//! `mace launch` — spawn a participant session via a configured command
//! template (#376).
//!
//! The bearer selects *which* participant joins and *what* it should do;
//! the spawn itself is a mechanical, policy-checked action: the command
//! template is deployment configuration (same trust level as
//! `watch --wake-command`), placeholders are substituted by Mace, and the
//! child runs detached with `MACE_PARTICIPANT_ID` injected so plugin hooks
//! auto-bind the new native session to the declared participant.
//!
//! With `--marker`, the launch goes through the authority-side execution
//! record (TD §12.3 local target): `admin.execution.prepare` authorizes
//! the spawn (current bearer only, one live execution per
//! marker+participant, `operation_id` idempotent), the local spawn is
//! reconciled through `.mace/spawn-<operation>.json`, and the observed
//! outcome is reported back via `admin.execution.report`. Without
//! `--marker` the legacy local-only path is kept for ad-hoc launches.
//!
//! Remote targets, grants, and quiesce wiring remain with the Execution
//! Host work (M2 #23–#26, transfer #378).

use mace_core::ids::ParticipantId;
use mace_protocol::jsonrpc::JsonRpcRequest;
use mace_protocol::methods;
use mace_runtime::net;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// One launch request: who joins, under which marker, doing what.
pub struct LaunchSpec {
    pub participant_id: String,
    pub marker_id: Option<String>,
    /// Command template; `{participant_id}`, `{marker_id}` and `{prompt}`
    /// placeholders are substituted. Unknown placeholders are preserved.
    pub command: String,
    pub prompt: Option<String>,
    pub cwd: PathBuf,
    pub label: Option<String>,
    /// Idempotency key for the authority-side spawn record; a fresh UUID
    /// is generated when absent. Reuse it to reconcile a retried launch.
    pub operation_id: Option<String>,
    /// Bearer execution issuing the launch. Resolved from the caller's
    /// `MACE_PARTICIPANT_ID` session binding when absent.
    pub requester_execution_id: Option<String>,
}

/// Render the launch command template. Unknown `{...}` groups are left
/// untouched so harness commands can keep their own arguments.
pub fn render_launch_command(template: &str, spec: &LaunchSpec) -> String {
    render_with_prompt(template, spec, spec.prompt.as_deref().unwrap_or(""))
}

fn render_with_prompt(template: &str, spec: &LaunchSpec, prompt: &str) -> String {
    let fields: [(&str, String); 3] = [
        ("participant_id", spec.participant_id.clone()),
        ("marker_id", spec.marker_id.clone().unwrap_or_default()),
        ("prompt", prompt.to_string()),
    ];
    let mut out = template.to_string();
    for (name, value) in fields {
        out = out.replace(&format!("{{{name}}}"), &value);
    }
    out
}

/// Shell expansion that resolves to the `MACE_LAUNCH_PROMPT` env var at
/// spawn time. `{prompt}` in the *spawned* command line is rendered to
/// this reference instead of the literal prompt so prompt text never
/// passes through shell parsing — backticks, `$()`, quotes and
/// newlines in a prompt must not corrupt or inject into the worker
/// command (#444). Templates must still quote the placeholder
/// (`"{prompt}"`), exactly as before.
#[cfg(unix)]
const SPAWN_PROMPT_REF: &str = "${MACE_LAUNCH_PROMPT}";
#[cfg(windows)]
const SPAWN_PROMPT_REF: &str = "%MACE_LAUNCH_PROMPT%";
#[cfg(not(any(unix, windows)))]
const SPAWN_PROMPT_REF: &str = "${MACE_LAUNCH_PROMPT}";

/// Command line actually handed to the spawn shell: identical to
/// `render_launch_command` except `{prompt}` becomes `SPAWN_PROMPT_REF`.
fn render_spawn_command(template: &str, spec: &LaunchSpec) -> String {
    render_with_prompt(template, spec, SPAWN_PROMPT_REF)
}

