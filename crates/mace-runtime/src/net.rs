//! Loopback TCP transport for the local Authority/Host endpoint.
//!
//! v0.0.1 scope is 127.0.0.1 only. The server binds an ephemeral port and
//! publishes `{port, pid, version, db_path}` as JSON to an endpoint file so
//! CLI clients can discover it without a fixed port.

use crate::host::Host;
use crate::ipc;
use mace_protocol::jsonrpc::JsonRpcRequest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// Published endpoint descriptor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EndpointInfo {
    pub port: u16,
    pub pid: u32,
    pub protocol_version: u32,
    pub host_version: String,
    #[serde(default)]
    pub db_path: Option<String>,
}

/// Default endpoint file location: `$MACE_STATE_DIR/authority.json`,
/// falling back to `<cwd>/.mace/authority.json`.
pub fn default_endpoint_path() -> PathBuf {
    if let Ok(dir) = std::env::var("MACE_STATE_DIR") {
        return Path::new(&dir).join("authority.json");
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(".mace")
        .join("authority.json")
}

/// User-level endpoint file shared by every project on this machine,
/// colocated with the plugin bundle cache. `serve` publishes here too so
/// clients whose cwd/env cannot see the project `.mace` copy (for example
/// an MCP server spawned without the caller's environment, XH-13) can
/// still discover the authority. Last writer wins when several
/// authorities run on one machine; project-scoped candidates are tried
/// first, so this is only a last resort.
pub fn shared_endpoint_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".local")
        .join("share")
        .join("mace")
        .join("authority.json")
}

/// Ordered endpoint file candidates for client discovery: the resolved
/// `primary` (explicit flag / `MACE_ENDPOINT` / default) first, then the
/// other canonical locations. Deduplicated; used by `serve` to publish
/// and by `rpc_failover` to recover from stale copies left behind by an
/// authority restart on a different port or path.
pub fn endpoint_candidates(primary: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![primary.to_path_buf()];
    let mut push = |p: PathBuf| {
        if !out.contains(&p) {
            out.push(p);
        }
    };
    if let Ok(dir) = std::env::var("MACE_STATE_DIR") {
        push(Path::new(&dir).join("authority.json"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        push(cwd.join(".mace").join("authority.json"));
    }
    push(shared_endpoint_path());
    out
}

fn write_endpoint_file(path: &Path, info: &EndpointInfo) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(info)?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, &bytes)?;
    std::fs::rename(&tmp, path)
}

/// Binds 127.0.0.1 (fixed `port` when given, otherwise ephemeral :0),
/// writes the endpoint file, and serves connections forever (one thread
/// per connection). Returns the bound port.
pub fn serve(
    host: Arc<Host>,
    endpoint_path: &Path,
    db_path: Option<&Path>,
    port: Option<u16>,
) -> std::io::Result<u16> {
    let bind = match port {
        Some(p) => format!("127.0.0.1:{p}"),
        None => "127.0.0.1:0".to_string(),
    };
    let listener = TcpListener::bind(&bind)?;
    let port = listener.local_addr()?.port();
    listener.set_nonblocking(false)?;

    let info = EndpointInfo {
        port,
        pid: std::process::id(),
        protocol_version: mace_protocol::types::PROTOCOL_VERSION,
        host_version: env!("CARGO_PKG_VERSION").to_string(),
        db_path: db_path.map(|p| p.to_string_lossy().to_string()),
    };
    // Publish to every canonical discovery location so clients resolving
    // any of them see this instance even when their cwd/env differs from
    // the server's (#110/XH-13 stale endpoint copy recovery). The primary
    // endpoint is required; alternates are best-effort because a service
    // manager may run us with an unwritable cwd (launchd cwd=/ on the
    // read-only system volume).
    for (i, target) in endpoint_candidates(endpoint_path).into_iter().enumerate() {
        if let Err(e) = write_endpoint_file(&target, &info) {
            if i == 0 {
                return Err(e);
            }
            eprintln!(
                "warning: cannot publish endpoint to {}: {e}",
                target.display()
            );
        }
    }

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let host = Arc::clone(&host);
                std::thread::spawn(move || {
                    let _ = serve_stream(stream, host);
                });
            }
            Err(e) => {
                eprintln!("accept error: {e}");
            }
        }
    }
    Ok(port)
}

fn serve_stream(stream: TcpStream, host: Arc<Host>) -> std::io::Result<()> {
    stream.set_nodelay(true)?;
    let handler = host.handler();
    let reader = stream.try_clone()?;
    let mut writer = stream;
    ipc::serve_connection(reader, &mut writer, handler)
}

