//! RPC method surface for the v0.0.1 local loop (subset of TD 12.3).
//!
//! Methods marked `admin.*` are a provisional v0.0.1 management extension;
//! the full §12.3 surface (execution.*/invocation.*/advisory.*/artifact.*)
//! is fixed by M1-06 for v0.0.1's product line and is not claimed here.

use mace_core::delivery::{Delivery, WakeClaim};
use mace_core::ids::*;
use mace_core::marker::MarkerEvent;
use mace_core::types::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Method name constants.
pub mod method {
    pub const HOST_HELLO: &str = "host.hello";
    pub const HOST_ATTACH: &str = "host.attach";
    pub const HOST_STATUS: &str = "host.status";
    pub const DELIVERY_SUBMIT: &str = "delivery.submit";
    pub const DELIVERY_INSPECT: &str = "delivery.inspect";
    pub const DELIVERY_LIST: &str = "delivery.list";
    pub const DELIVERY_GET: &str = "delivery.get";
    pub const DELIVERY_AWAIT: &str = "delivery.await";
    pub const DELIVERY_TRANSITION: &str = "delivery.transition";
    pub const DELIVERY_COMPLETE: &str = "delivery.complete";
    pub const DELIVERY_WAKE_CLAIM: &str = "delivery.wake_claim";
    pub const DELIVERY_WAKE_RELEASE: &str = "delivery.wake_release";
    pub const DELIVERY_WAKE_CLAIMS: &str = "delivery.wake_claims";
    pub const EVENTS_AVAILABLE: &str = "events.available";
    pub const EVENTS_READ: &str = "events.read";
    pub const EVENTS_ACK: &str = "events.ack";
    pub const STREAMS_LIST: &str = "streams.list";
    pub const EVIDENCE_RECORD: &str = "evidence.record";
    pub const ADMIN_EVIDENCE_LIST: &str = "admin.evidence.list";
    // Provisional v0.0.1 admin surface (pending M1-06 full contract).
    pub const ADMIN_MARKER_CREATE: &str = "admin.marker.create";
    pub const ADMIN_MARKER_GET: &str = "admin.marker.get";
    pub const ADMIN_MARKER_LIST: &str = "admin.marker.list";
    pub const ADMIN_MARKER_STOP: &str = "admin.marker.stop";
    pub const ADMIN_PARTICIPANT_REGISTER: &str = "admin.participant.register";
    pub const ADMIN_TARGET_REGISTER: &str = "admin.target.register";
    pub const ADMIN_PARTICIPANT_GET: &str = "admin.participant.get";
    pub const ADMIN_PARTICIPANT_LIST: &str = "admin.participant.list";
    pub const ADMIN_TARGET_GET: &str = "admin.target.get";
    pub const ADMIN_SESSION_BIND: &str = "admin.session.bind";
    pub const ADMIN_SESSION_AUTO_BIND: &str = "admin.session.auto_bind";
    pub const ADMIN_SESSION_GET: &str = "admin.session.get";
    pub const ADMIN_SESSION_FIND: &str = "admin.session.find";
    /// Resolve the active session binding for native coordinates
    /// (namespace + session_ref), the reverse of `admin.session.find`
    /// (#399 participant self-identification).
    pub const ADMIN_SESSION_RESOLVE: &str = "admin.session.resolve";
    pub const ADMIN_SESSION_TOUCH_PARTICIPANT: &str = "admin.session.touch_participant";
    pub const ADMIN_MARKER_EVENT: &str = "admin.marker.event";
    pub const ADMIN_MARKER_COMMIT: &str = "admin.marker.commit";
    pub const ADMIN_EXECUTION_GET: &str = "admin.execution.get";
    /// `admin.execution.prepare` — bearer-authorized spawn request with
    /// operation_id idempotency (#376, TD §12.3 local target).
    pub const ADMIN_EXECUTION_PREPARE: &str = "admin.execution.prepare";
    /// `admin.execution.report` — host-side observed state report for a
    /// prepared execution (#376).
    pub const ADMIN_EXECUTION_REPORT: &str = "admin.execution.report";
}