/// Spawn the rendered command detached so it survives this CLI process.
/// stdout+stderr go to `log_path`; stdin is closed. Returns the child pid.
fn spawn_detached_shell(
    line: &str,
    cwd: &Path,
    log_path: &Path,
    participant_id: &str,
    prompt: Option<&str>,
) -> std::io::Result<u32> {
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    let log_err = log.try_clone()?;
    // nohup ignores SIGHUP so the session survives terminal close; its own
    // process group escapes harness process-group kills (#390). Windows
    // uses a detached, windowless cmd. All inherit MACE_PARTICIPANT_ID.
    #[cfg(unix)]
    let child = {
        let mut cmd = Command::new("nohup");
        cmd.arg("sh")
            .arg("-c")
            .arg(line)
            .current_dir(cwd)
            .env("MACE_PARTICIPANT_ID", participant_id)
            .env("MACE_LAUNCH_PROMPT", prompt.unwrap_or(""))
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err));
        crate::daemon::detach_process_group(&mut cmd);
        cmd.spawn()?
    };
    #[cfg(windows)]
    let child = {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", line])
            .current_dir(cwd)
            .env("MACE_PARTICIPANT_ID", participant_id)
            .env("MACE_LAUNCH_PROMPT", prompt.unwrap_or(""))
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err))
            .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW);
        cmd.spawn()?
    };
    #[cfg(not(any(unix, windows)))]
    let child = {
        let _ = (log, log_err);
        Command::new("sh")
            .arg("-c")
            .arg(line)
            .current_dir(cwd)
            .env("MACE_PARTICIPANT_ID", participant_id)
            .env("MACE_LAUNCH_PROMPT", prompt.unwrap_or(""))
            .stdin(Stdio::null())
            .spawn()?
    };
    Ok(child.id())
}

fn rpc_call(endpoint: &Path, method: &str, params: Value) -> Result<Value, String> {
    net::rpc_timeout(
        endpoint,
        &JsonRpcRequest::new(method, params),
        std::time::Duration::from_secs(30),
    )
    .map_err(|e| e.to_string())
}

/// Resolve the bearer execution issuing this launch: explicit flag, then
/// the caller's `MACE_PARTICIPANT_ID` session binding.
fn resolve_requester_execution(endpoint: &Path, explicit: Option<&str>) -> Result<String, String> {
    if let Some(e) = explicit {
        return Ok(e.to_string());
    }
    if let Ok(pid_str) = std::env::var("MACE_PARTICIPANT_ID") {
        if let Ok(pid) = pid_str.parse::<ParticipantId>() {
            if let Ok(r) = rpc_call(
                endpoint,
                methods::method::ADMIN_SESSION_FIND,
                json!({"participant_id": pid}),
            ) {
                if let Some(eid) = r["bindings"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|b| b["execution_id"].as_str())
                {
                    return Ok(eid.to_string());
                }
            }
        }
    }
    Err(
        "cannot resolve requester execution; pass --requester-execution <uuid> \
         (the marker's bearer_execution_id from `mace marker inspect`)"
            .into(),
    )
}

/// Local spawn reconciliation record. Written next to the authority
/// endpoint (`.mace/spawn-<operation>.json`) so a retried `mace launch`
/// with the same operation_id can tell "never spawned" apart from
/// "spawn outcome unknown" — the latter must not be respawned blindly.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct SpawnRecord {
    operation_id: String,
    execution_id: String,
    /// intent = about to spawn (outcome unknown if found without pid);
    /// spawned = process started, pid recorded; failed = spawn errored.
    stage: String,
    pid: Option<u32>,
    ts: u64,
}

fn spawn_record_path(dir: &Path, operation_id: &str) -> PathBuf {
    let safe: String = operation_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    dir.join(format!("spawn-{safe}.json"))
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn read_spawn_record(path: &Path, operation_id: &str) -> Result<Option<SpawnRecord>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let rec: SpawnRecord =
                serde_json::from_str(&text).map_err(|e| format!("bad spawn record: {e}"))?;
            if rec.operation_id != operation_id {
                return Err(format!(
                    "spawn record {} belongs to operation {}, not {operation_id}",
                    path.display(),
                    rec.operation_id
                ));
            }
            Ok(Some(rec))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read spawn record: {e}")),
    }
}

