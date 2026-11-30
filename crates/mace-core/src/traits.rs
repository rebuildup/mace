//! Boundary traits (TD section 3). Core depends only on these contracts;
//! SQLite, OS, SSH, transports and native harness details stay outside.
//!
//! All traits are object-safe where practical. Async methods use native
//! `async fn` in trait; implementors in `mace-runtime`/`mace-bindings`.

use crate::ids::*;
use crate::time::{MonoMillis, Timestamp};
use crate::types::*;
use serde_json::Value;

/// Supplies wall-clock and monotonic time. Core never reads clocks itself.
pub trait Clock: Send + Sync {
    fn now(&self) -> Timestamp;
    fn mono_now(&self) -> MonoMillis;
}

/// Supplies identifiers. Deterministic implementations enable reproducible
/// tests; production uses UUID v4.
pub trait IdGenerator: Send + Sync {
    fn next_uuid(&self) -> uuid::Uuid;
}

/// Authoritative store contract implemented by `mace-runtime` over SQLite.
/// Every mutation is a CAS on expected revision/generation with the audit
/// record written in the same transaction (TD section 17, INV-11).
///
/// Methods are intentionally coarse: callers compose them inside explicit
/// transactions exposed by the runtime; fine-grained atomicity is a runtime
/// concern, not a core one.
pub trait AuthorityStore {
    /// Loads a marker by id, or `None` if absent.
    fn load_marker(&self, id: MarkerId) -> Result<Option<Marker>, StoreError>;

    /// CAS-updates the marker row. Fails with [`StoreError::CasConflict`] when
    /// `expected_revision`/`expected_generation` do not match.
    fn compare_and_swap_marker(
        &mut self,
        marker: &Marker,
        expected_revision: u64,
        expected_generation: u64,
    ) -> Result<(), StoreError>;

    /// Appends a mailbox entry with the next sequence for the marker.
    fn append_mailbox(&mut self, entry: &MailboxEntry) -> Result<u64, StoreError>;

    /// Lists unprocessed mailbox entries for a marker in sequence order.
    fn unprocessed_mailbox(&self, marker: MarkerId) -> Result<Vec<MailboxEntry>, StoreError>;

    /// Records an audit/transition entry in the same transaction scope.
    fn record_transition(&mut self, entry: TransitionRecord) -> Result<(), StoreError>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct TransitionRecord {
    pub marker_id: Option<MarkerId>,
    pub entity: String,
    pub entity_id: String,
    pub from_state: Option<String>,
    pub to_state: String,
    pub at: Timestamp,
    pub detail: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    NotFound,
    CasConflict { expected: u64, actual: u64 },
    ConstraintViolation(String),
    Corrupt(String),
    Unavailable(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::NotFound => write!(f, "not found"),
            StoreError::CasConflict { expected, actual } => {
                write!(f, "cas conflict: expected {expected}, actual {actual}")
            }
            StoreError::ConstraintViolation(m) => write!(f, "constraint violation: {m}"),
            StoreError::Corrupt(m) => write!(f, "store corrupt: {m}"),
            StoreError::Unavailable(m) => write!(f, "store unavailable: {m}"),
        }
    }
}

impl std::error::Error for StoreError {}

/// Transport boundary between Authority and Execution Host (TD section 12).
/// The wire contract lives in `mace-protocol`; this trait only moves opaque
/// validated frames.
pub trait HostTransport: Send {
    /// Sends one JSONL frame. Implementations must not interleave frames.
    fn send(&mut self, frame: &[u8]) -> Result<(), TransportError>;

    /// Receives the next frame, or `None` on orderly stream end.
    fn recv(&mut self) -> Result<Option<Vec<u8>>, TransportError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    Closed,
    FrameTooLarge,
    Io(String),
    Protocol(String),
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TransportError::Closed => write!(f, "transport closed"),
            TransportError::FrameTooLarge => write!(f, "frame exceeds 1 MiB limit"),
            TransportError::Io(m) => write!(f, "io error: {m}"),
            TransportError::Protocol(m) => write!(f, "protocol error: {m}"),
        }
    }
}

impl std::error::Error for TransportError {}

/// Native binding boundary (TD section 5). One implementation per harness;
/// `mace-bindings` supplies ACP first (provisional, ADR-0007).
pub trait NativeBinding {
    /// Capability evidence profile for this binding+harness version.
    fn capability_profile(&self) -> CapabilityProfile;

    /// Whether the binding can enforce the permission profile required by a
    /// grant. Fail-closed: `false` means the execution must be refused
    /// (INV-08, F-16).
    fn can_enforce_permissions(&self, profile_ref: &str) -> bool;

    /// Session exclusivity key components for this binding's sessions.
    fn session_namespace(&self) -> &str;
}

/// Machine-readable capability declaration; mirrors the shape of
/// CapabilityEvidence in TD section 5 without evidence references (those are
/// produced by probes, not claimed by the binding).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CapabilityProfile {
    pub binding_kind: String,
    pub harness: String,
    pub harness_version: String,
    /// capability -> status, where status is verified/conditional/unsupported/
    /// unverified. `conditional` is only admissible when the condition is
    /// machine-checkable.
    pub capabilities: std::collections::BTreeMap<String, CapabilityStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityStatus {
    Verified,
    Conditional,
    Unsupported,
    Unverified,
}