/// Reads the endpoint file and connects. Returns a connected stream pair
/// (reader half wrapped by caller in BufReader).
pub fn connect(endpoint_path: &Path) -> Result<TcpStream, ConnectError> {
    let info = read_endpoint(endpoint_path)?;
    let addr = format!("127.0.0.1:{}", info.port);
    // Connect first: the pid probe shells out to `kill -0`, which sandboxed
    // agent shells can deny — a false "stale endpoint" while the authority
    // is healthy (#399). The TCP connect is the authoritative check; the
    // pid probe only classifies a refused connection as stale vs
    // unreachable.
    match TcpStream::connect(&addr) {
        Ok(stream) => {
            stream.set_nodelay(true)?;
            Ok(stream)
        }
        Err(e) => {
            // Stale requires positive evidence: a refused/failed connect
            // plus a pid probe that *ran* and reported the process dead.
            // Sandboxed agent shells can deny both the TCP connect and the
            // `kill -0` probe — reporting "stale endpoint" there is a false
            // positive while the authority is healthy (#438).
            if pid_state(info.pid) == Some(false) {
                return Err(ConnectError::StaleEndpoint(format!(
                    "endpoint pid {} is not running",
                    info.pid
                )));
            }
            Err(ConnectError::Unreachable(format!("{addr}: {e}")))
        }
    }
}

#[derive(Debug)]
pub enum ConnectError {
    Io(std::io::Error),
    StaleEndpoint(String),
    Unreachable(String),
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConnectError::Io(e) => write!(f, "io: {e}"),
            ConnectError::StaleEndpoint(m) => write!(f, "stale endpoint: {m}"),
            ConnectError::Unreachable(m) => write!(f, "unreachable: {m}"),
        }
    }
}

impl std::error::Error for ConnectError {}

impl From<std::io::Error> for ConnectError {
    fn from(e: std::io::Error) -> Self {
        ConnectError::Io(e)
    }
}

fn read_endpoint(path: &Path) -> Result<EndpointInfo, ConnectError> {
    let bytes = std::fs::read(path)
        .map_err(|e| ConnectError::Unreachable(format!("cannot read {}: {e}", path.display())))?;
    serde_json::from_slice(&bytes)
        .map_err(|e| ConnectError::Unreachable(format!("bad endpoint file: {e}")))
}

/// Best-effort local process liveness probe used by endpoint validation
/// and launch reconciliation (#376).
pub fn pid_alive(pid: u32) -> bool {
    match pid_state(pid) {
        Some(alive) => alive,
        // unix probe spawn denied → dead (unchanged); platforms without a
        // probe stay advisory-alive.
        None => !cfg!(unix),
    }
}

/// Tri-state liveness probe: `Some(alive)` when the probe ran,
/// `None` when it could not (e.g. sandbox denies the `kill` spawn).
/// `connect` needs the distinction — an unavailable probe is not proof
/// of a dead endpoint (#438).
fn pid_state(pid: u32) -> Option<bool> {
    #[cfg(unix)]
    {
        // Linux: /proc needs no external binary (minimal containers may
        // lack procps, so `kill -0` is not reliable there).
        if Path::new("/proc").is_dir() {
            return Some(Path::new(&format!("/proc/{pid}")).exists());
        }
        // Other unixes (macOS): `kill -0` semantics via the kill binary.
        let rc = std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        match rc {
            Ok(s) => Some(s.success()),
            Err(_) => None,
        }
    }
    #[cfg(windows)]
    {
        // OpenProcess probe is heavier than the TCP connect the caller
        // performs anyway; treat the pid check as advisory on Windows.
        let _ = pid;
        None
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        None
    }
}

/// One blocking RPC round-trip over a fresh connection.
pub fn rpc(endpoint_path: &Path, request: &JsonRpcRequest) -> Result<Value, RpcError> {
    rpc_timeout(endpoint_path, request, Duration::from_secs(30))
}

/// RPC with endpoint failover: tries `primary` first, then the other
/// canonical endpoint files from [`endpoint_candidates`]. Falls back only
/// on connect-stage failures (missing/unreadable file, stale pid,
/// refused connection); a reachable endpoint that answers with a
/// protocol or remote error is authoritative and is not bypassed.
pub fn rpc_failover(
    primary: &Path,
    request: &JsonRpcRequest,
    read_timeout: Duration,
) -> Result<Value, RpcError> {
    rpc_try_candidates(&endpoint_candidates(primary), request, read_timeout)
}

fn rpc_try_candidates(
    candidates: &[PathBuf],
    request: &JsonRpcRequest,
    read_timeout: Duration,
) -> Result<Value, RpcError> {
    let mut last_connect = None;
    for candidate in candidates {
        match rpc_timeout(candidate, request, read_timeout) {
            Ok(v) => return Ok(v),
            Err(e @ (RpcError::Io(_) | RpcError::Protocol(_) | RpcError::Remote { .. })) => {
                return Err(e);
            }
            Err(e) => last_connect = Some(e),
        }
    }
    Err(last_connect.unwrap_or(RpcError::Connect("no endpoint candidates".into())))
}

