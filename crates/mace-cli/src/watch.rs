//! `mace watch` — binding-side watcher for external-event wake (#216).
//!
//! Holds a `delivery.await` long-poll per declared participant→session
//! binding. When an actionable delivery arrives (the external event that
//! releases the wait), the watcher renders the configured wake command
//! template and spawns it — typically a harness resume/notify invocation.
//! An accepted wake command is reported as `native_accepted` so the delivery
//! reaches `delivered` without the resumed session issuing a binding-side
//! transition itself; completion stays with the native session. The model
//! never has to poll spontaneously and no operator has to resume the
//! session by hand: detection, dedup, dispatch, and accept reporting are
//! binding-owned.
//!
//! Wake commands are deployment configuration: Mace owns the trigger,
//! the harness-specific resume/notify command is supplied via
//! `--wake-command` with `{placeholder}` substitution.

use mace_core::ids::OperationId;
use mace_protocol::jsonrpc::JsonRpcRequest;
use mace_protocol::methods;
use mace_runtime::net;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;
use std::process::Command as Proc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// One declared wake target: deliveries addressed to `participant_id`
/// wake the native session `namespace`/`session_ref`.
#[derive(Debug, Clone)]
pub struct WatchBinding {
    pub participant_id: String,
    pub session_namespace: String,
    pub session_ref: String,
}

/// Parse `--bind <participant_id>:<namespace>:<session_ref>`.
pub fn parse_binding(spec: &str) -> Result<WatchBinding, String> {
    let mut parts = spec.splitn(3, ':');
    let (Some(pid), Some(ns), Some(sr)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(format!(
            "invalid --bind {spec:?}: expected <participant_id>:<namespace>:<session_ref>"
        ));
    };
    if pid.is_empty() || ns.is_empty() || sr.is_empty() {
        return Err(format!("invalid --bind {spec:?}: empty component"));
    }
    Ok(WatchBinding {
        participant_id: pid.to_string(),
        session_namespace: ns.to_string(),
        session_ref: sr.to_string(),
    })
}

