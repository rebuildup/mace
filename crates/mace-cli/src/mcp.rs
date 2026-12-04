//! Minimal MCP stdio server exposing Mace coordination tools (#158).
//!
//! Transport: newline-delimited JSON-RPC 2.0 on stdin/stdout, matching the
//! MCP stdio transport. Tools mirror the opencode plugin surface
//! (`mace_status` / `mace_send` / `mace_await` / `mace_complete`) and call the
//! local authority over the same endpoint file the CLI/hooks use.

use mace_core::ids::{DeliveryId, ExecutionId, MarkerId, OperationId, ParticipantId};
use mace_protocol::jsonrpc::JsonRpcRequest;
use mace_protocol::methods;
use mace_runtime::net;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

const PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "mace";
const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Last delivery returned by `mace_await` in this MCP session, kept as
/// `(delivery_id, originator)` for automatic `reply_to` correlation on
/// `native_reply` sends that omit the argument (#110).
static LAST_AWAITED: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

fn endpoint() -> PathBuf {
    std::env::var("MACE_ENDPOINT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| net::default_endpoint_path())
}

/// True when `delivery` is addressed to `self_id`. UUIDs compare
/// case-insensitively (the authority normalizes to lowercase). Only
/// `participant`-kind addresses can match a declared participant identity;
/// marker-mailbox and native-invocation addresses cannot be claimed by an
/// MCP session (#204).
fn delivery_addressed_to(delivery: &Value, self_id: &str) -> bool {
    delivery.pointer("/address/kind").and_then(Value::as_str) == Some("participant")
        && delivery
            .pointer("/address/participant_id")
            .and_then(Value::as_str)
            .is_some_and(|id| id.eq_ignore_ascii_case(self_id.trim()))
}

/// True when `delivery` is addressed to the participant this session
/// declared via `MACE_PARTICIPANT_ID`. Harnesses that do not propagate
/// caller env to the MCP server spawn must set it through the server `env`
/// config (e.g. codex `[mcp_servers.mace.env]`). Without a declared
/// identity the session cannot prove which participant it serves and must
/// not acknowledge deliveries (#204).
fn addressed_to_self(delivery: &Value) -> bool {
    match std::env::var("MACE_PARTICIPANT_ID") {
        Ok(id) => delivery_addressed_to(delivery, &id),
        Err(_) => false,
    }
}

fn rpc(method: &str, params: Value) -> Result<Value, String> {
    let read_timeout = if method == methods::method::DELIVERY_AWAIT {
        let wait_ms = params
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(30_000)
            .min(300_000);
        Duration::from_millis(wait_ms + 15_000)
    } else {
        Duration::from_secs(30)
    };
    let req = JsonRpcRequest::new(method, params);
    let req = if mace_runtime::authority::requires_operation_id(method) {
        req.with_operation(OperationId::new())
    } else {
        req
    };
    net::rpc_failover(&endpoint(), &req, read_timeout).map_err(|e| e.to_string())
}

fn text_result(value: &Value) -> Value {
    json!({
        "content": [{ "type": "text", "text": serde_json::to_string(value).unwrap_or_default() }]
    })
}

fn err_result(message: &str) -> Value {
    json!({
        "content": [{ "type": "text", "text": message }],
        "isError": true
    })
}

fn tools_list() -> Value {
    json!({ "tools": [
        {
            "name": "mace_status",
            "description": "Query the local Mace authority for marker/coordination state and deliveries addressed to this participant.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "mace_send",
            "description": "Send a Mace delivery to a participant (or reply with mode native_reply). Returns delivery_id and state.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "marker_id": { "type": "string", "description": "Marker UUID" },
                    "participant_id": { "type": "string", "description": "Addressed participant UUID" },
                    "payload_ref": { "type": "string", "description": "Payload reference (path or URI)" },
                    "mode": { "type": "string", "description": "normal|native_reply (default normal)" },
                    "reply_to": { "type": "string", "description": "Delivery UUID this replies to (optional; auto-filled from the last mace_await result when omitted)" }
                },
                "required": ["marker_id", "participant_id", "payload_ref"]
            }
        },
        {
            "name": "mace_await",
            "description": "Wait for a Mace delivery. Blocks server-side until a delivery arrives or the timeout elapses.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "participant_id": { "type": "string", "description": "Receiver participant UUID" },
                    "delivery_id": { "type": "string", "description": "Optional: wait for one specific delivery" },
                    "states": { "type": "string", "description": "Optional comma-separated states to wait for" },
                    "timeout_ms": { "type": "number", "description": "Max wait ms (default 120000, max 300000)" }
                }
            }
        },
        {
            "name": "mace_ack",
            "description": "Acknowledge a Mace delivery addressed to this session's participant (host_accepted -> delivered). Explicit fallback when MACE_PARTICIPANT_ID auto-ack is not configured; only ack deliveries you actually received.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "delivery_id": { "type": "string", "description": "Delivery UUID to acknowledge" }
                },
                "required": ["delivery_id"]
            }
        },
        {
            "name": "mace_complete",
            "description": "Complete a Mace delivery with a result reference. Drives the delivery to consumed.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "delivery_id": { "type": "string", "description": "Delivery UUID to complete" },
                    "result_ref": { "type": "string", "description": "Result reference" },
                    "result_digest": { "type": "string", "description": "Optional result digest" }
                },
                "required": ["delivery_id"]
            }
        }
    ]})
}

