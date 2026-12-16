//! Error codes and protocol errors (TD section 12.3).

use serde::{Deserialize, Serialize};

/// JSON-RPC error codes defined by the Mace wire contract. Codes outside
/// this set are protocol violations, not retryable conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    ParseError,
    InvalidRequest,
    MethodNotFound,
    InvalidParams,
    InternalError,
    InvalidArgument,
    ProtocolMismatch,
    IdentityMismatch,
    StaleConnection,
    StaleGeneration,
    PermissionDenied,
    CapabilityUnsupported,
    SessionConflict,
    PreconditionFailed,
    BudgetExhausted,
    StateUnknown,
    ResourceExhausted,
    TransientFailure,
}

impl ErrorCode {
    /// JSON-RPC numeric code. Application codes use the -32000..-32099 range
    /// per JSON-RPC convention; parse/invalid-request keep standard codes.
    pub fn jsonrpc_code(self) -> i64 {
        match self {
            ErrorCode::ParseError => -32700,
            ErrorCode::InvalidRequest => -32600,
            ErrorCode::MethodNotFound => -32601,
            ErrorCode::InvalidParams => -32602,
            ErrorCode::InternalError => -32603,
            ErrorCode::InvalidArgument => -32000,
            ErrorCode::ProtocolMismatch => -32001,
            ErrorCode::IdentityMismatch => -32002,
            ErrorCode::StaleConnection => -32003,
            ErrorCode::StaleGeneration => -32004,
            ErrorCode::PermissionDenied => -32005,
            ErrorCode::CapabilityUnsupported => -32006,
            ErrorCode::SessionConflict => -32007,
            ErrorCode::PreconditionFailed => -32008,
            ErrorCode::BudgetExhausted => -32009,
            ErrorCode::StateUnknown => -32010,
            ErrorCode::ResourceExhausted => -32011,
            ErrorCode::TransientFailure => -32012,
        }
    }

    /// Whether the error is safe to retry. Unknown errors are never treated
    /// as retryable (TD section 12.3 note).
    pub fn retryable(self) -> bool {
        matches!(
            self,
            ErrorCode::TransientFailure | ErrorCode::ResourceExhausted
        )
    }
}

/// Protocol-level failure distinct from a JSON-RPC error response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    /// Frame exceeded the 1 MiB limit.
    FrameTooLarge { size: usize },
    /// Line was not valid UTF-8/JSON.
    MalformedFrame(String),
    /// Message violated canonical rules (bad ID, enum, digest, etc.).
    CanonicalViolation(String),
    /// Peer lacks a capability required by the contract (TD section 12:
    /// unknown required capability/version is an explicit refusal).
    UnsupportedCapability(String),
    /// Peer reported an unsupported protocol version.
    ProtocolMismatch { supported: u32, offered: u32 },
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProtocolError::FrameTooLarge { size } => {
                write!(f, "frame too large: {size} bytes")
            }
            ProtocolError::MalformedFrame(m) => write!(f, "malformed frame: {m}"),
            ProtocolError::CanonicalViolation(m) => write!(f, "canonical violation: {m}"),
            ProtocolError::UnsupportedCapability(m) => {
                write!(f, "unsupported capability: {m}")
            }
            ProtocolError::ProtocolMismatch { supported, offered } => {
                write!(
                    f,
                    "protocol mismatch: supported {supported}, offered {offered}"
                )
            }
        }
    }
}

impl std::error::Error for ProtocolError {}
