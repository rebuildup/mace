//! `mace hook` — harness lifecycle hook handlers (ADR-0008).
//!
//! Reads the harness hook JSON from stdin, queries the local authority when
//! reachable, and emits harness-appropriate hook output JSON on stdout.
//! Hooks must never block the harness: every failure path exits 0 with empty
//! or minimal output.

use crate::daemon;
use mace_core::ids::ParticipantId;
use mace_protocol::jsonrpc::JsonRpcRequest;
use mace_protocol::methods;
use mace_runtime::net::{self, RpcError};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub(crate) mod session_pointer;

/// One ensure attempt per hook invocation: a failed or slow spawn must not
/// be retried by every context query inside the same hook budget.
static ENSURE_TRIED: AtomicBool = AtomicBool::new(false);

fn endpoint() -> PathBuf {
    std::env::var("MACE_ENDPOINT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| net::default_endpoint_path())
}

fn read_stdin() -> Value {
    let mut buf = String::new();
    let _ = std::io::stdin().read_to_string(&mut buf);
    serde_json::from_str(&buf).unwrap_or(Value::Null)
}

/// Whole-hook budget: the bundled hooks.json sets a 10s timeout and the
/// harness discards hook output on expiry, so every authority call must
/// finish well inside it. 8s leaves margin for process startup and I/O.
const HOOK_BUDGET: Duration = Duration::from_secs(8);
/// Per-RPC cap for context queries: one slow authority response must not
/// consume the whole hook budget.
const HOOK_RPC_CAP: Duration = Duration::from_secs(3);
/// Per-RPC cap for acknowledgements: tighter because acks run after
/// emission and only have the leftover budget.
const HOOK_ACK_RPC_CAP: Duration = Duration::from_secs(2);

/// Best-effort authority query bounded by the hook deadline and `cap`;
/// `None` when unreachable or out of budget. On a connect failure the hook
/// gets one chance to spawn the authority (`ensure`, capped at 5s) and
/// retry, so a cold project still surfaces Mace context on first use.
pub(crate) fn try_rpc(
    method: &str,
    params: Value,
    deadline: Instant,
    cap: Duration,
) -> Option<Value> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return None;
    }
    let ep = endpoint();
    let req = JsonRpcRequest::new(method, params);
    match net::rpc_timeout(&ep, &req, remaining.min(cap)) {
        Ok(v) => Some(v),
        Err(RpcError::Connect(_))
            if !daemon::autostart_disabled() && !ENSURE_TRIED.swap(true, Ordering::SeqCst) =>
        {
            let ready = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_secs(5));
            if ready.is_zero() {
                return None;
            }
            let _ = daemon::ensure(&ep, ready);
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return None;
            }
            net::rpc_timeout(&ep, &req, remaining.min(cap)).ok()
        }
        Err(_) => None,
    }
}

/// Marker summary for context injection: counts by status.
fn marker_summary(deadline: Instant) -> Option<String> {
    let markers = try_rpc(
        methods::method::ADMIN_MARKER_LIST,
        json!({}),
        deadline,
        HOOK_RPC_CAP,
    )?;
    let ids = markers["markers"].as_array()?;
    if ids.is_empty() {
        return Some("Mace: no markers registered.".into());
    }
    let mut active = 0;
    let mut unowned = 0;
    let mut other = 0;
    for id in ids.iter().filter_map(Value::as_str).take(50) {
        if Instant::now() >= deadline {
            break;
        }
        if let Some(m) = try_rpc(
            methods::method::ADMIN_MARKER_GET,
            json!({"marker_id": id}),
            deadline,
            HOOK_RPC_CAP,
        ) {
            match m["marker"]["status"].as_str() {
                Some("active") => active += 1,
                Some("unowned") => unowned += 1,
                _ => other += 1,
            }
        }
    }
    Some(format!(
        "Mace authority: {} marker(s) — active={active} unowned={unowned} other={other}. Use `mace marker inspect <id>` for detail.",
        ids.len()
    ))
}

/// Participant this harness session serves, when the operator/binding has
/// declared it (`MACE_PARTICIPANT_ID`). Without it the hook can only report
/// aggregate counts and cannot attribute or acknowledge deliveries.
fn self_participant() -> Option<ParticipantId> {
    std::env::var("MACE_PARTICIPANT_ID")
        .ok()
        .and_then(|s| s.parse().ok())
}

fn is_actionable(state: Option<&str>) -> bool {
    !matches!(state, Some("consumed") | Some("failed"))
}

