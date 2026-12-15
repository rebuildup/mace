//! Domain types (TD section 7). The four authoritative areas are Marker /
//! objective reference, Ownership / Term / Lease, Durable Mailbox, and
//! Active Participants / Execution; only exclusion, delivery, audit and
//! recovery adjuncts are added.

use crate::ids::*;
use crate::time::{DurationMs, MonoMillis, Timestamp};
use serde::{Deserialize, Serialize};

/// Fixed reference to the external objective source of truth.
/// The anchor is never updated implicitly (INV-14); changes require an
/// approved change event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObjectiveAnchor {
    pub source_kind: String,
    pub source_ref: String,
    /// Revision of the external source the anchor pins.
    pub revision: String,
    /// sha256 digest of the agreed canonical bytes: `sha256:` + 64 lowercase hex.
    pub content_digest: String,
    pub acceptance_refs: Vec<String>,
}

/// Marker status (TD section 8.2). `Closed` is terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkerStatus {
    Unowned,
    Active,
    Awaiting,
    Evaluating,
    Transferring,
    Blocked,
    Closed,
}

impl MarkerStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, MarkerStatus::Closed)
    }

    pub fn is_non_terminal(self) -> bool {
        !self.is_terminal()
    }
}

/// Technical exclusivity lease state (distinct from the institutional term).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LeaseState {
    /// No active lease; ownership operations must re-acquire.
    None,
    Active {
        lease_id: LeaseId,
        /// Monotonic deadline; wall-clock sync is not assumed (TD 9.4).
        expires_at: MonoMillis,
    },
    /// Lease lapsed or fenced; requires revalidation before use.
    Fenced,
}

/// Marker: the transferable point of coordination.
///
/// The authoritative row aggregates current state (TD section 17).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub marker_id: MarkerId,
    pub objective_anchor: ObjectiveAnchor,
    pub policy_ref: String,
    pub status: MarkerStatus,
    /// Ownership epoch; increases on acquire/transfer/revoke+reacquire,
    /// unchanged on ordinary renew of the same bearer (TD 9.4, INV-02).
    pub current_generation: u64,
    pub bearer_execution_id: Option<ExecutionId>,
    pub current_term_id: Option<TermId>,
    /// Institutional reevaluation sequence within the current epoch.
    pub term_seq: u64,
    /// Consecutive terms served; bounded by policy (F-18).
    pub consecutive_terms: u32,
    pub lease_state: LeaseState,
    /// Remaining finite term budget for the marker.
    pub term_budget: TermBudget,
    pub active_transfer_id: Option<TransferId>,
    /// Transfer whose atomic commit already succeeded; used to make a
    /// replayed commit idempotent instead of double-bumping the generation.
    #[serde(default)]
    pub committed_transfer_id: Option<TransferId>,
    /// When the in-flight `active_transfer_id` was selected. Bounds how
    /// long an uncommitted Transferring state may persist before
    /// governance treats the driver as dead (#436). Cleared together with
    /// `active_transfer_id`.
    #[serde(default)]
    pub transfer_started_at: Option<Timestamp>,
    /// Snapshot of the current term including its soft/hard deadlines.
    /// Persisted inside the marker record so deadline enforcement survives
    /// restarts without a separate terms table (TD section 17).
    #[serde(default)]
    pub current_term: Option<Term>,
    /// CAS revision; every authoritative change increments it (INV-11).
    pub revision: u64,
}

/// Finite budgets fixed at marker creation (TD section 9 initial values are
/// experimental, not product defaults).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermBudget {
    /// Soft reevaluation point in seconds of ownership time.
    pub soft_deadline_secs: u64,
    /// Hard deadline; new owner operations are forbidden beyond it.
    pub hard_deadline_secs: u64,
    /// Maximum consecutive terms before forced reevaluation/transfer.
    pub max_consecutive_terms: u32,
    /// Marker-wide total lifetime budget in seconds.
    pub total_budget_secs: u64,
    /// Marker-wide total term count budget.
    pub total_term_budget: u32,
}

/// One bounded term of ownership.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Term {
    pub term_id: TermId,
    pub marker_id: MarkerId,
    pub term_seq: u64,
    pub bearer_execution_id: ExecutionId,
    pub generation: u64,
    pub started_at: Timestamp,
    pub soft_deadline: Timestamp,
    pub hard_deadline: Timestamp,
    pub budget: TermBudget,
}

/// Execution environment identity. A Target is not a physical machine:
/// it may be an OS user, container or WSL instance (TD section 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    pub target_id: TargetId,
    /// Stable identity fingerprint used to re-identify the same target
    /// across reconnects; mutable IP/SSH aliases are never identifiers.
    pub identity_fingerprint: String,
    pub transport_config: serde_json::Value,
    pub capability_profile_ref: String,
}

/// Native session reference within a binding-specific namespace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeRef {
    pub binding_kind: String,
    /// True uniqueness scope of the native ID (user/store/tenant).
    pub session_namespace: String,
    pub session_ref: String,
    pub run_ref: Option<String>,
    pub process_identity: Option<ProcessIdentity>,
}