fn write_spawn_record(path: &Path, rec: &SpawnRecord) -> Result<(), String> {
    let text = serde_json::to_string_pretty(rec).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("cannot write spawn record: {e}"))
}

/// `admin.execution.report` wrapper; failures are reported to stderr but
/// never mask the launch outcome the caller already observed.
fn report_state(endpoint: &Path, execution_id: &str, state: &str) {
    if let Err(e) = rpc_call(
        endpoint,
        methods::method::ADMIN_EXECUTION_REPORT,
        json!({"execution_id": execution_id, "state": state}),
    ) {
        eprintln!("warning: execution report ({state}) failed: {e}");
    }
}

/// Marker-scoped launch: authority prepare → reconcile → spawn → report.
fn run_execution_launch(
    endpoint: &Path,
    json_out: bool,
    spec: &LaunchSpec,
    marker_id: &str,
    dir: &Path,
    rendered: &str,
    log_path: &Path,
) -> std::process::ExitCode {
    use std::process::ExitCode;
    let requester =
        match resolve_requester_execution(endpoint, spec.requester_execution_id.as_deref()) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        };
    let operation_id = spec
        .operation_id
        .clone()
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let prep = match rpc_call(
        endpoint,
        methods::method::ADMIN_EXECUTION_PREPARE,
        json!({
            "operation_id": operation_id,
            "marker_id": marker_id,
            "participant_id": spec.participant_id,
            "requester_execution_id": requester,
        }),
    ) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: execution prepare failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    let execution_id = prep["execution_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let deduplicated = prep["deduplicated"].as_bool().unwrap_or(false);
    let exec_state = prep["state"].as_str().unwrap_or_default().to_string();
    if execution_id.is_empty() {
        eprintln!("error: execution prepare returned no execution_id");
        return ExitCode::FAILURE;
    }

    let rec_path = spawn_record_path(dir, &operation_id);
    let prior = match read_spawn_record(&rec_path, &operation_id) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    // Terminal executions never respawn.
    if matches!(exec_state.as_str(), "completed" | "failed" | "cancelled") {
        eprintln!(
            "error: execution {execution_id} is already {exec_state}; not respawning \
             (use a new --operation-id for a fresh launch)"
        );
        return ExitCode::FAILURE;
    }

    // Reconcile: an intent record without a pid means a previous attempt
    // died between prepare and spawn — the outcome is unknown, so do not
    // blindly respawn.
    if let Some(rec) = &prior {
        if rec.stage == "intent" && rec.pid.is_none() {
            eprintln!(
                "error: previous launch of operation {operation_id} has unknown outcome \
                 (record {}). Inspect the process list, then either remove the record \
                 to allow a respawn or use a new --operation-id",
                rec_path.display()
            );
            return ExitCode::FAILURE;
        }
        if let Some(pid) = rec.pid {
            if net::pid_alive(pid) {
                // Authority may already know (reported earlier) or not;
                // reporting running again is idempotent.
                report_state(endpoint, &execution_id, "running");
                let record = json!({
                    "participant_id": spec.participant_id,
                    "marker_id": marker_id,
                    "execution_id": execution_id,
                    "operation_id": operation_id,
                    "pid": pid,
                    "command": rendered,
                    "log_path": log_path.display().to_string(),
                    "cwd": spec.cwd.display().to_string(),
                    "deduplicated": deduplicated,
                    "already_running": true,
                });
                if json_out {
                    println!("{}", serde_json::to_string_pretty(&record).unwrap());
                } else {
                    println!(
                        "participant {} already running (pid {}, execution {})",
                        spec.participant_id, pid, execution_id
                    );
                }
                return ExitCode::SUCCESS;
            }
            // Recorded pid is gone: outcome unknown (clean exit vs crash
            // is indistinguishable). Do not respawn under this operation.
            report_state(endpoint, &execution_id, "unknown");
            eprintln!(
                "error: recorded launch pid {pid} is gone; outcome unknown — not \
                 respawning operation {operation_id} (record {})",
                rec_path.display()
            );
            return ExitCode::FAILURE;
        }
    }

    // Authority believes the execution is already live but no usable local
    // record exists — likely spawned elsewhere or the record was lost.
    // Refuse rather than risk a duplicate process.
    if deduplicated && matches!(exec_state.as_str(), "starting" | "running" | "idle") {
        eprintln!(
            "error: execution {execution_id} is {exec_state} per the authority but no \
             live local spawn record exists; not respawning (operation {operation_id})"
        );
        return ExitCode::FAILURE;
    }

    // Fresh spawn: record intent first so an interrupted attempt is
    // detectable as unknown rather than silently repeated.
    let intent = SpawnRecord {
        operation_id: operation_id.clone(),
        execution_id: execution_id.clone(),
        stage: "intent".into(),
        pid: None,
        ts: now_secs(),
    };
    if let Err(e) = write_spawn_record(&rec_path, &intent) {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }
    let spawn_line = render_spawn_command(&spec.command, spec);
    match spawn_detached_shell(
        &spawn_line,
        &spec.cwd,
        log_path,
        &spec.participant_id,
        spec.prompt.as_deref(),
    ) {
        Ok(pid_num) => {
            let spawned = SpawnRecord {
                stage: "spawned".into(),
                pid: Some(pid_num),
                ..intent
            };
            if let Err(e) = write_spawn_record(&rec_path, &spawned) {
                eprintln!("warning: cannot update spawn record: {e}");
            }
            report_state(endpoint, &execution_id, "running");
            let record = json!({
                "participant_id": spec.participant_id,
                "marker_id": marker_id,
                "execution_id": execution_id,
                "operation_id": operation_id,
                "pid": pid_num,
                "command": rendered,
                "log_path": log_path.display().to_string(),
                "cwd": spec.cwd.display().to_string(),
                "deduplicated": deduplicated,
            });
            if json_out {
                println!("{}", serde_json::to_string_pretty(&record).unwrap());
            } else {
                println!(
                    "launched participant {} (pid {}, execution {}, log {})",
                    spec.participant_id,
                    pid_num,
                    execution_id,
                    log_path.display()
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            let failed = SpawnRecord {
                stage: "failed".into(),
                ..intent
            };
            let _ = write_spawn_record(&rec_path, &failed);
            report_state(endpoint, &execution_id, "failed");
            eprintln!("error: launch spawn failed: {e}");
            ExitCode::FAILURE
        }
    }
}

/// `mace launch` entry: ensure the participant is registered, render and
/// spawn the command, report the launch record.
pub fn run(endpoint: &Path, json_out: bool, spec: LaunchSpec) -> std::process::ExitCode {
    use std::process::ExitCode;
    if spec.command.trim().is_empty() {
        eprintln!("error: --command must be non-empty");
        return ExitCode::from(2);
    }
    // Register the participant idempotently so deliveries can address it
    // before its first session binds (same rule as `goal start`, #375).
    let pid: ParticipantId = match spec.participant_id.parse() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: invalid --participant UUID: {e}");
            return ExitCode::from(2);
        }
    };
    let existing = rpc_call(
        endpoint,
        methods::method::ADMIN_PARTICIPANT_GET,
        json!({"participant_id": pid}),
    );
    let registered = existing
        .as_ref()
        .ok()
        .and_then(|r| r["participant"].as_object().cloned());
    if registered.is_none() {
        if let Err(e) = rpc_call(
            endpoint,
            methods::method::ADMIN_PARTICIPANT_REGISTER,
            json!({"participant": {
                "participant_id": pid,
                "binding_kinds": [],
                "wait_refs": [],
                "capability_profile_ref": "default",
                "status": "registered",
            }}),
        ) {
            eprintln!("error: participant register failed: {e}");
            return ExitCode::FAILURE;
        }
    }

    let rendered = render_launch_command(&spec.command, &spec);
    // Log file lives next to the authority endpoint (.mace/launch-*.log).
    let dir = endpoint
        .parent()
        .map(Path::to_path_buf)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let label = spec
        .label
        .clone()
        .unwrap_or_else(|| spec.participant_id.chars().take(8).collect());
    let log_path = dir.join(format!("launch-{stamp}-{label}.log"));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("error: cannot create {}: {e}", dir.display());
        return ExitCode::FAILURE;
    }

    // Marker-scoped launches go through the authority execution record;
    // marker-less launches keep the legacy local-only path.
    if let Some(marker_id) = &spec.marker_id {
        return run_execution_launch(
            endpoint, json_out, &spec, marker_id, &dir, &rendered, &log_path,
        );
    }

    // MACE_PARTICIPANT_ID is injected into the child environment so plugin
    // hooks auto-bind the new native session to the declared participant.
    // The prompt travels via MACE_LAUNCH_PROMPT, never through shell
    // parsing (#444); `rendered` stays literal for the launch record.
    let spawn_line = render_spawn_command(&spec.command, &spec);
    match spawn_detached_shell(
        &spawn_line,
        &spec.cwd,
        &log_path,
        &spec.participant_id,
        spec.prompt.as_deref(),
    ) {
        Ok(pid_num) => {
            let record = json!({
                "participant_id": spec.participant_id,
                "marker_id": spec.marker_id,
                "pid": pid_num,
                "command": rendered,
                "log_path": log_path.display().to_string(),
                "cwd": spec.cwd.display().to_string(),
            });
            if json_out {
                println!("{}", serde_json::to_string_pretty(&record).unwrap());
            } else {
                println!(
                    "launched participant {} (pid {}, log {})",
                    spec.participant_id,
                    pid_num,
                    log_path.display()
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: launch spawn failed: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> LaunchSpec {
        LaunchSpec {
            participant_id: "pid-1".into(),
            marker_id: Some("m-1".into()),
            command: String::new(),
            prompt: Some("do it".into()),
            cwd: PathBuf::from("."),
            label: None,
            operation_id: None,
            requester_execution_id: None,
        }
    }

    #[test]
    fn render_substitutes_known_placeholders() {
        let mut s = spec();
        s.command =
            "agent opencode minimax -- run \"{prompt}\" --for {participant_id} on {marker_id}"
                .into();
        assert_eq!(
            render_launch_command(&s.command, &s),
            "agent opencode minimax -- run \"do it\" --for pid-1 on m-1"
        );
    }

    #[test]
    fn render_keeps_unknown_braces_and_empty_marker() {
        let mut s = spec();
        s.marker_id = None;
        s.command = "run {prompt} {custom} {marker_id}".into();
        assert_eq!(render_launch_command(&s.command, &s), "run do it {custom} ");
    }

    #[test]
    fn spawn_line_routes_prompt_through_env_ref() {
        // #444: the spawned command must not embed prompt text — shell
        // metacharacters in a prompt would otherwise be interpreted.
        let mut s = spec();
        s.prompt = Some("echo `id` $(whoami) \"quoted\"".into());
        s.command = "agent --run \"{prompt}\" --for {participant_id}".into();
        let spawn = render_spawn_command(&s.command, &s);
        assert!(!spawn.contains("`id`"));
        assert!(
            spawn.contains("\"${MACE_LAUNCH_PROMPT}\"")
                || spawn.contains("\"%MACE_LAUNCH_PROMPT%\"")
        );
        assert!(spawn.contains("--for pid-1"));
        // The record-facing render still shows the literal prompt.
        assert!(render_launch_command(&s.command, &s).contains("`id`"));
    }
}
