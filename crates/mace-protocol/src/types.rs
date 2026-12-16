//! Wire-level domain types (TD sections 12–14).

use crate::canonical::{format_timestamp, parse_timestamp};
use mace_core::ids::*;
use serde::{Deserialize, Serialize};

/// Authenticated connection identity exchanged during attach (TD 12).
/// `connection_generation` fences older attaches from the same authority;
/// it is distinct from the marker ownership generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionIdentity {
    pub authority_id: String,
    pub target_id: TargetId,
    pub host_instance_id: String,
    pub connection_generation: u64,
    pub protocol_version: u32,
}

/// Current protocol version implemented by this crate.
pub const PROTOCOL_VERSION: u32 = 1;

/// Event envelope (TD section 13). `execution_id` is optional only for
/// management streams.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub stream_id: StreamId,
    /// Monotonic per-stream sequence; gaps stall only that stream's cursor.
    pub seq: u64,
    pub event_id: EventId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_id: Option<ExecutionId>,
    pub kind: String,
    /// Exactly one of `payload` / `payload_ref` must be present; having both
    /// or neither is an integrity violation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_ref: Option<PayloadRef>,
    /// `sha256:` digest of the agreed canonical bytes of the payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_digest: Option<String>,
    /// UTC RFC 3339 timestamp.
    pub observed_at: String,
}

impl EventEnvelope {
    /// Validates the inline/ref exclusivity and digest presence rules.
    pub fn validate_shape(&self) -> Result<(), crate::error::ProtocolError> {
        match (&self.payload, &self.payload_ref) {
            (Some(_), None) | (None, Some(_)) => {}
            _ => {
                return Err(crate::error::ProtocolError::CanonicalViolation(
                    "exactly one of payload / payload_ref is required".into(),
                ));
            }
        }
        if self.payload_digest.is_none() {
            return Err(crate::error::ProtocolError::CanonicalViolation(
                "payload_digest is required".into(),
            ));
        }
        Ok(())
    }
}

/// Reference to a payload stored outside the frame, with content digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PayloadRef {
    /// Reachable reference (artifact ref, store key, etc.).
    pub reference: String,
    pub digest: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
}

/// Wire timestamp: UTC RFC 3339 seconds precision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct WireTimestamp(i64);

impl WireTimestamp {
    pub fn from_unix(secs: i64) -> Self {
        Self(secs)
    }

    pub fn unix(self) -> i64 {
        self.0
    }
}

impl TryFrom<String> for WireTimestamp {
    type Error = crate::error::ProtocolError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        parse_timestamp(&s).map(WireTimestamp).ok_or_else(|| {
            crate::error::ProtocolError::CanonicalViolation(format!("bad timestamp: {s}"))
        })
    }
}

impl From<WireTimestamp> for String {
    fn from(t: WireTimestamp) -> String {
        format_timestamp(t.0)
    }
}

/// Non-negative counter used for generation/seq/revision on the wire.
/// Wraparound is forbidden; checked arithmetic happens before encoding.
/// Negative values are rejected at deserialization, not only by `new`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
pub struct NonNegativeI64(pub i64);

impl NonNegativeI64 {
    pub fn new(v: i64) -> Result<Self, crate::error::ProtocolError> {
        if v < 0 {
            return Err(crate::error::ProtocolError::CanonicalViolation(
                "negative counter".into(),
            ));
        }
        Ok(Self(v))
    }
}

impl TryFrom<i64> for NonNegativeI64 {
    type Error = crate::error::ProtocolError;

    fn try_from(v: i64) -> Result<Self, Self::Error> {
        Self::new(v)
    }
}

impl From<NonNegativeI64> for i64 {
    fn from(v: NonNegativeI64) -> i64 {
        v.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope_requires_exactly_one_payload_form() {
        let env = EventEnvelope {
            stream_id: StreamId::new(),
            seq: 1,
            event_id: EventId::new(),
            execution_id: None,
            kind: "test".into(),
            payload: Some(serde_json::json!({"a":1})),
            payload_ref: None,
            payload_digest: Some("sha256:x".into()),
            observed_at: "2026-01-01T00:00:00Z".into(),
        };
        assert!(env.validate_shape().is_ok());
        let mut bad = env.clone();
        bad.payload_ref = Some(PayloadRef {
            reference: "r".into(),
            digest: "d".into(),
            size_bytes: None,
        });
        assert!(bad.validate_shape().is_err());
        let mut bad2 = env.clone();
        bad2.payload_digest = None;
        assert!(bad2.validate_shape().is_err());
    }

    #[test]
    fn wire_timestamp_canonical() {
        let t = WireTimestamp::from_unix(1_700_000_000);
        let s: String = t.into();
        assert!(s.ends_with('Z'));
        let back: WireTimestamp = serde_json::from_value(serde_json::json!(s)).unwrap();
        assert_eq!(back.unix(), 1_700_000_000);
        assert!(serde_json::from_value::<WireTimestamp>(serde_json::json!("bogus")).is_err());
    }

    #[test]
    fn non_negative_rejects_negative() {
        assert!(NonNegativeI64::new(-1).is_err());
        assert!(NonNegativeI64::new(0).is_ok());
    }
}