/// Process identity for safe stop/reconcile decisions; PID alone is
/// insufficient (F-14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcessIdentity {
    pub runtime_instance_id: String,
    pub boot_identity: Option<String>,
    pub pid: u32,
    pub process_start_identity: String,
}

/// Execution lifecycle state (TD section 8.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionState {
    Preparing,
    Starting,
    Running,
    Idle,
    Cancelling,
    Completed,
    Failed,
    Cancelled,
    Unknown,
}

impl ExecutionState {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            ExecutionState::Completed | ExecutionState::Failed | ExecutionState::Cancelled
        )
    }
}

/// Connectivity is tracked separately from execution state and the last
/// observation (TD section 8.3 note).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectivityState {
    Connected,
    Disconnected,
    Unreachable,
}

/// Logical participant: the entity Mace coordinates. Independent of any
/// single external execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Participant {
    pub participant_id: ParticipantId,
    /// Binding kinds this participant may be realized through.
    pub binding_kinds: Vec<String>,
    /// Registered wait conditions usable by governance Await decisions.
    pub wait_refs: Vec<String>,
    pub capability_profile_ref: String,
    pub status: ParticipantStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticipantStatus {
    Registered,
    Suspended,
    Retired,
}

/// External execution bound to a marker and participant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Execution {
    pub execution_id: ExecutionId,
    pub marker_id: MarkerId,
    pub participant_id: ParticipantId,
    pub target_id: TargetId,
    pub native_ref: Option<NativeRef>,
    pub native_invocation_ref: Option<InvocationId>,
    /// Ownership generation in effect when this execution was initiated.
    pub initiated_generation: u64,
    pub state: ExecutionState,
    pub connectivity: ConnectivityState,
    pub current_grant_id: Option<GrantId>,
    /// Last authoritative observation; never inferred from connectivity.
    pub last_observed_at: Option<Timestamp>,
}

/// Finite execution grant (TD section 9). Each update issues a new
/// grant_id and monotonic grant_seq and revokes the previous grant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutionGrant {
    pub grant_id: GrantId,
    pub execution_id: ExecutionId,
    pub grant_seq: u64,
    pub permission_profile_ref: String,
    pub workspace_scope_ref: String,
    /// Deadline anchored to the host's monotonic clock at request time;
    /// delayed responses never extend it (TD section 9).
    pub max_duration: DurationMs,
    pub expires_at_mono: MonoMillis,
    pub disconnect_policy: DisconnectPolicy,
    pub resource_budget: ResourceBudget,
    pub revoked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisconnectPolicy {
    /// Existing independent work continues within the grant window.
    ContinueWithinGrant,
    /// New managed input/resume is refused; safe stop is requested.
    StopOnDisconnect,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResourceBudget {
    pub max_steps: Option<u64>,
    pub max_tokens: Option<u64>,
    /// Only strict limits actually enforceable are recorded; unobtainable
    /// token/amount limits are not claimed (TD section 18).
    pub note: Option<String>,
}

/// Durable mailbox entry attributed to the Marker, not the current bearer
/// (TD section 4.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MailboxEntry {
    pub message_id: MessageId,
    pub marker_id: MarkerId,
    pub sender_participant_id: ParticipantId,
    pub source_event_id: Option<EventId>,
    pub kind: MailboxKind,
    /// Reference to the native payload; the payload itself is untrusted
    /// external data and never promoted into policy (TD section 18).
    pub native_payload_ref: String,
    pub reply_to: Option<DeliveryId>,
    /// Authority receipt order; only contiguous sequences advance cursors.
    pub mailbox_sequence: u64,
    pub created_at: Timestamp,
    /// Delivered-to-bearer-generation; durable across ownership transfer.
    pub delivered_generation: Option<u64>,
    pub processed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailboxKind {
    /// Addressed to the Marker itself.
    Marker,
    /// Addressed to a specific participant.
    Participant,
    /// Response bound for the original native invocation address; never
    /// redirected to a different bearer by ownership change alone.
    NativeReply,
}

/// Delivery state machine state (TD section 8.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryState {
    Pending,
    Dispatching,
    HostAccepted,
    Delivered,
    Consumed,
    Failed,
    Unknown,
}

/// Verification evidence (TD section 7.7). Only pre-registered verifiers,
/// fixed revisions and unique run/evidence IDs are accepted; self-reported
/// pass is not evidence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerificationResult {
    pub evidence_id: EvidenceId,
    pub marker_id: MarkerId,
    pub objective_revision: String,
    pub acceptance_ref: String,
    pub artifact_ref: Option<String>,
    pub commit_oid: Option<String>,
    pub verification_run_id: String,
    pub verifier_id: String,
    pub outcome: VerificationOutcome,
    pub summary_ref: String,
    pub verified_at: Timestamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationOutcome {
    Pass,
    Fail,
    /// Error means unverified; it must never be treated as pass.
    Error,
}

/// Transfer state machine state (TD section 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    Requested,
    Quiescing,
    Frozen,
    PreparingTarget,
    Ready,
    Committed,
    Activating,
    Activated,
    ActivationUnknown,
    Aborted,
    RecoveryRequired,
}

impl TransferState {
    pub fn is_terminal(self) -> bool {
        matches!(self, TransferState::Activated | TransferState::Aborted)
    }
}