// ---------- host.* ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostHelloParams {
    pub expected: ExpectedIdentity,
    pub versions: VersionInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpectedIdentity {
    pub authority_id: String,
    pub target_id: TargetId,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionInfo {
    pub protocol_version: u32,
    pub host_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostHelloResult {
    pub identity: crate::types::ConnectionIdentity,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostAttachParams {
    pub identity: crate::types::ConnectionIdentity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostAttachResult {
    /// New connection generation fencing previous attaches.
    pub connection_generation: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostStatusParams;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostStatusResult {
    pub host_instance_id: String,
    pub uptime_secs: u64,
    pub active_executions: u32,
    pub pending_deliveries: u32,
    pub outbox_pending_events: u64,
}

// ---------- delivery.* ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliverySubmitParams {
    pub delivery: WireDelivery,
}

/// Wire form of a delivery; mirrors `mace_core::delivery::Delivery` with
/// canonical field names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WireDelivery {
    pub delivery_id: DeliveryId,
    pub marker_id: MarkerId,
    pub execution_id: ExecutionId,
    pub expected_generation: u64,
    pub address: WireDeliveryAddress,
    pub mode: WireDeliveryMode,
    pub payload_ref: String,
    pub payload_digest: String,
    /// Originator participant UUID; validated against registered participants.
    #[serde(default)]
    pub originator: Option<ParticipantId>,
    /// Delivery this one replies to (native_reply correlation).
    #[serde(default)]
    pub reply_to: Option<DeliveryId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WireDeliveryAddress {
    Marker,
    Participant { participant_id: ParticipantId },
    NativeInvocation { invocation_id: InvocationId },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireDeliveryMode {
    Normal,
    Activation,
    NativeReply,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliverySubmitResult {
    /// Durable acceptance state; duplicates return the recorded state.
    pub delivery_id: DeliveryId,
    pub state: DeliveryState,
    /// True when this was an idempotent replay of a recorded operation.
    pub replayed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryInspectParams {
    pub delivery_id: DeliveryId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryInspectResult {
    pub delivery_id: DeliveryId,
    pub state: DeliveryState,
    pub last_error: Option<String>,
    pub attempts: u32,
    /// Durable wake-dispatch claim for this delivery (#371).
    #[serde(default)]
    pub wake_claim: Option<WakeClaim>,
}

/// `delivery.list` — receiver-side discovery of durable deliveries.
/// All filters optional; absent filters match everything.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryListParams {
    #[serde(default)]
    pub marker_id: Option<MarkerId>,
    #[serde(default)]
    pub participant_id: Option<ParticipantId>,
    #[serde(default)]
    pub state: Option<DeliveryState>,
    /// Only deliveries replying to this delivery id (native_reply correlation).
    #[serde(default)]
    pub reply_to: Option<DeliveryId>,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryListResult {
    pub deliveries: Vec<Delivery>,
    /// Wake claims for the returned deliveries (#371).
    #[serde(default)]
    pub wake_claims: Vec<WakeClaim>,
}

/// `delivery.get` — full durable record including result fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryGetParams {
    pub delivery_id: DeliveryId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryGetResult {
    pub delivery: Delivery,
    /// Durable wake-dispatch claim for this delivery (#371).
    #[serde(default)]
    pub wake_claim: Option<WakeClaim>,
}

/// `delivery.await` — server-side long-poll for a matching delivery.
/// Returns the first matching delivery (insertion order) or `timed_out`.
/// Stateless: safe to reconnect and re-await; already-matching deliveries
/// are returned immediately so callers can resume after restart.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryAwaitParams {
    /// Wait for one specific delivery (e.g. originator-side result wait:
    /// `--delivery <id> --states consumed`).
    #[serde(default)]
    pub delivery_id: Option<DeliveryId>,
    #[serde(default)]
    pub marker_id: Option<MarkerId>,
    #[serde(default)]
    pub participant_id: Option<ParticipantId>,
    /// Only deliveries replying to this delivery id (native_reply correlation).
    #[serde(default)]
    pub reply_to: Option<DeliveryId>,
    /// States considered actionable; defaults to all non-terminal states.
    #[serde(default)]
    pub states: Option<Vec<DeliveryState>>,
    /// Deliveries to skip (e.g. already-woken ids for `mace watch`).
    /// Prevents a lingering actionable delivery from shadowing later ones
    /// and being returned instantly on every poll (#216).
    #[serde(default)]
    pub exclude_delivery_ids: Option<Vec<DeliveryId>>,
    /// Max wait in milliseconds; clamped to [1, 300_000]. Default 30_000.
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryAwaitResult {
    pub delivery: Option<Delivery>,
    pub timed_out: bool,
    /// Wake claim for the returned delivery, when present (#371).
    #[serde(default)]
    pub wake_claim: Option<WakeClaim>,
}

/// `delivery.transition` — host/binding reports a delivery state-machine
/// event; the authority validates via `apply_delivery` and persists.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryTransitionParams {
    pub delivery_id: DeliveryId,
    pub event: mace_core::delivery::DeliveryEvent,
    /// Free-form actor label recorded in the transition log.
    #[serde(default)]
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryTransitionResult {
    pub delivery_id: DeliveryId,
    pub state: DeliveryState,
}

/// `delivery.complete` — responder finalizes a delivered delivery with an
/// optional result reference. Equivalent to the `CompletionObserved`
/// transition plus result attribution on the durable record. Idempotent on
/// an already-`Consumed` record: missing result fields are attached once,
/// identical resubmissions succeed, conflicting values are rejected (#368).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryCompleteParams {
    pub delivery_id: DeliveryId,
    #[serde(default)]
    pub result_ref: Option<String>,
    #[serde(default)]
    pub result_digest: Option<String>,
    #[serde(default)]
    pub actor: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryCompleteResult {
    pub delivery_id: DeliveryId,
    pub state: DeliveryState,
}

/// `delivery.wake_claim` — binding-side watcher claims the right to dispatch
/// a wake for a delivery. First claim wins; the same session re-claiming is
/// idempotent (`claimed: true`) and a different session gets
/// `claimed: false` plus the existing claimant (#371).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryWakeClaimParams {
    pub delivery_id: DeliveryId,
    pub participant_id: ParticipantId,
    pub session_namespace: String,
    pub session_ref: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryWakeClaimResult {
    pub delivery_id: DeliveryId,
    /// True when this caller owns (or re-owns) the wake dispatch.
    pub claimed: bool,
    pub claimant: Option<WakeClaim>,
}

/// `delivery.wake_release` — the claiming session releases its wake dispatch
/// right (e.g. the wake command failed to spawn) so another binding can
/// claim. Only the recorded claimant can release.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryWakeReleaseParams {
    pub delivery_id: DeliveryId,
    pub session_namespace: String,
    pub session_ref: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryWakeReleaseResult {
    pub released: bool,
}

/// `delivery.wake_claims` — lists durable wake claims, optionally scoped to
/// one delivery. Exposes the delivery → dispatch-session correspondence.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryWakeClaimsParams {
    #[serde(default)]
    pub delivery_id: Option<DeliveryId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryWakeClaimsResult {
    pub claims: Vec<WakeClaim>,
}

// ---------- events.* / streams.* ----------

/// `events.available` notification params (Host -> Authority).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventsAvailableParams {
    pub stream_id: StreamId,
    pub latest_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventsReadParams {
    pub stream_id: StreamId,
    pub after_seq: u64,
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventsReadResult {
    pub events: Vec<crate::types::EventEnvelope>,
    /// Highest contiguous seq the authority may ack after persisting.
    pub contiguous_upto: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventsAckParams {
    pub stream_id: StreamId,
    /// Last contiguous acked seq; non-contiguous acks are rejected.
    pub last_contiguous_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventsAckResult {
    pub acked_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamsListParams {
    #[serde(default)]
    pub target_id: Option<TargetId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamInfo {
    pub stream_id: StreamId,
    pub kind: StreamKind,
    pub retained_from_seq: u64,
    pub latest_seq: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamKind {
    /// Per-execution event stream.
    Execution,
    /// Host management stream (execution_id may be absent).
    HostManagement,
    /// Marker-level management stream.
    MarkerManagement,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamsListResult {
    pub streams: Vec<StreamInfo>,
}

// ---------- evidence.record ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceRecordParams {
    pub evidence: WireVerificationResult,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WireVerificationResult {
    pub evidence_id: EvidenceId,
    pub marker_id: MarkerId,
    pub objective_revision: String,
    pub acceptance_ref: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_oid: Option<String>,
    pub verification_run_id: String,
    pub verifier_id: String,
    pub outcome: VerificationOutcome,
    pub summary_ref: String,
    /// UTC RFC 3339.
    pub verified_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceRecordResult {
    pub evidence_id: EvidenceId,
    /// True when identical content was already recorded (idempotent).
    pub replayed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminEvidenceListParams {
    pub marker_id: MarkerId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminEvidenceListResult {
    pub evidence: Vec<WireVerificationResult>,
}

// ---------- admin.* (provisional v0.0.1) ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerCreateParams {
    pub marker: WireMarkerCreate,
    #[serde(default)]
    pub operation_id: Option<OperationId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireMarkerCreate {
    pub objective_anchor: serde_json::Value,
    pub policy_ref: String,
    pub budget: Option<TermBudget>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerCreateResult {
    pub marker_id: MarkerId,
    pub generation: u64,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerGetParams {
    pub marker_id: MarkerId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerGetResult {
    pub marker: Marker,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerListParams {
    #[serde(default)]
    pub status: Option<MarkerStatus>,
    /// Optional bearer execution filter (#377): markers whose
    /// `bearer_execution_id` matches.
    #[serde(default)]
    pub bearer_execution_id: Option<ExecutionId>,
    /// Optional ObjectiveAnchor `source_ref` filter (#375): markers whose
    /// anchor was derived from the same source (e.g. a goal digest), used
    /// for idempotent goal entry.
    #[serde(default)]
    pub anchor_source_ref: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerListResult {
    pub markers: Vec<MarkerId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerStopParams {
    pub marker_id: MarkerId,
    pub reason: String,
    #[serde(default)]
    pub operation_id: Option<OperationId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerStopResult {
    pub marker_id: MarkerId,
    pub status: MarkerStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminParticipantRegisterParams {
    pub participant: Participant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminTargetRegisterParams {
    pub target: Target,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminParticipantGetParams {
    pub participant_id: ParticipantId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminParticipantGetResult {
    pub participant: Option<Participant>,
}

/// `admin.participant.list` — enumerate registered participants for
/// governance candidate selection (#384).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminParticipantListResult {
    pub participants: Vec<Participant>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminTargetGetParams {
    pub target_id: TargetId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminTargetGetResult {
    pub target: Option<Target>,
}

/// `admin.session.bind` — reserve a native session binding for an execution
/// (resume linkage substrate, #110). One active binding per
/// (namespace, session_ref); conflict returns an error.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionBindParams {
    pub session_namespace: String,
    pub session_ref: String,
    pub execution_id: ExecutionId,
    /// Optional denormalized participant for `admin.session.find`
    /// resolution when no executions row exists yet (#240).
    #[serde(default)]
    pub participant_id: Option<ParticipantId>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionBindResult {
    pub binding_id: SessionBindingId,
}

/// `admin.session.auto_bind` — ensure that a native harness session is
/// attached to the declared participant. Repeated calls for the same
/// (namespace, session_ref, participant) return the existing binding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionAutoBindParams {
    pub session_namespace: String,
    pub session_ref: String,
    pub participant_id: ParticipantId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionAutoBindResult {
    pub binding_id: SessionBindingId,
    pub execution_id: ExecutionId,
}

/// `admin.session.get` — resolve the active native session for an execution,
/// used by the originator to resume the worker's harness session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionGetParams {
    pub execution_id: ExecutionId,
}

/// `admin.session.find` — resolve active session bindings for a
/// participant via `executions.participant_id → session_bindings`
/// (#234). Returns all unreleased bindings, newest first.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionFindParams {
    pub participant_id: ParticipantId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionFindResult {
    pub bindings: Vec<SessionBindingInfo>,
}

/// `admin.session.resolve` — resolve the active session binding for native
/// session coordinates. Used by `mace participant current` to identify the
/// caller's participant from hook-recorded session pointers (#399).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionResolveParams {
    pub session_namespace: String,
    pub session_ref: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionResolveResult {
    pub binding: Option<SessionBindingInfo>,
}

/// `admin.session.touch_participant` — heartbeat: mark the participant's
/// unreleased session bindings as observed now (#395). Called best-effort
/// by the CLI on coordination RPCs so bearer liveness is measured by real
/// agent activity, not dedicated heartbeat traffic.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionTouchParticipantParams {
    pub participant_id: ParticipantId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionTouchParticipantResult {
    pub touched: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionBindingInfo {
    pub binding_id: SessionBindingId,
    pub session_namespace: String,
    pub session_ref: String,
    pub execution_id: ExecutionId,
    /// Denormalized participant when known at bind time or resolvable via
    /// the executions join (#378 transfer participant resolution).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub participant_id: Option<ParticipantId>,
    /// Unix seconds of the last observed activity on this binding
    /// (auto-bind or touch), falling back to bind time (#395).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminSessionGetResult {
    pub binding: Option<SessionBindingInfo>,
}

/// `admin.marker.event` — drive one MarkerEvent through the real domain
/// transition (provisional admin surface for Stage-1 feasibility, #98).
/// Illegal transitions are rejected by `Marker::apply`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerEventParams {
    pub marker_id: MarkerId,
    pub event: MarkerEvent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerEventResult {
    pub marker_id: MarkerId,
    pub status: MarkerStatus,
}

/// `admin.marker.commit` — atomic ownership-transfer commit (TD 15 step 3).
/// Valid only while Transferring with the matching active_transfer_id;
/// bumps generation and installs the new bearer. Sequence:
/// `transfer_selected` event → `admin.marker.commit` → `activation_confirmed` event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerCommitParams {
    pub marker_id: MarkerId,
    pub transfer_id: TransferId,
    pub new_bearer: ExecutionId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminMarkerCommitResult {
    pub marker_id: MarkerId,
    pub status: MarkerStatus,
    pub generation: u64,
}

/// `admin.execution.get` — resolve one execution record (state,
/// connectivity, participant) for transfer preflight/quiesce checks (#378).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminExecutionGetParams {
    pub execution_id: ExecutionId,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminExecutionGetResult {
    pub execution: Option<Execution>,
}

/// `admin.execution.prepare` — record a bearer-authorized participant
/// spawn request. `operation_id` makes retries idempotent: replaying the
/// same operation returns the existing execution instead of forking a
/// second spawn (#376).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminExecutionPrepareParams {
    /// Idempotency key chosen by the requester (UUID recommended).
    pub operation_id: String,
    pub marker_id: MarkerId,
    pub participant_id: ParticipantId,
    /// Execution of the session issuing the request; must equal the
    /// marker's current bearer_execution_id (only the bearer may spawn).
    pub requester_execution_id: ExecutionId,
    /// Optional explicit target; absent means the local target.
    #[serde(default)]
    pub target_id: Option<TargetId>,
    #[serde(default)]
    pub permission_profile_ref: Option<String>,
    #[serde(default)]
    pub workspace_ref: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminExecutionPrepareResult {
    pub execution_id: ExecutionId,
    pub operation_id: String,
    pub state: ExecutionState,
    /// True when the operation_id was already recorded (idempotent replay).
    pub deduplicated: bool,
}

/// `admin.execution.report` — the spawning side reports the observed
/// execution state (running/failed/unknown) back to the authority.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminExecutionReportParams {
    pub execution_id: ExecutionId,
    pub state: ExecutionState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdminExecutionReportResult {
    pub execution_id: ExecutionId,
    pub state: ExecutionState,
}

/// Catch-all for methods not yet typed: params/result stay opaque JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpaqueParams(pub Value);
