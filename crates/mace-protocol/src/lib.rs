//! mace-protocol: JSON-RPC 2.0 / JSONL wire contract (TD section 12).
//!
//! Canonical rules: UTF-8 JSONL, one message per line, LF standard with CRLF
//! tolerated, no batching, 1 MiB frame limit, stdout protocol / stderr
//! diagnostics. IDs are canonical lowercase UUID v4 strings; counters are
//! non-negative i64; times are UTC RFC 3339; digests are `sha256:` + 64
//! lowercase hex; enums are snake_case.

#![forbid(unsafe_code)]

pub mod canonical;
pub mod codec;
pub mod error;
pub mod jsonrpc;
pub mod methods;
pub mod types;

pub use canonical::{content_digest, verify_digest};
pub use codec::{MAX_FRAME_BYTES, decode_frame, encode_frame};
pub use error::{ErrorCode, ProtocolError};
pub use jsonrpc::{JsonRpcError, JsonRpcId, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse};
pub use methods::*;
pub use types::*;
