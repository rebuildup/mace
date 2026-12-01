//! `mace hook` — harness lifecycle hook handlers (ADR-0008).
//!
//! Reads the harness hook JSON from stdin, queries the local authority when
//! reachable, and emits harness-appropriate hook output JSON on stdout.
//! Hooks must never block the harness: every failure path exits 0 with empty
//! or minimal output.

use mace_core::ids::ParticipantId;
use mace_protocol::jsonrpc::JsonRpcRequest;
use mace_protocol::methods;
use mace_runtime::net;
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;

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

/// Best-effort authority query; `None` when unreachable.
fn try_rpc(method: &str, params: Value) -> Option<Value> {
    net::rpc_failover(
        &endpoint(),
        &JsonRpcRequest::new(method, params),
        std::time::Duration::from_secs(30),
    )
    .ok()
}

/// Marker summary for context injection: counts by status.
fn marker_summary() -> Option<String> {
    let markers = try_rpc(methods::method::ADMIN_MARKER_LIST, json!({}))?;
    let ids = markers["markers"].as_array()?;
    if ids.is_empty() {
        return Some("Mace: no markers registered.".into());
    }
    let mut active = 0;
    let mut unowned = 0;
    let mut other = 0;
    for id in ids.iter().filter_map(Value::as_str).take(50) {
        if let Some(m) = try_rpc(methods::method::ADMIN_MARKER_GET, json!({"marker_id": id})) {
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
fn ack_deliveries(deliveries: &[Value]) {
    for d in deliveries {
        if d["state"].as_str() != Some("host_accepted") {
            continue;
        }
        let Some(id) = d["delivery_id"].as_str() else {
            continue;
        };
        let _ = try_rpc(
            methods::method::DELIVERY_TRANSITION,
            json!({
                "delivery_id": id,
                "event": {"event": "native_accepted"},
                "actor": "mace-hook",
            }),
        );
    }
}

/// Pending/actionable delivery summary for context injection (ADR-0009:
/// hooks surface inbound work so agents do not need to poll spontaneously).
/// When `MACE_PARTICIPANT_ID` is set, deliveries addressed to that
/// participant are listed individually and host-accepted ones are
/// acknowledged automatically.
fn delivery_summary() -> Option<String> {
    if let Some(pid) = self_participant() {
        let list = try_rpc(
            methods::method::DELIVERY_LIST,
            json!({"participant_id": pid.to_string()}),
        )?;
        let deliveries = list["deliveries"].as_array()?;
        let actionable: Vec<Value> = deliveries
            .iter()
            .filter(|d| is_actionable(d["state"].as_str()))
            .cloned()
            .collect();
        if actionable.is_empty() {
            return None;
        }
        ack_deliveries(&actionable);
        let shown: Vec<String> = actionable
            .iter()
            .take(10)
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
        return Some(format!(
            "Mace deliveries for {pid}: {} actionable — {}{}. Reply via `mace delivery complete <id> --result-ref <ref>`; correlate replies with `--reply-to <task-delivery-id>`; wait via `mace delivery await --participant {pid}`.",
            actionable.len(),
            shown.join(", "),
            more
        ));
    }
    let list = try_rpc(methods::method::DELIVERY_LIST, json!({}))?;
    let deliveries = list["deliveries"].as_array()?;
    let actionable = deliveries
        .iter()
        .filter(|d| is_actionable(d["state"].as_str()))
        .count();
    if actionable == 0 {
        return None;
    }
    Some(format!(
        "Mace deliveries: {actionable} actionable (non-terminal). Set MACE_PARTICIPANT_ID for per-participant notify; use `mace delivery list` / `mace delivery await` to receive."
    ))
}

fn context() -> Option<String> {
    let mut parts = Vec::new();
    if let Some(s) = marker_summary() {
        parts.push(s);
    }
    if let Some(s) = delivery_summary() {
        parts.push(s);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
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
}

/// `mace hook session-start`
pub fn session_start() {
    let _input = read_stdin();
    match context() {
        Some(s) => emit_context("SessionStart", &s),
        None => println!("{{}}"),
    }
}

/// `mace hook prompt-submit`
pub fn prompt_submit() {
    let input = read_stdin();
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
    match context() {
        Some(s) => emit_context("UserPromptSubmit", &s),
        None => println!("{{}}"),
    }
}

/// `mace hook stop` — turn end: report pending coordination state to stderr
/// (harness ignores stdout here); never blocks.
pub fn stop() {
    let _input = read_stdin();
    if let Some(s) = context() {
        eprintln!("[mace] {s}");
    }
    println!("{{}}");
}
