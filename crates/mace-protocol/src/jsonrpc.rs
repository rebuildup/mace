//! JSON-RPC 2.0 message envelope (TD section 12).

use crate::error::ErrorCode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::str::FromStr;

/// Request/response/correlation ID. Canonical form is a lowercase UUID v4
/// string; numeric IDs are rejected to keep one canonical form.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct JsonRpcId(uuid::Uuid);

impl JsonRpcId {
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4())
    }

    pub fn as_uuid(&self) -> uuid::Uuid {
        self.0
    }
}

impl Default for JsonRpcId {
    fn default() -> Self {
        Self::new()
    }
}

/// Rejection reason for a malformed JSON-RPC id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JsonRpcIdError {
    /// Not a syntactically valid UUID.
    InvalidUuid,
    /// Valid UUID but not the canonical lowercase form.
    NonCanonicalCase,
}

impl std::fmt::Display for JsonRpcIdError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JsonRpcIdError::InvalidUuid => write!(f, "invalid uuid"),
            JsonRpcIdError::NonCanonicalCase => write!(f, "uuid must be lowercase"),
        }
    }
}

impl std::error::Error for JsonRpcIdError {}

impl TryFrom<String> for JsonRpcId {
    type Error = JsonRpcIdError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        // Canonical form requires lowercase; reject uppercase/mixed input.
        if s != s.to_lowercase() {
            return Err(JsonRpcIdError::NonCanonicalCase);
        }
        uuid::Uuid::parse_str(&s)
            .map(Self)
            .map_err(|_| JsonRpcIdError::InvalidUuid)
    }
}

impl From<JsonRpcId> for String {
    fn from(id: JsonRpcId) -> String {
        id.0.to_string()
    }
}

impl FromStr for JsonRpcId {
    type Err = JsonRpcIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::try_from(s.to_string())
    }
}

impl std::fmt::Display for JsonRpcId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// JSON-RPC request. `operation_id` is a separate persistent identity for
/// state-changing methods (TD 12.3): resending the same ID with identical
/// content returns the recorded state; different content is rejected.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    pub id: JsonRpcId,
    pub method: String,
    #[serde(default)]
    pub params: Value,
    /// Persistent operation identity for state-changing methods; absent for
    /// read-only queries and notifications.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<mace_core::ids::OperationId>,
}

impl JsonRpcRequest {
    pub const JSONRPC: &'static str = "2.0";

    pub fn new(method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: Self::JSONRPC.to_string(),
            id: JsonRpcId::new(),
            method: method.into(),
            params,
            operation_id: None,
        }
    }

    pub fn with_operation(mut self, op: mace_core::ids::OperationId) -> Self {
        self.operation_id = Some(op);
        self
    }

    pub fn validate(&self) -> Result<(), crate::error::ProtocolError> {
        if self.jsonrpc != Self::JSONRPC {
            return Err(crate::error::ProtocolError::CanonicalViolation(
                "jsonrpc must be \"2.0\"".into(),
            ));
        }
        Ok(())
    }
}

/// JSON-RPC error object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i64,
    pub message: String,
    /// Mace error code when the numeric code is an application code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mace_code: Option<ErrorCode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcError {
    pub fn from_code(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code: code.jsonrpc_code(),
            message: message.into(),
            mace_code: Some(code),
            data: None,
        }
    }
}

/// JSON-RPC success or error response correlated by id.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: JsonRpcId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    pub fn ok(id: JsonRpcId, result: Value) -> Self {
        Self {
            jsonrpc: JsonRpcRequest::JSONRPC.to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: JsonRpcId, code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: JsonRpcRequest::JSONRPC.to_string(),
            id,
            result: None,
            error: Some(JsonRpcError::from_code(code, message)),
        }
    }
}

/// Outgoing notification (no id, no response expected).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcNotification {
    pub jsonrpc: String,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

impl JsonRpcNotification {
    pub fn new(method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: JsonRpcRequest::JSONRPC.to_string(),
            method: method.into(),
            params,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_rejects_uppercase() {
        let lower = uuid::Uuid::new_v4().to_string();
        assert!(JsonRpcId::from_str(&lower).is_ok());
        assert!(JsonRpcId::from_str(&lower.to_uppercase()).is_err());
    }

    #[test]
    fn request_roundtrip() {
        let req = JsonRpcRequest::new("host.hello", serde_json::json!({"v":1}))
            .with_operation(mace_core::ids::OperationId::new());
        let text = serde_json::to_string(&req).unwrap();
        let back: JsonRpcRequest = serde_json::from_str(&text).unwrap();
        assert_eq!(back.method, "host.hello");
        assert!(back.operation_id.is_some());
        assert_eq!(back.jsonrpc, "2.0");
    }
}