/// Reports `native_accepted` for deliveries this binding just surfaced into
/// the harness context (ADR-0009: the binding, not the agent, drives the
/// native-side transition). Only `host_accepted` records can take this event;
/// anything else is left for the operator/await path.
fn ack_deliveries(deliveries: &[Value], deadline: Instant) {
    // Acknowledging runs after context emission and shares the hook
    // deadline: each transition gets at most 2s and whatever budget
    // remains. Deliveries skipped here stay `host_accepted` and resurface
    // on the next hook event.
    for d in deliveries {
        if d["state"].as_str() != Some("host_accepted") {
            continue;
        }
        let Some(id) = d["delivery_id"].as_str() else {
            continue;
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        let _ = try_rpc(
            methods::method::DELIVERY_TRANSITION,
            json!({
                "delivery_id": id,
                "event": {"event": "native_accepted"},
                "actor": "mace-hook",
            }),
            deadline,
            HOOK_ACK_RPC_CAP,
        );
    }
}

/// Pending/actionable delivery summary for context injection (ADR-0009:
/// hooks surface inbound work so agents do not need to poll spontaneously).
/// When `MACE_PARTICIPANT_ID` is set, deliveries addressed to that
/// participant are listed individually. Returns the context text plus the
/// deliveries actually shown; the caller acknowledges them only after the
/// context has been emitted, so a receipt never claims deliveries the
/// harness did not see and a slow ack cannot race the hook timeout.
fn delivery_summary(deadline: Instant) -> Option<(String, Vec<Value>)> {
    if let Some(pid) = self_participant() {
        let list = try_rpc(
            methods::method::DELIVERY_LIST,
            json!({"participant_id": pid.to_string()}),
            deadline,
            HOOK_RPC_CAP,
        )?;
        let deliveries = list["deliveries"].as_array()?;
        let mut actionable: Vec<Value> = deliveries
            .iter()
            .filter(|d| is_actionable(d["state"].as_str()))
            .cloned()
            .collect();
        if actionable.is_empty() {
            return None;
        }
        // The display is capped; prioritize host_accepted records that the
        // binding has not acknowledged yet so a backlog of already-acked
        // deliveries cannot starve them out of the context window.
        actionable.sort_by_key(|d| match d["state"].as_str() {
            Some("host_accepted") => 0,
            _ => 1,
        });
        let shown: Vec<Value> = actionable.iter().take(10).cloned().collect();
        let rendered: Vec<String> = shown
            .iter()
            .map(|d| {
                let reply = d["reply_to"]
                    .as_str()
                    .map(|rt| format!(",reply_to={}", &rt[..rt.len().min(8)]))
                    .unwrap_or_default();
                format!(
                    "{}({},{}){}",
                    d["delivery_id"].as_str().unwrap_or("?"),
                    d["mode"].as_str().unwrap_or("?"),
                    d["payload_ref"].as_str().unwrap_or("?"),
                    reply
                )
            })
            .collect();
        let more = if actionable.len() > shown.len() {
            format!(" +{} more", actionable.len() - shown.len())
        } else {
            String::new()
        };
        return Some((
            format!(
                "Mace deliveries for {pid}: {} actionable — {}{}. Reply via `mace delivery complete <id> --result-ref <ref>`; correlate replies with `--reply-to <task-delivery-id>`; wait via `mace delivery await --participant {pid}`.",
                actionable.len(),
                rendered.join(", "),
                more
            ),
            shown,
        ));
    }
    let list = try_rpc(
        methods::method::DELIVERY_LIST,
        json!({}),
        deadline,
        HOOK_RPC_CAP,
    )?;
    let deliveries = list["deliveries"].as_array()?;
    let actionable = deliveries
        .iter()
        .filter(|d| is_actionable(d["state"].as_str()))
        .count();
    if actionable == 0 {
        return None;
    }
    Some((
        format!(
            "Mace deliveries: {actionable} actionable (non-terminal). Set MACE_PARTICIPANT_ID for per-participant notify; use `mace delivery list` / `mace delivery await` to receive."
        ),
        Vec::new(),
    ))
}

/// `ack` selects whether the shown deliveries may be acknowledged after
/// emission; diagnostic-only events (Stop) pass false and leave state
/// untouched. `identity` is prepended to the context when present.
fn context(deadline: Instant, ack: bool, identity: Option<String>) -> Option<(String, Vec<Value>)> {
    let mut parts: Vec<String> = identity.into_iter().collect();
    let mut shown = Vec::new();
    if let Some(s) = marker_summary(deadline) {
        parts.push(s);
    }
    if let Some((s, d)) = delivery_summary(deadline) {
        parts.push(s);
        if ack {
            shown = d;
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some((parts.join(" "), shown))
    }
}

fn native_session_ref(input: &Value) -> Option<&str> {
    input
        .get("session_id")
        .and_then(Value::as_str)
        .filter(|session_ref| !session_ref.trim().is_empty())
}

/// Session coordinates for pointer files and context injection (#399).
/// `namespace` is only known when the hook command declares it; without it
/// the session cannot be attributed, matching `auto_bind_session`.
fn session_coords<'a>(namespace: Option<&'a str>, input: &'a Value) -> Option<(&'a str, &'a str)> {
    let namespace = namespace.filter(|n| !n.trim().is_empty())?;
    let session_ref = native_session_ref(input)?;
    Some((namespace, session_ref))
}

/// One-line identity preamble for hook context so the agent can learn its
/// session coordinates (and participant, when env-visible) without shell
/// env access (#399).
fn identity_line(
    coords: Option<(&str, &str)>,
    participant: Option<ParticipantId>,
) -> Option<String> {
    let (namespace, session_ref) = coords?;
    match participant {
        Some(pid) => Some(format!(
            "Mace session {namespace}/{session_ref} (participant {pid})."
        )),
        None => Some(format!(
            "Mace session {namespace}/{session_ref}; participant unidentified — if your task names a participant UUID, bind it with `mace participant current --participant <uuid>`."
        )),
    }
}

fn auto_bind_session(namespace: &str, input: &Value, deadline: Instant) {
    let (Some(session_ref), Some(participant_id)) = (native_session_ref(input), self_participant())
    else {
        return;
    };
    let _ = try_rpc(
        methods::method::ADMIN_SESSION_AUTO_BIND,
        json!({
            "session_namespace": namespace,
            "session_ref": session_ref,
            "participant_id": participant_id,
        }),
        deadline,
        HOOK_RPC_CAP,
    );
}

fn emit_context(event: &str, context: &str) {
    // Claude Code hookSpecificOutput shape; Codex accepts the same JSON
    // context fields for UserPromptSubmit-class events (verified at install
    // time; unsupported fields are ignored by the harness).
    let out = json!({
        "hookSpecificOutput": {
            "hookEventName": event,
            "additionalContext": context,
        }
    });
    println!("{}", serde_json::to_string(&out).unwrap());
    let _ = std::io::stdout().flush();
}

/// `mace hook session-start`
pub fn session_start(namespace: Option<&str>) {
    let input = read_stdin();
    let deadline = Instant::now() + HOOK_BUDGET;
    let participant = self_participant();
    if let Some((namespace, session_ref)) = session_coords(namespace, &input) {
        auto_bind_session(namespace, &input, deadline);
        // Record session coordinates for `mace participant current` even
        // when MACE_PARTICIPANT_ID is not visible to the agent's shell
        // (#399): hooks run outside the harness's env-sanitized tool
        // environment.
        session_pointer::write(
            &endpoint(),
            namespace,
            session_ref,
            participant.map(|p| p.to_string()).as_deref(),
        );
    }
    let identity = identity_line(session_coords(namespace, &input), participant);
    match context(deadline, true, identity) {
        Some((s, shown)) => {
            emit_context("SessionStart", &s);
            ack_deliveries(&shown, deadline);
        }
        None => println!("{{}}"),
    }
}

/// `mace hook prompt-submit`
pub fn prompt_submit(namespace: Option<&str>) {
    let input = read_stdin();
    let participant = self_participant();
    // Refresh the session pointer every turn: it carries the hook
    // process ancestry used to prove caller identity (#432), and keeps
    // pre-upgrade pointers current without waiting for a new session.
    if let Some((ns, sr)) = session_coords(namespace, &input) {
        session_pointer::write(
            &endpoint(),
            ns,
            sr,
            participant.map(|p| p.to_string()).as_deref(),
        );
    }
    let prompt = input
        .pointer("/prompt")
        .and_then(Value::as_str)
        .unwrap_or("");
    // Only inject when the prompt plausibly concerns coordination; avoids
    // noise on every turn. The match is deliberately conservative.
    let coordination = [
        "marker",
        "mace",
        "mailbox",
        "participant",
        "handoff",
        "transfer",
    ]
    .iter()
    .any(|k| prompt.to_lowercase().contains(k));
    if !coordination {
        println!("{{}}");
        return;
    }
    let deadline = Instant::now() + HOOK_BUDGET;
    let identity = identity_line(session_coords(namespace, &input), participant);
    match context(deadline, true, identity) {
        Some((s, shown)) => {
            emit_context("UserPromptSubmit", &s);
            ack_deliveries(&shown, deadline);
        }
        None => println!("{{}}"),
    }
}

/// `mace hook stop` — turn end: report pending coordination state to stderr
/// (harness ignores stdout here); never blocks. The summary is read-only:
/// deliveries are not acknowledged here because they were not injected
/// into the harness context on this event.
pub fn stop(namespace: Option<&str>) {
    let input = read_stdin();
    let deadline = Instant::now() + HOOK_BUDGET;
    let participant = self_participant();
    let identity = identity_line(session_coords(namespace, &input), participant);
    if let Some((s, _)) = context(deadline, false, identity) {
        eprintln!("[mace] {s}");
    }
    // Governance (#377): natural term boundary for markers this session's
    // execution bears. Deterministic renew/reevaluate only — no advisory
    // inference; best-effort inside the same hook budget.
    if let Some(pid) = self_participant() {
        crate::governance::apply_bearer_boundaries(&pid.to_string(), deadline);
    }
    println!("{{}}");
}

#[cfg(test)]
mod tests {
    use super::native_session_ref;
    use serde_json::json;

    #[test]
    fn reads_only_non_empty_native_session_ids() {
        assert_eq!(
            native_session_ref(&json!({"session_id": "s-1"})),
            Some("s-1")
        );
        assert_eq!(native_session_ref(&json!({"session_id": "  "})), None);
        assert_eq!(native_session_ref(&json!({})), None);
        assert_eq!(native_session_ref(&json!({"sessionId": "s-1"})), None);
    }
}