fn call_status() -> Result<Value, String> {
    let res = rpc(methods::method::ADMIN_MARKER_LIST, json!({}))?;
    let ids = res
        .get("markers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut active = 0u64;
    let mut unowned = 0u64;
    for id in ids.iter().take(50) {
        if let Some(mid) = id.as_str() {
            if let Ok(m) = rpc(
                methods::method::ADMIN_MARKER_GET,
                json!({ "marker_id": mid }),
            ) {
                match m.pointer("/marker/status").and_then(Value::as_str) {
                    Some("active") => active += 1,
                    Some("unowned") => unowned += 1,
                    _ => {}
                }
            }
        }
    }
    let total = ids.len() as u64;
    let mut out = json!({
        "markers_total": total,
        "markers_active": active,
        "markers_unowned": unowned,
    });
    if let Ok(pid) = std::env::var("MACE_PARTICIPANT_ID") {
        if let Ok(d) = rpc(
            methods::method::DELIVERY_LIST,
            json!({ "participant_id": pid }),
        ) {
            let deliveries = d
                .get("deliveries")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let actionable = deliveries
                .iter()
                .filter(|d| {
                    !matches!(
                        d.get("state").and_then(Value::as_str),
                        Some("consumed") | Some("failed") | Some("cancelled")
                    )
                })
                .count();
            out["participant_id"] = json!(pid);
            out["deliveries_actionable"] = json!(actionable);
        }
    }
    Ok(out)
}

fn call_send(args: &Value) -> Result<Value, String> {
    let marker_id = args
        .get("marker_id")
        .and_then(Value::as_str)
        .ok_or("marker_id required")?;
    let participant_id = args
        .get("participant_id")
        .and_then(Value::as_str)
        .ok_or("participant_id required")?;
    let payload_ref = args
        .get("payload_ref")
        .and_then(Value::as_str)
        .ok_or("payload_ref required")?;
    MarkerId::from_str(marker_id).map_err(|e| format!("invalid marker_id: {e}"))?;
    ParticipantId::from_str(participant_id).map_err(|e| format!("invalid participant_id: {e}"))?;
    let mode = args.get("mode").and_then(Value::as_str).unwrap_or("normal");
    if !matches!(mode, "normal" | "native_reply" | "activation") {
        return Err(format!("invalid mode: {mode}"));
    }
    let mg = rpc(
        methods::method::ADMIN_MARKER_GET,
        json!({ "marker_id": marker_id }),
    )?;
    let generation = mg
        .pointer("/marker/current_generation")
        .and_then(Value::as_u64)
        .ok_or("marker not found or has no generation")?;
    let digest = format!(
        "sha256:{}",
        Sha256::digest(payload_ref.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    let mut delivery = json!({
        "delivery_id": DeliveryId::new(),
        "marker_id": marker_id,
        "execution_id": ExecutionId::new(),
        "expected_generation": generation,
        "address": { "kind": "participant", "participant_id": participant_id },
        "mode": mode,
        "payload_ref": payload_ref,
        "payload_digest": digest,
    });
    if let Ok(from) = std::env::var("MACE_PARTICIPANT_ID") {
        delivery["originator"] = json!(from);
    }
    if let Some(rt) = args.get("reply_to").and_then(Value::as_str) {
        DeliveryId::from_str(rt).map_err(|e| format!("invalid reply_to: {e}"))?;
        delivery["reply_to"] = json!(rt);
    } else if mode == "native_reply" {
        // Auto-correlation: a native_reply that omits reply_to is attached
        // to the most recent awaited delivery when its originator matches
        // the addressed participant (or is unknown). Best effort (#110).
        let candidate = LAST_AWAITED
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .filter(|(_, originator)| originator.is_empty() || originator == participant_id);
        if let Some((did, _)) = candidate {
            delivery["reply_to"] = json!(did.clone());
            if let Ok(mut g) = LAST_AWAITED.lock() {
                *g = None;
            }
        }
    }
    rpc(
        methods::method::DELIVERY_SUBMIT,
        json!({ "delivery": delivery }),
    )
}

fn call_await(args: &Value) -> Result<Value, String> {
    let mut params = json!({
        "timeout_ms": args
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(120_000)
            .min(300_000),
    });
    if let Some(p) = args.get("participant_id").and_then(Value::as_str) {
        params["participant_id"] = json!(p);
    }
    if let Some(d) = args.get("delivery_id").and_then(Value::as_str) {
        params["delivery_id"] = json!(d);
    }
    if let Some(s) = args.get("states").and_then(Value::as_str) {
        params["states"] = json!(
            s.split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
        );
    }
    let res = rpc(methods::method::DELIVERY_AWAIT, params)?;
    // Remember the awaited delivery for automatic reply_to correlation on
    // subsequent native_reply sends (#110).
    if let Some(d) = res.get("delivery") {
        if let Some(did) = d.get("delivery_id").and_then(Value::as_str) {
            let originator = d
                .get("originator")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if let Ok(mut g) = LAST_AWAITED.lock() {
                *g = Some((did.to_string(), originator));
            }
        }
    }
    // Binding-side notify parity with the opencode plugin: a delivery that
    // reached this harness via await is reported native_accepted so the
    // record advances host_accepted -> delivered. Only deliveries addressed
    // to the participant this session declared are acknowledged — the await
    // `participant_id` argument is a search filter, not an identity, so an
    // unscoped or foreign-inbox wait must stay read-only (#204). Sessions
    // without `MACE_PARTICIPANT_ID` never auto-ack; they can still report
    // receipts explicitly via `mace_ack`.
    if let Some(d) = res.get("delivery") {
        if d.get("state").and_then(Value::as_str) == Some("host_accepted") && addressed_to_self(d) {
            if let Some(did) = d.get("delivery_id").and_then(Value::as_str) {
                let _ = rpc(
                    methods::method::DELIVERY_TRANSITION,
                    json!({
                        "delivery_id": did,
                        "event": { "event": "native_accepted" },
                        "actor": "mace-mcp:mace_await",
                    }),
                );
            }
        }
    }
    Ok(res)
}

/// Explicit `native_accepted` report for sessions that cannot prove their
/// participant identity to the auto-ack path (no `MACE_PARTICIPANT_ID`).
/// Same trust level as `mace delivery transition` on the CLI: the caller
/// asserts the delivery reached this harness. Only ack deliveries actually
/// received — acking another participant's record steals the `delivered`
/// transition from the real receiver (#204).
fn call_ack(args: &Value) -> Result<Value, String> {
    let delivery_id = args
        .get("delivery_id")
        .and_then(Value::as_str)
        .ok_or("delivery_id required")?;
    DeliveryId::from_str(delivery_id).map_err(|e| format!("invalid delivery_id: {e}"))?;
    rpc(
        methods::method::DELIVERY_TRANSITION,
        json!({
            "delivery_id": delivery_id,
            "event": { "event": "native_accepted" },
            "actor": "mace-mcp:mace_ack",
        }),
    )
}

fn call_complete(args: &Value) -> Result<Value, String> {
    let delivery_id = args
        .get("delivery_id")
        .and_then(Value::as_str)
        .ok_or("delivery_id required")?;
    DeliveryId::from_str(delivery_id).map_err(|e| format!("invalid delivery_id: {e}"))?;
    let mut params = json!({ "delivery_id": delivery_id });
    if let Some(r) = args.get("result_ref").and_then(Value::as_str) {
        params["result_ref"] = json!(r);
    }
    if let Some(d) = args.get("result_digest").and_then(Value::as_str) {
        params["result_digest"] = json!(d);
    }
    rpc(methods::method::DELIVERY_COMPLETE, params)
}

fn call_tool(name: &str, args: &Value) -> Value {
    let result = match name {
        "mace_status" => call_status(),
        "mace_send" => call_send(args),
        "mace_await" => call_await(args),
        "mace_ack" => call_ack(args),
        "mace_complete" => call_complete(args),
        other => return err_result(&format!("unknown tool: {other}")),
    };
    match result {
        Ok(v) => text_result(&v),
        Err(e) => err_result(&e),
    }
}

fn handle(message: &Value, out: &mut dyn Write) {
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    // Notifications carry no id and expect no response.
    let is_notification = id.is_none();
    let mut respond = |result: Value| {
        if is_notification {
            return;
        }
        let msg = json!({ "jsonrpc": "2.0", "id": id.clone(), "result": result });
        let _ = writeln!(out, "{}", serde_json::to_string(&msg).unwrap());
        let _ = out.flush();
    };
    match method {
        "initialize" => respond(json!({
            "protocolVersion": PROTOCOL_VERSION,
            "capabilities": { "tools": {} },
            "serverInfo": { "name": SERVER_NAME, "version": SERVER_VERSION }
        })),
        "notifications/initialized" | "notifications/cancelled" => {}
        "ping" => respond(json!({})),
        "tools/list" => respond(tools_list()),
        "tools/call" => {
            let params = message.get("params").cloned().unwrap_or(json!({}));
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            respond(call_tool(name, &args));
        }
        // Unknown methods get a JSON-RPC error so clients fail fast.
        _ if !is_notification => {
            if let Some(id) = id {
                let msg = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32601, "message": format!("method not found: {method}") }
                });
                let _ = writeln!(out, "{}", serde_json::to_string(&msg).unwrap());
                let _ = out.flush();
            }
        }
        _ => {}
    }
}