/// Render the wake command template for one delivery. Unknown placeholders
/// are left untouched so harness commands can keep their own `{...}` args.
pub fn render_wake_command(template: &str, b: &WatchBinding, d: &Value) -> String {
    let fields: [(&str, String); 7] = [
        ("participant_id", b.participant_id.clone()),
        ("session_namespace", b.session_namespace.clone()),
        ("session_ref", b.session_ref.clone()),
        (
            "delivery_id",
            d.get("delivery_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
        (
            "marker_id",
            d.get("marker_id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
        (
            "payload_ref",
            d.get("payload_ref")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
        (
            "mode",
            d.get("mode")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
    ];
    let mut out = template.to_string();
    for (name, value) in fields {
        out = out.replace(&format!("{{{name}}}"), &value);
    }
    out
}

fn is_terminal(state: Option<&str>) -> bool {
    matches!(state, Some("consumed") | Some("failed") | Some("cancelled"))
}

/// Wake decision contract (#216 AC): fire at most once per
/// (binding, delivery_id) and never for terminal deliveries.
/// Returns the delivery_id to wake, or `None` to skip.
pub fn wake_decision(woken: &HashSet<String>, d: &Value) -> Option<String> {
    let did = d.get("delivery_id").and_then(Value::as_str)?.to_string();
    if did.is_empty() || woken.contains(&did) || is_terminal(d.get("state").and_then(Value::as_str))
    {
        return None;
    }
    Some(did)
}

/// Reports `native_accepted` for a delivery whose wake command was
/// accepted. Best-effort: an already-advanced or terminal delivery is
/// rejected by the authority and left alone.
fn report_native_accepted(endpoint: &Path, b: &WatchBinding, delivery_id: &str) {
    let params = json!({
        "delivery_id": delivery_id,
        "event": { "event": "native_accepted" },
        "actor": format!("mace-watch:{}:{}", b.session_namespace, b.session_ref),
    });
    let request = JsonRpcRequest::new(methods::method::DELIVERY_TRANSITION, params)
        .with_operation(OperationId::new());
    match net::rpc_failover(endpoint, &request, Duration::from_secs(10)) {
        Ok(res) => eprintln!(
            "[mace-watch] native_accepted delivery={} state={}",
            delivery_id,
            res.get("state").and_then(Value::as_str).unwrap_or("?")
        ),
        Err(net::RpcError::Remote {
            mace_code: Some(code),
            ..
        }) if code.as_str() == "PreconditionFailed" => {}
        Err(e) => {
            eprintln!("[mace-watch] native_accepted report failed delivery={delivery_id}: {e}")
        }
    }
}

/// A wake command counts as accepted once it survives a short launch
/// window: quick non-zero exits are dispatch failures, while commands
/// still running (resume/run invocations) have been handed to the native
/// side and may complete the delivery before they exit.
fn wake_launch_accepted(child: &mut std::process::Child) -> bool {
    const LAUNCH_GRACE: Duration = Duration::from_millis(500);
    let deadline = Instant::now() + LAUNCH_GRACE;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if Instant::now() >= deadline {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => return false,
        }
    }
}

/// One await→wake cycle for a binding. Returns the number of wakes fired.
/// `once` mode performs a single await; otherwise loops until await errors
/// are exhausted by the caller's retry policy (connect errors re-poll after
/// a short backoff so an authority restart does not kill the watcher).
fn watch_binding(
    endpoint: &Path,
    b: WatchBinding,
    template: &str,
    await_timeout_ms: u64,
    once: bool,
) {
    let mut woken: HashSet<String> = HashSet::new();
    loop {
        let params = json!({
            "participant_id": b.participant_id,
            "timeout_ms": await_timeout_ms,
            "exclude_delivery_ids": woken.iter().collect::<Vec<_>>(),
        });
        let read_timeout = Duration::from_millis(await_timeout_ms + 15_000);
        match net::rpc_failover(
            endpoint,
            &JsonRpcRequest::new(methods::method::DELIVERY_AWAIT, params),
            read_timeout,
        ) {
            Ok(res) => {
                if res.get("timed_out").and_then(Value::as_bool) == Some(true) {
                    if once {
                        return;
                    }
                    continue;
                }
                let Some(d) = res.get("delivery") else {
                    if once {
                        return;
                    }
                    continue;
                };
                let Some(did) = wake_decision(&woken, d) else {
                    if once {
                        return;
                    }
                    continue;
                };
                woken.insert(did.clone());
                let cmd = render_wake_command(template, &b, d);
                eprintln!(
                    "[mace-watch] wake participant={} session={}:{} delivery={} -> {cmd}",
                    b.participant_id, b.session_namespace, b.session_ref, did
                );
                let spawned = if cfg!(windows) {
                    Proc::new("cmd").args(["/C", &cmd]).spawn()
                } else {
                    Proc::new("sh").args(["-c", &cmd]).spawn()
                };
                match spawned {
                    Ok(mut child) => {
                        if wake_launch_accepted(&mut child) {
                            report_native_accepted(endpoint, &b, &did);
                        }
                        match child.wait() {
                            Ok(s) => eprintln!(
                                "[mace-watch] wake exit={} delivery={}",
                                s.code()
                                    .map(|c| c.to_string())
                                    .unwrap_or_else(|| "signal".into()),
                                did
                            ),
                            Err(e) => {
                                eprintln!("[mace-watch] wake wait failed delivery={did}: {e}")
                            }
                        }
                    }
                    Err(e) => eprintln!("[mace-watch] wake spawn failed delivery={did}: {e}"),
                }
                if once {
                    return;
                }
            }
            Err(e) => {
                eprintln!(
                    "[mace-watch] await failed for {}: {e}; retrying in 5s",
                    b.participant_id
                );
                if once {
                    return;
                }
                std::thread::sleep(Duration::from_secs(5));
            }
        }
    }
}

/// Runs the watcher until all binding threads exit (only possible in
/// `--once` mode; otherwise runs forever).
pub fn run(
    endpoint: &Path,
    bindings: Vec<WatchBinding>,
    wake_command: &str,
    await_timeout_ms: u64,
    once: bool,
) -> std::process::ExitCode {
    let endpoint = Arc::new(endpoint.to_path_buf());
    let mut handles = Vec::new();
    for b in bindings {
        let ep = Arc::clone(&endpoint);
        let template = wake_command.to_string();
        handles.push(std::thread::spawn(move || {
            watch_binding(&ep, b, &template, await_timeout_ms, once);
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_binding_roundtrip() {
        let b = parse_binding("pid-1:opencode:ses_123").unwrap();
        assert_eq!(b.participant_id, "pid-1");
        assert_eq!(b.session_namespace, "opencode");
        assert_eq!(b.session_ref, "ses_123");
    }

    #[test]
    fn parse_binding_rejects_malformed() {
        assert!(parse_binding("only-one").is_err());
        assert!(parse_binding("a:b").is_err());
        assert!(parse_binding(":ns:ref").is_err());
        assert!(parse_binding("pid:ns:").is_err());
    }

    #[test]
    fn render_substitutes_all_placeholders() {
        let b = WatchBinding {
            participant_id: "P".into(),
            session_namespace: "opencode".into(),
            session_ref: "ses_1".into(),
        };
        let d = json!({
            "delivery_id": "d1", "marker_id": "m1",
            "payload_ref": "task.md", "mode": "normal"
        });
        let cmd = render_wake_command(
            "resume {session_namespace}:{session_ref} for {participant_id} re {delivery_id} {marker_id} {payload_ref} {mode}",
            &b,
            &d,
        );
        assert_eq!(cmd, "resume opencode:ses_1 for P re d1 m1 task.md normal");
    }

    #[test]
    fn wake_decision_fires_once_per_delivery() {
        let mut woken = HashSet::new();
        let d = json!({"delivery_id": "d1", "state": "delivered"});
        assert_eq!(wake_decision(&woken, &d).as_deref(), Some("d1"));
        woken.insert("d1".to_string());
        assert_eq!(wake_decision(&woken, &d), None);
    }

    #[test]
    fn wake_decision_skips_terminal_and_missing_id() {
        let woken = HashSet::new();
        for state in ["consumed", "failed", "cancelled"] {
            let d = json!({"delivery_id": "d1", "state": state});
            assert_eq!(wake_decision(&woken, &d), None, "state={state}");
        }
        assert_eq!(wake_decision(&woken, &json!({"state": "delivered"})), None);
        assert_eq!(
            wake_decision(&woken, &json!({"delivery_id": "", "state": "delivered"})),
            None
        );
    }

    #[test]
    fn render_leaves_unknown_braces() {
        let b = WatchBinding {
            participant_id: "P".into(),
            session_namespace: "ns".into(),
            session_ref: "r".into(),
        };
        let cmd = render_wake_command("echo {unknown} {delivery_id}", &b, &json!({}));
        assert_eq!(cmd, "echo {unknown} ");
    }
}