/// One blocking RPC round-trip with an explicit read timeout. Long-poll
/// methods such as `delivery.await` need a timeout exceeding their server
/// side wait.
pub fn rpc_timeout(
    endpoint_path: &Path,
    request: &JsonRpcRequest,
    read_timeout: Duration,
) -> Result<Value, RpcError> {
    let stream = connect(endpoint_path).map_err(|e| RpcError::Connect(e.to_string()))?;
    stream
        .set_read_timeout(Some(read_timeout))
        .map_err(|e| RpcError::Io(e.to_string()))?;
    let mut reader = std::io::BufReader::new(
        stream
            .try_clone()
            .map_err(|e| RpcError::Io(e.to_string()))?,
    );
    let mut writer = stream;
    let response = ipc::call(&mut writer, &mut reader, request)
        .map_err(|e| RpcError::Protocol(e.to_string()))?;
    if let Some(err) = response.error {
        return Err(RpcError::Remote {
            code: err.code,
            mace_code: err.mace_code.map(|c| format!("{c:?}")),
            message: err.message,
        });
    }
    Ok(response.result.unwrap_or(Value::Null))
}

#[derive(Debug)]
pub enum RpcError {
    Connect(String),
    Io(String),
    Protocol(String),
    Remote {
        code: i64,
        mace_code: Option<String>,
        message: String,
    },
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RpcError::Connect(m) => write!(f, "connect: {m}"),
            RpcError::Io(m) => write!(f, "io: {m}"),
            RpcError::Protocol(m) => write!(f, "protocol: {m}"),
            RpcError::Remote { code, message, .. } => write!(f, "remote {code}: {message}"),
        }
    }
}

impl std::error::Error for RpcError {}

#[cfg(test)]
mod tests {
    use super::*;
    use mace_protocol::methods;
    use std::sync::atomic::{AtomicU32, Ordering};

    static TEST_DIR_SEQ: AtomicU32 = AtomicU32::new(0);

    fn test_dir(name: &str) -> PathBuf {
        let n = TEST_DIR_SEQ.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "mace-net-test-{}-{}-{}",
            name,
            std::process::id(),
            n
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn dead_port() -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    }

    fn endpoint_info(port: u16) -> EndpointInfo {
        EndpointInfo {
            port,
            pid: std::process::id(),
            protocol_version: mace_protocol::types::PROTOCOL_VERSION,
            host_version: "test".into(),
            db_path: None,
        }
    }

    /// Minimal serve loop that publishes only the given endpoint file, so
    /// tests do not touch the canonical discovery locations.
    fn spawn_test_server(dir: &Path) -> PathBuf {
        let host: &'static Arc<Host> = Box::leak(Box::new(Arc::new(Host::in_memory().unwrap())));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let endpoint = dir.join("authority.json");
        write_endpoint_file(&endpoint, &endpoint_info(port)).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        let host = Arc::clone(host);
                        std::thread::spawn(move || {
                            let _ = serve_stream(stream, host);
                        });
                    }
                    Err(_) => break,
                }
            }
        });
        endpoint
    }

    #[test]
    fn endpoint_candidates_primary_first_dedup_shared_last() {
        let primary = PathBuf::from("/tmp/custom-ep.json");
        let candidates = endpoint_candidates(&primary);
        assert_eq!(candidates[0], primary);
        assert_eq!(candidates.last().unwrap(), &shared_endpoint_path());
        let mut deduped = candidates.clone();
        deduped.dedup();
        assert_eq!(candidates.len(), deduped.len());
    }

    #[test]
    fn rpc_try_candidates_fails_over_stale_endpoint() {
        let dir = test_dir("failover");
        let live = spawn_test_server(&dir);
        // Stale copy: live pid but a port nothing listens on.
        let stale = dir.join("stale.json");
        write_endpoint_file(&stale, &endpoint_info(dead_port())).unwrap();

        let req = JsonRpcRequest::new(methods::method::HOST_STATUS, Value::Null);
        let res = rpc_try_candidates(&[stale, live], &req, Duration::from_secs(5))
            .expect("failover should reach the live endpoint");
        assert!(res.get("host_instance_id").is_some() || res.is_object());
    }

    #[test]
    fn rpc_try_candidates_primary_error_is_authoritative() {
        let dir = test_dir("authoritative");
        let live = spawn_test_server(&dir);
        let stale = dir.join("stale.json");
        write_endpoint_file(&stale, &endpoint_info(dead_port())).unwrap();

        // Unknown method: the reachable endpoint's error must be
        // returned, not bypassed to the next candidate.
        let req = JsonRpcRequest::new("no.such.method", Value::Null);
        let err = rpc_try_candidates(&[live, stale], &req, Duration::from_secs(5))
            .expect_err("remote error expected");
        assert!(matches!(
            err,
            RpcError::Remote { .. } | RpcError::Protocol(_)
        ));
    }

    #[test]
    fn rpc_try_candidates_all_stale_returns_connect_error() {
        let dir = test_dir("allstale");
        let a = dir.join("a.json");
        let b = dir.join("b.json");
        write_endpoint_file(&a, &endpoint_info(dead_port())).unwrap();
        write_endpoint_file(&b, &endpoint_info(dead_port())).unwrap();
        let req = JsonRpcRequest::new(methods::method::HOST_STATUS, Value::Null);
        let err = rpc_try_candidates(&[a, b], &req, Duration::from_secs(5))
            .expect_err("all endpoints dead");
        assert!(matches!(err, RpcError::Connect(_)));
    }
}