/// Runs the MCP stdio loop until stdin closes. Returns process exit code.
pub fn serve() -> std::process::ExitCode {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(trimmed) {
            Ok(msg) => handle(&msg, &mut out),
            Err(_) => {
                // Malformed frame: ignore and keep serving (MCP peers may
                // interleave non-protocol lines on some transports).
            }
        }
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delivery(address: Value) -> Value {
        json!({ "delivery_id": "d", "address": address, "state": "host_accepted" })
    }

    #[test]
    fn addressed_to_self_matches_participant_case_insensitive() {
        let d = delivery(json!({
            "kind": "participant",
            "participant_id": "AAAAAAAA-0000-4000-8000-0000000000A1"
        }));
        assert!(delivery_addressed_to(
            &d,
            "aaaaaaaa-0000-4000-8000-0000000000a1"
        ));
    }

    #[test]
    fn addressed_to_self_rejects_other_participant() {
        let d = delivery(json!({
            "kind": "participant",
            "participant_id": "bbbbbbbb-0000-4000-8000-0000000000b2"
        }));
        assert!(!delivery_addressed_to(
            &d,
            "aaaaaaaa-0000-4000-8000-0000000000a1"
        ));
    }

    #[test]
    fn addressed_to_self_rejects_non_participant_addresses() {
        for address in [
            json!({ "kind": "marker" }),
            json!({ "kind": "native_invocation", "invocation_id": "i-1" }),
        ] {
            let d = delivery(address);
            assert!(!delivery_addressed_to(
                &d,
                "aaaaaaaa-0000-4000-8000-0000000000a1"
            ));
        }
    }

    #[test]
    fn addressed_to_self_rejects_missing_address() {
        let d = json!({ "delivery_id": "d", "state": "host_accepted" });
        assert!(!delivery_addressed_to(
            &d,
            "aaaaaaaa-0000-4000-8000-0000000000a1"
        ));
    }
}
