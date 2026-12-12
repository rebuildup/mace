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
//! This is the local-target minimum of TD §12.3 `execution.start`: remote
//! targets, grants, and quiesce wiring remain with the Execution Host work
//! (M2 #23–#26, transfer #378).

use mace_protocol::jsonrpc::JsonRpcRequest;
use mace_protocol::methods;
use mace_runtime::net;
use serde_json::json;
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
}

/// Render the launch command template. Unknown `{...}` groups are left
/// untouched so harness commands can keep their own arguments.
pub fn render_launch_command(template: &str, spec: &LaunchSpec) -> String {
    let fields: [(&str, String); 3] = [
        ("participant_id", spec.participant_id.clone()),
        ("marker_id", spec.marker_id.clone().unwrap_or_default()),
        ("prompt", spec.prompt.clone().unwrap_or_default()),
    ];
    let mut out = template.to_string();
    for (name, value) in fields {
        out = out.replace(&format!("{{{name}}}"), &value);
    }
    out
}

/// Spawn the rendered command detached so it survives this CLI process.
/// stdout+stderr go to `log_path`; stdin is closed. Returns the child pid.
fn spawn_detached_shell(
    line: &str,
    cwd: &Path,
    log_path: &Path,
    participant_id: &str,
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
        Command::new("cmd")
            .args(["/C", line])
            .current_dir(cwd)
            .env("MACE_PARTICIPANT_ID", participant_id)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err))
            .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
            .spawn()?
    };
    #[cfg(not(any(unix, windows)))]
    let child = {
        let _ = (log, log_err);
        Command::new("sh")
            .arg("-c")
            .arg(line)
            .current_dir(cwd)
            .env("MACE_PARTICIPANT_ID", participant_id)
            .stdin(Stdio::null())
            .spawn()?
    };
    Ok(child.id())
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
    let pid: mace_core::ids::ParticipantId = match spec.participant_id.parse() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: invalid --participant UUID: {e}");
            return ExitCode::from(2);
        }
    };
    let existing = net::rpc_timeout(
        endpoint,
        &JsonRpcRequest::new(
            methods::method::ADMIN_PARTICIPANT_GET,
            json!({"participant_id": pid}),
        ),
        std::time::Duration::from_secs(30),
    );
    let registered = existing
        .as_ref()
        .ok()
        .and_then(|r| r["participant"].as_object().cloned());
    if registered.is_none() {
        if let Err(e) = net::rpc_timeout(
            endpoint,
            &JsonRpcRequest::new(
                methods::method::ADMIN_PARTICIPANT_REGISTER,
                json!({"participant": {
                    "participant_id": pid,
                    "binding_kinds": [],
                    "wait_refs": [],
                    "capability_profile_ref": "default",
                    "status": "registered",
                }}),
            ),
            std::time::Duration::from_secs(30),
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

    // MACE_PARTICIPANT_ID is injected into the child environment so plugin
    // hooks auto-bind the new native session to the declared participant.
    match spawn_detached_shell(&rendered, &spec.cwd, &log_path, &spec.participant_id) {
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
}
