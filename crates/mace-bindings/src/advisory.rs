//! Shared prompt contract for native advisory runners (M1-10 / TD 10.9).
//!
//! The prompt is untrusted guidance only: authority-side
//! `mace_core::advisory::validate_advisory` remains the sole enforcement.

use serde_json::Value;

/// Response contract every advisory runner asks the model to echo.
pub(crate) const INSTRUCTIONS: &str = "You are a governance advisory for the Mace ownership protocol. \
You are in a judgement-only session: do not use tools, do not write files, do not delegate. \
Respond with ONLY a single JSON object — no prose, no markdown fences — matching this schema: \
{\"request_id\": <echo>, \"marker_id\": <echo>, \"generation\": <echo>, \"term_id\": <echo>, \
\"decision\": \"renew\"|\"transfer\"|\"await\"|\"finish\"|\"blocked\", \
\"candidate\": <execution_id, only for transfer, must be one of eligible_candidates>, \
\"wait_ref\": <string, only for await, must be one of registered_wait_refs>, \
\"reason\": <non-empty string>, \"handoff\": <optional string>, \
\"evidence_refs\": <optional array of citable refs>}. \
Echo the correlation fields exactly. Never invent candidate or wait IDs.";

/// Renders the instruction preamble plus the serialized request payload.
pub(crate) fn prompt(payload: &Value) -> String {
    format!("{INSTRUCTIONS}\n\nRequest payload:\n{payload}")
}
