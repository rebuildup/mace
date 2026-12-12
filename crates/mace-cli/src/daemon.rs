//! `mace authority` lifecycle helpers: status probe and on-demand spawn.
//!
//! The authority is per-project: clients discover it through the endpoint
//! file (`$MACE_STATE_DIR/authority.json` or `./.mace/authority.json`).
//! `ensure` respawns `mace authority serve` detached when the endpoint is
//! missing or stale so hooks/watch/CLI work in a normal dev shell without a
//! manually started daemon. Set `MACE_AUTHORITY_AUTOSTART=0` to disable.

use mace_protocol::jsonrpc::JsonRpcRequest;
use mace_protocol::methods;
use mace_runtime::net::{self, EndpointInfo};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long `ensure` waits for a freshly spawned authority to publish a
/// reachable endpoint before giving up.
pub const READY_TIMEOUT: Duration = Duration::from_secs(15);
const READY_POLL: Duration = Duration::from_millis(100);
/// Spawn lock is considered stale after this age; a live spawner refreshes
/// it implicitly by finishing (removal) well within the window.
const LOCK_STALE: Duration = Duration::from_secs(120);

/// Autostart can be disabled per environment (hooks, CI, debugging).
pub fn autostart_disabled() -> bool {
    std::env::var("MACE_AUTHORITY_AUTOSTART")
        .map(|v| v == "0" || v.eq_ignore_ascii_case("false"))
        .unwrap_or(false)
}

/// Read the endpoint descriptor without connecting.
pub fn read_endpoint(endpoint_path: &Path) -> Option<EndpointInfo> {
    let bytes = std::fs::read(endpoint_path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Cheap liveness probe: TCP connect plus a `host.status` round-trip.
/// Returns the endpoint info on success.
pub fn probe(endpoint_path: &Path) -> Result<EndpointInfo, String> {
    let info = read_endpoint(endpoint_path)
        .ok_or_else(|| format!("no endpoint file at {}", endpoint_path.display()))?;
    net::rpc_timeout(
        endpoint_path,
        &JsonRpcRequest::new(methods::method::HOST_STATUS, Value::Null),
        Duration::from_secs(3),
    )
    .map_err(|e| e.to_string())?;
    Ok(info)
}

/// DB path a respawned authority should use: prefer the `db_path` recorded
/// in the existing endpoint file so a respawn never silently switches to a
/// different database; fall back to `authority.db` next to the endpoint.
pub(crate) fn resolve_db_path(endpoint_path: &Path) -> PathBuf {
    if let Some(info) = read_endpoint(endpoint_path) {
        if let Some(db) = info.db_path {
            let p = PathBuf::from(db);
            if p.is_absolute() {
                return p;
            }
        }
    }
    endpoint_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("authority.db")
}

fn spawn_lock_path(endpoint_path: &Path) -> PathBuf {
    endpoint_path.with_file_name("authority.spawn.lock")
}

/// Try to create the spawn lock. Returns true when this process owns it.
fn acquire_lock(lock: &Path) -> bool {
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(lock)
    {
        Ok(mut f) => {
            use std::io::Write;
            let _ = writeln!(f, "{}", std::process::id());
            true
        }
        Err(_) => {
            // Stale lock from a crashed spawner: remove and retry once.
            if let Ok(meta) = std::fs::metadata(lock) {
                if meta
                    .modified()
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .map(|e| e > LOCK_STALE)
                    .unwrap_or(false)
                {
                    let _ = std::fs::remove_file(lock);
                    return acquire_lock(lock);
                }
            }
            false
        }
    }
}

/// Spawn `mace authority serve` detached so it survives the caller.
/// stderr goes to `authority.log` next to the endpoint file.
fn spawn_serve(mace: &Path, db: &Path, endpoint: &Path) -> std::io::Result<()> {
    let log_path = endpoint
        .parent()
        .map(|d| d.join("authority.log"))
        .unwrap_or_else(|| PathBuf::from("authority.log"));
    let log_err = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    let serve_args = [
        "authority".to_string(),
        "serve".to_string(),
        "--db".to_string(),
        db.to_string_lossy().to_string(),
        "--endpoint".to_string(),
        endpoint.to_string_lossy().to_string(),
    ];
    spawn_detached(mace, &serve_args, log_err).map(|_| ())
}

/// Put the spawned child in its own process group so harness
/// process-group cleanup cannot reap it (#390). `nohup` alone only
/// ignores SIGHUP; agents that kill the whole foreground process group
/// still take the child down. A separate process group keeps the child
/// out of that kill's target set, and `nohup` covers terminal SIGHUP.
/// No-op semantics on non-unix targets (Windows uses DETACHED_PROCESS).
#[cfg(unix)]
pub(crate) fn detach_process_group(cmd: &mut Command) {
    use std::os::unix::process::CommandExt;
    // group 0 asks the kernel to make the child a process-group leader.
    cmd.process_group(0);
}

// Only referenced from cfg(unix) call sites; Windows detaches via
// DETACHED_PROCESS instead.
#[cfg(not(unix))]
#[allow(dead_code)]
pub(crate) fn detach_process_group(_cmd: &mut Command) {}

#[cfg(unix)]
pub(crate) fn spawn_detached(
    mace: &Path,
    args: &[String],
    log_err: std::fs::File,
) -> std::io::Result<u32> {
    // nohup ignores SIGHUP so the daemon survives terminal close; its own
    // process group escapes harness process-group kills (#390).
    let mut cmd = Command::new("nohup");
    cmd.arg(mace)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_err));
    detach_process_group(&mut cmd);
    Ok(cmd.spawn()?.id())
}

#[cfg(windows)]
pub(crate) fn spawn_detached(
    mace: &Path,
    args: &[String],
    log_err: std::fs::File,
) -> std::io::Result<u32> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = Command::new(mace);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_err))
        .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW);
    Ok(cmd.spawn()?.id())
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn spawn_detached(
    mace: &Path,
    args: &[String],
    log_err: std::fs::File,
) -> std::io::Result<u32> {
    let mut cmd = Command::new(mace);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_err));
    Ok(cmd.spawn()?.id())
}

/// Ensure a reachable authority for `endpoint_path`, spawning one if needed.
/// `ready_timeout` bounds the wait for a spawned authority to publish a
/// reachable endpoint. Returns a JSON status object.
pub fn ensure(endpoint_path: &Path, ready_timeout: Duration) -> Value {
    if let Ok(info) = probe(endpoint_path) {
        return json!({
            "running": true,
            "spawned": false,
            "pid": info.pid,
            "port": info.port,
            "db_path": info.db_path,
        });
    }
    if autostart_disabled() {
        return json!({"running": false, "spawned": false, "error": "autostart disabled (MACE_AUTHORITY_AUTOSTART=0)"});
    }
    let mace = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            return json!({"running": false, "spawned": false, "error": format!("cannot resolve current exe: {e}")});
        }
    };
    let db = resolve_db_path(endpoint_path);
    if let Some(parent) = endpoint_path.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return json!({"running": false, "spawned": false, "error": format!("cannot create endpoint dir: {e}")});
        }
    }
    if let Some(parent) = db.parent() {
        if let Err(e) = std::fs::create_dir_all(parent) {
            return json!({"running": false, "spawned": false, "error": format!("cannot create db dir: {e}")});
        }
    }
    let lock = spawn_lock_path(endpoint_path);
    let _guard = LockGuard(lock.clone());
    if !acquire_lock(&lock) {
        // Another process is spawning; wait for it to publish the endpoint.
        let deadline = Instant::now() + ready_timeout;
        while Instant::now() < deadline {
            if let Ok(info) = probe(endpoint_path) {
                return json!({
                    "running": true,
                    "spawned": false,
                    "spawned_by_peer": true,
                    "pid": info.pid,
                    "port": info.port,
                });
            }
            std::thread::sleep(READY_POLL);
        }
        return json!({"running": false, "spawned": false, "error": "spawn already in progress but endpoint never became ready"});
    }
    if let Err(e) = spawn_serve(&mace, &db, endpoint_path) {
        return json!({"running": false, "spawned": false, "error": format!("spawn failed: {e}")});
    }
    let deadline = Instant::now() + ready_timeout;
    while Instant::now() < deadline {
        if let Ok(info) = probe(endpoint_path) {
            return json!({
                "running": true,
                "spawned": true,
                "pid": info.pid,
                "port": info.port,
                "db_path": info.db_path,
            });
        }
        std::thread::sleep(READY_POLL);
    }
    json!({"running": false, "spawned": true, "error": "spawned but endpoint never became ready (see authority.log)"})
}

/// Removes the spawn lock on drop so a panicking ensure cannot wedge peers.
struct LockGuard(PathBuf);

impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_db_prefers_recorded_db_path() {
        let dir = std::env::temp_dir().join(format!("mace-daemon-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ep = dir.join("authority.json");
        let custom_db = dir.join("custom").join("auth.db");
        std::fs::write(
            &ep,
            serde_json::to_vec(&json!({
                "port": 1, "pid": 1, "protocol_version": 1,
                "host_version": "test", "db_path": custom_db.to_string_lossy(),
            }))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(resolve_db_path(&ep), custom_db);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn resolve_db_falls_back_to_endpoint_sibling() {
        let dir = std::env::temp_dir().join(format!("mace-daemon-test2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ep = dir.join("authority.json");
        assert_eq!(resolve_db_path(&ep), dir.join("authority.db"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn probe_reports_missing_endpoint() {
        let dir = std::env::temp_dir().join(format!("mace-daemon-test3-{}", std::process::id()));
        let ep = dir.join("authority.json");
        assert!(probe(&ep).is_err());
        assert!(read_endpoint(&ep).is_none());
    }
}
