//! Authority request dispatch: maps wire methods to store operations.
//!
//! v0.0.1 implements the local-loop subset of TD §12.3 plus the provisional
//! `admin.*` management surface. Remote transport and the remaining
//! M1/M2 surfaces are later milestones.

use crate::store::{AttachOutcome, DeliveryCreate, SqliteStore};
use mace_core::delivery::{Delivery, DeliveryAddress, DeliveryMode};
use mace_core::governance;
use mace_core::ids::*;
use mace_core::marker::MarkerEvent;
use mace_core::time::{DurationMs, Timestamp};
use mace_core::traits::{CapabilityStatus, Clock, StoreError, TransitionRecord};
use mace_core::types::*;
use mace_protocol::error::ErrorCode;
use mace_protocol::jsonrpc::{JsonRpcError, JsonRpcRequest};
use mace_protocol::methods::{self, *};
use serde_json::Value;
use std::sync::OnceLock;
use std::time::Duration;

/// Technical exclusivity lease TTL (TD 9.4 initial experimental value:
/// lease 60s). Lease updates never move the ownership generation.
const LEASE_TTL: Duration = Duration::from_secs(60);

/// Process-wide system clock so every in-process caller shares one
/// monotonic origin (lease deadlines are only comparable within a single
/// clock). Tests inject their own [`Clock`] via `dispatch_with_clock`.
pub(crate) fn system_clock() -> &'static crate::clock::SystemClock {
    static CLOCK: OnceLock<crate::clock::SystemClock> = OnceLock::new();
    CLOCK.get_or_init(crate::clock::SystemClock::new)
}

/// Dispatch one validated request against the store.
pub fn dispatch(store: &SqliteStore, req: &JsonRpcRequest) -> Result<Value, JsonRpcError> {
    dispatch_with_clock(store, req, system_clock())
}

/// Dispatch with an injected clock (TD 9.4: wall/monotonic time comes from
/// the Clock boundary; tests drive lease/term deadlines deterministically).
/// Requests carrying `operation_id` on a state-changing method go through
/// the durable receipt journal first (TD 12.3).
pub fn dispatch_with_clock(
    store: &SqliteStore,
    req: &JsonRpcRequest,
    clock: &dyn Clock,
) -> Result<Value, JsonRpcError> {
    dispatch_with_advisory(store, req, clock, None)
}

/// Dispatch with an injected advisory runner (TD 10, TD 12.3). The runner
/// backs `admin.marker.advise` and `advisory.request`; every other method
/// behaves exactly as [`dispatch_with_clock`]. A `None` runner makes advise
/// report the deterministic fallback and `advisory.request` reject the
/// consultation — never an error.
pub fn dispatch_with_advisory(
    store: &SqliteStore,
    req: &JsonRpcRequest,
    clock: &dyn Clock,
    advisory_runner: Option<&dyn crate::advisory::AdvisoryRunner>,
) -> Result<Value, JsonRpcError> {
    req.validate()
        .map_err(|e| JsonRpcError::from_code(ErrorCode::InvalidRequest, e.to_string()))?;
    if journaled_method(&req.method) {
        let op = req.operation_id.ok_or_else(|| {
            err(
                ErrorCode::InvalidRequest,
                "operation_id required for journaled method",
            )
        })?;
        return dispatch_journaled(store, req, op, clock, advisory_runner);
    }
    dispatch_inner(store, req, clock, advisory_runner)
}

/// Methods whose `operation_id` is journaled (TD 12.3), including
/// advisory cycles that can launch external evaluation work.
/// Read-only queries are excluded: their results are not recorded state.
fn journaled_method(method: &str) -> bool {
    use methods::method as m;
    matches!(
        method,
        m::DELIVERY_SUBMIT
            | m::DELIVERY_TRANSITION
            | m::DELIVERY_COMPLETE
            | m::INVOCATION_REQUEST
            | m::EXECUTION_PREPARE
            | m::EXECUTION_START
            | m::EXECUTION_QUIESCE
            | m::EXECUTION_CANCEL
            | m::EXECUTION_GRANT
            | m::HOST_ATTACH
            | m::ARTIFACT_VERIFY
            | m::ADVISORY_REQUEST
            | m::EVIDENCE_RECORD
            | m::EVENTS_ACK
            | m::ADMIN_MARKER_CREATE
            | m::ADMIN_MARKER_STOP
            | m::ADMIN_MARKER_EVENT
            | m::ADMIN_MARKER_ADVISE
            | m::ADMIN_MARKER_COMMIT
            | m::ADMIN_SESSION_BIND
            | m::ADMIN_PARTICIPANT_REGISTER
            | m::ADMIN_TARGET_REGISTER
    )
}

/// Whether `method` is journaled and therefore requires a persistent
/// `operation_id` on the request envelope (TD 12.3). Clients use this to
/// attach an operation id only where the contract demands one.
pub fn requires_operation_id(method: &str) -> bool {
    journaled_method(method)
}

/// Digest over the canonical parsed params: key order and whitespace in
/// the raw frame do not change it, but any content difference does (F-26).
fn params_digest(params: &Value) -> String {
    value_digest(params)
}

/// `sha256:` digest over the canonical JSON encoding of `value`.
fn value_digest(value: &Value) -> String {
    use sha2::Digest;
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    let digest = sha2::Sha256::digest(&bytes);
    format!("sha256:{}", hex_lower(&digest))
}

fn rfc3339_now(clock: &dyn Clock) -> String {
    time::OffsetDateTime::from_unix_timestamp(clock.now().0)
        .ok()
        .and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_else(|| clock.now().0.to_string())
}

/// Operation journal (TD 12.3, TD 17 operation receipts):
/// - completed receipt + same method/content -> recorded result replayed;
/// - same operation_id with different method/content -> integrity
///   violation, never a silent success (F-26);
/// - in-flight receipt -> `STATE_UNKNOWN`; the outcome is reconciled via
///   inspect methods, never re-executed blindly (INV-07);
/// - clean handler error -> receipt aborted so a retry is not blocked.
///
/// The effect and the completion write are not one transaction; a crash
/// in that window leaves an in-flight receipt, which fails safe.
fn dispatch_journaled(
    store: &SqliteStore,
    req: &JsonRpcRequest,
    operation_id: OperationId,
    clock: &dyn Clock,
    advisory_runner: Option<&dyn crate::advisory::AdvisoryRunner>,
) -> Result<Value, JsonRpcError> {
    let digest = params_digest(&req.params);
    let now = rfc3339_now(clock);
    if let Some(receipt) = store.operation_receipt(operation_id).map_err(store_err)? {
        if receipt.method != req.method || receipt.params_digest != digest {
            return Err(err(
                ErrorCode::PreconditionFailed,
                "operation_id replayed with different content",
            ));
        }
        return match receipt.state {
            crate::store::ReceiptState::Completed => Ok(receipt.result.unwrap_or(Value::Null)),
            crate::store::ReceiptState::InFlight => Err(err(
                ErrorCode::StateUnknown,
                "operation outcome unknown; reconcile before retry",
            )),
        };
    }
    if !store
        .record_operation_receipt(operation_id, &req.method, &digest, &now)
        .map_err(store_err)?
    {
        // Lost a concurrent insert race: apply replay rules to the
        // winner's receipt instead of executing twice.
        return dispatch_journaled(store, req, operation_id, clock, advisory_runner);
    }
    match dispatch_inner(store, req, clock, advisory_runner) {
        Ok(result) => {
            store
                .complete_operation_receipt(operation_id, &result, &now)
                .map_err(store_err)?;
            Ok(result)
        }
        Err(e) => {
            store
                .abort_operation_receipt(operation_id)
                .map_err(store_err)?;
            Err(e)
        }
    }
}

fn dispatch_inner(
    store: &SqliteStore,
    req: &JsonRpcRequest,
    clock: &dyn Clock,
    advisory_runner: Option<&dyn crate::advisory::AdvisoryRunner>,
) -> Result<Value, JsonRpcError> {
    let params = req.params.clone();
    match req.method.as_str() {
        methods::method::HOST_HELLO => {
            let p: HostHelloParams = parse(params)?;
            // Version negotiation: only protocol 1 is defined in v0.0.1.
            if p.versions.protocol_version != 1 {
                return Err(err(
                    ErrorCode::ProtocolMismatch,
                    format!(
                        "unsupported protocol_version {}",
                        p.versions.protocol_version
                    ),
                ));
            }
            Ok(serde_json::to_value(HostHelloResult {
                identity: mace_protocol::types::ConnectionIdentity {
                    authority_id: p.expected.authority_id.clone(),
                    target_id: p.expected.target_id,
                    host_instance_id: "authority-local".into(),
                    connection_generation: 0,
                    protocol_version: mace_protocol::types::PROTOCOL_VERSION,
                },
                capabilities: vec![
                    "delivery.submit".into(),
                    "delivery.inspect".into(),
                    "delivery.list".into(),
                    "delivery.get".into(),
                    "delivery.await".into(),
                    "delivery.transition".into(),
                    "delivery.complete".into(),
                    "delivery.wake_claim".into(),
                    "delivery.wake_release".into(),
                    "delivery.wake_claims".into(),
                    "events.read".into(),
                    "events.ack".into(),
                    "streams.list".into(),
                    "evidence.record".into(),
                    "admin.*".into(),
                ],
            })
            .unwrap())
        }
        methods::method::HOST_ATTACH => {
            let p: HostAttachParams = parse(params)?;
            host_attach(store, p, clock)
        }
        methods::method::HOST_STATUS => {
            let _p: HostStatusParams = parse(params)?;
            let streams = store.list_streams().map_err(store_err)?;
            let outbox: u64 = streams.iter().map(|(_, _, q)| *q).sum();
            Ok(serde_json::to_value(HostStatusResult {
                host_instance_id: "authority-local".into(),
                uptime_secs: 0,
                active_executions: 0,
                pending_deliveries: 0,
                outbox_pending_events: outbox,
            })
            .unwrap())
        }
        methods::method::DELIVERY_SUBMIT => {
            let p: DeliverySubmitParams = parse(params)?;
            submit_delivery(store, p)
        }
        methods::method::DELIVERY_INSPECT => {
            let p: DeliveryInspectParams = parse(params)?;
            let d = store
                .get_delivery(p.delivery_id)
                .map_err(store_err)?
                .ok_or_else(|| err(ErrorCode::InvalidArgument, "delivery not found"))?;
            let wake_claim = store.get_wake_claim(d.delivery_id).map_err(store_err)?;
            Ok(serde_json::to_value(DeliveryInspectResult {
                delivery_id: d.delivery_id,
                state: d.state,
                last_error: None,
                attempts: d.attempt,
                wake_claim,
            })
            .unwrap())
        }
        methods::method::DELIVERY_LIST => {
            let p: DeliveryListParams = parse(params)?;
            let deliveries: Vec<Delivery> = store
                .list_deliveries(p.marker_id)
                .map_err(store_err)?
                .into_iter()
                .filter(|d| {
                    p.participant_id.is_none_or(|pid| {
                        matches!(
                            &d.address,
                            mace_core::delivery::DeliveryAddress::Participant {
                                participant_id
                            } if *participant_id == pid
                        )
                    }) && p.state.is_none_or(|s| d.state == s)
                        && p.reply_to.is_none_or(|rt| d.reply_to == Some(rt))
                        && p.originator.is_none_or(|o| d.originator == Some(o))
                })
                .take(p.limit.unwrap_or(u32::MAX) as usize)
                .collect();
            let ids: std::collections::HashSet<DeliveryId> =
                deliveries.iter().map(|d| d.delivery_id).collect();
            let wake_claims = store
                .list_wake_claims(None)
                .map_err(store_err)?
                .into_iter()
                .filter(|c| ids.contains(&c.delivery_id))
                .collect();
            Ok(serde_json::to_value(DeliveryListResult {
                deliveries,
                wake_claims,
            })
            .unwrap())
        }
        methods::method::DELIVERY_GET => {
            let p: DeliveryGetParams = parse(params)?;
            let d = store
                .get_delivery(p.delivery_id)
                .map_err(store_err)?
                .ok_or_else(|| err(ErrorCode::InvalidArgument, "delivery not found"))?;
            let wake_claim = store.get_wake_claim(d.delivery_id).map_err(store_err)?;
            Ok(serde_json::to_value(DeliveryGetResult {
                delivery: d,
                wake_claim,
            })
            .unwrap())
        }
        methods::method::DELIVERY_AWAIT => {
            let p: DeliveryAwaitParams = parse(params)?;
            await_delivery(store, p)
        }
        methods::method::DELIVERY_TRANSITION => {
            let p: DeliveryTransitionParams = parse(params)?;
            let (id, state) = transition_delivery(
                store,
                p.delivery_id,
                p.event,
                p.actor.as_deref(),
                None,
                None,
                false,
            )?;
            Ok(serde_json::to_value(DeliveryTransitionResult {
                delivery_id: id,
                state,
            })
            .unwrap())
        }
        methods::method::DELIVERY_COMPLETE => {
            let p: DeliveryCompleteParams = parse(params)?;
            let completed = transition_delivery(
                store,
                p.delivery_id,
                mace_core::delivery::DeliveryEvent::CompletionObserved,
                p.actor.as_deref(),
                p.result_ref.as_deref(),
                p.result_digest.as_deref(),
                true,
            );
            let (id, state) = match completed {
                Ok(v) => v,
                Err(e) => {
                    // #392: a bare illegal-transition leaves agents guessing.
                    // When the record is still HostAccepted, name the exact
                    // recovery (native_accepted first) in the error itself.
                    if let Ok(Some(d)) = store.get_delivery(p.delivery_id) {
                        if d.state == DeliveryState::HostAccepted {
                            let code = e.mace_code.unwrap_or(ErrorCode::PreconditionFailed);
                            return Err(err(
                                code,
                                format!(
                                    "{}; delivery is host_accepted — run `mace delivery transition {} --event native_accepted` first (session hooks normally do this automatically)",
                                    e.message, p.delivery_id
                                ),
                            ));
                        }
                    }
                    return Err(e);
                }
            };
            Ok(serde_json::to_value(DeliveryCompleteResult {
                delivery_id: id,
                state,
            })
            .unwrap())
        }
        methods::method::DELIVERY_WAKE_CLAIM => {
            let p: DeliveryWakeClaimParams = parse(params)?;
            let (claimed, claimant) = store
                .claim_wake(
                    p.delivery_id,
                    p.participant_id,
                    &p.session_namespace,
                    &p.session_ref,
                )
                .map_err(store_err)?;
            Ok(serde_json::to_value(DeliveryWakeClaimResult {
                delivery_id: p.delivery_id,
                claimed,
                claimant: Some(claimant),
            })
            .unwrap())
        }
        methods::method::DELIVERY_WAKE_RELEASE => {
            let p: DeliveryWakeReleaseParams = parse(params)?;
            let released = store
                .release_wake(p.delivery_id, &p.session_namespace, &p.session_ref)
                .map_err(store_err)?;
            Ok(serde_json::to_value(DeliveryWakeReleaseResult { released }).unwrap())
        }
        methods::method::DELIVERY_WAKE_CLAIMS => {
            let p: DeliveryWakeClaimsParams = parse(params)?;
            let claims = store.list_wake_claims(p.delivery_id).map_err(store_err)?;
            Ok(serde_json::to_value(DeliveryWakeClaimsResult { claims }).unwrap())
        }
        methods::method::EVENTS_READ => {
            let p: EventsReadParams = parse(params)?;
            let events = store
                .read_events(p.stream_id, p.after_seq, p.limit)
                .map_err(store_err)?;
            let contiguous = store.contiguous_seq(p.stream_id).map_err(store_err)?;
            Ok(serde_json::to_value(EventsReadResult {
                events,
                contiguous_upto: contiguous,
            })
            .unwrap())
        }
        methods::method::EVENTS_ACK => {
            let p: EventsAckParams = parse(params)?;
            let contiguous = store.contiguous_seq(p.stream_id).map_err(store_err)?;
            if p.last_contiguous_seq > contiguous {
                return Err(err(
                    ErrorCode::PreconditionFailed,
                    "ack exceeds contiguous seq",
                ));
            }
            store
                .ack_stream(p.stream_id, p.last_contiguous_seq)
                .map_err(store_err)?;
            Ok(serde_json::to_value(EventsAckResult {
                acked_seq: p.last_contiguous_seq,
            })
            .unwrap())
        }
        methods::method::STREAMS_LIST => {
            let p: StreamsListParams = parse(params)?;
            let _ = p; // target filter is v0.1.0 scope; list is global for now
            let streams = store.list_streams().map_err(store_err)?;
            Ok(serde_json::to_value(StreamsListResult {
                streams: streams
                    .into_iter()
                    .map(|(stream_id, kind, latest_seq)| StreamInfo {
                        stream_id,
                        kind: match kind.as_str() {
                            "execution" => StreamKind::Execution,
                            "marker_management" => StreamKind::MarkerManagement,
                            _ => StreamKind::HostManagement,
                        },
                        retained_from_seq: 0,
                        latest_seq,
                    })
                    .collect(),
            })
            .unwrap())
        }
        methods::method::EVIDENCE_RECORD => {
            let p: EvidenceRecordParams = parse(params)?;
            let e = wire_to_verification(p.evidence)?;
            let replayed = record_evidence(store, &e)?;
            Ok(serde_json::to_value(EvidenceRecordResult {
                evidence_id: e.evidence_id,
                replayed,
            })
            .unwrap())
        }
        methods::method::INVOCATION_REQUEST => {
            let p: InvocationRequestParams = parse(params)?;
            invocation_request(store, p, clock)
        }
        methods::method::EXECUTION_INSPECT => {
            let p: ExecutionInspectParams = parse(params)?;
            execution_inspect(store, p)
        }
        methods::method::EXECUTION_PREPARE => {
            let p: ExecutionPrepareParams = parse(params)?;
            execution_prepare(store, p)
        }
        methods::method::ARTIFACT_VERIFY => {
            let p: ArtifactVerifyParams = parse(params)?;
            artifact_verify(store, p)
        }
        methods::method::EXECUTION_START => {
            let p: ExecutionStartParams = parse(params)?;
            execution_start(store, p)
        }
        methods::method::EXECUTION_GRANT => {
            let p: ExecutionGrantParams = parse(params)?;
            execution_grant(store, p, clock)
        }
        methods::method::EXECUTION_QUIESCE => {
            let p: ExecutionQuiesceParams = parse(params)?;
            execution_quiesce(store, p)
        }
        methods::method::EXECUTION_CANCEL => {
            let p: ExecutionCancelParams = parse(params)?;
            execution_cancel(store, p)
        }
        methods::method::ADVISORY_REQUEST => {
            let p: AdvisoryRequestParams = parse(params)?;
            advisory_request(store, p, clock, advisory_runner)
        }
        methods::method::ADMIN_EVIDENCE_LIST => {
            let p: AdminEvidenceListParams = parse(params)?;
            let evidence = store
                .list_evidence(p.marker_id)
                .map_err(store_err)?
                .into_iter()
                .map(verification_to_wire)
                .collect();
            Ok(serde_json::to_value(AdminEvidenceListResult { evidence }).unwrap())
        }
        methods::method::ADMIN_MARKER_CREATE => {
            let p: AdminMarkerCreateParams = parse(params)?;
            create_marker(store, p)
        }
        methods::method::ADMIN_MARKER_GET => {
            let p: AdminMarkerGetParams = parse(params)?;
            let marker = store
                .get_marker(p.marker_id)
                .map_err(store_err)?
                .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
            Ok(serde_json::to_value(AdminMarkerGetResult { marker }).unwrap())
        }
        methods::method::ADMIN_MARKER_LIST => {
            let p: AdminMarkerListParams = parse(params)?;
            let markers = store
                .list_markers(
                    p.status,
                    p.bearer_execution_id,
                    p.anchor_source_ref.as_deref(),
                )
                .map_err(store_err)?;
            Ok(serde_json::to_value(AdminMarkerListResult { markers }).unwrap())
        }
        methods::method::ADMIN_MARKER_STOP => {
            let p: AdminMarkerStopParams = parse(params)?;
            stop_marker(store, p, clock)
        }
        methods::method::ADMIN_PARTICIPANT_REGISTER => {
            let p: AdminParticipantRegisterParams = parse(params)?;
            store
                .upsert_participant(&p.participant)
                .map_err(store_err)?;
            Ok(Value::Null)
        }
        methods::method::ADMIN_TARGET_REGISTER => {
            let p: AdminTargetRegisterParams = parse(params)?;
            store.upsert_target(&p.target).map_err(store_err)?;
            Ok(Value::Null)
        }
        methods::method::ADMIN_PARTICIPANT_GET => {
            let p: AdminParticipantGetParams = parse(params)?;
            let participant = store.get_participant(p.participant_id).map_err(store_err)?;
            Ok(serde_json::to_value(AdminParticipantGetResult { participant }).unwrap())
        }
        methods::method::ADMIN_PARTICIPANT_LIST => {
            let participants = store.list_participants().map_err(store_err)?;
            Ok(serde_json::to_value(AdminParticipantListResult { participants }).unwrap())
        }
        methods::method::ADMIN_TARGET_GET => {
            let p: AdminTargetGetParams = parse(params)?;
            let target = store.get_target(p.target_id).map_err(store_err)?;
            Ok(serde_json::to_value(AdminTargetGetResult { target }).unwrap())
        }
        methods::method::ADMIN_MARKER_EVENT => {
            let p: AdminMarkerEventParams = parse(params)?;
            apply_marker_event(store, p, clock)
        }
        methods::method::ADMIN_MARKER_ADVISE => {
            let p: AdminMarkerAdviseParams = parse(params)?;
            advise_marker(store, p, clock, advisory_runner)
        }
        methods::method::ADMIN_MARKER_COMMIT => {
            let p: AdminMarkerCommitParams = parse(params)?;
            commit_marker_transfer(store, p, clock)
        }
        methods::method::ADMIN_MARKER_EVALUATE => {
            let p: AdminMarkerEvaluateParams = parse(params)?;
            evaluate_marker(store, p, clock)
        }
        methods::method::ADMIN_EXECUTION_GET => {
            let p: AdminExecutionGetParams = parse(params)?;
            let execution = store.get_execution(p.execution_id).map_err(store_err)?;
            Ok(serde_json::to_value(AdminExecutionGetResult { execution }).unwrap())
        }
        methods::method::ADMIN_EXECUTION_PREPARE => {
            let p: AdminExecutionPrepareParams = parse(params)?;
            prepare_execution(store, p)
        }
        methods::method::ADMIN_EXECUTION_REPORT => {
            let p: AdminExecutionReportParams = parse(params)?;
            report_execution(store, p)
        }
        methods::method::ADMIN_SESSION_BIND => {
            let p: AdminSessionBindParams = parse(params)?;
            let binding_id = SessionBindingId::new();
            let now = time::OffsetDateTime::from_unix_timestamp(clock.now().0)
                .ok()
                .and_then(|t| {
                    t.format(&time::format_description::well_known::Rfc3339)
                        .ok()
                })
                .unwrap_or_else(|| clock.now().0.to_string());
            store
                .reserve_session(
                    binding_id,
                    &p.session_namespace,
                    &p.session_ref,
                    p.execution_id,
                    p.participant_id,
                    &now,
                )
                .map_err(store_err)?;
            Ok(serde_json::to_value(AdminSessionBindResult { binding_id }).unwrap())
        }
        methods::method::ADMIN_SESSION_AUTO_BIND => {
            let p: AdminSessionAutoBindParams = parse(params)?;
            let now = time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_else(|_| "now".into());
            let (binding_id, execution_id) = store
                .auto_bind_session(&p.session_namespace, &p.session_ref, p.participant_id, &now)
                .map_err(store_err)?;
            Ok(serde_json::to_value(AdminSessionAutoBindResult {
                binding_id,
                execution_id,
            })
            .unwrap())
        }
        methods::method::ADMIN_SESSION_GET => {
            let p: AdminSessionGetParams = parse(params)?;
            let binding = store
                .active_session(p.execution_id)
                .map_err(store_err)?
                .map(
                    |(binding_id, session_namespace, session_ref, participant_id)| {
                        let last_seen_at = store.session_liveness(p.execution_id).ok().flatten();
                        SessionBindingInfo {
                            binding_id,
                            session_namespace,
                            session_ref,
                            execution_id: p.execution_id,
                            participant_id,
                            last_seen_at,
                        }
                    },
                );
            Ok(serde_json::to_value(AdminSessionGetResult { binding }).unwrap())
        }
        methods::method::ADMIN_SESSION_FIND => {
            let p: AdminSessionFindParams = parse(params)?;
            let bindings = store
                .sessions_for_participant(p.participant_id)
                .map_err(store_err)?
                .into_iter()
                .map(
                    |(binding_id, session_namespace, session_ref, execution_id)| {
                        let last_seen_at = store.session_liveness(execution_id).ok().flatten();
                        SessionBindingInfo {
                            binding_id,
                            session_namespace,
                            session_ref,
                            execution_id,
                            participant_id: Some(p.participant_id),
                            last_seen_at,
                        }
                    },
                )
                .collect();
            Ok(serde_json::to_value(AdminSessionFindResult { bindings }).unwrap())
        }
        methods::method::ADMIN_SESSION_RESOLVE => {
            let p: AdminSessionResolveParams = parse(params)?;
            let binding = store
                .active_session_by_ref(&p.session_namespace, &p.session_ref)
                .map_err(store_err)?
                .map(|(binding_id, execution_id, participant_id)| {
                    let last_seen_at = store.session_liveness(execution_id).ok().flatten();
                    SessionBindingInfo {
                        binding_id,
                        session_namespace: p.session_namespace.clone(),
                        session_ref: p.session_ref.clone(),
                        execution_id,
                        participant_id,
                        last_seen_at,
                    }
                });
            Ok(serde_json::to_value(AdminSessionResolveResult { binding }).unwrap())
        }
        methods::method::ADMIN_SESSION_TOUCH_PARTICIPANT => {
            let p: AdminSessionTouchParticipantParams = parse(params)?;
            let touched = store
                .touch_participant(p.participant_id)
                .map_err(store_err)?;
            Ok(serde_json::to_value(AdminSessionTouchParticipantResult { touched }).unwrap())
        }
        other => Err(err(
            ErrorCode::MethodNotFound,
            format!("unknown method: {other}"),
        )),
    }
}

fn parse<T: serde::de::DeserializeOwned>(v: Value) -> Result<T, JsonRpcError> {
    serde_json::from_value(v)
        .map_err(|e| err(ErrorCode::InvalidParams, format!("invalid params: {e}")))
}

fn err(code: ErrorCode, msg: impl Into<String>) -> JsonRpcError {
    JsonRpcError::from_code(code, msg)
}

fn store_err(e: mace_core::traits::StoreError) -> JsonRpcError {
    match e {
        mace_core::traits::StoreError::NotFound => err(ErrorCode::InvalidArgument, "not found"),
        mace_core::traits::StoreError::CasConflict { expected, actual } => err(
            ErrorCode::StaleGeneration,
            format!("cas conflict: expected {expected}, actual {actual}"),
        ),
        mace_core::traits::StoreError::ConstraintViolation(m) => {
            err(ErrorCode::PreconditionFailed, m)
        }
        mace_core::traits::StoreError::Corrupt(m) => {
            err(ErrorCode::InternalError, format!("store corrupt: {m}"))
        }
        mace_core::traits::StoreError::Unavailable(m) => err(ErrorCode::TransientFailure, m),
    }
}

fn submit_delivery(store: &SqliteStore, p: DeliverySubmitParams) -> Result<Value, JsonRpcError> {
    let w = p.delivery;
    // Idempotent replay: same delivery_id returns recorded state.
    if let Some(existing) = store.get_delivery(w.delivery_id).map_err(store_err)? {
        return Ok(serde_json::to_value(DeliverySubmitResult {
            delivery_id: existing.delivery_id,
            state: existing.state,
            replayed: true,
        })
        .unwrap());
    }
    // Verify expected generation against the marker (INV-03).
    let marker = store
        .get_marker(w.marker_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
    if marker.status.is_terminal() {
        return Err(err(ErrorCode::PreconditionFailed, "marker closed"));
    }
    if marker.current_generation != w.expected_generation {
        return Err(err(
            ErrorCode::StaleGeneration,
            format!(
                "expected generation {} but marker is at {}",
                w.expected_generation, marker.current_generation
            ),
        ));
    }
    // Wire-level originator attribution (#110): when supplied, the
    // originator must be a registered, non-retired participant. Execution-
    // scoped membership enforcement lands with the execution model (M1+).
    if let Some(originator) = w.originator {
        let p = store
            .get_participant(originator)
            .map_err(store_err)?
            .ok_or_else(|| err(ErrorCode::InvalidArgument, "originator not found"))?;
        if p.status != ParticipantStatus::Registered {
            return Err(err(
                ErrorCode::PreconditionFailed,
                format!("originator participant is {:?}", p.status),
            ));
        }
    }
    // Reply correlation (#110): a reply must reference an existing delivery
    // on the same marker so the originator can auto-match results.
    if let Some(reply_to) = w.reply_to {
        let target = store
            .get_delivery(reply_to)
            .map_err(store_err)?
            .ok_or_else(|| err(ErrorCode::InvalidArgument, "reply_to not found"))?;
        if target.marker_id != w.marker_id {
            return Err(err(
                ErrorCode::InvalidArgument,
                "reply_to delivery is on a different marker",
            ));
        }
    }
    let address = match w.address {
        WireDeliveryAddress::Marker => DeliveryAddress::Marker,
        WireDeliveryAddress::Participant { participant_id } => {
            DeliveryAddress::Participant { participant_id }
        }
        WireDeliveryAddress::NativeInvocation { invocation_id } => {
            DeliveryAddress::NativeInvocation { invocation_id }
        }
    };
    let mode = match w.mode {
        WireDeliveryMode::Normal => DeliveryMode::Normal,
        WireDeliveryMode::Activation => DeliveryMode::Activation,
        WireDeliveryMode::NativeReply => DeliveryMode::NativeReply,
    };
    let delivery = Delivery {
        delivery_id: w.delivery_id,
        marker_id: w.marker_id,
        execution_id: w.execution_id,
        expected_generation: w.expected_generation,
        address,
        mode,
        payload_ref: w.payload_ref,
        payload_digest: w.payload_digest,
        state: DeliveryState::Pending,
        attempt: 0,
        originator: w.originator,
        reply_to: w.reply_to,
        result_ref: None,
        result_digest: None,
    };
    // v0.0.x colocates the authority and host durable store (`Host::open`
    // shares this `SqliteStore`), so the host-side prefix of the TD 8.5
    // machine is driven atomically with the insert: a crash before commit
    // leaves no record (a replayed submit redoes the whole sequence), and
    // a committed record always reports its persisted state. The binding
    // still reports `native_accepted` when the delivery is surfaced into
    // the harness (ADR-0009). The replay check and the state-machine
    // steps run inside one store transaction so concurrent submits of the
    // same delivery_id cannot interleave into an illegal transition
    // (#225).
    let steps = [
        (
            mace_core::delivery::DeliveryEvent::DispatchPersisted,
            Some("authority.submit"),
        ),
        (
            mace_core::delivery::DeliveryEvent::HostDurableReceipt,
            Some("authority.submit"),
        ),
    ];
    match store
        .create_delivery(&delivery, &steps)
        .map_err(store_err)?
    {
        DeliveryCreate::Existing(existing) => Ok(serde_json::to_value(DeliverySubmitResult {
            delivery_id: existing.delivery_id,
            state: existing.state,
            replayed: true,
        })
        .unwrap()),
        DeliveryCreate::Created(d) => Ok(serde_json::to_value(DeliverySubmitResult {
            delivery_id: d.delivery_id,
            state: d.state,
            replayed: false,
        })
        .unwrap()),
    }
}

/// Server-side long-poll: blocks the connection thread (one thread per
/// connection in `net::serve`) until a matching delivery appears or the
/// deadline passes. Each poll takes the store lock briefly, so other
/// connections are not starved.
fn await_delivery(store: &SqliteStore, p: DeliveryAwaitParams) -> Result<Value, JsonRpcError> {
    let timeout_ms = p.timeout_ms.unwrap_or(30_000).clamp(1, 300_000);
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
    let default_states = [
        DeliveryState::Pending,
        DeliveryState::Dispatching,
        DeliveryState::HostAccepted,
        DeliveryState::Delivered,
        DeliveryState::Unknown,
    ];
    let states: Vec<DeliveryState> = p.states.unwrap_or_else(|| default_states.to_vec());
    // Normal deliveries are held while the marker's transfer hold is active
    // (TD 8.2/15: until Activation confirms) and fenced to the bearer epoch
    // they were submitted against (INV-03). Activation/native-reply modes
    // are exempt. Marker lookups are cached per poll iteration.
    let mut hold_cache: std::collections::HashMap<MarkerId, Option<Marker>> =
        std::collections::HashMap::new();
    loop {
        let found = store
            .list_deliveries(p.marker_id)
            .map_err(store_err)?
            .into_iter()
            .find(|d| {
                p.delivery_id.is_none_or(|id| d.delivery_id == id)
                    && p.participant_id.is_none_or(|pid| {
                        matches!(
                            &d.address,
                            mace_core::delivery::DeliveryAddress::Participant {
                                participant_id
                            } if *participant_id == pid
                        )
                    })
                    && p.reply_to.is_none_or(|rt| d.reply_to == Some(rt))
                    && !p
                        .exclude_delivery_ids
                        .as_ref()
                        .is_some_and(|ex| ex.contains(&d.delivery_id))
                    && states.contains(&d.state)
                    && normal_delivery_available(store, d, &mut hold_cache)
            });
        if let Some(d) = found {
            let wake_claim = store.get_wake_claim(d.delivery_id).map_err(store_err)?;
            return Ok(serde_json::to_value(DeliveryAwaitResult {
                delivery: Some(d),
                timed_out: false,
                wake_claim,
            })
            .unwrap());
        }
        if std::time::Instant::now() >= deadline {
            return Ok(serde_json::to_value(DeliveryAwaitResult {
                delivery: None,
                timed_out: true,
                wake_claim: None,
            })
            .unwrap());
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Whether a delivery may surface to the bearer through `delivery.await`
/// (TD 8.2/15, INV-03). Non-normal modes are exempt: activation deliveries
/// exist precisely for the transfer window and native replies follow the
/// original invocation path. A `Normal` delivery is masked while its
/// marker holds normal delivery, and permanently once its pinned bearer
/// epoch is stale — a held-then-released delivery must never reach a
/// bearer of a different generation.
fn normal_delivery_available(
    store: &SqliteStore,
    d: &Delivery,
    cache: &mut std::collections::HashMap<MarkerId, Option<Marker>>,
) -> bool {
    if d.mode != DeliveryMode::Normal {
        return true;
    }
    let marker = cache
        .entry(d.marker_id)
        .or_insert_with(|| store.get_marker(d.marker_id).ok().flatten());
    match marker {
        // Unknown marker: keep prior behavior rather than guessing.
        None => true,
        Some(m) => !m.normal_delivery_held() && d.expected_generation == m.current_generation,
    }
}

/// Applies a delivery state-machine event, persists the record, and writes
/// a transition-log entry for marker attribution (ADR-0009). The read,
/// transition validation, record write, and audit row commit in one store
/// transaction so concurrent transitions cannot overwrite each other.
fn transition_delivery(
    store: &SqliteStore,
    delivery_id: DeliveryId,
    event: mace_core::delivery::DeliveryEvent,
    actor: Option<&str>,
    result_ref: Option<&str>,
    result_digest: Option<&str>,
    idempotent_complete: bool,
) -> Result<(DeliveryId, DeliveryState), JsonRpcError> {
    // Atomic read→validate→persist→audit in one store transaction (#227):
    // concurrent transitions cannot interleave a stale read into an
    // overwrite, and the audit row cannot be lost after the record write.
    store
        .apply_delivery_event(
            delivery_id,
            &event,
            actor,
            result_ref,
            result_digest,
            idempotent_complete,
        )
        .map_err(store_err)
}

fn wire_to_verification(w: WireVerificationResult) -> Result<VerificationResult, JsonRpcError> {
    let verified_at = time::OffsetDateTime::parse(
        &w.verified_at,
        &time::format_description::well_known::Rfc3339,
    )
    .map_err(|e| err(ErrorCode::InvalidParams, format!("verified_at: {e}")))?;
    Ok(VerificationResult {
        evidence_id: w.evidence_id,
        marker_id: w.marker_id,
        objective_revision: w.objective_revision,
        acceptance_ref: w.acceptance_ref,
        artifact_ref: w.artifact_ref,
        commit_oid: w.commit_oid,
        verification_run_id: w.verification_run_id,
        verifier_id: w.verifier_id,
        outcome: w.outcome,
        summary_ref: w.summary_ref,
        verified_at: Timestamp(verified_at.unix_timestamp()),
    })
}

/// Participant id of the marker's current bearer execution, used for the
/// self-report rejection in TD 7.7. `None` when there is no bearer.
fn bearer_participant_id(
    store: &SqliteStore,
    marker: &Marker,
) -> Result<Option<String>, StoreError> {
    let Some(execution_id) = marker.bearer_execution_id else {
        return Ok(None);
    };
    let execution = store.get_execution(execution_id)?;
    Ok(execution.map(|e| e.participant_id.to_string()))
}

/// Validates and persists `evidence.record` (TD 7.7): marker binding,
/// current objective revision, registered acceptance ref, registered
/// verifier, no self-report, then store-level id/run uniqueness.
fn record_evidence(store: &SqliteStore, e: &VerificationResult) -> Result<bool, JsonRpcError> {
    let marker = store
        .get_marker(e.marker_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
    let policy = store
        .get_verification_policy(marker.marker_id)
        .map_err(store_err)?
        .unwrap_or_default();
    let bearer = bearer_participant_id(store, &marker).map_err(store_err)?;
    governance::validate_evidence(&marker, e, &policy, bearer.as_deref()).map_err(|r| {
        let code = match r {
            governance::EvidenceReject::UnregisteredVerifier(_)
            | governance::EvidenceReject::SelfReported => ErrorCode::PermissionDenied,
            _ => ErrorCode::InvalidArgument,
        };
        err(code, r.to_string())
    })?;
    let inserted = store.record_evidence(e).map_err(store_err)?;
    Ok(!inserted)
}

fn verification_to_wire(e: VerificationResult) -> WireVerificationResult {
    let verified_at = time::OffsetDateTime::from_unix_timestamp(e.verified_at.0)
        .ok()
        .and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_default();
    WireVerificationResult {
        evidence_id: e.evidence_id,
        marker_id: e.marker_id,
        objective_revision: e.objective_revision,
        acceptance_ref: e.acceptance_ref,
        artifact_ref: e.artifact_ref,
        commit_oid: e.commit_oid,
        verification_run_id: e.verification_run_id,
        verifier_id: e.verifier_id,
        outcome: e.outcome,
        summary_ref: e.summary_ref,
        verified_at,
    }
}

fn create_marker(store: &SqliteStore, p: AdminMarkerCreateParams) -> Result<Value, JsonRpcError> {
    let w = p.marker;
    let marker_id = mace_core::ids::MarkerId::new();
    // Caller-supplied anchors are honored when they name a concrete source
    // (#110/G1: the Git ObjectiveAnchor must survive marker creation).
    // `{}` and the CLI's `unspecified` sentinel (sent when --anchor is
    // omitted) keep the provisional admin anchor; any other explicit
    // anchor must carry non-empty source_kind and source_ref or it is
    // rejected rather than silently replaced.
    let is_default = w.objective_anchor.as_object().is_some_and(|o| o.is_empty())
        || w.objective_anchor
            .get("source_kind")
            .and_then(Value::as_str)
            .is_some_and(|k| k == "unspecified");
    let supplied = if is_default {
        None
    } else {
        Some(
            serde_json::from_value::<ObjectiveAnchor>(w.objective_anchor.clone()).map_err(|e| {
                err(
                    ErrorCode::InvalidArgument,
                    format!("invalid objective_anchor: {e}"),
                )
            })?,
        )
    };
    let objective_anchor = match supplied {
        Some(a) if !a.source_kind.is_empty() && !a.source_ref.is_empty() => a,
        Some(_) => {
            return Err(err(
                ErrorCode::InvalidArgument,
                "objective_anchor requires non-empty source_kind and source_ref",
            ));
        }
        None => {
            let digest = {
                use sha2::Digest;
                sha2::Sha256::digest(w.policy_ref.as_bytes())
            };
            ObjectiveAnchor {
                source_kind: "admin".into(),
                source_ref: w.policy_ref.clone(),
                revision: "0".into(),
                content_digest: format!("sha256:{}", hex_lower(&digest)),
                acceptance_refs: vec![],
            }
        }
    };
    let marker = Marker {
        marker_id,
        objective_anchor,
        policy_ref: w.policy_ref,
        status: MarkerStatus::Unowned,
        current_generation: 0,
        bearer_execution_id: None,
        current_term_id: None,
        term_seq: 0,
        consecutive_terms: 0,
        lease_state: LeaseState::None,
        term_budget: w.budget.unwrap_or(TermBudget {
            soft_deadline_secs: 3600,
            hard_deadline_secs: 7200,
            max_consecutive_terms: 8,
            total_budget_secs: 86400,
            total_term_budget: 64,
        }),
        active_transfer_id: None,
        committed_transfer_id: None,
        transfer_started_at: None,
        current_term: None,
        revision: 0,
    };
    store.insert_marker(&marker).map_err(store_err)?;
    if let Some(policy) = w.verification_policy {
        store
            .upsert_verification_policy(marker_id, &policy)
            .map_err(store_err)?;
    }
    // Marker management stream for observability.
    let stream_id = mace_core::ids::StreamId::new();
    store
        .ensure_stream(stream_id, "marker_management", None, Some(marker_id))
        .map_err(store_err)?;
    Ok(serde_json::to_value(AdminMarkerCreateResult {
        marker_id,
        generation: marker.current_generation,
        revision: marker.revision,
    })
    .unwrap())
}

fn stop_marker(
    store: &SqliteStore,
    p: AdminMarkerStopParams,
    clock: &dyn Clock,
) -> Result<Value, JsonRpcError> {
    let mut marker = store
        .get_marker(p.marker_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
    if marker.status.is_terminal() {
        return Ok(serde_json::to_value(AdminMarkerStopResult {
            marker_id: marker.marker_id,
            status: marker.status,
        })
        .unwrap());
    }
    // Closure stays available on a fenced marker: stopping is the safe
    // recovery direction, not a bearer operation.
    let expected_rev = marker.revision;
    let expected_gen = marker.current_generation;
    let now = Timestamp(clock.now().0);
    marker
        .apply(MarkerEvent::AuthorizedClosure, now, &mut || TermId::new())
        .map_err(|e| err(ErrorCode::PreconditionFailed, e.to_string()))?;
    store
        .cas_update_marker(&marker, expected_rev, expected_gen)
        .map_err(store_err)?;
    Ok(serde_json::to_value(AdminMarkerStopResult {
        marker_id: marker.marker_id,
        status: marker.status,
    })
    .unwrap())
}

/// Commits one marker event through the authoritative CAS path shared by
/// `admin.marker.event` and `admin.marker.advise` `apply`. Returns the
/// post-commit marker.
fn commit_marker_event(
    store: &SqliteStore,
    marker_id: MarkerId,
    event: MarkerEvent,
    clock: &dyn Clock,
) -> Result<Marker, JsonRpcError> {
    let mut marker = store
        .get_marker(marker_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
    reject_fenced_lease(&marker)?;
    if event == MarkerEvent::FinishVerified {
        // TD 7.7: Finish is only legal when every mandatory acceptance ref has
        // current Pass evidence; the state machine alone must not close on a
        // bare event.
        let evidence = store.list_evidence(marker.marker_id).map_err(store_err)?;
        if !governance::finish_verified(&marker, &evidence) {
            return Err(err(
                ErrorCode::PreconditionFailed,
                "finish requires current pass evidence for all acceptance refs",
            ));
        }
    }
    let expected_rev = marker.revision;
    let expected_gen = marker.current_generation;
    let now = Timestamp(clock.now().0);
    let is_acquire = matches!(event, MarkerEvent::OwnershipAcquired { .. });
    let fx = marker
        .apply(event, now, &mut || TermId::new())
        .map_err(|e| err(ErrorCode::PreconditionFailed, e.to_string()))?;
    if is_acquire {
        // Ownership acquisition also takes the technical exclusivity lease
        // in the same authoritative write (TD 9.4).
        marker
            .acquire_lease(LeaseId::new(), LEASE_TTL, clock.mono_now())
            .map_err(|e| err(ErrorCode::PreconditionFailed, e.to_string()))?;
    }
    store
        .cas_update_marker_with_term(&marker, expected_rev, expected_gen, fx.new_term.as_ref())
        .map_err(store_err)?;
    Ok(marker)
}

fn apply_marker_event(
    store: &SqliteStore,
    p: AdminMarkerEventParams,
    clock: &dyn Clock,
) -> Result<Value, JsonRpcError> {
    let marker = commit_marker_event(store, p.marker_id, p.event, clock)?;
    Ok(serde_json::to_value(AdminMarkerEventResult {
        marker_id: marker.marker_id,
        status: marker.status,
    })
    .unwrap())
}

/// Default grant window for invocation-authorized executions (conservative
/// v0.1.0 placeholder until M1-04 policy terms land; never claimed as a
/// strict enforceable limit — TD 18).
const INVOCATION_GRANT_MS: u64 = 3_600_000;

/// `invocation.request` (H→A, TD 5.5): validates the parent execution's
/// participant authorization and marker state, resolves the target, then
/// records the new execution and its first grant in one transaction.
/// Authorization is participant-scoped — ownership transfer does not strip
/// a registered participant's right to invoke (TD 4.1 note). `invocation_id`
/// is the idempotency key: a replayed request returns the recorded outcome.
fn invocation_request(
    store: &SqliteStore,
    p: InvocationRequestParams,
    clock: &dyn Clock,
) -> Result<Value, JsonRpcError> {
    p.validate_shape()
        .map_err(|e| err(ErrorCode::InvalidArgument, e.to_string()))?;
    let refused = |reason: &str| {
        Ok(serde_json::to_value(InvocationRequestResult {
            invocation_id: p.invocation_id,
            outcome: InvocationOutcome::Refused {
                reason: reason.into(),
            },
        })
        .unwrap())
    };
    let parent = store
        .get_execution(p.parent_execution_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "parent execution not found"))?;
    // Idempotent replay: the same invocation_id returns the recorded
    // execution/grant pair (TD 5.5: 返答喪失時は同ID再照合).
    if let Some(existing) = store
        .execution_for_invocation(parent.marker_id, p.invocation_id)
        .map_err(store_err)?
    {
        let grant_id = match existing.current_grant_id {
            Some(g) => g,
            None => store
                .grants_for_execution(existing.execution_id)
                .map_err(store_err)?
                .last()
                .map(|g| g.grant_id)
                .ok_or_else(|| err(ErrorCode::InternalError, "recorded execution has no grant"))?,
        };
        return Ok(serde_json::to_value(InvocationRequestResult {
            invocation_id: p.invocation_id,
            outcome: InvocationOutcome::Accepted {
                execution_id: existing.execution_id,
                grant_id,
            },
        })
        .unwrap());
    }
    // Participant authorization: the invoking participant must be
    // registered (suspended/retired participants cannot spawn work).
    let participant = store
        .get_participant(parent.participant_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "participant not found"))?;
    if participant.status != ParticipantStatus::Registered {
        return refused(&format!("participant is {:?}", participant.status));
    }
    let marker = store
        .get_marker(parent.marker_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
    if marker.status.is_terminal() {
        return refused("marker is closed");
    }
    // Target resolution: explicit target must exist; a participant selector
    // resolves through that participant's active session bindings and must
    // yield exactly one target.
    let target_id = match &p.target {
        TargetSelector::Target { target_id } => {
            if store.get_target(*target_id).map_err(store_err)?.is_none() {
                return refused("target not found");
            }
            *target_id
        }
        TargetSelector::Participant { participant_id } => {
            let sel = store
                .get_participant(*participant_id)
                .map_err(store_err)?
                .ok_or_else(|| err(ErrorCode::InvalidArgument, "selector participant not found"))?;
            if sel.status != ParticipantStatus::Registered {
                return refused("selector participant is not registered");
            }
            let mut targets = std::collections::BTreeSet::new();
            for (_, _, _, exec_id) in store
                .sessions_for_participant(*participant_id)
                .map_err(store_err)?
            {
                if let Some(e) = store.get_execution(exec_id).map_err(store_err)? {
                    targets.insert(e.target_id);
                }
            }
            match targets.len() {
                1 => *targets.iter().next().unwrap(),
                0 => return refused("participant has no bound target"),
                _ => return refused("participant bindings resolve multiple targets"),
            }
        }
    };
    let target = store
        .get_target(target_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InternalError, "resolved target missing"))?;
    // Record execution + first grant atomically (TD 5.5: 許可と外部
    // Execution ID・対応関係を同一トランザクションで記録).
    let execution_id = ExecutionId::new();
    let grant_id = GrantId::new();
    let mono = clock.mono_now();
    let grant = ExecutionGrant {
        grant_id,
        execution_id,
        grant_seq: 1,
        permission_profile_ref: target.capability_profile_ref.clone(),
        workspace_scope_ref: "default".into(),
        max_duration: DurationMs(INVOCATION_GRANT_MS),
        expires_at_mono: mono
            .checked_add(Duration::from_millis(INVOCATION_GRANT_MS))
            .unwrap_or(mono),
        disconnect_policy: DisconnectPolicy::ContinueWithinGrant,
        resource_budget: ResourceBudget {
            max_steps: None,
            max_tokens: None,
            note: Some("no enforceable limits claimed (TD 18)".into()),
        },
        revoked: false,
    };
    let exec = Execution {
        execution_id,
        marker_id: parent.marker_id,
        participant_id: parent.participant_id,
        target_id,
        native_ref: None,
        native_invocation_ref: Some(p.invocation_id),
        initiated_generation: marker.current_generation,
        state: ExecutionState::Preparing,
        connectivity: ConnectivityState::Disconnected,
        current_grant_id: Some(grant_id),
        last_observed_at: None,
    };
    store
        .create_execution_with_grant(&exec, &grant)
        .map_err(store_err)?;
    Ok(serde_json::to_value(InvocationRequestResult {
        invocation_id: p.invocation_id,
        outcome: InvocationOutcome::Accepted {
            execution_id,
            grant_id,
        },
    })
    .unwrap())
}

/// `execution.inspect` (A→H): reports the durable state and connectivity of
/// a recorded execution. `Unknown` is reported as `Unknown`, never guessed.
fn execution_inspect(
    store: &SqliteStore,
    p: ExecutionInspectParams,
) -> Result<Value, JsonRpcError> {
    let e = store
        .get_execution(p.execution_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "execution not found"))?;
    Ok(serde_json::to_value(ExecutionInspectResult {
        execution_id: e.execution_id,
        state: e.state,
        connectivity: e.connectivity,
        native_ref: e.native_ref,
    })
    .unwrap())
}

/// `execution.prepare` (A→H): verifies the execution exists, the requested
/// target matches its recorded target, and returns readiness. Artifact
/// reachability proofs are `artifact.verify` scope; until then a matching
/// target reports `Ready` (mock boundary, M1-07).
fn execution_prepare(
    store: &SqliteStore,
    p: ExecutionPrepareParams,
) -> Result<Value, JsonRpcError> {
    let e = store
        .get_execution(p.execution_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "execution not found"))?;
    if e.target_id != p.target_id {
        return Err(err(
            ErrorCode::PreconditionFailed,
            "prepare target does not match execution target",
        ));
    }
    Ok(serde_json::to_value(ExecutionPrepareResult {
        execution_id: e.execution_id,
        readiness: PrepareReadiness::Ready,
        proof_refs: vec![],
    })
    .unwrap())
}

/// `artifact.verify` (A→H): per-ref reachability proof on the registered
/// target (TD 16, INV-09). M1-11 scope is same-target proof only: workspace-
/// local references (`artifact://…`, bare relative paths, `host_local://`
/// naming this target) are reachable; references naming a different target
/// or schemes that need cross-target/sync verification (`git_ref://`,
/// `shared_uri://`, other `scheme://`) fail closed until M2-08. Content
/// digest verification is not performed at this boundary, so
/// `digest_verified` stays absent rather than claiming an unchecked pass.
fn artifact_verify(store: &SqliteStore, p: ArtifactVerifyParams) -> Result<Value, JsonRpcError> {
    store
        .get_target(p.target_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "target not registered"))?;
    let proof = format!(
        "proof://artifact.verify/{}/{}",
        p.target_id,
        &value_digest(&serde_json::to_value(&p).unwrap_or_default())[..19]
    );
    let results = p
        .required_artifacts
        .iter()
        .map(|a| ArtifactVerification {
            reference: a.reference.clone(),
            reachable: artifact_reachable_same_target(&p.target_id, &a.reference),
            proof_ref: Some(proof.clone()),
            digest_verified: None,
        })
        .collect();
    Ok(serde_json::to_value(ArtifactVerifyResult {
        target_id: p.target_id,
        results,
    })
    .unwrap())
}

/// Same-target reachability classification (TD 16 table). Only references
/// that cannot leave the target's own workspace are provable at this
/// boundary; everything else is unreachable, never optimistically passed.
fn artifact_reachable_same_target(target_id: &TargetId, reference: &str) -> bool {
    let r = reference.trim();
    if r.is_empty() {
        return false;
    }
    if let Some(rest) = r.strip_prefix("host_local://") {
        let owner = rest.split('/').next().unwrap_or("");
        return owner == target_id.to_string();
    }
    if let Some((scheme, _)) = r.split_once("://") {
        if scheme != "artifact" {
            return false;
        }
    }
    true
}

/// `execution.start` (A→H): requires the presented grant to be the
/// execution's current, unrevoked grant, then drives `StartAccepted`
/// (Preparing → Starting). Native start observation is a separate event;
/// the mock boundary reports no `native_ref` yet.
fn execution_start(store: &SqliteStore, p: ExecutionStartParams) -> Result<Value, JsonRpcError> {
    let mut e = store
        .get_execution(p.execution_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "execution not found"))?;
    if e.current_grant_id != Some(p.grant_id) {
        return Err(err(
            ErrorCode::PermissionDenied,
            "grant is not the execution's current grant",
        ));
    }
    let grant = store
        .grants_for_execution(e.execution_id)
        .map_err(store_err)?
        .into_iter()
        .find(|g| g.grant_id == p.grant_id)
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "grant not recorded"))?;
    if grant.revoked {
        return Err(err(ErrorCode::PermissionDenied, "grant is revoked"));
    }
    e.apply(mace_core::execution::ExecutionEvent::StartAccepted)
        .map_err(|er| err(ErrorCode::PreconditionFailed, er.to_string()))?;
    store.upsert_execution(&e).map_err(store_err)?;
    Ok(serde_json::to_value(ExecutionStartResult {
        execution_id: e.execution_id,
        state: e.state,
        native_ref: e.native_ref,
    })
    .unwrap())
}

/// `execution.grant` (A→H): durably accepts a finite grant on the host
/// side. Replays of an already-recorded `(grant_id, grant_seq)` are
/// idempotent; a conflicting seq for the same execution is rejected by
/// `record_grant`'s monotonic check.
fn execution_grant(
    store: &SqliteStore,
    p: ExecutionGrantParams,
    clock: &dyn Clock,
) -> Result<Value, JsonRpcError> {
    let w = p.grant;
    let grant = ExecutionGrant {
        grant_id: w.grant_id,
        execution_id: w.execution_id,
        grant_seq: w.grant_seq,
        permission_profile_ref: w.permission_profile_ref,
        workspace_scope_ref: w.workspace_scope_ref,
        max_duration: DurationMs(w.max_duration_ms),
        expires_at_mono: clock
            .mono_now()
            .checked_add(Duration::from_millis(w.max_duration_ms))
            .unwrap_or_else(|| clock.mono_now()),
        disconnect_policy: w.disconnect_policy,
        resource_budget: w.resource_budget,
        revoked: false,
    };
    // Idempotent replay: identical recorded grant returns accepted.
    let history = store
        .grants_for_execution(w.execution_id)
        .map_err(store_err)?;
    if let Some(existing) = history.iter().find(|g| g.grant_id == w.grant_id) {
        if existing.grant_seq == w.grant_seq {
            return Ok(serde_json::to_value(ExecutionGrantResult {
                grant_id: w.grant_id,
                grant_seq: w.grant_seq,
                accepted: true,
            })
            .unwrap());
        }
        return Err(err(
            ErrorCode::PreconditionFailed,
            "grant_id replayed with a different seq",
        ));
    }
    store.record_grant(&grant).map_err(store_err)?;
    Ok(serde_json::to_value(ExecutionGrantResult {
        grant_id: w.grant_id,
        grant_seq: w.grant_seq,
        accepted: true,
    })
    .unwrap())
}

/// `advisory.request` (A→H, TD 12.3): admits a read-only authority
/// consultation, runs it through the configured isolated advisory runner,
/// and reports admission inline. The correlated structured response is
/// emitted as an `advisory.response` event on the host-management stream
/// (TD 13), never inline. Admission is fail-closed: without a runner whose
/// isolation is enforceable the request is `Rejected` and no event is
/// produced; once admitted, the attempt outcome (response, unavailable,
/// timeout) is what the event carries.
fn advisory_request(
    store: &SqliteStore,
    p: AdvisoryRequestParams,
    clock: &dyn Clock,
    runner: Option<&dyn crate::advisory::AdvisoryRunner>,
) -> Result<Value, JsonRpcError> {
    let reject = |reason: &str| {
        serde_json::to_value(AdvisoryRequestResult {
            request_id: p.request_id,
            acceptance: AdvisoryAcceptance::Rejected {
                reason: reason.to_string(),
            },
        })
        .map_err(|e| err(ErrorCode::InternalError, e.to_string()))
    };
    if p.kind.trim().is_empty() || p.profile_ref.trim().is_empty() {
        return reject("invalid_advisory_request");
    }
    let Some(runner) = runner.filter(|r| r.isolation().usable()) else {
        return reject("advisory_isolation_unsupported");
    };
    let payload = serde_json::json!({
        "request_id": p.request_id,
        "kind": p.kind.as_str(),
        "profile_ref": p.profile_ref.as_str(),
        "payload": p.payload,
        "constraints": [
            "judgement_only",
            "no_writes",
            "no_delegation",
            "no_permission_changes",
        ],
    });
    let (status, response) = match runner.advise(&payload, crate::advisory::ADVISORY_TIMEOUT) {
        crate::advisory::AdvisoryAttempt::Responded(raw) => ("responded", Some(raw)),
        crate::advisory::AdvisoryAttempt::Unavailable => ("unavailable", None),
        crate::advisory::AdvisoryAttempt::Timeout => ("timeout", None),
    };
    let mut event_payload = serde_json::json!({
        "request_id": p.request_id,
        "kind": p.kind.as_str(),
        "profile_ref": p.profile_ref.as_str(),
        "status": status,
    });
    if let Some(response) = response {
        event_payload["response"] = response;
    }
    let stream_id = store
        .ensure_unscoped_stream("host_management")
        .map_err(store_err)?;
    store
        .append_event_next(
            stream_id,
            "host_management",
            None,
            "advisory.response",
            Some(event_payload.clone()),
            Some(value_digest(&event_payload)),
            rfc3339_now(clock),
        )
        .map_err(store_err)?;
    serde_json::to_value(AdvisoryRequestResult {
        request_id: p.request_id,
        acceptance: AdvisoryAcceptance::Accepted,
    })
    .map_err(|e| err(ErrorCode::InternalError, e.to_string()))
}

/// `host.attach` (A→H, TD 12): records the attach and returns the new
/// connection generation, fencing the previous attach. A stale presented
/// generation is rejected (`STALE_CONNECTION`); an attach claiming a
/// different authority/target for a recorded host instance is rejected
/// (`IDENTITY_MISMATCH`) so a late foreign authority cannot take over.
/// Transport-level enforcement that old connections stop being served is
/// the connection-tracking slice; this records the durable fence.
fn host_attach(
    store: &SqliteStore,
    p: HostAttachParams,
    clock: &dyn Clock,
) -> Result<Value, JsonRpcError> {
    if p.identity.protocol_version != mace_protocol::types::PROTOCOL_VERSION {
        return Err(err(
            ErrorCode::ProtocolMismatch,
            format!(
                "unsupported protocol_version {}",
                p.identity.protocol_version
            ),
        ));
    }
    let now = time::OffsetDateTime::from_unix_timestamp(clock.now().0)
        .ok()
        .and_then(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .unwrap_or_else(|| clock.now().0.to_string());
    match store
        .attach_host_connection(
            &p.identity.host_instance_id,
            &p.identity.authority_id,
            p.identity.target_id,
            p.identity.connection_generation,
            &now,
        )
        .map_err(store_err)?
    {
        AttachOutcome::Attached(generation) => Ok(serde_json::to_value(HostAttachResult {
            connection_generation: generation,
        })
        .unwrap()),
        AttachOutcome::Stale { current } => Err(err(
            ErrorCode::StaleConnection,
            format!("stale connection generation; current is {current}"),
        )),
        AttachOutcome::IdentityConflict => Err(err(
            ErrorCode::IdentityMismatch,
            "host instance is bound to a different authority/target",
        )),
    }
}

/// `execution.quiesce` (A→H, TD 15 step 1): verifies the request targets
/// the transferring marker's bearer execution, then reports the safe
/// boundary observed at the mock native boundary. `Idle` is the verified
/// processing boundary; terminal executions can no longer perform owner
/// operations so their boundary is trivially satisfied. `Unknown` is
/// reported as `Unknown`, never guessed; in-flight states report
/// `Pending` until a native observation lands (binding scope, M1-08/09).
fn execution_quiesce(
    store: &SqliteStore,
    p: ExecutionQuiesceParams,
) -> Result<Value, JsonRpcError> {
    let e = store
        .get_execution(p.execution_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "execution not found"))?;
    let marker = store
        .get_marker(e.marker_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InternalError, "execution marker missing"))?;
    if marker.status != MarkerStatus::Transferring
        || marker.active_transfer_id != Some(p.transfer_id)
    {
        return Err(err(
            ErrorCode::PreconditionFailed,
            "quiesce requires the marker's active transfer",
        ));
    }
    // Only the old bearer's execution freezes for ownership transfer;
    // independent participants continue within their grants (TD 15.1).
    if marker.bearer_execution_id != Some(e.execution_id) {
        return Err(err(
            ErrorCode::PreconditionFailed,
            "only the transferring bearer's execution quiesces",
        ));
    }
    let boundary = match e.state {
        ExecutionState::Idle => QuiesceBoundary::Safe {
            proof_ref: format!("proof://quiesce/{}/{}", e.execution_id, p.transfer_id),
        },
        s if s.is_terminal() => QuiesceBoundary::Safe {
            proof_ref: format!("proof://quiesce/{}/{}", e.execution_id, p.transfer_id),
        },
        ExecutionState::Unknown => QuiesceBoundary::Unknown,
        _ => QuiesceBoundary::Pending,
    };
    Ok(serde_json::to_value(ExecutionQuiesceResult {
        execution_id: e.execution_id,
        transfer_id: p.transfer_id,
        boundary,
    })
    .unwrap())
}

/// `execution.cancel` (A→H): requests cancellation and reports the observed
/// status. Running/Idle executions take `CancelRequested` (→ Cancelling)
/// and report `Pending` until native confirmation; the mock boundary never
/// confirms on its own. `Unknown` and non-cancellable pre-start states are
/// reported honestly instead of guessing (INV-07).
fn execution_cancel(store: &SqliteStore, p: ExecutionCancelParams) -> Result<Value, JsonRpcError> {
    let mut e = store
        .get_execution(p.execution_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "execution not found"))?;
    let (observation, state) = match e.state {
        ExecutionState::Running | ExecutionState::Idle => {
            e.apply(mace_core::execution::ExecutionEvent::CancelRequested)
                .map_err(|er| err(ErrorCode::PreconditionFailed, er.to_string()))?;
            store.upsert_execution(&e).map_err(store_err)?;
            (CancelObservation::Pending, Some(e.state))
        }
        ExecutionState::Cancelling => (CancelObservation::Pending, Some(e.state)),
        ExecutionState::Unknown => (CancelObservation::Unknown, Some(e.state)),
        ExecutionState::Cancelled => (CancelObservation::Confirmed, Some(e.state)),
        s if s.is_terminal() => (CancelObservation::Unknown, Some(s)),
        _ => {
            return Err(err(
                ErrorCode::PreconditionFailed,
                "execution is not in a cancellable state",
            ));
        }
    };
    Ok(serde_json::to_value(ExecutionCancelResult {
        execution_id: e.execution_id,
        observation,
        state,
    })
    .unwrap())
}

/// Builds the [`governance::GovernanceSnapshot`] from authoritative store
/// state. Shared by `admin.marker.evaluate` and the advisory path so both
/// see identical inputs. Inputs the store cannot yet source are
/// conservative: capability profiles are not persisted, so every candidate
/// reports `Unverified` (ineligible) until a capability registry lands;
/// `verified_wait_ref` is always `None`; `finish_requested` stays `false`
/// because Finish is driven through `admin.marker.event` + evidence.
pub(crate) fn governance_snapshot(
    store: &SqliteStore,
    marker: &Marker,
    forced_reevaluation: bool,
    clock: &dyn Clock,
) -> Result<governance::GovernanceSnapshot, JsonRpcError> {
    let terms = store.list_terms(marker.marker_id).map_err(store_err)?;
    let term = match marker.current_term_id {
        Some(id) => store.get_term(id).map_err(store_err)?,
        None => None,
    }
    .or_else(|| terms.last().cloned());
    let budget_started_at = terms.first().map(|t| t.started_at);

    let executions = store.list_executions(marker.marker_id).map_err(store_err)?;
    let mut candidates = Vec::new();
    let mut current_participant_id = None;
    let mut owner_unusable = false;
    for e in &executions {
        let participant = store.get_participant(e.participant_id).map_err(store_err)?;
        if Some(e.execution_id) == marker.bearer_execution_id {
            current_participant_id = Some(e.participant_id);
            owner_unusable = e.state.is_terminal();
        }
        if e.state.is_terminal() {
            continue;
        }
        candidates.push(governance::GovernanceCandidate {
            execution_id: e.execution_id,
            participant_id: e.participant_id,
            // No priority registry exists yet; stable id order decides.
            priority: 0,
            // Capability profiles are not persisted; Unverified keeps the
            // candidate ineligible until a registry lands (fail-closed).
            capability: CapabilityStatus::Unverified,
            condition_met: false,
            permissions_ok: participant
                .as_ref()
                .is_some_and(|p| p.status == ParticipantStatus::Registered),
            env_ok: e.connectivity == ConnectivityState::Connected,
            budget_ok: true,
            term_ok: true,
            session_exclusive_ok: true,
            safe_coexistence_ok: true,
        });
    }

    let mut registered_wait_refs = std::collections::BTreeSet::new();
    for participant in store.list_participants().map_err(store_err)? {
        if participant.status == ParticipantStatus::Registered {
            for w in &participant.wait_refs {
                registered_wait_refs.insert(w.clone());
            }
        }
    }

    let executable_inputs = store
        .list_deliveries(Some(marker.marker_id))
        .map_err(store_err)?
        .iter()
        .filter(|d| d.state != DeliveryState::Consumed)
        .count();

    Ok(governance::GovernanceSnapshot {
        marker: marker.clone(),
        now: Timestamp(clock.now().0),
        term,
        budget_started_at,
        candidates,
        current_participant_id,
        failed_candidates: std::collections::BTreeSet::new(),
        stop_confirmed: false,
        close_confirmed: false,
        finish_requested: false,
        permission_violation: false,
        old_side_effect_unknown: false,
        owner_unusable,
        forced_reevaluation,
        verified_wait_ref: None,
        registered_wait_refs,
        executable_inputs,
        renew_allowed: marker.status == MarkerStatus::Active,
        evidence: store.list_evidence(marker.marker_id).map_err(store_err)?,
        verification_policy: store
            .get_verification_policy(marker.marker_id)
            .map_err(store_err)?
            .unwrap_or_default(),
    })
}

/// `admin.marker.evaluate` — read-only mandatory-policy evaluation (TD 10).
/// Builds the [`governance::GovernanceSnapshot`] from authoritative store
/// state and returns the deterministic decision. Inputs the store cannot
/// yet source are conservative: capability profiles are not persisted, so
/// every candidate reports `Unverified` (ineligible) until a capability
/// registry lands; `verified_wait_ref` is always `None` (no verified wait
/// source exists yet); `finish_requested` stays `false` because Finish is
/// driven through `admin.marker.event` + evidence, not this surface.
fn evaluate_marker(
    store: &SqliteStore,
    p: AdminMarkerEvaluateParams,
    clock: &dyn Clock,
) -> Result<Value, JsonRpcError> {
    let marker = store
        .get_marker(p.marker_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
    reject_fenced_lease(&marker)?;
    let snapshot = governance_snapshot(store, &marker, p.forced_reevaluation, clock)?;
    let decision = governance::evaluate(&snapshot);
    let (kind, candidate, wait_ref) = match &decision {
        governance::GovernanceDecision::Stop { .. } => ("stop", None, None),
        governance::GovernanceDecision::Close { .. } => ("close", None, None),
        governance::GovernanceDecision::Revoke { .. } => ("revoke", None, None),
        governance::GovernanceDecision::Block { .. } => ("block", None, None),
        governance::GovernanceDecision::Reconcile { .. } => ("reconcile", None, None),
        governance::GovernanceDecision::SelectOwner { candidate, .. } => {
            ("select_owner", Some(*candidate), None)
        }
        governance::GovernanceDecision::Evaluate { .. } => ("evaluate", None, None),
        governance::GovernanceDecision::Await { wait_ref, .. } => {
            ("await", None, Some(wait_ref.clone()))
        }
        governance::GovernanceDecision::Deliver { .. } => ("deliver", None, None),
        governance::GovernanceDecision::Renew { .. } => ("renew", None, None),
        governance::GovernanceDecision::NoAction { .. } => ("no_action", None, None),
    };
    Ok(serde_json::to_value(AdminMarkerEvaluateResult {
        marker_id: marker.marker_id,
        decision: kind.to_string(),
        reason: decision.reason().to_string(),
        candidate,
        wait_ref,
    })
    .unwrap())
}

/// Snake-case kind for a mandatory-policy decision (shared by evaluate and
/// advise result surfaces).
fn gov_decision_kind(d: &governance::GovernanceDecision) -> &'static str {
    match d {
        governance::GovernanceDecision::Stop { .. } => "stop",
        governance::GovernanceDecision::Close { .. } => "close",
        governance::GovernanceDecision::Revoke { .. } => "revoke",
        governance::GovernanceDecision::Block { .. } => "block",
        governance::GovernanceDecision::Reconcile { .. } => "reconcile",
        governance::GovernanceDecision::SelectOwner { .. } => "select_owner",
        governance::GovernanceDecision::Evaluate { .. } => "evaluate",
        governance::GovernanceDecision::Await { .. } => "await",
        governance::GovernanceDecision::Deliver { .. } => "deliver",
        governance::GovernanceDecision::Renew { .. } => "renew",
        governance::GovernanceDecision::NoAction { .. } => "no_action",
    }
}

/// `admin.marker.advise` — one advisory cycle (TD 10). Read-only by
/// default: the validated proposal or the deterministic fallback is
/// reported. With `apply`, the outcome's marker event is committed
/// through the same CAS-guarded path as `admin.marker.event`; outcomes
/// with no marker-event equivalent report `applied = false`.
fn advise_marker(
    store: &SqliteStore,
    p: AdminMarkerAdviseParams,
    clock: &dyn Clock,
    runner: Option<&dyn crate::advisory::AdvisoryRunner>,
) -> Result<Value, JsonRpcError> {
    let exec = crate::advisory::execute_advisory(store, clock, runner, p.marker_id, p.trigger)?;
    // Resolve the committable event before consuming `exec` into the
    // result. Fresh ids: the echoed term/transfer ids are correlation
    // data, never reusable state identifiers.
    let event = if p.apply {
        match &exec {
            crate::advisory::AdvisoryExecution::Proposed { response, .. } => Some(
                crate::advisory::advisory_event(response, TermId::new(), TransferId::new()),
            ),
            crate::advisory::AdvisoryExecution::Fallback { decision, .. } => {
                crate::advisory::fallback_marker_event(decision, TermId::new(), TransferId::new())
            }
        }
    } else {
        None
    };
    let mut result = match exec {
        crate::advisory::AdvisoryExecution::Proposed { response, attempts } => {
            let decision = serde_json::to_value(response.decision)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            AdminMarkerAdviseResult {
                marker_id: p.marker_id,
                outcome: "proposed".into(),
                decision,
                reason: response.reason,
                attempts,
                fallback_reason: None,
                candidate: response.candidate,
                wait_ref: response.wait_ref,
                applied: false,
            }
        }
        crate::advisory::AdvisoryExecution::Fallback { reason, decision } => {
            AdminMarkerAdviseResult {
                marker_id: p.marker_id,
                outcome: "fallback".into(),
                decision: gov_decision_kind(&decision).to_string(),
                reason: decision.reason().to_string(),
                attempts: 0,
                fallback_reason: Some(reason),
                candidate: None,
                wait_ref: None,
                applied: false,
            }
        }
    };
    if let Some(event) = event {
        commit_marker_event(store, p.marker_id, event, clock)?;
        result.applied = true;
    }
    Ok(serde_json::to_value(result).unwrap())
}

fn commit_marker_transfer(
    store: &SqliteStore,
    p: AdminMarkerCommitParams,
    clock: &dyn Clock,
) -> Result<Value, JsonRpcError> {
    let mut marker = store
        .get_marker(p.marker_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
    reject_fenced_lease(&marker)?;
    let expected_rev = marker.revision;
    let expected_gen = marker.current_generation;
    let now = Timestamp(clock.now().0);
    let old_bearer = marker.bearer_execution_id;
    let fx = marker
        .commit_transfer(p.transfer_id, p.new_bearer, TermId::new(), now)
        .map_err(|e| err(ErrorCode::PreconditionFailed, e.to_string()))?;
    // INV-09/TD 16: a transfer must not commit while required artifact
    // reachability on the destination target is unverified. The check runs
    // against the new bearer's recorded target before the CAS write, so
    // there is no verify-then-commit gap and a refusal leaves the marker
    // untouched.
    if !p.required_artifacts.is_empty() {
        let bearer = store
            .get_execution(p.new_bearer)
            .map_err(store_err)?
            .ok_or_else(|| err(ErrorCode::InvalidArgument, "new bearer execution not found"))?;
        let unreachable: Vec<&str> = p
            .required_artifacts
            .iter()
            .filter(|a| !artifact_reachable_same_target(&bearer.target_id, &a.reference))
            .map(|a| a.reference.as_str())
            .collect();
        if !unreachable.is_empty() {
            return Err(err(
                ErrorCode::PreconditionFailed,
                format!(
                    "required artifacts unreachable on target {}: {}",
                    bearer.target_id,
                    unreachable.join(", ")
                ),
            ));
        }
    }
    // F-23/TD 15: ownership must not move while the old bearer could still
    // perform owner operations. The same boundary rule as `execution.quiesce`
    // is re-derived at commit time: `Idle` or a terminal execution is safe;
    // in-flight, `Unknown`, or an unrecorded bearer fails closed.
    if let Some(old_id) = old_bearer {
        let safe = match store.get_execution(old_id).map_err(store_err)? {
            Some(e) => matches!(e.state, ExecutionState::Idle) || e.state.is_terminal(),
            None => false,
        };
        if !safe {
            return Err(err(
                ErrorCode::PreconditionFailed,
                "old bearer has not reached a safe quiesce boundary",
            ));
        }
    }
    // A committed transfer is a new ownership epoch: the previous lease
    // belonged to the old epoch, so a fresh lease is taken atomically.
    // A replayed commit does not bump the generation and must not rotate
    // the lease either.
    if marker.current_generation != expected_gen {
        marker
            .acquire_lease(LeaseId::new(), LEASE_TTL, clock.mono_now())
            .map_err(|e| err(ErrorCode::PreconditionFailed, e.to_string()))?;
    }
    store
        .cas_update_marker_with_term(&marker, expected_rev, expected_gen, fx.new_term.as_ref())
        .map_err(store_err)?;
    // TD 15.3: the commit carries the mailbox delivery generation so the
    // new bearer can be surfaced the retained unprocessed entries. A
    // replayed commit does not bump the generation and must not restamp.
    if marker.current_generation != expected_gen {
        store
            .stamp_mailbox_delivery(marker.marker_id, marker.current_generation)
            .map_err(store_err)?;
    }
    Ok(serde_json::to_value(AdminMarkerCommitResult {
        marker_id: marker.marker_id,
        status: marker.status,
        generation: marker.current_generation,
    })
    .unwrap())
}

/// Marker mutations that exercise bearer/ownership authority are refused
/// while the technical lease is fenced; the explicit re-acquire path is
/// [`acquire_marker_lease`] (TD 9.4).
fn reject_fenced_lease(marker: &Marker) -> Result<(), JsonRpcError> {
    if marker.lease_state == LeaseState::Fenced {
        return Err(err(
            ErrorCode::PreconditionFailed,
            "lease fenced; explicit re-acquire required",
        ));
    }
    Ok(())
}

/// Explicitly acquires (or re-acquires after fencing) the marker's
/// technical exclusivity lease. Does not move the ownership generation.
pub fn acquire_marker_lease(
    store: &SqliteStore,
    marker_id: MarkerId,
    clock: &dyn Clock,
) -> Result<(), StoreError> {
    let mut marker = store.get_marker(marker_id)?.ok_or(StoreError::NotFound)?;
    let expected_rev = marker.revision;
    let expected_gen = marker.current_generation;
    marker
        .acquire_lease(LeaseId::new(), LEASE_TTL, clock.mono_now())
        .map_err(|e| StoreError::ConstraintViolation(e.to_string()))?;
    store.cas_update_marker(&marker, expected_rev, expected_gen)
}

/// Renews the active lease, extending its monotonic deadline. Fails when
/// the lease is absent, fenced, expired, or the id does not match — leases
/// are never renewed by inference (TD 9.4).
pub fn renew_marker_lease(
    store: &SqliteStore,
    marker_id: MarkerId,
    clock: &dyn Clock,
) -> Result<mace_core::time::MonoMillis, StoreError> {
    let mut marker = store.get_marker(marker_id)?.ok_or(StoreError::NotFound)?;
    let lease_id = match &marker.lease_state {
        LeaseState::Active { lease_id, .. } => *lease_id,
        _ => {
            return Err(StoreError::ConstraintViolation(
                "no active lease to renew".into(),
            ));
        }
    };
    let expected_rev = marker.revision;
    let expected_gen = marker.current_generation;
    marker
        .renew_lease(lease_id, LEASE_TTL, clock.mono_now())
        .map_err(|e| StoreError::ConstraintViolation(e.to_string()))?;
    let expires_at = match &marker.lease_state {
        LeaseState::Active { expires_at, .. } => *expires_at,
        _ => unreachable!(),
    };
    store.cas_update_marker(&marker, expected_rev, expected_gen)?;
    Ok(expires_at)
}

/// Restart/suspend revalidation (TD 9.4): fences every marker lease whose
/// monotonic deadline has passed and records the transition in the audit
/// log. Returns the number of leases fenced. Call on Authority startup and
/// after any clock-continuity gap.
pub fn revalidate_marker_leases(store: &SqliteStore, clock: &dyn Clock) -> Result<u64, StoreError> {
    let mut fenced = 0u64;
    for marker_id in store.list_markers(None, None, None)? {
        let mut marker = store.get_marker(marker_id)?.ok_or(StoreError::NotFound)?;
        let expected_rev = marker.revision;
        let expected_gen = marker.current_generation;
        if !marker.fence_expired_lease(clock.mono_now()) {
            continue;
        }
        store.cas_update_marker(&marker, expected_rev, expected_gen)?;
        store.record_transition(&TransitionRecord {
            marker_id: Some(marker_id),
            entity: "marker".into(),
            entity_id: marker_id.to_string(),
            from_state: Some("lease_active".into()),
            to_state: "lease_fenced".into(),
            at: Timestamp(clock.now().0),
            detail: serde_json::json!({"reason": "lease_deadline_elapsed"}),
        })?;
        fenced += 1;
    }
    Ok(fenced)
}

/// `admin.execution.prepare` (#376): bearer-authorized, operation_id-
/// idempotent spawn request for the local target. Mechanical checks:
/// marker live, requester is the current bearer, participant registered,
/// and no other live execution already covers (marker, participant).
fn prepare_execution(
    store: &SqliteStore,
    p: AdminExecutionPrepareParams,
) -> Result<Value, JsonRpcError> {
    if p.operation_id.trim().is_empty() {
        return Err(err(ErrorCode::InvalidArgument, "operation_id required"));
    }
    let marker = store
        .get_marker(p.marker_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
    if marker.status.is_terminal() {
        return Err(err(ErrorCode::PreconditionFailed, "marker closed"));
    }
    // Permission: only the marker's current bearer may spawn participants.
    match marker.bearer_execution_id {
        Some(bearer) if bearer == p.requester_execution_id => {}
        _ => {
            return Err(err(
                ErrorCode::PreconditionFailed,
                "only the current bearer may prepare participant executions",
            ));
        }
    }
    let participant = store
        .get_participant(p.participant_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "participant not found"))?;
    if participant.status != ParticipantStatus::Registered {
        return Err(err(
            ErrorCode::PreconditionFailed,
            format!("participant is {:?}", participant.status),
        ));
    }
    // Idempotent replay fast path: a recorded operation returns its
    // execution before eligibility is re-checked — a retried prepare must
    // not fail because the participant now has a live execution (its own).
    if let Some(existing) = store
        .execution_for_operation(&p.operation_id)
        .map_err(store_err)?
    {
        return Ok(serde_json::to_value(AdminExecutionPrepareResult {
            execution_id: existing.execution_id,
            operation_id: p.operation_id,
            state: existing.state,
            deduplicated: true,
        })
        .unwrap());
    }
    // Candidate eligibility: one live execution per (marker, participant).
    if !store
        .active_executions_for(p.marker_id, p.participant_id)
        .map_err(store_err)?
        .is_empty()
    {
        return Err(err(
            ErrorCode::PreconditionFailed,
            "participant already has a live execution on this marker",
        ));
    }
    let target_id = match p.target_id {
        Some(t) => t,
        None => store.ensure_local_target().map_err(store_err)?.target_id,
    };
    let exec = Execution {
        execution_id: ExecutionId::new(),
        marker_id: p.marker_id,
        participant_id: p.participant_id,
        target_id,
        native_ref: None,
        native_invocation_ref: None,
        initiated_generation: marker.current_generation,
        state: ExecutionState::Preparing,
        connectivity: ConnectivityState::Disconnected,
        current_grant_id: None,
        last_observed_at: None,
    };
    match store
        .prepare_execution(&p.operation_id, &exec)
        .map_err(store_err)?
    {
        crate::store::ExecutionPrepare::Created(e)
        | crate::store::ExecutionPrepare::Existing(e) => {
            Ok(serde_json::to_value(AdminExecutionPrepareResult {
                execution_id: e.execution_id,
                operation_id: p.operation_id,
                state: e.state,
                deduplicated: false,
            })
            .unwrap())
        }
    }
}

/// `admin.execution.report` (#376): the spawning side reports the observed
/// state; the authority stamps connectivity/last_observed_at.
fn report_execution(
    store: &SqliteStore,
    p: AdminExecutionReportParams,
) -> Result<Value, JsonRpcError> {
    let execution = store
        .report_execution(p.execution_id, p.state)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "execution not found"))?;
    Ok(serde_json::to_value(AdminExecutionReportResult {
        execution_id: execution.execution_id,
        state: execution.state,
    })
    .unwrap())
}

fn hex_lower(digest: &sha2::digest::Output<sha2::Sha256>) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store_with_marker() -> (SqliteStore, MarkerId) {
        let store = SqliteStore::in_memory().unwrap();
        let req = JsonRpcRequest::new(
            methods::method::ADMIN_MARKER_CREATE,
            serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
        )
        .with_operation(OperationId::new());
        let res = dispatch(&store, &req).unwrap();
        let marker_id: MarkerId = serde_json::from_value(res["marker_id"].clone()).unwrap();
        (store, marker_id)
    }

    fn submit(store: &SqliteStore, marker_id: MarkerId, pid: &str) -> DeliveryId {
        let req = JsonRpcRequest::new(
            methods::method::DELIVERY_SUBMIT,
            serde_json::json!({"delivery": {
                "delivery_id": DeliveryId::new(),
                "marker_id": marker_id,
                "execution_id": ExecutionId::new(),
                "expected_generation": 0,
                "address": {"kind": "participant", "participant_id": pid},
                "mode": "normal",
                "payload_ref": "test/task",
                "payload_digest": format!("sha256:{}", "0".repeat(64))
            }}),
        )
        .with_operation(OperationId::new());
        let res = dispatch(store, &req).unwrap();
        serde_json::from_value(res["delivery_id"].clone()).unwrap()
    }

    fn call(store: &SqliteStore, method: &str, params: Value) -> Result<Value, JsonRpcError> {
        let req = JsonRpcRequest::new(method, params);
        let req = if requires_operation_id(method) {
            req.with_operation(OperationId::new())
        } else {
            req
        };
        dispatch(store, &req)
    }

    #[test]
    fn await_returns_pending_delivery() {
        let (store, mid) = store_with_marker();
        let did = submit(&store, mid, &ParticipantId::new().to_string());
        let res = call(
            &store,
            methods::method::DELIVERY_AWAIT,
            serde_json::json!({"timeout_ms": 1000}),
        )
        .unwrap();
        assert_eq!(res["timed_out"], false);
        assert_eq!(res["delivery"]["delivery_id"], did.to_string());
    }

    #[test]
    fn await_times_out_when_empty() {
        let (store, _mid) = store_with_marker();
        let res = call(
            &store,
            methods::method::DELIVERY_AWAIT,
            serde_json::json!({"timeout_ms": 50}),
        )
        .unwrap();
        assert_eq!(res["timed_out"], true);
        assert!(res["delivery"].is_null());
    }

    /// External-event wake contract: a blocked `delivery.await` must return
    /// promptly when another connection submits a matching delivery, not
    /// only on its own poll boundary or timeout (#110 wait leg).
    #[test]
    fn await_wakes_on_concurrent_submit() {
        let (store, mid) = store_with_marker();
        let store = std::sync::Arc::new(store);
        let pid = ParticipantId::new().to_string();
        let waiter = {
            let store = std::sync::Arc::clone(&store);
            let pid = pid.clone();
            std::thread::spawn(move || {
                call(
                    &store,
                    methods::method::DELIVERY_AWAIT,
                    serde_json::json!({
                        "participant_id": pid,
                        "timeout_ms": 10_000
                    }),
                )
            })
        };
        // Ensure the waiter is parked inside await before submitting.
        std::thread::sleep(std::time::Duration::from_millis(400));
        let did = submit(&store, mid, &pid);
        let res = waiter.join().unwrap().unwrap();
        assert_eq!(res["timed_out"], false);
        assert_eq!(res["delivery"]["delivery_id"], did.to_string());
    }

    /// Duplicate-submit contract: two racing submits of the same
    /// `delivery_id` must not double-insert or overwrite progressed state;
    /// exactly one reports `replayed: false` and the store keeps one
    /// record (#110 idempotency / 障害注入).
    #[test]
    fn concurrent_submit_same_delivery_id_is_idempotent() {
        let (store, mid) = store_with_marker();
        let store = std::sync::Arc::new(store);
        let did = DeliveryId::new();
        let pid = ParticipantId::new().to_string();
        let delivery_json = serde_json::json!({"delivery": {
            "delivery_id": did,
            "marker_id": mid,
            "execution_id": ExecutionId::new(),
            "expected_generation": 0,
            "address": {"kind": "participant", "participant_id": pid},
            "mode": "normal",
            "payload_ref": "test/task",
            "payload_digest": format!("sha256:{}", "0".repeat(64))
        }});
        let submit_once = |store: &SqliteStore| {
            call(
                store,
                methods::method::DELIVERY_SUBMIT,
                delivery_json.clone(),
            )
        };
        let (r1, r2) = std::thread::scope(|s| {
            let t1 = s.spawn(|| submit_once(&store));
            let t2 = s.spawn(|| submit_once(&store));
            (t1.join().unwrap(), t2.join().unwrap())
        });
        let r1 = r1.unwrap();
        let r2 = r2.unwrap();
        let replays = [&r1["replayed"], &r2["replayed"]]
            .iter()
            .filter(|v| v.as_bool() == Some(true))
            .count();
        assert_eq!(replays, 1, "exactly one submit must report replayed");
        let got = call(
            &store,
            methods::method::DELIVERY_GET,
            serde_json::json!({"delivery_id": did}),
        )
        .unwrap();
        assert_eq!(got["delivery"]["delivery_id"], did.to_string());
        // The record must sit at the post-submit host-accepted state,
        // not a duplicated or regressed one.
        assert_eq!(got["delivery"]["state"], "host_accepted");
    }

    #[test]
    fn await_exclude_delivery_ids_skips_known() {
        // #216: a watcher excludes already-woken deliveries so a lingering
        // actionable record neither shadows newer deliveries nor is
        // returned instantly on every poll.
        let (store, mid) = store_with_marker();
        let pid = ParticipantId::new().to_string();
        let first = submit(&store, mid, &pid);
        let second = submit(&store, mid, &pid);
        let res = call(
            &store,
            methods::method::DELIVERY_AWAIT,
            serde_json::json!({
                "timeout_ms": 1000,
                "exclude_delivery_ids": [first.to_string()]
            }),
        )
        .unwrap();
        assert_eq!(res["timed_out"], false);
        assert_eq!(res["delivery"]["delivery_id"], second.to_string());
        let res = call(
            &store,
            methods::method::DELIVERY_AWAIT,
            serde_json::json!({
                "timeout_ms": 50,
                "exclude_delivery_ids": [first.to_string(), second.to_string()]
            }),
        )
        .unwrap();
        assert_eq!(res["timed_out"], true);
        assert!(res["delivery"].is_null());
    }

    #[test]
    fn submit_auto_advances_to_host_accepted() {
        let (store, mid) = store_with_marker();
        let res = call(
            &store,
            methods::method::DELIVERY_SUBMIT,
            serde_json::json!({"delivery": {
                "delivery_id": DeliveryId::new(),
                "marker_id": mid,
                "execution_id": ExecutionId::new(),
                "expected_generation": 0,
                "address": {"kind": "participant", "participant_id": ParticipantId::new()},
                "mode": "normal",
                "payload_ref": "test/task",
                "payload_digest": format!("sha256:{}", "0".repeat(64))
            }}),
        )
        .unwrap();
        // Authority and host share the store in v0.0.x, so submit drives
        // dispatch_persisted + host_durable_receipt itself (ADR-0009).
        assert_eq!(res["state"], "host_accepted");
    }

    #[test]
    fn full_transition_path_to_consumed() {
        let (store, mid) = store_with_marker();
        let did = submit(&store, mid, &ParticipantId::new().to_string());
        // Submit already advanced the record to host_accepted; the binding
        // reports native_accepted when the delivery reaches the harness.
        call(
            &store,
            methods::method::DELIVERY_TRANSITION,
            serde_json::json!({"delivery_id": did, "event": {"event": "native_accepted"}, "actor": "test"}),
        )
        .unwrap();
        let res = call(
            &store,
            methods::method::DELIVERY_COMPLETE,
            serde_json::json!({"delivery_id": did, "result_ref": "reply:42", "actor": "responder"}),
        )
        .unwrap();
        assert_eq!(res["state"], "consumed");
        // Result attribution persisted on the durable record.
        let got = call(
            &store,
            methods::method::DELIVERY_GET,
            serde_json::json!({"delivery_id": did}),
        )
        .unwrap();
        assert_eq!(got["delivery"]["result_ref"], "reply:42");
        assert_eq!(got["delivery"]["state"], "consumed");
    }

    #[test]
    fn illegal_transition_rejected() {
        let (store, mid) = store_with_marker();
        let did = submit(&store, mid, &ParticipantId::new().to_string());
        // CompletionObserved from Pending is illegal per TD 8.5.
        let res = call(
            &store,
            methods::method::DELIVERY_COMPLETE,
            serde_json::json!({"delivery_id": did}),
        );
        assert!(res.is_err());
    }

    fn register_participant(store: &SqliteStore, pid: ParticipantId) {
        call(
            store,
            methods::method::ADMIN_PARTICIPANT_REGISTER,
            serde_json::json!({"participant": {
                "participant_id": pid,
                "binding_kinds": ["test"],
                "wait_refs": [],
                "capability_profile_ref": "test",
                "status": "registered"
            }}),
        )
        .unwrap();
    }

    fn submit_with_originator(
        store: &SqliteStore,
        marker_id: MarkerId,
        originator: Option<ParticipantId>,
    ) -> Result<Value, JsonRpcError> {
        let mut delivery = serde_json::json!({
            "delivery_id": DeliveryId::new(),
            "marker_id": marker_id,
            "execution_id": ExecutionId::new(),
            "expected_generation": 0,
            "address": {"kind": "participant", "participant_id": ParticipantId::new()},
            "mode": "normal",
            "payload_ref": "test/task",
            "payload_digest": format!("sha256:{}", "0".repeat(64))
        });
        if let Some(o) = originator {
            delivery["originator"] = serde_json::json!(o);
        }
        call(
            store,
            methods::method::DELIVERY_SUBMIT,
            serde_json::json!({"delivery": delivery}),
        )
    }

    #[test]
    fn submit_records_registered_originator() {
        let (store, mid) = store_with_marker();
        let originator = ParticipantId::new();
        register_participant(&store, originator);
        let res = submit_with_originator(&store, mid, Some(originator)).unwrap();
        let did: DeliveryId = serde_json::from_value(res["delivery_id"].clone()).unwrap();
        let got = call(
            &store,
            methods::method::DELIVERY_GET,
            serde_json::json!({"delivery_id": did}),
        )
        .unwrap();
        assert_eq!(
            got["delivery"]["originator"].as_str().unwrap(),
            originator.to_string()
        );
    }

    #[test]
    fn submit_rejects_unknown_originator() {
        let (store, mid) = store_with_marker();
        let res = submit_with_originator(&store, mid, Some(ParticipantId::new()));
        let err = res.unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::InvalidArgument));
    }

    fn submit_reply(
        store: &SqliteStore,
        marker_id: MarkerId,
        reply_to: Option<DeliveryId>,
    ) -> Result<Value, JsonRpcError> {
        let mut delivery = serde_json::json!({
            "delivery_id": DeliveryId::new(),
            "marker_id": marker_id,
            "execution_id": ExecutionId::new(),
            "expected_generation": 0,
            "address": {"kind": "participant", "participant_id": ParticipantId::new()},
            "mode": "native_reply",
            "payload_ref": "test/reply",
            "payload_digest": format!("sha256:{}", "0".repeat(64))
        });
        if let Some(rt) = reply_to {
            delivery["reply_to"] = serde_json::json!(rt);
        }
        call(
            store,
            methods::method::DELIVERY_SUBMIT,
            serde_json::json!({"delivery": delivery}),
        )
    }

    #[test]
    fn create_marker_preserves_git_objective_anchor() {
        let store = SqliteStore::in_memory().unwrap();
        let req = JsonRpcRequest::new(
            methods::method::ADMIN_MARKER_CREATE,
            serde_json::json!({"marker": {
                "objective_anchor": {
                    "source_kind": "git",
                    "source_ref": "file:///tmp/repo",
                    "revision": "abc123",
                    "content_digest": format!("sha256:{}", "1".repeat(64)),
                    "acceptance_refs": ["task:x"]
                },
                "policy_ref": "test"
            }}),
        )
        .with_operation(OperationId::new());
        let res = dispatch(&store, &req).unwrap();
        let mid: MarkerId = serde_json::from_value(res["marker_id"].clone()).unwrap();
        let got = call(
            &store,
            methods::method::ADMIN_MARKER_GET,
            serde_json::json!({"marker_id": mid}),
        )
        .unwrap();
        let anchor = &got["marker"]["objective_anchor"];
        assert_eq!(anchor["source_kind"], "git");
        assert_eq!(anchor["revision"], "abc123");
        assert_eq!(anchor["acceptance_refs"][0], "task:x");
    }

    #[test]
    fn create_marker_rejects_partial_anchor() {
        let store = SqliteStore::in_memory().unwrap();
        let req = JsonRpcRequest::new(
            methods::method::ADMIN_MARKER_CREATE,
            serde_json::json!({"marker": {
                "objective_anchor": {"source_kind": "git"},
                "policy_ref": "test"
            }}),
        )
        .with_operation(OperationId::new());
        let err = dispatch(&store, &req).unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::InvalidArgument));
    }

    #[test]
    fn submit_records_reply_to() {
        let (store, mid) = store_with_marker();
        let original = submit(&store, mid, &ParticipantId::new().to_string());
        let res = submit_reply(&store, mid, Some(original)).unwrap();
        let reply_id: DeliveryId = serde_json::from_value(res["delivery_id"].clone()).unwrap();
        let got = call(
            &store,
            methods::method::DELIVERY_GET,
            serde_json::json!({"delivery_id": reply_id}),
        )
        .unwrap();
        assert_eq!(
            got["delivery"]["reply_to"].as_str().unwrap(),
            original.to_string()
        );
    }

    #[test]
    fn submit_rejects_unknown_reply_to() {
        let (store, mid) = store_with_marker();
        let err = submit_reply(&store, mid, Some(DeliveryId::new())).unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::InvalidArgument));
    }

    #[test]
    fn submit_rejects_reply_to_on_other_marker() {
        let (store, mid) = store_with_marker();
        let other = submit(&store, mid, &ParticipantId::new().to_string());
        let req = JsonRpcRequest::new(
            methods::method::ADMIN_MARKER_CREATE,
            serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
        )
        .with_operation(OperationId::new());
        let res = dispatch(&store, &req).unwrap();
        let mid2: MarkerId = serde_json::from_value(res["marker_id"].clone()).unwrap();
        let err = submit_reply(&store, mid2, Some(other)).unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::InvalidArgument));
    }

    #[test]
    fn list_filters_by_reply_to() {
        let (store, mid) = store_with_marker();
        let task = submit(&store, mid, &ParticipantId::new().to_string());
        let reply = submit_reply(&store, mid, Some(task)).unwrap();
        let reply_id: DeliveryId = serde_json::from_value(reply["delivery_id"].clone()).unwrap();
        submit(&store, mid, &ParticipantId::new().to_string());
        let res = call(
            &store,
            methods::method::DELIVERY_LIST,
            serde_json::json!({"reply_to": task}),
        )
        .unwrap();
        let ids: Vec<&str> = res["deliveries"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|d| d["delivery_id"].as_str())
            .collect();
        assert_eq!(ids, vec![reply_id.to_string().as_str()]);
    }

    #[test]
    fn list_filters_by_originator() {
        let (store, mid) = store_with_marker();
        let originator = ParticipantId::new();
        register_participant(&store, originator);
        submit_with_originator(&store, mid, Some(originator)).unwrap();
        submit(&store, mid, &ParticipantId::new().to_string());
        let res = call(
            &store,
            methods::method::DELIVERY_LIST,
            serde_json::json!({"originator": originator}),
        )
        .unwrap();
        let deliveries = res["deliveries"].as_array().unwrap();
        assert_eq!(deliveries.len(), 1);
        assert_eq!(
            deliveries[0]["originator"].as_str().unwrap(),
            originator.to_string()
        );
    }

    #[test]
    fn await_filters_by_reply_to() {
        let (store, mid) = store_with_marker();
        let task = submit(&store, mid, &ParticipantId::new().to_string());
        let reply = submit_reply(&store, mid, Some(task)).unwrap();
        let reply_id: DeliveryId = serde_json::from_value(reply["delivery_id"].clone()).unwrap();
        submit(&store, mid, &ParticipantId::new().to_string());
        let res = call(
            &store,
            methods::method::DELIVERY_AWAIT,
            serde_json::json!({"reply_to": task, "timeout_ms": 1000}),
        )
        .unwrap();
        assert_eq!(res["timed_out"], false);
        assert_eq!(
            res["delivery"]["delivery_id"].as_str().unwrap(),
            reply_id.to_string()
        );
    }

    /// Originator-side reply wait (#110 reply leg): `delivery.await` with
    /// `reply_to` + `states:["consumed"]` must block until the native_reply
    /// delivery is completed, and must not match the still-open task or an
    /// unconsumed reply.
    #[test]
    fn reply_wait_returns_consumed_native_reply() {
        let (store, mid) = store_with_marker();
        let task = submit(&store, mid, &ParticipantId::new().to_string());
        let reply = submit_reply(&store, mid, Some(task)).unwrap();
        let reply_id: DeliveryId = serde_json::from_value(reply["delivery_id"].clone()).unwrap();
        // Before completion the reply is host_accepted: a consumed-only
        // wait must time out rather than return it early.
        let early = call(
            &store,
            methods::method::DELIVERY_AWAIT,
            serde_json::json!({
                "reply_to": task,
                "states": ["consumed"],
                "timeout_ms": 100
            }),
        )
        .unwrap();
        assert_eq!(early["timed_out"], true);
        // Drive the reply through native_accepted -> consumed.
        call(
            &store,
            methods::method::DELIVERY_TRANSITION,
            serde_json::json!({"delivery_id": reply_id, "event": {"event": "native_accepted"}, "actor": "test"}),
        )
        .unwrap();
        call(
            &store,
            methods::method::DELIVERY_COMPLETE,
            serde_json::json!({"delivery_id": reply_id, "result_ref": "reply:42", "actor": "responder"}),
        )
        .unwrap();
        let res = call(
            &store,
            methods::method::DELIVERY_AWAIT,
            serde_json::json!({
                "reply_to": task,
                "states": ["consumed"],
                "timeout_ms": 1000
            }),
        )
        .unwrap();
        assert_eq!(res["timed_out"], false);
        assert_eq!(
            res["delivery"]["delivery_id"].as_str().unwrap(),
            reply_id.to_string()
        );
        assert_eq!(res["delivery"]["state"], "consumed");
    }

    #[test]
    fn session_bind_and_get_roundtrip() {
        let (store, _mid) = store_with_marker();
        let exec = ExecutionId::new();
        let res = call(
            &store,
            methods::method::ADMIN_SESSION_BIND,
            serde_json::json!({
                "session_namespace": "opencode",
                "session_ref": "ses_test_123",
                "execution_id": exec,
            }),
        )
        .unwrap();
        assert!(res["binding_id"].is_string());
        let got = call(
            &store,
            methods::method::ADMIN_SESSION_GET,
            serde_json::json!({"execution_id": exec}),
        )
        .unwrap();
        assert_eq!(got["binding"]["session_ref"], "ses_test_123");
        assert_eq!(got["binding"]["session_namespace"], "opencode");
        // Unknown execution resolves to no binding.
        let none = call(
            &store,
            methods::method::ADMIN_SESSION_GET,
            serde_json::json!({"execution_id": ExecutionId::new()}),
        )
        .unwrap();
        assert!(none["binding"].is_null());
    }

    /// `admin.session.find` resolves a participant's active session
    /// bindings via executions.participant_id → session_bindings (#234).
    #[test]
    fn session_find_resolves_participant_bindings() {
        let (store, _mid) = store_with_marker();
        let pid = ParticipantId::new();
        let exec = Execution {
            execution_id: ExecutionId::new(),
            marker_id: MarkerId::new(),
            participant_id: pid,
            target_id: TargetId::new(),
            native_ref: None,
            native_invocation_ref: None,
            initiated_generation: 0,
            state: ExecutionState::Running,
            connectivity: ConnectivityState::Connected,
            current_grant_id: None,
            last_observed_at: None,
        };
        store.upsert_execution(&exec).unwrap();

        call(
            &store,
            methods::method::ADMIN_SESSION_BIND,
            serde_json::json!({
                "session_namespace": "opencode",
                "session_ref": "ses_find_1",
                "execution_id": exec.execution_id,
            }),
        )
        .unwrap();

        let res = call(
            &store,
            methods::method::ADMIN_SESSION_FIND,
            serde_json::json!({"participant_id": pid}),
        )
        .unwrap();
        let bindings = res["bindings"].as_array().unwrap();
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0]["session_ref"], "ses_find_1");
        assert_eq!(bindings[0]["execution_id"], exec.execution_id.to_string());

        // Denormalized participant_id resolves bindings whose execution
        // row does not exist yet (#240).
        call(
            &store,
            methods::method::ADMIN_SESSION_BIND,
            serde_json::json!({
                "session_namespace": "cli",
                "session_ref": "sess_noexec",
                "execution_id": ExecutionId::new(),
                "participant_id": pid,
            }),
        )
        .unwrap();
        let res = call(
            &store,
            methods::method::ADMIN_SESSION_FIND,
            serde_json::json!({"participant_id": pid}),
        )
        .unwrap();
        assert_eq!(res["bindings"].as_array().unwrap().len(), 2);

        // A participant with no executions resolves to an empty list.
        let empty = call(
            &store,
            methods::method::ADMIN_SESSION_FIND,
            serde_json::json!({"participant_id": ParticipantId::new()}),
        )
        .unwrap();
        assert_eq!(empty["bindings"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn marker_event_drives_domain_transition() {
        let (store, mid) = store_with_marker();
        let bearer = ExecutionId::new();
        let res = call(
            &store,
            methods::method::ADMIN_MARKER_EVENT,
            serde_json::json!({
                "marker_id": mid,
                "event": {"event": "ownership_acquired", "bearer_execution_id": bearer},
            }),
        )
        .unwrap();
        assert_eq!(res["status"], "active");
        // Illegal transition rejected by the domain machine.
        let bad = call(
            &store,
            methods::method::ADMIN_MARKER_EVENT,
            serde_json::json!({
                "marker_id": mid,
                "event": {"event": "no_eligible_candidate"},
            }),
        );
        assert!(bad.is_err());
    }

    #[test]
    fn marker_full_transfer_to_activation() {
        let (store, mid) = store_with_marker();
        let bearer_a = ExecutionId::new();
        let bearer_b = ExecutionId::new();
        let transfer = TransferId::new();
        let ev = |event: Value| {
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": event}),
            )
            .unwrap()
        };
        ev(serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": bearer_a}));
        register_execution(&store, mid, bearer_a, ExecutionState::Idle);
        ev(serde_json::json!({"event": "reevaluation_required"}));
        ev(serde_json::json!({
            "event": "transfer_selected",
            "transfer_id": transfer,
            "candidate": bearer_b,
        }));
        let commit = call(
            &store,
            methods::method::ADMIN_MARKER_COMMIT,
            serde_json::json!({
                "marker_id": mid,
                "transfer_id": transfer,
                "new_bearer": bearer_b,
            }),
        )
        .unwrap();
        // Commit bumps the ownership generation (INV-03 fencing).
        assert_eq!(commit["generation"], 2);
        ev(serde_json::json!({"event": "activation_confirmed"}));
        let got = call(
            &store,
            methods::method::ADMIN_MARKER_GET,
            serde_json::json!({"marker_id": mid}),
        )
        .unwrap();
        assert_eq!(got["marker"]["status"], "active");
        assert_eq!(
            got["marker"]["bearer_execution_id"].as_str().unwrap(),
            bearer_b.to_string()
        );
    }

    // ---------- M1-05 mailbox / participant / execution registry ----------

    #[test]
    fn transfer_commit_stamps_mailbox_delivery_generation() {
        let (store, mid) = store_with_marker();
        let bearer_a = ExecutionId::new();
        let bearer_b = ExecutionId::new();
        let transfer = TransferId::new();
        let ev = |event: Value| {
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": event}),
            )
            .unwrap()
        };
        ev(serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": bearer_a}));
        register_execution(&store, mid, bearer_a, ExecutionState::Idle);
        // Mailbox entries are attributed to the Marker, not the bearer:
        // they must survive the A->B transfer and be restamped with the
        // new delivery generation (TD 15.3).
        let sender = ParticipantId::new();
        for kind in [MailboxKind::Marker, MailboxKind::NativeReply] {
            store
                .append_mailbox(&MailboxEntry {
                    message_id: MessageId::new(),
                    marker_id: mid,
                    sender_participant_id: sender,
                    source_event_id: None,
                    kind,
                    native_payload_ref: "ref".into(),
                    reply_to: None,
                    mailbox_sequence: 0,
                    created_at: Timestamp(0),
                    delivered_generation: None,
                    processed: false,
                })
                .unwrap();
        }
        ev(serde_json::json!({"event": "reevaluation_required"}));
        ev(serde_json::json!({
            "event": "transfer_selected",
            "transfer_id": transfer,
            "candidate": bearer_b,
        }));
        let commit = call(
            &store,
            methods::method::ADMIN_MARKER_COMMIT,
            serde_json::json!({
                "marker_id": mid,
                "transfer_id": transfer,
                "new_bearer": bearer_b,
            }),
        )
        .unwrap();
        assert_eq!(commit["generation"], 2);
        let entries = store.unprocessed_mailbox(mid).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(
            entries
                .iter()
                .all(|e| e.delivered_generation == Some(2) && !e.processed)
        );
        // Ordering is the authority receipt order, preserved across the
        // transfer.
        assert_eq!(entries[0].mailbox_sequence, 1);
        assert_eq!(entries[1].mailbox_sequence, 2);
    }

    fn mailbox_entry(marker: MarkerId, kind: MailboxKind) -> MailboxEntry {
        MailboxEntry {
            message_id: MessageId::new(),
            marker_id: marker,
            sender_participant_id: ParticipantId::new(),
            source_event_id: None,
            kind,
            native_payload_ref: "ref".into(),
            reply_to: None,
            mailbox_sequence: 0,
            created_at: Timestamp(0),
            delivered_generation: None,
            processed: false,
        }
    }

    /// AC: the mailbox is attributed to the Marker, so entries and
    /// deliveries are retained while the marker has no bearer at all.
    #[test]
    fn mailbox_and_delivery_retained_while_marker_unowned() {
        let (store, mid) = store_with_marker();
        store
            .append_mailbox(&mailbox_entry(mid, MailboxKind::Marker))
            .unwrap();
        let did = submit(&store, mid, &ParticipantId::new().to_string());
        assert_eq!(store.unprocessed_mailbox(mid).unwrap().len(), 1);
        assert!(store.get_delivery(did).unwrap().is_some());
    }

    /// AC: multi-marker isolation — deliveries and mailbox entries of one
    /// marker are never visible through another marker's views.
    #[test]
    fn deliveries_and_mailbox_isolated_per_marker() {
        let (store, mid_a) = store_with_marker();
        let req = JsonRpcRequest::new(
            methods::method::ADMIN_MARKER_CREATE,
            serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
        )
        .with_operation(OperationId::new());
        let res = dispatch(&store, &req).unwrap();
        let mid_b: MarkerId = serde_json::from_value(res["marker_id"].clone()).unwrap();

        submit(&store, mid_a, &ParticipantId::new().to_string());
        store
            .append_mailbox(&mailbox_entry(mid_a, MailboxKind::Marker))
            .unwrap();

        assert_eq!(store.list_deliveries(Some(mid_b)).unwrap().len(), 0);
        assert!(store.unprocessed_mailbox(mid_b).unwrap().is_empty());
        assert_eq!(store.list_deliveries(Some(mid_a)).unwrap().len(), 1);
        assert_eq!(store.unprocessed_mailbox(mid_a).unwrap().len(), 1);
        assert_eq!(store.list_deliveries(None).unwrap().len(), 1);
    }

    /// AC: an independent Execution keeps its own record across a marker
    /// transfer — ownership change does not rewrite or drop it.
    #[test]
    fn independent_execution_survives_transfer() {
        let (store, mid) = store_with_marker();
        let bearer_a = ExecutionId::new();
        let bearer_b = ExecutionId::new();
        let transfer = TransferId::new();
        let ev = |event: Value| {
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": event}),
            )
            .unwrap()
        };
        ev(serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": bearer_a}));
        register_execution(&store, mid, bearer_a, ExecutionState::Idle);
        let exec = Execution {
            execution_id: ExecutionId::new(),
            marker_id: mid,
            participant_id: ParticipantId::new(),
            target_id: TargetId::new(),
            native_ref: None,
            native_invocation_ref: None,
            initiated_generation: store.get_marker(mid).unwrap().unwrap().current_generation,
            state: ExecutionState::Running,
            connectivity: ConnectivityState::Connected,
            current_grant_id: None,
            last_observed_at: None,
        };
        store.upsert_execution(&exec).unwrap();
        ev(serde_json::json!({"event": "reevaluation_required"}));
        ev(serde_json::json!({
            "event": "transfer_selected",
            "transfer_id": transfer,
            "candidate": bearer_b,
        }));
        call(
            &store,
            methods::method::ADMIN_MARKER_COMMIT,
            serde_json::json!({
                "marker_id": mid,
                "transfer_id": transfer,
                "new_bearer": bearer_b,
            }),
        )
        .unwrap();
        let got = store.get_execution(exec.execution_id).unwrap().unwrap();
        assert_eq!(got.state, ExecutionState::Running);
        assert_eq!(got.initiated_generation, exec.initiated_generation);
    }

    /// AC: a reply addressed to the original native invocation is never
    /// retargeted by ownership change; the old generation is fenced for
    /// new owner operations only.
    #[test]
    fn native_invocation_reply_never_retargets() {
        let (store, mid) = store_with_marker();
        let bearer_a = ExecutionId::new();
        let bearer_b = ExecutionId::new();
        let transfer = TransferId::new();
        let invocation = InvocationId::new();
        let ev = |event: Value| {
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": event}),
            )
            .unwrap()
        };
        ev(serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": bearer_a}));
        register_execution(&store, mid, bearer_a, ExecutionState::Idle);
        let gen_a = store.get_marker(mid).unwrap().unwrap().current_generation;
        let res = call(
            &store,
            methods::method::DELIVERY_SUBMIT,
            serde_json::json!({"delivery": {
                "delivery_id": DeliveryId::new(),
                "marker_id": mid,
                "execution_id": ExecutionId::new(),
                "expected_generation": gen_a,
                "address": {"kind": "native_invocation", "invocation_id": invocation},
                "mode": "native_reply",
                "payload_ref": "result/1",
                "payload_digest": format!("sha256:{}", "0".repeat(64))
            }}),
        )
        .unwrap();
        let did: DeliveryId = serde_json::from_value(res["delivery_id"].clone()).unwrap();

        ev(serde_json::json!({"event": "reevaluation_required"}));
        ev(serde_json::json!({
            "event": "transfer_selected",
            "transfer_id": transfer,
            "candidate": bearer_b,
        }));
        call(
            &store,
            methods::method::ADMIN_MARKER_COMMIT,
            serde_json::json!({
                "marker_id": mid,
                "transfer_id": transfer,
                "new_bearer": bearer_b,
            }),
        )
        .unwrap();

        // The stored delivery keeps its original invocation address and
        // generation expectation; nothing retargets it to bearer B.
        let got = store.get_delivery(did).unwrap().unwrap();
        assert_eq!(
            got.address,
            DeliveryAddress::NativeInvocation {
                invocation_id: invocation
            }
        );
        assert_eq!(got.mode, DeliveryMode::NativeReply);
        assert_eq!(got.expected_generation, gen_a);
        // New owner operations on the old generation are rejected.
        let stale = call(
            &store,
            methods::method::DELIVERY_SUBMIT,
            serde_json::json!({"delivery": {
                "delivery_id": DeliveryId::new(),
                "marker_id": mid,
                "execution_id": ExecutionId::new(),
                "expected_generation": gen_a,
                "address": {"kind": "marker"},
                "mode": "normal",
                "payload_ref": "stale",
                "payload_digest": format!("sha256:{}", "0".repeat(64))
            }}),
        );
        assert!(matches!(
            stale,
            Err(JsonRpcError {
                mace_code: Some(ErrorCode::StaleGeneration),
                ..
            })
        ));
    }

    // ---------- M1-07 local runtime / invocation ----------

    fn invocation_fixture(
        store: &SqliteStore,
        mid: MarkerId,
    ) -> (ParticipantId, TargetId, ExecutionId) {
        let pid = ParticipantId::new();
        let tid = TargetId::new();
        store
            .upsert_participant(&Participant {
                participant_id: pid,
                binding_kinds: vec!["mock".into()],
                wait_refs: vec![],
                capability_profile_ref: "cap/test".into(),
                status: ParticipantStatus::Registered,
            })
            .unwrap();
        store
            .upsert_target(&Target {
                target_id: tid,
                identity_fingerprint: "fp".into(),
                transport_config: serde_json::json!({}),
                capability_profile_ref: "cap/target".into(),
            })
            .unwrap();
        let parent = ExecutionId::new();
        store
            .upsert_execution(&Execution {
                execution_id: parent,
                marker_id: mid,
                participant_id: pid,
                target_id: tid,
                native_ref: None,
                native_invocation_ref: None,
                initiated_generation: 0,
                state: ExecutionState::Running,
                connectivity: ConnectivityState::Connected,
                current_grant_id: None,
                last_observed_at: None,
            })
            .unwrap();
        (pid, tid, parent)
    }

    fn invocation_params(invocation: InvocationId, parent: ExecutionId, target: Value) -> Value {
        serde_json::json!({
            "invocation_id": invocation,
            "parent_execution_id": parent,
            "target": target,
            "payload": {"task": "do"},
            "payload_digest": format!("sha256:{}", "0".repeat(64))
        })
    }

    #[test]
    fn invocation_request_accepts_records_and_replays() {
        let (store, mid) = store_with_marker();
        let (_pid, tid, parent) = invocation_fixture(&store, mid);
        let invocation = InvocationId::new();
        let params = invocation_params(
            invocation,
            parent,
            serde_json::json!({"kind": "target", "target_id": tid}),
        );
        let res = call(&store, methods::method::INVOCATION_REQUEST, params.clone()).unwrap();
        assert_eq!(res["outcome"]["kind"], "accepted");
        let exec_id: ExecutionId =
            serde_json::from_value(res["outcome"]["execution_id"].clone()).unwrap();
        let grant_id: GrantId = serde_json::from_value(res["outcome"]["grant_id"].clone()).unwrap();

        // Execution + grant were recorded atomically and linked.
        let exec = store.get_execution(exec_id).unwrap().unwrap();
        assert_eq!(exec.marker_id, mid);
        assert_eq!(exec.native_invocation_ref, Some(invocation));
        assert_eq!(exec.state, ExecutionState::Preparing);
        assert_eq!(exec.current_grant_id, Some(grant_id));
        let grants = store.grants_for_execution(exec_id).unwrap();
        assert_eq!(grants.len(), 1);
        assert_eq!(grants[0].grant_seq, 1);
        assert!(!grants[0].revoked);

        // Replay returns the recorded pair, not a second execution.
        let replay = call(&store, methods::method::INVOCATION_REQUEST, params).unwrap();
        assert_eq!(
            replay["outcome"]["execution_id"],
            res["outcome"]["execution_id"]
        );
        assert_eq!(replay["outcome"]["grant_id"], res["outcome"]["grant_id"]);
    }

    #[test]
    fn invocation_request_refuses_unauthorized() {
        let (store, mid) = store_with_marker();
        let (pid, tid, parent) = invocation_fixture(&store, mid);
        let invocation = InvocationId::new();

        // Unknown target is refused, not an RPC error.
        let res = call(
            &store,
            methods::method::INVOCATION_REQUEST,
            invocation_params(
                invocation,
                parent,
                serde_json::json!({"kind": "target", "target_id": TargetId::new()}),
            ),
        )
        .unwrap();
        assert_eq!(res["outcome"]["kind"], "refused");

        // Suspended participant cannot spawn work.
        let mut p = store.get_participant(pid).unwrap().unwrap();
        p.status = ParticipantStatus::Suspended;
        store.upsert_participant(&p).unwrap();
        let res = call(
            &store,
            methods::method::INVOCATION_REQUEST,
            invocation_params(
                InvocationId::new(),
                parent,
                serde_json::json!({"kind": "target", "target_id": tid}),
            ),
        )
        .unwrap();
        assert_eq!(res["outcome"]["kind"], "refused");

        // Malformed payload shape is an RPC-level invalid argument.
        let bad = call(
            &store,
            methods::method::INVOCATION_REQUEST,
            serde_json::json!({
                "invocation_id": InvocationId::new(),
                "parent_execution_id": parent,
                "target": {"kind": "target", "target_id": tid},
                "payload": {},
                "payload_ref": "ref/x",
                "payload_digest": format!("sha256:{}", "0".repeat(64))
            }),
        );
        assert!(bad.is_err());
    }

    #[test]
    fn invocation_request_participant_selector_resolves_target() {
        let (store, mid) = store_with_marker();
        let (pid, tid, parent) = invocation_fixture(&store, mid);
        // Give the selector participant an active session bound to an
        // execution on `tid` so the selector resolves exactly one target.
        let sel_exec = ExecutionId::new();
        store
            .upsert_execution(&Execution {
                execution_id: sel_exec,
                marker_id: mid,
                participant_id: pid,
                target_id: tid,
                native_ref: None,
                native_invocation_ref: None,
                initiated_generation: 0,
                state: ExecutionState::Running,
                connectivity: ConnectivityState::Connected,
                current_grant_id: None,
                last_observed_at: None,
            })
            .unwrap();
        call(
            &store,
            methods::method::ADMIN_SESSION_BIND,
            serde_json::json!({
                "session_namespace": "mock",
                "session_ref": "sess-sel",
                "execution_id": sel_exec,
                "participant_id": pid,
            }),
        )
        .unwrap();
        let res = call(
            &store,
            methods::method::INVOCATION_REQUEST,
            invocation_params(
                InvocationId::new(),
                parent,
                serde_json::json!({"kind": "participant", "participant_id": pid}),
            ),
        )
        .unwrap();
        assert_eq!(res["outcome"]["kind"], "accepted");
        let exec_id: ExecutionId =
            serde_json::from_value(res["outcome"]["execution_id"].clone()).unwrap();
        assert_eq!(
            store.get_execution(exec_id).unwrap().unwrap().target_id,
            tid
        );
    }

    #[test]
    fn execution_lifecycle_prepare_start_inspect_grant() {
        let (store, mid) = store_with_marker();
        let (_pid, tid, _parent) = invocation_fixture(&store, mid);
        // Simulate an invocation-accepted execution in Preparing state.
        let exec = Execution {
            execution_id: ExecutionId::new(),
            marker_id: mid,
            participant_id: _pid,
            target_id: tid,
            native_ref: None,
            native_invocation_ref: None,
            initiated_generation: 0,
            state: ExecutionState::Preparing,
            connectivity: ConnectivityState::Disconnected,
            current_grant_id: None,
            last_observed_at: None,
        };
        let exec_id = exec.execution_id;
        let grant_id = GrantId::new();
        let grant = ExecutionGrant {
            grant_id,
            execution_id: exec_id,
            grant_seq: 1,
            permission_profile_ref: "cap/target".into(),
            workspace_scope_ref: "default".into(),
            max_duration: DurationMs(60_000),
            expires_at_mono: mace_core::time::MonoMillis(60_000),
            disconnect_policy: DisconnectPolicy::ContinueWithinGrant,
            resource_budget: ResourceBudget {
                max_steps: None,
                max_tokens: None,
                note: None,
            },
            revoked: false,
        };
        let mut exec_with_grant = exec.clone();
        exec_with_grant.current_grant_id = Some(grant_id);
        store
            .create_execution_with_grant(&exec_with_grant, &grant)
            .unwrap();

        // prepare: matching target -> Ready; wrong target -> error.
        let prep = call(
            &store,
            methods::method::EXECUTION_PREPARE,
            serde_json::json!({
                "execution_id": exec_id,
                "target_id": tid,
                "permission_profile_ref": "cap/target",
                "workspace_scope_ref": "default",
                "required_artifacts": []
            }),
        )
        .unwrap();
        assert_eq!(prep["readiness"]["kind"], "ready");
        let bad_prep = call(
            &store,
            methods::method::EXECUTION_PREPARE,
            serde_json::json!({
                "execution_id": exec_id,
                "target_id": TargetId::new(),
                "permission_profile_ref": "cap/x",
                "workspace_scope_ref": "default"
            }),
        );
        assert!(bad_prep.is_err());

        // start: correct current grant -> Starting; wrong grant -> denied.
        let wrong = call(
            &store,
            methods::method::EXECUTION_START,
            serde_json::json!({
                "execution_id": exec_id,
                "grant_id": GrantId::new()
            }),
        );
        assert!(wrong.is_err());
        let started = call(
            &store,
            methods::method::EXECUTION_START,
            serde_json::json!({
                "execution_id": exec_id,
                "grant_id": grant_id
            }),
        )
        .unwrap();
        assert_eq!(started["state"], "starting");

        // inspect reflects the durable state.
        let insp = call(
            &store,
            methods::method::EXECUTION_INSPECT,
            serde_json::json!({"execution_id": exec_id}),
        )
        .unwrap();
        assert_eq!(insp["state"], "starting");

        // grant: replay of the recorded grant is idempotent.
        let g = call(
            &store,
            methods::method::EXECUTION_GRANT,
            serde_json::json!({"grant": {
                "grant_id": grant_id,
                "execution_id": exec_id,
                "grant_seq": 1,
                "permission_profile_ref": "cap/target",
                "workspace_scope_ref": "default",
                "max_duration_ms": 60_000,
                "disconnect_policy": "continue_within_grant",
                "resource_budget": {"max_steps": null, "max_tokens": null, "note": null}
            }}),
        )
        .unwrap();
        assert_eq!(g["accepted"], true);
        assert_eq!(g["grant_seq"], 1);
    }

    /// Bearer execution on `mid` plus the marker driven to Transferring
    /// with `transfer` active. Returns (execution_id, transfer_id).
    fn transferring_fixture(
        store: &SqliteStore,
        mid: MarkerId,
        state: ExecutionState,
    ) -> (ExecutionId, TransferId) {
        let exec_id = ExecutionId::new();
        store
            .upsert_execution(&Execution {
                execution_id: exec_id,
                marker_id: mid,
                participant_id: ParticipantId::new(),
                target_id: TargetId::new(),
                native_ref: None,
                native_invocation_ref: None,
                initiated_generation: 0,
                state,
                connectivity: ConnectivityState::Connected,
                current_grant_id: None,
                last_observed_at: None,
            })
            .unwrap();
        let transfer = TransferId::new();
        let ev = |event: Value| {
            call(
                store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": event}),
            )
            .unwrap()
        };
        ev(serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": exec_id}));
        ev(serde_json::json!({"event": "reevaluation_required"}));
        ev(serde_json::json!({
            "event": "transfer_selected",
            "transfer_id": transfer,
            "candidate": ExecutionId::new(),
        }));
        (exec_id, transfer)
    }

    /// Registers a bare execution record for `id` on `mid`; used by
    /// transfer fixtures whose bearer must exist for the commit-time
    /// quiesce-boundary check (F-23).
    fn register_execution(
        store: &SqliteStore,
        mid: MarkerId,
        id: ExecutionId,
        state: ExecutionState,
    ) {
        store
            .upsert_execution(&Execution {
                execution_id: id,
                marker_id: mid,
                participant_id: ParticipantId::new(),
                target_id: TargetId::new(),
                native_ref: None,
                native_invocation_ref: None,
                initiated_generation: 0,
                state,
                connectivity: ConnectivityState::Connected,
                current_grant_id: None,
                last_observed_at: None,
            })
            .unwrap();
    }

    fn set_execution_state(store: &SqliteStore, id: ExecutionId, state: ExecutionState) {
        let mut e = store.get_execution(id).unwrap().unwrap();
        e.state = state;
        store.upsert_execution(&e).unwrap();
    }

    #[test]
    fn execution_quiesce_boundary_reflects_state() {
        let (store, mid) = store_with_marker();
        let (exec_id, transfer) = transferring_fixture(&store, mid, ExecutionState::Running);
        let quiesce = |state_exec: ExecutionId| {
            call(
                &store,
                methods::method::EXECUTION_QUIESCE,
                serde_json::json!({
                    "execution_id": state_exec,
                    "transfer_id": transfer,
                    "deadline_ms": 30_000
                }),
            )
            .unwrap()
        };

        // In-flight states cannot confirm a safe boundary yet.
        assert_eq!(quiesce(exec_id)["boundary"]["kind"], "pending");
        set_execution_state(&store, exec_id, ExecutionState::Unknown);
        assert_eq!(quiesce(exec_id)["boundary"]["kind"], "unknown");
        set_execution_state(&store, exec_id, ExecutionState::Idle);
        let safe = quiesce(exec_id);
        assert_eq!(safe["boundary"]["kind"], "safe");
        assert!(
            safe["boundary"]["proof_ref"]
                .as_str()
                .unwrap()
                .starts_with("proof://quiesce/")
        );
        // A terminal bearer can no longer perform owner operations.
        set_execution_state(&store, exec_id, ExecutionState::Completed);
        assert_eq!(quiesce(exec_id)["boundary"]["kind"], "safe");
    }

    #[test]
    fn execution_quiesce_requires_active_transfer_and_bearer() {
        let (store, mid) = store_with_marker();
        let exec_id = ExecutionId::new();
        store
            .upsert_execution(&Execution {
                execution_id: exec_id,
                marker_id: mid,
                participant_id: ParticipantId::new(),
                target_id: TargetId::new(),
                native_ref: None,
                native_invocation_ref: None,
                initiated_generation: 0,
                state: ExecutionState::Idle,
                connectivity: ConnectivityState::Connected,
                current_grant_id: None,
                last_observed_at: None,
            })
            .unwrap();
        let quiesce = |transfer: TransferId, exec: ExecutionId| {
            call(
                &store,
                methods::method::EXECUTION_QUIESCE,
                serde_json::json!({
                    "execution_id": exec,
                    "transfer_id": transfer,
                    "deadline_ms": 30_000
                }),
            )
        };
        // No active transfer on the marker yet.
        assert!(quiesce(TransferId::new(), exec_id).is_err());

        let (bearer, transfer) = transferring_fixture(&store, mid, ExecutionState::Idle);
        // Stale/unknown transfer id is rejected.
        assert!(quiesce(TransferId::new(), bearer).is_err());
        // A non-bearer execution on the same marker cannot quiesce.
        assert!(quiesce(transfer, exec_id).is_err());
        // The bearer itself succeeds.
        assert_eq!(
            quiesce(transfer, bearer).unwrap()["boundary"]["kind"],
            "safe"
        );
    }

    #[test]
    fn execution_cancel_reports_observed_status() {
        let (store, mid) = store_with_marker();
        let exec_id = ExecutionId::new();
        store
            .upsert_execution(&Execution {
                execution_id: exec_id,
                marker_id: mid,
                participant_id: ParticipantId::new(),
                target_id: TargetId::new(),
                native_ref: None,
                native_invocation_ref: None,
                initiated_generation: 0,
                state: ExecutionState::Running,
                connectivity: ConnectivityState::Connected,
                current_grant_id: None,
                last_observed_at: None,
            })
            .unwrap();
        let cancel = || {
            call(
                &store,
                methods::method::EXECUTION_CANCEL,
                serde_json::json!({"execution_id": exec_id, "reason": "stop"}),
            )
            .unwrap()
        };

        // Running -> Cancelling, observation stays Pending until native
        // confirmation (the mock boundary never confirms on its own).
        let res = cancel();
        assert_eq!(res["observation"], "pending");
        assert_eq!(res["state"], "cancelling");
        assert_eq!(
            store.get_execution(exec_id).unwrap().unwrap().state,
            ExecutionState::Cancelling
        );
        // Re-request while Cancelling is an idempotent Pending.
        assert_eq!(cancel()["observation"], "pending");

        // Authoritative observation of cancellation reports Confirmed.
        set_execution_state(&store, exec_id, ExecutionState::Cancelled);
        let res = cancel();
        assert_eq!(res["observation"], "confirmed");
        assert_eq!(res["state"], "cancelled");

        // A terminal non-cancelled state cannot confirm cancellation.
        set_execution_state(&store, exec_id, ExecutionState::Completed);
        let res = cancel();
        assert_eq!(res["observation"], "unknown");
        assert_eq!(res["state"], "completed");

        // Unknown state is reported, never guessed.
        set_execution_state(&store, exec_id, ExecutionState::Unknown);
        let res = cancel();
        assert_eq!(res["observation"], "unknown");
        assert_eq!(res["state"], "unknown");

        // Pre-start states are not cancellable.
        set_execution_state(&store, exec_id, ExecutionState::Preparing);
        assert!(
            call(
                &store,
                methods::method::EXECUTION_CANCEL,
                serde_json::json!({"execution_id": exec_id, "reason": "stop"}),
            )
            .is_err()
        );
    }

    #[test]
    fn host_attach_assigns_and_fences_generations() {
        let (store, _mid) = store_with_marker();
        let tid = TargetId::new();
        let attach = |generation: u64, authority: &str, target: TargetId, host: &str| {
            call(
                &store,
                methods::method::HOST_ATTACH,
                serde_json::json!({"identity": {
                    "authority_id": authority,
                    "target_id": target,
                    "host_instance_id": host,
                    "connection_generation": generation,
                    "protocol_version": 1
                }}),
            )
        };

        // First attach assigns presented + 1.
        let res = attach(0, "auth-1", tid, "host-1").unwrap();
        assert_eq!(res["connection_generation"], 1);
        // Caught-up re-attach bumps again, fencing the previous connection.
        let res = attach(1, "auth-1", tid, "host-1").unwrap();
        assert_eq!(res["connection_generation"], 2);
        // A stale presented generation is rejected, not silently fenced.
        let stale = attach(1, "auth-1", tid, "host-1").unwrap_err();
        assert_eq!(stale.mace_code, Some(ErrorCode::StaleConnection));
        // A different authority cannot take over the recorded host instance.
        let foreign = attach(2, "auth-2", tid, "host-1").unwrap_err();
        assert_eq!(foreign.mace_code, Some(ErrorCode::IdentityMismatch));
        let foreign_target = attach(2, "auth-1", TargetId::new(), "host-1").unwrap_err();
        assert_eq!(foreign_target.mace_code, Some(ErrorCode::IdentityMismatch));
        // A different host instance has an independent generation space.
        let res = attach(0, "auth-1", tid, "host-2").unwrap();
        assert_eq!(res["connection_generation"], 1);
        // Unsupported protocol version is refused explicitly.
        let bad = call(
            &store,
            methods::method::HOST_ATTACH,
            serde_json::json!({"identity": {
                "authority_id": "auth-1",
                "target_id": tid,
                "host_instance_id": "host-3",
                "connection_generation": 0,
                "protocol_version": 99
            }}),
        )
        .unwrap_err();
        assert_eq!(bad.mace_code, Some(ErrorCode::ProtocolMismatch));
    }

    // ---------- M1-03 ownership / lease / fencing ----------

    struct FakeClock(std::sync::Mutex<(i64, u64)>);

    impl FakeClock {
        fn new() -> Self {
            Self(std::sync::Mutex::new((1_700_000_000, 0)))
        }
        fn advance_mono(&self, ms: u64) {
            self.0.lock().unwrap().1 += ms;
        }
        fn mono(&self) -> mace_core::time::MonoMillis {
            mace_core::time::MonoMillis(self.0.lock().unwrap().1)
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> Timestamp {
            Timestamp(self.0.lock().unwrap().0)
        }
        fn mono_now(&self) -> mace_core::time::MonoMillis {
            self.mono()
        }
    }

    fn marker_event_with_clock(
        store: &SqliteStore,
        mid: MarkerId,
        event: Value,
        clock: &dyn Clock,
    ) -> Result<Value, JsonRpcError> {
        dispatch_with_clock(
            store,
            &JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": event}),
            )
            .with_operation(OperationId::new()),
            clock,
        )
    }

    fn marker_get(store: &SqliteStore, mid: MarkerId) -> Marker {
        store.get_marker(mid).unwrap().unwrap()
    }

    fn submit_gen(
        store: &SqliteStore,
        mid: MarkerId,
        expected_generation: u64,
    ) -> Result<Value, JsonRpcError> {
        call(
            store,
            methods::method::DELIVERY_SUBMIT,
            serde_json::json!({"delivery": {
                "delivery_id": DeliveryId::new(),
                "marker_id": mid,
                "execution_id": ExecutionId::new(),
                "expected_generation": expected_generation,
                "address": {"kind": "marker"},
                "mode": "normal",
                "payload_ref": "test/task",
                "payload_digest": format!("sha256:{}", "0".repeat(64))
            }}),
        )
    }

    #[test]
    fn concurrent_ownership_acquire_has_single_winner() {
        let dir = std::env::temp_dir().join(format!("mace-test-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("authority.db");
        let mid;
        {
            let store = SqliteStore::open(&path).unwrap();
            let res = dispatch(
                &store,
                &JsonRpcRequest::new(
                    methods::method::ADMIN_MARKER_CREATE,
                    serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
                )
                .with_operation(OperationId::new()),
            )
            .unwrap();
            mid = serde_json::from_value(res["marker_id"].clone()).unwrap();
        }
        // Two independent connections race ownership acquisition; CAS on
        // (revision, generation) admits exactly one winner (INV-02/03).
        let bearer_a = ExecutionId::new();
        let bearer_b = ExecutionId::new();
        let mut handles = Vec::new();
        for bearer in [bearer_a, bearer_b, bearer_a, bearer_b] {
            let path = path.clone();
            handles.push(std::thread::spawn(move || {
                let store = SqliteStore::open(&path).unwrap();
                dispatch(
                    &store,
                    &JsonRpcRequest::new(
                        methods::method::ADMIN_MARKER_EVENT,
                        serde_json::json!({
                            "marker_id": mid,
                            "event": {"event": "ownership_acquired", "bearer_execution_id": bearer},
                        }),
                    )
                    .with_operation(OperationId::new()),
                )
                .is_ok()
            }));
        }
        let wins = handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|w| *w)
            .count();
        assert_eq!(wins, 1);
        let store = SqliteStore::open(&path).unwrap();
        let m = marker_get(&store, mid);
        assert_eq!(m.current_generation, 1);
        assert_eq!(m.status, MarkerStatus::Active);
        assert!(matches!(m.lease_state, LeaseState::Active { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn renew_keeps_generation_and_stale_epoch_is_rejected() {
        let (store, mid) = store_with_marker();
        let bearer_a = ExecutionId::new();
        let bearer_b = ExecutionId::new();
        let transfer = TransferId::new();
        let ev = |event: Value| {
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": event}),
            )
            .unwrap()
        };
        ev(serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": bearer_a}));
        register_execution(&store, mid, bearer_a, ExecutionState::Idle);
        // Ordinary renew boundary: term advances, generation does not, so
        // in-flight operations pinned to the epoch remain valid (TD 9.4).
        ev(serde_json::json!({"event": "ordinary_boundary", "renew_allowed": true}));
        let m = marker_get(&store, mid);
        assert_eq!(m.current_generation, 1);
        assert_eq!(m.term_seq, 2);
        submit_gen(&store, mid, 1).unwrap();

        // Transfer commit is a new epoch: old-epoch submits are fenced.
        ev(serde_json::json!({"event": "reevaluation_required"}));
        ev(serde_json::json!({
            "event": "transfer_selected",
            "transfer_id": transfer,
            "candidate": bearer_b,
        }));
        call(
            &store,
            methods::method::ADMIN_MARKER_COMMIT,
            serde_json::json!({
                "marker_id": mid,
                "transfer_id": transfer,
                "new_bearer": bearer_b,
            }),
        )
        .unwrap();
        let m = marker_get(&store, mid);
        assert_eq!(m.current_generation, 2);
        // The new epoch took a fresh lease; the old one is gone.
        assert!(matches!(m.lease_state, LeaseState::Active { .. }));
        let err = submit_gen(&store, mid, 1).unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::StaleGeneration));
        submit_gen(&store, mid, 2).unwrap();
    }

    #[test]
    fn lease_expiry_fences_until_explicit_reacquire() {
        let clock = FakeClock::new();
        let store = SqliteStore::in_memory().unwrap();
        let res = dispatch_with_clock(
            &store,
            &JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_CREATE,
                serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
            )
            .with_operation(OperationId::new()),
            &clock,
        )
        .unwrap();
        let mid: MarkerId = serde_json::from_value(res["marker_id"].clone()).unwrap();
        let bearer = ExecutionId::new();
        marker_event_with_clock(
            &store,
            mid,
            serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": bearer}),
            &clock,
        )
        .unwrap();
        let m = marker_get(&store, mid);
        assert!(matches!(m.lease_state, LeaseState::Active { .. }));
        let generation = m.current_generation;

        // Renew at t=30s extends the deadline to t=90s; generation unchanged.
        clock.advance_mono(30_000);
        let exp = renew_marker_lease(&store, mid, &clock).unwrap();
        assert_eq!(exp, mace_core::time::MonoMillis(90_000));
        assert_eq!(marker_get(&store, mid).current_generation, generation);

        // Past the deadline the lease is fenced by explicit revalidation.
        clock.advance_mono(65_000); // t=95s
        assert_eq!(revalidate_marker_leases(&store, &clock).unwrap(), 1);
        assert_eq!(marker_get(&store, mid).lease_state, LeaseState::Fenced);
        // Bearer operations are refused while fenced; renew is impossible.
        assert!(matches!(
            marker_event_with_clock(
                &store,
                mid,
                serde_json::json!({"event": "ordinary_boundary", "renew_allowed": true}),
                &clock,
            ),
            Err(e) if e.mace_code == Some(ErrorCode::PreconditionFailed)
        ));
        assert!(matches!(
            renew_marker_lease(&store, mid, &clock),
            Err(StoreError::ConstraintViolation(_))
        ));

        // Explicit re-acquire restores operations without a new epoch.
        acquire_marker_lease(&store, mid, &clock).unwrap();
        let m = marker_get(&store, mid);
        assert!(matches!(m.lease_state, LeaseState::Active { .. }));
        assert_eq!(m.current_generation, generation);
        marker_event_with_clock(
            &store,
            mid,
            serde_json::json!({"event": "ordinary_boundary", "renew_allowed": true}),
            &clock,
        )
        .unwrap();
    }

    #[test]
    fn authority_restart_revalidates_expired_lease() {
        let dir = std::env::temp_dir().join(format!("mace-test-lease-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("authority.db");
        let mid;
        {
            let clock = FakeClock::new(); // mono starts at 0
            let store = SqliteStore::open(&path).unwrap();
            let res = dispatch_with_clock(
                &store,
                &JsonRpcRequest::new(
                    methods::method::ADMIN_MARKER_CREATE,
                    serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
                )
                .with_operation(OperationId::new()),
                &clock,
            )
            .unwrap();
            mid = serde_json::from_value(res["marker_id"].clone()).unwrap();
            let bearer = ExecutionId::new();
            marker_event_with_clock(
                &store,
                mid,
                serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": bearer}),
                &clock,
            )
            .unwrap();
        }
        // Restart: reopen and revalidate. At t=30s the lease is still live.
        let clock = FakeClock::new();
        clock.advance_mono(30_000);
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(revalidate_marker_leases(&store, &clock).unwrap(), 0);
        assert!(matches!(
            marker_get(&store, mid).lease_state,
            LeaseState::Active { .. }
        ));
        // At t=61s the deadline elapsed while down: fenced on revalidation.
        clock.advance_mono(31_000);
        assert_eq!(revalidate_marker_leases(&store, &clock).unwrap(), 1);
        assert_eq!(marker_get(&store, mid).lease_state, LeaseState::Fenced);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_db_restore_fails_closed_on_stale_epoch() {
        let dir = std::env::temp_dir().join(format!("mace-test-restore-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("authority.db");
        let mid;
        {
            let store = SqliteStore::open(&path).unwrap();
            let res = dispatch(
                &store,
                &JsonRpcRequest::new(
                    methods::method::ADMIN_MARKER_CREATE,
                    serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
                )
                .with_operation(OperationId::new()),
            )
            .unwrap();
            mid = serde_json::from_value(res["marker_id"].clone()).unwrap();
            let bearer = ExecutionId::new();
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({
                    "marker_id": mid,
                    "event": {"event": "ownership_acquired", "bearer_execution_id": bearer},
                }),
            )
            .unwrap();
            register_execution(&store, mid, bearer, ExecutionState::Idle);
            submit_gen(&store, mid, 1).unwrap();
        }
        // Snapshot the gen-1 database (WAL sidecars included), then move to
        // gen 2 via a committed transfer.
        for suffix in ["", "-wal", "-shm"] {
            let src = dir.join(format!("authority.db{suffix}"));
            if src.exists() {
                std::fs::copy(&src, dir.join(format!("snapshot.db{suffix}"))).unwrap();
            }
        }
        {
            let store = SqliteStore::open(&path).unwrap();
            let transfer = TransferId::new();
            let bearer_b = ExecutionId::new();
            for event in [
                serde_json::json!({"event": "reevaluation_required"}),
                serde_json::json!({
                    "event": "transfer_selected",
                    "transfer_id": transfer,
                    "candidate": bearer_b,
                }),
            ] {
                call(
                    &store,
                    methods::method::ADMIN_MARKER_EVENT,
                    serde_json::json!({"marker_id": mid, "event": event}),
                )
                .unwrap();
            }
            call(
                &store,
                methods::method::ADMIN_MARKER_COMMIT,
                serde_json::json!({
                    "marker_id": mid,
                    "transfer_id": transfer,
                    "new_bearer": bearer_b,
                }),
            )
            .unwrap();
            assert_eq!(marker_get(&store, mid).current_generation, 2);
        }
        // Restore the older database: generation rolls back to 1. Operations
        // pinned to the lost epoch fail closed; the restored state stays
        // self-consistent and explicit recovery (reconcile + re-acquire) is
        // required before gen-2 work may resume (TD 9.4/15).
        for suffix in ["", "-wal", "-shm"] {
            let dst = dir.join(format!("authority.db{suffix}"));
            let _ = std::fs::remove_file(&dst);
            let snap = dir.join(format!("snapshot.db{suffix}"));
            if snap.exists() {
                std::fs::copy(&snap, &dst).unwrap();
            }
        }
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(marker_get(&store, mid).current_generation, 1);
        let err = submit_gen(&store, mid, 2).unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::StaleGeneration));
        submit_gen(&store, mid, 1).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn journaled_submit_params(marker_id: MarkerId, pid: &str) -> Value {
        serde_json::json!({"delivery": {
            "delivery_id": DeliveryId::new(),
            "marker_id": marker_id,
            "execution_id": ExecutionId::new(),
            "expected_generation": 0,
            "address": {"kind": "participant", "participant_id": pid},
            "mode": "normal",
            "payload_ref": "test/task",
            "payload_digest": format!("sha256:{}", "0".repeat(64))
        }})
    }

    #[test]
    fn operation_receipt_replays_completed_result() {
        let (store, mid) = store_with_marker();
        let pid = ParticipantId::new().to_string();
        let op = OperationId::new();
        let params = journaled_submit_params(mid, &pid);
        let req = || {
            JsonRpcRequest::new(methods::method::DELIVERY_SUBMIT, params.clone()).with_operation(op)
        };
        let first = dispatch(&store, &req()).unwrap();
        let second = dispatch(&store, &req()).unwrap();
        assert_eq!(first, second);
        assert_eq!(store.list_deliveries(Some(mid)).unwrap().len(), 1);
    }

    #[test]
    fn operation_receipt_rejects_conflicting_replay() {
        let (store, mid) = store_with_marker();
        let pid = ParticipantId::new().to_string();
        let op = OperationId::new();
        let params = journaled_submit_params(mid, &pid);
        dispatch(
            &store,
            &JsonRpcRequest::new(methods::method::DELIVERY_SUBMIT, params.clone())
                .with_operation(op),
        )
        .unwrap();
        let mut tampered = params.clone();
        tampered["delivery"]["payload_ref"] = Value::from("test/other");
        let err = dispatch(
            &store,
            &JsonRpcRequest::new(methods::method::DELIVERY_SUBMIT, tampered).with_operation(op),
        )
        .unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::PreconditionFailed));
        assert_eq!(store.list_deliveries(Some(mid)).unwrap().len(), 1);
    }

    #[test]
    fn operation_receipt_in_flight_reports_state_unknown() {
        let (store, mid) = store_with_marker();
        let pid = ParticipantId::new().to_string();
        let op = OperationId::new();
        let params = journaled_submit_params(mid, &pid);
        // Simulate a crash after the receipt was recorded but before the
        // operation finished: the retry must fail safe, never re-execute.
        store
            .record_operation_receipt(
                op,
                methods::method::DELIVERY_SUBMIT,
                &params_digest(&params),
                "2024-01-01T00:00:00Z",
            )
            .unwrap();
        let err = dispatch(
            &store,
            &JsonRpcRequest::new(methods::method::DELIVERY_SUBMIT, params).with_operation(op),
        )
        .unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::StateUnknown));
        assert!(store.list_deliveries(Some(mid)).unwrap().is_empty());
    }

    #[test]
    fn operation_receipt_error_allows_retry() {
        let (store, mid) = store_with_marker();
        let pid = ParticipantId::new().to_string();
        let op = OperationId::new();
        let bad = JsonRpcRequest::new(
            methods::method::DELIVERY_TRANSITION,
            serde_json::json!({"delivery_id": DeliveryId::new()}),
        )
        .with_operation(op);
        assert!(dispatch(&store, &bad).is_err());
        // A clean handler error aborts the receipt, so a later request may
        // reuse the operation id once the cause is fixed.
        assert!(store.operation_receipt(op).unwrap().is_none());
        let params = journaled_submit_params(mid, &pid);
        dispatch(
            &store,
            &JsonRpcRequest::new(methods::method::DELIVERY_SUBMIT, params).with_operation(op),
        )
        .unwrap();
    }

    #[test]
    fn journaled_methods_require_operation_id() {
        let store = SqliteStore::in_memory().unwrap();
        for method in [
            methods::method::DELIVERY_SUBMIT,
            methods::method::ADMIN_MARKER_EVENT,
            methods::method::ADMIN_MARKER_ADVISE,
            methods::method::EVIDENCE_RECORD,
            methods::method::HOST_ATTACH,
            methods::method::EVENTS_ACK,
            methods::method::ADMIN_PARTICIPANT_REGISTER,
        ] {
            let err = dispatch(&store, &JsonRpcRequest::new(method, Value::Null)).unwrap_err();
            assert_eq!(
                err.mace_code,
                Some(ErrorCode::InvalidRequest),
                "{method} must require operation_id"
            );
        }

        // Read-only surfaces still accept requests without operation_id.
        dispatch(
            &store,
            &JsonRpcRequest::new(methods::method::ADMIN_MARKER_LIST, serde_json::json!({})),
        )
        .unwrap();
        dispatch(
            &store,
            &JsonRpcRequest::new(methods::method::HOST_STATUS, Value::Null),
        )
        .unwrap();
    }

    #[test]
    fn marker_event_operation_receipt_dedups_ordinary_boundary() {
        let (store, mid) = store_with_marker();
        let bearer = ExecutionId::new();
        dispatch(
            &store,
            &JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": {
                    "event": "ownership_acquired",
                    "bearer_execution_id": bearer
                }}),
            )
            .with_operation(OperationId::new()),
        )
        .unwrap();

        let op = OperationId::new();
        let req = || {
            JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": {
                    "event": "ordinary_boundary",
                    "renew_allowed": true
                }}),
            )
            .with_operation(op)
        };
        let first = dispatch(&store, &req()).unwrap();
        let second = dispatch(&store, &req()).unwrap();
        assert_eq!(first, second);
        assert_eq!(marker_get(&store, mid).term_seq, 2);
    }

    fn store_with_evidence_marker() -> (SqliteStore, MarkerId) {
        let store = SqliteStore::in_memory().unwrap();
        let res = dispatch(
            &store,
            &JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_CREATE,
                serde_json::json!({"marker": {
                    "objective_anchor": {
                        "source_kind": "git",
                        "source_ref": "repo",
                        "revision": "rev-1",
                        "content_digest": format!("sha256:{}", "0".repeat(64)),
                        "acceptance_refs": ["ac:1", "ac:2"]
                    },
                    "policy_ref": "test",
                    "budget": null,
                    "verification_policy": {
                        "max_consecutive_failures": 2,
                        "verifiers": [
                            {"acceptance_ref": "ac:1", "verifier_id": "verifier-1"},
                            {"acceptance_ref": "ac:2", "verifier_id": "verifier-1"}
                        ]
                    }
                }}),
            )
            .with_operation(OperationId::new()),
        )
        .unwrap();
        let marker_id: MarkerId = serde_json::from_value(res["marker_id"].clone()).unwrap();
        (store, marker_id)
    }

    fn evidence_params(
        marker_id: MarkerId,
        acceptance_ref: &str,
        run: &str,
        outcome: &str,
    ) -> Value {
        serde_json::json!({"evidence": {
            "evidence_id": EvidenceId::new(),
            "marker_id": marker_id,
            "objective_revision": "rev-1",
            "acceptance_ref": acceptance_ref,
            "verification_run_id": run,
            "verifier_id": "verifier-1",
            "outcome": outcome,
            "summary_ref": "summary",
            "verified_at": "2024-01-01T00:00:00Z"
        }})
    }

    #[test]
    fn evidence_record_validates_and_replays() {
        let (store, mid) = store_with_evidence_marker();
        let params = evidence_params(mid, "ac:1", "run-1", "pass");
        let res = call(&store, methods::method::EVIDENCE_RECORD, params.clone()).unwrap();
        assert_eq!(res["replayed"], false);
        let res = call(&store, methods::method::EVIDENCE_RECORD, params).unwrap();
        assert_eq!(res["replayed"], true);

        // Same run id with a fresh evidence id is a different record: the run
        // uniqueness rule rejects it rather than replaying.
        let res = call(
            &store,
            methods::method::EVIDENCE_RECORD,
            evidence_params(mid, "ac:1", "run-1", "pass"),
        );
        assert!(res.is_err());

        // Unregistered verifier is refused before persistence.
        let mut bad = evidence_params(mid, "ac:1", "run-2", "pass");
        bad["evidence"]["verifier_id"] = Value::from("verifier-9");
        let err = call(&store, methods::method::EVIDENCE_RECORD, bad).unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::PermissionDenied));

        // Stale objective revision is refused.
        let mut stale = evidence_params(mid, "ac:1", "run-3", "pass");
        stale["evidence"]["objective_revision"] = Value::from("rev-0");
        let err = call(&store, methods::method::EVIDENCE_RECORD, stale).unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::InvalidArgument));
    }

    #[test]
    fn finish_verified_requires_current_pass_evidence() {
        let (store, mid) = store_with_evidence_marker();
        let bearer = ExecutionId::new();
        let ev = |event: Value| {
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": event}),
            )
        };
        ev(serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": bearer}))
            .unwrap();
        ev(serde_json::json!({"event": "reevaluation_required"})).unwrap();

        // No evidence yet: FinishVerified must not close the marker.
        let err = ev(serde_json::json!({"event": "finish_verified"})).unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::PreconditionFailed));
        assert_eq!(marker_get(&store, mid).status, MarkerStatus::Evaluating);

        for (i, ac) in ["ac:1", "ac:2"].iter().enumerate() {
            call(
                &store,
                methods::method::EVIDENCE_RECORD,
                evidence_params(mid, ac, &format!("run-{i}"), "pass"),
            )
            .unwrap();
        }
        ev(serde_json::json!({"event": "finish_verified"})).unwrap();
        assert_eq!(marker_get(&store, mid).status, MarkerStatus::Closed);
    }

    fn evaluate_call(store: &SqliteStore, mid: MarkerId, forced: bool) -> Value {
        dispatch(
            store,
            &JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_EVALUATE,
                serde_json::json!({"marker_id": mid, "forced_reevaluation": forced}),
            ),
        )
        .unwrap()
    }

    #[test]
    fn marker_evaluate_reports_mandatory_decision() {
        let (store, mid) = store_with_evidence_marker();

        // Unowned marker: no safe basis -> insufficient_basis evaluation.
        let res = evaluate_call(&store, mid, false);
        assert_eq!(res["decision"], "evaluate");
        assert_eq!(res["reason"], "insufficient_basis");

        // Active at an ordinary boundary with no pending input -> renew.
        let bearer = ExecutionId::new();
        call(
            &store,
            methods::method::ADMIN_MARKER_EVENT,
            serde_json::json!({"marker_id": mid, "event": {
                "event": "ownership_acquired",
                "bearer_execution_id": bearer
            }}),
        )
        .unwrap();
        let res = evaluate_call(&store, mid, false);
        assert_eq!(res["decision"], "renew");
        assert_eq!(res["reason"], "ordinary_boundary");

        // Caller-asserted forced reevaluation wins over ordinary renew.
        let res = evaluate_call(&store, mid, true);
        assert_eq!(res["decision"], "evaluate");
        assert_eq!(res["reason"], "forced_reevaluation");

        // Executable unprocessed input is delivered before any renew.
        let generation = marker_get(&store, mid).current_generation;
        submit_gen(&store, mid, generation).unwrap();
        let res = evaluate_call(&store, mid, false);
        assert_eq!(res["decision"], "deliver");
        assert_eq!(res["reason"], "executable_input");
    }

    #[test]
    fn marker_evaluate_flags_verification_failure_threshold() {
        let (store, mid) = store_with_evidence_marker();
        let bearer = ExecutionId::new();
        call(
            &store,
            methods::method::ADMIN_MARKER_EVENT,
            serde_json::json!({"marker_id": mid, "event": {
                "event": "ownership_acquired",
                "bearer_execution_id": bearer
            }}),
        )
        .unwrap();

        // Two consecutive failures on the same acceptance ref reach the
        // policy cap (failure counting is scoped per acceptance ref).
        for i in 0..2 {
            call(
                &store,
                methods::method::EVIDENCE_RECORD,
                evidence_params(mid, "ac:1", &format!("fail-{i}"), "fail"),
            )
            .unwrap();
        }
        let res = evaluate_call(&store, mid, false);
        assert_eq!(res["decision"], "evaluate");
        assert_eq!(res["reason"], "forced_reevaluation");
    }

    #[test]
    fn marker_advise_reports_fallback_without_runner() {
        let (store, mid) = store_with_evidence_marker();
        let bearer = ExecutionId::new();
        let ev = |event: Value| {
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": event}),
            )
        };
        ev(serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": bearer}))
            .unwrap();
        ev(serde_json::json!({"event": "reevaluation_required"})).unwrap();
        assert_eq!(marker_get(&store, mid).status, MarkerStatus::Evaluating);

        // No advisory runner configured: the deterministic mandatory policy
        // answers instead of erroring (TD 10.9 fallback).
        let res = dispatch(
            &store,
            &JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_ADVISE,
                serde_json::json!({"marker_id": mid, "trigger": "undecidable"}),
            )
            .with_operation(OperationId::new()),
        )
        .unwrap();
        assert_eq!(res["outcome"], "fallback");
        assert_eq!(res["decision"], "block");
        assert_eq!(res["fallback_reason"], "advisory_isolation_unsupported");

        // Advisory on a non-Evaluating marker is a precondition failure.
        ev(serde_json::json!({"event": "no_safe_transition"})).unwrap();
        let err = dispatch(
            &store,
            &JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_ADVISE,
                serde_json::json!({"marker_id": mid, "trigger": "undecidable"}),
            )
            .with_operation(OperationId::new()),
        )
        .unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::PreconditionFailed));
    }

    /// Drives a marker to `Evaluating` with a bearer (same shape as
    /// `marker_advise_reports_fallback_without_runner`).
    fn evaluating_marker(store: &SqliteStore, mid: MarkerId) {
        call(
            store,
            methods::method::ADMIN_MARKER_EVENT,
            serde_json::json!({"marker_id": mid, "event": {
                "event": "ownership_acquired",
                "bearer_execution_id": ExecutionId::new()
            }}),
        )
        .unwrap();
        call(
            store,
            methods::method::ADMIN_MARKER_EVENT,
            serde_json::json!({"marker_id": mid, "event": {"event": "reevaluation_required"}}),
        )
        .unwrap();
        assert_eq!(marker_get(store, mid).status, MarkerStatus::Evaluating);
    }

    #[test]
    fn marker_advise_apply_commits_fallback_event() {
        let (store, mid) = store_with_evidence_marker();
        evaluating_marker(&store, mid);

        // No runner: the deterministic fallback (block) is committed
        // through the same CAS path as admin.marker.event.
        let res = dispatch(
            &store,
            &JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_ADVISE,
                serde_json::json!({"marker_id": mid, "trigger": "undecidable", "apply": true}),
            )
            .with_operation(OperationId::new()),
        )
        .unwrap();
        assert_eq!(res["outcome"], "fallback");
        assert_eq!(res["decision"], "block");
        assert_eq!(res["applied"], true);
        assert_eq!(marker_get(&store, mid).status, MarkerStatus::Blocked);

        // Without apply the same cycle stays read-only.
        let (store, mid) = store_with_evidence_marker();
        evaluating_marker(&store, mid);
        let res = dispatch(
            &store,
            &JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_ADVISE,
                serde_json::json!({"marker_id": mid, "trigger": "undecidable"}),
            )
            .with_operation(OperationId::new()),
        )
        .unwrap();
        assert_eq!(res["applied"], false);
        assert_eq!(marker_get(&store, mid).status, MarkerStatus::Evaluating);
    }

    /// Advisory runner that echoes the request correlation ids and
    /// proposes `renew` (always allowed while the renew budget holds).
    struct RenewRunner {
        calls: std::sync::Mutex<u32>,
    }

    impl RenewRunner {
        fn new() -> Self {
            Self {
                calls: std::sync::Mutex::new(0),
            }
        }
    }

    impl crate::advisory::AdvisoryRunner for RenewRunner {
        fn isolation(&self) -> crate::advisory::AdvisoryIsolation {
            crate::advisory::AdvisoryIsolation::EnforcedReadOnly
        }
        fn advise(&self, payload: &Value, _deadline: Duration) -> crate::advisory::AdvisoryAttempt {
            *self.calls.lock().unwrap() += 1;
            let req = &payload["request"];
            crate::advisory::AdvisoryAttempt::Responded(serde_json::json!({
                "request_id": req["request_id"],
                "marker_id": req["marker_id"],
                "generation": req["generation"],
                "term_id": req["term_id"],
                "decision": "renew",
                "reason": "advisor renews the term",
            }))
        }
    }

    #[test]
    fn marker_advise_apply_commits_proposed_renew() {
        let (store, mid) = store_with_evidence_marker();
        evaluating_marker(&store, mid);
        let before = marker_get(&store, mid);
        let terms_before = store.list_terms(mid).unwrap().len();

        let res = dispatch_with_advisory(
            &store,
            &JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_ADVISE,
                serde_json::json!({"marker_id": mid, "trigger": "undecidable", "apply": true}),
            )
            .with_operation(OperationId::new()),
            system_clock(),
            Some(&RenewRunner::new()),
        )
        .unwrap();
        assert_eq!(res["outcome"], "proposed");
        assert_eq!(res["decision"], "renew");
        assert_eq!(res["applied"], true);

        let after = marker_get(&store, mid);
        assert_eq!(after.status, MarkerStatus::Active);
        // The renewed term is a fresh row: the echoed term_id was only
        // correlation data and must not be reused.
        assert_ne!(after.current_term_id, before.current_term_id);
        assert_eq!(store.list_terms(mid).unwrap().len(), terms_before + 1);
    }

    fn advise_request(
        marker_id: MarkerId,
        operation_id: OperationId,
        apply: bool,
    ) -> JsonRpcRequest {
        JsonRpcRequest::new(
            methods::method::ADMIN_MARKER_ADVISE,
            serde_json::json!({
                "marker_id": marker_id,
                "trigger": "undecidable",
                "apply": apply,
            }),
        )
        .with_operation(operation_id)
    }

    #[test]
    fn marker_advise_operation_receipt_replays_without_second_run() {
        let (store, mid) = store_with_evidence_marker();
        evaluating_marker(&store, mid);
        let runner = RenewRunner::new();
        let op = OperationId::new();
        let req = || advise_request(mid, op, false);

        let first = dispatch_with_advisory(&store, &req(), system_clock(), Some(&runner)).unwrap();
        let second = dispatch_with_advisory(&store, &req(), system_clock(), Some(&runner)).unwrap();
        assert_eq!(first, second);
        assert_eq!(*runner.calls.lock().unwrap(), 1);
        assert_eq!(marker_get(&store, mid).status, MarkerStatus::Evaluating);
    }

    #[test]
    fn marker_advise_apply_operation_receipt_replays_committed_result() {
        let (store, mid) = store_with_evidence_marker();
        evaluating_marker(&store, mid);
        let runner = RenewRunner::new();
        let op = OperationId::new();
        let req = || advise_request(mid, op, true);

        let first = dispatch_with_advisory(&store, &req(), system_clock(), Some(&runner)).unwrap();
        let second = dispatch_with_advisory(&store, &req(), system_clock(), Some(&runner)).unwrap();
        assert_eq!(first, second);
        assert_eq!(first["applied"], true);
        assert_eq!(*runner.calls.lock().unwrap(), 1);
        assert_eq!(marker_get(&store, mid).status, MarkerStatus::Active);
    }

    /// Scripted advisory runner for `advisory.request` tests.
    struct AdvisoryWireRunner {
        isolation: crate::advisory::AdvisoryIsolation,
        attempts: std::sync::Mutex<std::collections::VecDeque<crate::advisory::AdvisoryAttempt>>,
        calls: std::sync::Mutex<u32>,
    }

    impl AdvisoryWireRunner {
        fn new(
            isolation: crate::advisory::AdvisoryIsolation,
            attempts: Vec<crate::advisory::AdvisoryAttempt>,
        ) -> Self {
            Self {
                isolation,
                attempts: std::sync::Mutex::new(attempts.into()),
                calls: std::sync::Mutex::new(0),
            }
        }
    }

    impl crate::advisory::AdvisoryRunner for AdvisoryWireRunner {
        fn isolation(&self) -> crate::advisory::AdvisoryIsolation {
            self.isolation
        }
        fn advise(
            &self,
            _payload: &Value,
            _deadline: Duration,
        ) -> crate::advisory::AdvisoryAttempt {
            *self.calls.lock().unwrap() += 1;
            self.attempts
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(crate::advisory::AdvisoryAttempt::Unavailable)
        }
    }

    fn advisory_wire_call(
        store: &SqliteStore,
        runner: Option<&dyn crate::advisory::AdvisoryRunner>,
        params: Value,
        operation_id: Option<OperationId>,
    ) -> Result<Value, JsonRpcError> {
        let req = JsonRpcRequest::new(methods::method::ADVISORY_REQUEST, params);
        let req = match operation_id {
            Some(op) => req.with_operation(op),
            None => req.with_operation(OperationId::new()),
        };
        dispatch_with_advisory(store, &req, system_clock(), runner)
    }

    fn advisory_wire_params(request_id: OperationId) -> Value {
        serde_json::json!({
            "request_id": request_id,
            "kind": "wait_condition",
            "profile_ref": "profile:readonly",
            "payload": {"question": "is review done?"}
        })
    }

    #[test]
    fn advisory_request_accepted_emits_correlated_event_once() {
        let store = SqliteStore::in_memory().unwrap();
        let request_id = OperationId::new();
        let runner = AdvisoryWireRunner::new(
            crate::advisory::AdvisoryIsolation::EnforcedReadOnly,
            vec![crate::advisory::AdvisoryAttempt::Responded(
                serde_json::json!({"answer": 42}),
            )],
        );
        let params = advisory_wire_params(request_id);
        let op = OperationId::new();

        let res = advisory_wire_call(&store, Some(&runner), params.clone(), Some(op)).unwrap();
        assert_eq!(res["request_id"].as_str().unwrap(), request_id.to_string());
        assert_eq!(res["acceptance"]["kind"], "accepted");

        // Journaled replay returns the recorded result: no second runner
        // call and no duplicate event (TD 12.3 / TD 13).
        let replay = advisory_wire_call(&store, Some(&runner), params, Some(op)).unwrap();
        assert_eq!(replay, res);
        assert_eq!(*runner.calls.lock().unwrap(), 1);

        let streams = store.list_streams().unwrap();
        assert_eq!(streams.len(), 1);
        let (stream_id, kind, latest) = &streams[0];
        assert_eq!(kind, "host_management");
        assert_eq!(*latest, 1);
        let events = store.read_events(*stream_id, 0, 10).unwrap();
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(event.kind, "advisory.response");
        assert_eq!(event.seq, 1);
        assert_eq!(event.execution_id, None);
        event.validate_shape().unwrap();
        let payload = event.payload.as_ref().unwrap();
        assert_eq!(
            payload["request_id"].as_str().unwrap(),
            request_id.to_string()
        );
        assert_eq!(payload["kind"], "wait_condition");
        assert_eq!(payload["status"], "responded");
        assert_eq!(payload["response"]["answer"], 42);
        assert!(payload.get("payload_digest").is_none());
        assert!(
            event
                .payload_digest
                .as_deref()
                .unwrap()
                .starts_with("sha256:")
        );
    }

    #[test]
    fn advisory_request_rejected_without_usable_runner() {
        let store = SqliteStore::in_memory().unwrap();
        let request_id = OperationId::new();

        // No runner configured: fail-closed rejection, no event produced.
        let res = advisory_wire_call(&store, None, advisory_wire_params(request_id), None).unwrap();
        assert_eq!(res["acceptance"]["kind"], "rejected");
        assert_eq!(
            res["acceptance"]["reason"],
            "advisory_isolation_unsupported"
        );
        assert!(store.list_streams().unwrap().is_empty());

        // Unsupported isolation is equally unusable and never invoked.
        let runner =
            AdvisoryWireRunner::new(crate::advisory::AdvisoryIsolation::Unsupported, vec![]);
        let res = advisory_wire_call(
            &store,
            Some(&runner),
            advisory_wire_params(OperationId::new()),
            None,
        )
        .unwrap();
        assert_eq!(res["acceptance"]["kind"], "rejected");
        assert_eq!(*runner.calls.lock().unwrap(), 0);
        assert!(store.list_streams().unwrap().is_empty());

        // Empty selectors are rejected before any runner call.
        let res = advisory_wire_call(
            &store,
            Some(&runner),
            serde_json::json!({
                "request_id": OperationId::new(),
                "kind": "  ",
                "profile_ref": "profile:readonly"
            }),
            None,
        )
        .unwrap();
        assert_eq!(res["acceptance"]["kind"], "rejected");
        assert_eq!(res["acceptance"]["reason"], "invalid_advisory_request");
    }

    #[test]
    fn advisory_request_attempt_outcomes_become_events() {
        let store = SqliteStore::in_memory().unwrap();
        let runner = AdvisoryWireRunner::new(
            crate::advisory::AdvisoryIsolation::EnforcedReadOnly,
            vec![
                crate::advisory::AdvisoryAttempt::Timeout,
                crate::advisory::AdvisoryAttempt::Unavailable,
            ],
        );
        for _ in 0..2 {
            let res = advisory_wire_call(
                &store,
                Some(&runner),
                advisory_wire_params(OperationId::new()),
                None,
            )
            .unwrap();
            assert_eq!(res["acceptance"]["kind"], "accepted");
        }
        assert_eq!(*runner.calls.lock().unwrap(), 2);

        let streams = store.list_streams().unwrap();
        assert_eq!(streams.len(), 1);
        let events = store.read_events(streams[0].0, 0, 10).unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].payload.as_ref().unwrap()["status"], "timeout");
        assert_eq!(events[1].payload.as_ref().unwrap()["status"], "unavailable");
        assert_eq!(events[0].seq, 1);
        assert_eq!(events[1].seq, 2);
    }

    fn register_target(store: &SqliteStore) -> TargetId {
        let tid = TargetId::new();
        store
            .upsert_target(&Target {
                target_id: tid,
                identity_fingerprint: "fp".into(),
                transport_config: serde_json::json!({}),
                capability_profile_ref: "cap/target".into(),
            })
            .unwrap();
        tid
    }

    /// TD 16/INV-09: artifact.verify proves same-target reachability and
    /// fails closed on cross-target or not-yet-verifiable schemes; an
    /// unregistered target is rejected outright (F-17).
    #[test]
    fn artifact_verify_same_target_scope() {
        let (store, _mid) = store_with_marker();
        let tid = register_target(&store);
        let other = TargetId::new();

        // Unknown target is rejected.
        let err = call(
            &store,
            methods::method::ARTIFACT_VERIFY,
            serde_json::json!({
                "target_id": TargetId::new(),
                "workspace_ref": "ws:/repo",
                "required_artifacts": []
            }),
        )
        .unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::InvalidArgument));

        let res = call(
            &store,
            methods::method::ARTIFACT_VERIFY,
            serde_json::json!({
                "target_id": tid,
                "workspace_ref": "ws:/repo",
                "required_artifacts": [
                    {"reference": "artifact://src/main.rs", "digest": format!("sha256:{}", "0".repeat(64))},
                    {"reference": format!("host_local://{tid}/src/lib.rs")},
                    {"reference": format!("host_local://{other}/src/secret.rs")},
                    {"reference": "git_ref://repo/abc123/src/x.rs"},
                    {"reference": "shared_uri://nas/blob/1"},
                    {"reference": "src/relative/path.txt"},
                    {"reference": "   "}
                ]
            }),
        )
        .unwrap();
        let results = res["results"].as_array().unwrap();
        assert_eq!(results.len(), 7);
        let reachable: Vec<bool> = results
            .iter()
            .map(|r| r["reachable"].as_bool().unwrap())
            .collect();
        assert_eq!(
            reachable,
            vec![true, true, false, false, false, true, false]
        );
        // Every result carries the verification proof ref; content digest
        // verification is not claimed at this boundary.
        for r in results {
            assert!(
                r["proof_ref"]
                    .as_str()
                    .unwrap()
                    .starts_with("proof://artifact.verify/")
            );
            assert!(r.get("digest_verified").is_none());
        }
        assert_eq!(res["target_id"].as_str().unwrap(), tid.to_string());
    }

    fn submit_mode(
        store: &SqliteStore,
        marker_id: MarkerId,
        mode: &str,
        expected_generation: u64,
    ) -> DeliveryId {
        let req = JsonRpcRequest::new(
            methods::method::DELIVERY_SUBMIT,
            serde_json::json!({"delivery": {
                "delivery_id": DeliveryId::new(),
                "marker_id": marker_id,
                "execution_id": ExecutionId::new(),
                "expected_generation": expected_generation,
                "address": {"kind": "marker"},
                "mode": mode,
                "payload_ref": "test/task",
                "payload_digest": format!("sha256:{}", "0".repeat(64))
            }}),
        )
        .with_operation(OperationId::new());
        let res = dispatch(store, &req).unwrap();
        serde_json::from_value(res["delivery_id"].clone()).unwrap()
    }

    fn await_marker(
        store: &SqliteStore,
        marker_id: MarkerId,
        timeout_ms: u64,
        exclude: &[DeliveryId],
    ) -> Value {
        call(
            store,
            methods::method::DELIVERY_AWAIT,
            serde_json::json!({
                "marker_id": marker_id,
                "timeout_ms": timeout_ms,
                "exclude_delivery_ids": exclude
            }),
        )
        .unwrap()
    }

    /// TD 8.2/15: normal deliveries are held from Transferring until
    /// activation confirms; activation-mode deliveries still surface, and
    /// a held delivery pinned to the old epoch never reaches the new
    /// bearer (INV-03).
    #[test]
    fn normal_delivery_held_until_activation_and_epoch_fenced() {
        let (store, mid) = store_with_marker();
        let (bearer_a, transfer) = transferring_fixture(&store, mid, ExecutionState::Idle);
        let _ = bearer_a;
        let generation = marker_get(&store, mid).current_generation;

        // Pre-commit Transferring: normal delivery is durably accepted but
        // masked from the bearer surface; activation mode still flows.
        let normal = submit_mode(&store, mid, "normal", generation);
        assert_eq!(await_marker(&store, mid, 300, &[])["timed_out"], true);
        let activation = submit_mode(&store, mid, "activation", generation);
        let got = await_marker(&store, mid, 2_000, &[]);
        assert_eq!(got["timed_out"], false);
        assert_eq!(got["delivery"]["delivery_id"], activation.to_string());
        // The held normal delivery is still durably inspectable.
        let inspect = call(
            &store,
            methods::method::DELIVERY_GET,
            serde_json::json!({"delivery_id": normal}),
        )
        .unwrap();
        assert_eq!(inspect["delivery"]["state"], "host_accepted");

        // Commit: generation bumps, still Transferring -> still held.
        let bearer_b = ExecutionId::new();
        call(
            &store,
            methods::method::ADMIN_MARKER_COMMIT,
            serde_json::json!({
                "marker_id": mid,
                "transfer_id": transfer,
                "new_bearer": bearer_b
            }),
        )
        .unwrap();
        assert_eq!(
            await_marker(&store, mid, 300, &[activation])["timed_out"],
            true
        );

        // Activation confirmed: hold lifts, but the pre-commit normal
        // delivery is pinned to the old epoch and stays fenced.
        call(
            &store,
            methods::method::ADMIN_MARKER_EVENT,
            serde_json::json!({"marker_id": mid, "event": {"event": "activation_confirmed"}}),
        )
        .unwrap();
        assert_eq!(marker_get(&store, mid).status, MarkerStatus::Active);
        assert_eq!(
            await_marker(&store, mid, 300, &[activation])["timed_out"],
            true
        );

        // A normal delivery submitted against the new epoch surfaces.
        let generation2 = marker_get(&store, mid).current_generation;
        let fresh = submit_mode(&store, mid, "normal", generation2);
        let got = await_marker(&store, mid, 2_000, &[activation]);
        assert_eq!(got["timed_out"], false);
        assert_eq!(got["delivery"]["delivery_id"], fresh.to_string());
    }

    /// F-17/INV-09: `admin.marker.commit` refuses while a required artifact
    /// is unreachable on the new bearer's target; the marker stays
    /// Transferring and a later reachable commit succeeds.
    #[test]
    fn transfer_commit_refuses_unreachable_required_artifacts() {
        let (store, mid) = store_with_marker();
        let (_a, transfer) = transferring_fixture(&store, mid, ExecutionState::Idle);
        let bearer = ExecutionId::new();
        let tid = TargetId::new();
        store
            .upsert_execution(&Execution {
                execution_id: bearer,
                marker_id: mid,
                participant_id: ParticipantId::new(),
                target_id: tid,
                native_ref: None,
                native_invocation_ref: None,
                initiated_generation: 0,
                state: ExecutionState::Idle,
                connectivity: ConnectivityState::Connected,
                current_grant_id: None,
                last_observed_at: None,
            })
            .unwrap();
        let generation = marker_get(&store, mid).current_generation;
        let commit = |artifacts: Value| {
            call(
                &store,
                methods::method::ADMIN_MARKER_COMMIT,
                serde_json::json!({
                    "marker_id": mid,
                    "transfer_id": transfer,
                    "new_bearer": bearer,
                    "required_artifacts": artifacts
                }),
            )
        };

        // Unreachable required artifact: commit refused, marker untouched.
        let err = commit(serde_json::json!([
            {"reference": "artifact://src/main.rs"},
            {"reference": "git_ref://repo/deadbeef/src/x.rs"}
        ]))
        .unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::PreconditionFailed));
        let m = marker_get(&store, mid);
        assert_eq!(m.status, MarkerStatus::Transferring);
        assert_eq!(m.current_generation, generation);
        assert_eq!(m.active_transfer_id, Some(transfer));

        // Required artifacts but unknown bearer: cannot resolve target.
        let err = call(
            &store,
            methods::method::ADMIN_MARKER_COMMIT,
            serde_json::json!({
                "marker_id": mid,
                "transfer_id": transfer,
                "new_bearer": ExecutionId::new(),
                "required_artifacts": [{"reference": "artifact://a"}]
            }),
        )
        .unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::InvalidArgument));

        // Same-target reachable artifacts: commit proceeds.
        let ok = commit(serde_json::json!([
            {"reference": "artifact://src/main.rs"},
            {"reference": format!("host_local://{tid}/src/lib.rs")}
        ]))
        .unwrap();
        assert_eq!(ok["status"], "transferring");
        assert_eq!(marker_get(&store, mid).current_generation, generation + 1);
    }

    /// F-23/TD 15: commit is refused while the old bearer has not reached a
    /// safe quiesce boundary — in-flight, `Unknown`, or unrecorded — so an
    /// unstoppable old execution can never race the new owner.
    #[test]
    fn transfer_commit_requires_safe_old_bearer_boundary() {
        let (store, mid) = store_with_marker();
        let (bearer_a, transfer) = transferring_fixture(&store, mid, ExecutionState::Running);
        let bearer_b = ExecutionId::new();
        let commit = || {
            call(
                &store,
                methods::method::ADMIN_MARKER_COMMIT,
                serde_json::json!({
                    "marker_id": mid,
                    "transfer_id": transfer,
                    "new_bearer": bearer_b
                }),
            )
        };
        let generation = marker_get(&store, mid).current_generation;

        // In-flight old bearer: refused, marker untouched.
        let err = commit().unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::PreconditionFailed));
        assert_eq!(marker_get(&store, mid).current_generation, generation);

        // Unknown old bearer: still refused — never guessed safe.
        set_execution_state(&store, bearer_a, ExecutionState::Unknown);
        assert_eq!(
            commit().unwrap_err().mace_code,
            Some(ErrorCode::PreconditionFailed)
        );

        // Safe boundary (Idle): commit proceeds.
        set_execution_state(&store, bearer_a, ExecutionState::Idle);
        commit().unwrap();
        assert_eq!(marker_get(&store, mid).current_generation, generation + 1);

        // An unrecorded old bearer fails closed on a second marker.
        let res = dispatch(
            &store,
            &JsonRpcRequest::new(
                methods::method::ADMIN_MARKER_CREATE,
                serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
            )
            .with_operation(OperationId::new()),
        )
        .unwrap();
        let mid2: MarkerId = serde_json::from_value(res["marker_id"].clone()).unwrap();
        let ghost = ExecutionId::new();
        let ev = |event: Value| {
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid2, "event": event}),
            )
            .unwrap()
        };
        ev(serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": ghost}));
        ev(serde_json::json!({"event": "reevaluation_required"}));
        let transfer2 = TransferId::new();
        ev(serde_json::json!({
            "event": "transfer_selected",
            "transfer_id": transfer2,
            "candidate": ExecutionId::new(),
        }));
        let err = call(
            &store,
            methods::method::ADMIN_MARKER_COMMIT,
            serde_json::json!({
                "marker_id": mid2,
                "transfer_id": transfer2,
                "new_bearer": ExecutionId::new()
            }),
        )
        .unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::PreconditionFailed));
    }

    /// F-04/F-05: a restart mid-transfer preserves the hold and the epoch.
    /// Pre-commit crash leaves ownership untouched; post-commit crash keeps
    /// the new generation without reaching Active until activation confirms.
    #[test]
    fn transfer_state_survives_restart_across_commit_boundary() {
        let dir =
            std::env::temp_dir().join(format!("mace-test-transfer-restart-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("authority.db");
        let mid;
        let transfer;
        let normal;
        {
            let store = SqliteStore::open(&path).unwrap();
            let res = dispatch(
                &store,
                &JsonRpcRequest::new(
                    methods::method::ADMIN_MARKER_CREATE,
                    serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
                )
                .with_operation(OperationId::new()),
            )
            .unwrap();
            mid = serde_json::from_value(res["marker_id"].clone()).unwrap();
            let bearer_a = ExecutionId::new();
            for event in [
                serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": bearer_a}),
                serde_json::json!({"event": "reevaluation_required"}),
            ] {
                call(
                    &store,
                    methods::method::ADMIN_MARKER_EVENT,
                    serde_json::json!({"marker_id": mid, "event": event}),
                )
                .unwrap();
            }
            register_execution(&store, mid, bearer_a, ExecutionState::Idle);
            normal = submit_mode(&store, mid, "normal", 1);
            transfer = TransferId::new();
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({
                    "marker_id": mid,
                    "event": {
                        "event": "transfer_selected",
                        "transfer_id": transfer,
                        "candidate": ExecutionId::new()
                    }
                }),
            )
            .unwrap();
            // Crash boundary: store dropped while Transferring, pre-commit.
        }
        {
            // F-04: reopen — still Transferring on the old epoch, normal
            // delivery still held, no new ownership materialized.
            let store = SqliteStore::open(&path).unwrap();
            let m = marker_get(&store, mid);
            assert_eq!(m.status, MarkerStatus::Transferring);
            assert_eq!(m.current_generation, 1);
            assert_eq!(m.active_transfer_id, Some(transfer));
            assert_eq!(await_marker(&store, mid, 200, &[])["timed_out"], true);

            // Commit, then crash again before activation (F-05).
            call(
                &store,
                methods::method::ADMIN_MARKER_COMMIT,
                serde_json::json!({
                    "marker_id": mid,
                    "transfer_id": transfer,
                    "new_bearer": ExecutionId::new()
                }),
            )
            .unwrap();
        }
        {
            // F-05: reopen — new epoch committed but not Active; the held
            // delivery is now also stale-epoch fenced.
            let store = SqliteStore::open(&path).unwrap();
            let m = marker_get(&store, mid);
            assert_eq!(m.status, MarkerStatus::Transferring);
            assert_eq!(m.current_generation, 2);
            assert!(m.committed_transfer_id.is_some());
            assert_eq!(await_marker(&store, mid, 200, &[])["timed_out"], true);

            // Recovery: activation confirms -> Active on gen 2.
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": {"event": "activation_confirmed"}}),
            )
            .unwrap();
            let m = marker_get(&store, mid);
            assert_eq!(m.status, MarkerStatus::Active);
            assert_eq!(m.current_generation, 2);
            // The pre-commit delivery stays fenced to gen 1 forever.
            assert_eq!(await_marker(&store, mid, 200, &[])["timed_out"], true);
            let inspect = call(
                &store,
                methods::method::DELIVERY_GET,
                serde_json::json!({"delivery_id": normal}),
            )
            .unwrap();
            assert_eq!(inspect["delivery"]["state"], "host_accepted");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A pre-commit failure aborts the transfer back to Evaluating and
    /// releases the delivery hold on the unchanged epoch.
    #[test]
    fn pre_commit_failure_releases_delivery_hold() {
        let (store, mid) = store_with_marker();
        let (_bearer, _transfer) = transferring_fixture(&store, mid, ExecutionState::Idle);
        let generation = marker_get(&store, mid).current_generation;
        let normal = submit_mode(&store, mid, "normal", generation);
        assert_eq!(await_marker(&store, mid, 200, &[])["timed_out"], true);

        call(
            &store,
            methods::method::ADMIN_MARKER_EVENT,
            serde_json::json!({
                "marker_id": mid,
                "event": {"event": "pre_commit_failure"}
            }),
        )
        .unwrap();
        let m = marker_get(&store, mid);
        assert_eq!(m.status, MarkerStatus::Evaluating);
        assert_eq!(m.active_transfer_id, None);
        assert_eq!(m.current_generation, generation);

        // Hold released: the same-epoch normal delivery surfaces again.
        let got = await_marker(&store, mid, 2_000, &[]);
        assert_eq!(got["timed_out"], false);
        assert_eq!(got["delivery"]["delivery_id"], normal.to_string());
    }

    /// Post-commit activation failure keeps the hold while the marker
    /// reconciles (Evaluating with committed_transfer_id set); a
    /// pre-commit failure releases it.
    #[test]
    fn normal_delivery_hold_survives_activation_unknown() {
        let (store, mid) = store_with_marker();
        let (_bearer, transfer) = transferring_fixture(&store, mid, ExecutionState::Idle);
        let generation = marker_get(&store, mid).current_generation;
        let normal = submit_mode(&store, mid, "normal", generation);

        let bearer_b = ExecutionId::new();
        call(
            &store,
            methods::method::ADMIN_MARKER_COMMIT,
            serde_json::json!({
                "marker_id": mid,
                "transfer_id": transfer,
                "new_bearer": bearer_b
            }),
        )
        .unwrap();
        call(
            &store,
            methods::method::ADMIN_MARKER_EVENT,
            serde_json::json!({"marker_id": mid, "event": {"event": "activation_failed_or_unknown"}}),
        )
        .unwrap();
        assert_eq!(marker_get(&store, mid).status, MarkerStatus::Evaluating);
        // Still held while the committed transfer is unresolved.
        assert_eq!(await_marker(&store, mid, 300, &[])["timed_out"], true);
        let inspect = call(
            &store,
            methods::method::DELIVERY_GET,
            serde_json::json!({"delivery_id": normal}),
        )
        .unwrap();
        assert_eq!(inspect["delivery"]["state"], "host_accepted");
    }

    #[test]
    fn complete_on_host_accepted_names_recovery() {
        // #392: agents that reach `delivery complete` while the record is
        // still host_accepted must get the exact recovery command, not a
        // bare illegal-transition.
        let (store, mid) = store_with_marker();
        let did = submit(&store, mid, &ParticipantId::new().to_string());
        let err = call(
            &store,
            methods::method::DELIVERY_COMPLETE,
            serde_json::json!({"delivery_id": did, "result_ref": "reply:42"}),
        )
        .unwrap_err();
        assert!(
            err.message.contains("native_accepted"),
            "unexpected message: {}",
            err.message
        );
        assert!(err.message.contains(&did.to_string()));
    }

    #[test]
    fn auto_session_bind_is_idempotent_and_preserves_parallel_sessions() {
        let (store, _mid) = store_with_marker();
        let participant = ParticipantId::new();
        let first_params = serde_json::json!({
            "session_namespace": "codex",
            "session_ref": "session-1",
            "participant_id": participant,
        });
        let first = call(
            &store,
            methods::method::ADMIN_SESSION_AUTO_BIND,
            first_params.clone(),
        )
        .unwrap();
        let repeated = call(
            &store,
            methods::method::ADMIN_SESSION_AUTO_BIND,
            first_params.clone(),
        )
        .unwrap();
        assert_eq!(first["binding_id"], repeated["binding_id"]);
        assert_eq!(first["execution_id"], repeated["execution_id"]);

        let parallel = call(
            &store,
            methods::method::ADMIN_SESSION_AUTO_BIND,
            serde_json::json!({
                "session_namespace": "codex",
                "session_ref": "session-2",
                "participant_id": participant,
            }),
        )
        .unwrap();
        assert_ne!(first["execution_id"], parallel["execution_id"]);

        let bindings = call(
            &store,
            methods::method::ADMIN_SESSION_FIND,
            serde_json::json!({"participant_id": participant}),
        )
        .unwrap();
        let bindings = bindings["bindings"].as_array().unwrap();
        assert_eq!(bindings.len(), 2);
        assert!(bindings.iter().any(|b| b["session_ref"] == "session-1"));
        assert!(bindings.iter().any(|b| b["session_ref"] == "session-2"));

        let wrong_participant = call(
            &store,
            methods::method::ADMIN_SESSION_AUTO_BIND,
            serde_json::json!({
                "session_namespace": "codex",
                "session_ref": "session-1",
                "participant_id": ParticipantId::new(),
            }),
        );
        assert!(wrong_participant.is_err());
        let bindings_after_conflict = call(
            &store,
            methods::method::ADMIN_SESSION_FIND,
            serde_json::json!({"participant_id": participant}),
        )
        .unwrap();
        assert_eq!(
            bindings_after_conflict["bindings"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn touch_participant_refreshes_liveness() {
        // #395: auto_bind stamps last_seen_at; touch_participant bumps it;
        // session.get surfaces it for bearer-stale checks.
        let (store, _mid) = store_with_marker();
        let pid = ParticipantId::new();
        let bound = call(
            &store,
            methods::method::ADMIN_SESSION_AUTO_BIND,
            serde_json::json!({
                "session_namespace": "codex",
                "session_ref": "sess-tick",
                "participant_id": pid,
            }),
        )
        .unwrap();
        let exec = bound["execution_id"].as_str().unwrap().to_string();

        let got = call(
            &store,
            methods::method::ADMIN_SESSION_GET,
            serde_json::json!({"execution_id": exec}),
        )
        .unwrap();
        let first_seen = got["binding"]["last_seen_at"].as_i64();
        assert!(first_seen.is_some(), "auto_bind must stamp last_seen_at");

        std::thread::sleep(std::time::Duration::from_millis(1100));
        let touched = call(
            &store,
            methods::method::ADMIN_SESSION_TOUCH_PARTICIPANT,
            serde_json::json!({"participant_id": pid}),
        )
        .unwrap();
        assert!(touched["touched"].as_u64().unwrap() >= 1);

        let got2 = call(
            &store,
            methods::method::ADMIN_SESSION_GET,
            serde_json::json!({"execution_id": exec}),
        )
        .unwrap();
        assert!(got2["binding"]["last_seen_at"].as_i64().unwrap() > first_seen.unwrap());

        // Unknown participant touches nothing.
        let none = call(
            &store,
            methods::method::ADMIN_SESSION_TOUCH_PARTICIPANT,
            serde_json::json!({"participant_id": ParticipantId::new()}),
        )
        .unwrap();
        assert_eq!(none["touched"].as_u64().unwrap(), 0);
    }

    /// `admin.session.resolve` reverses session.find: native coordinates
    /// resolve to the active binding and its participant (#399).
    #[test]
    fn session_resolve_by_ref_returns_binding_and_participant() {
        let (store, _mid) = store_with_marker();
        let pid = ParticipantId::new();

        // No binding yet.
        let none = call(
            &store,
            methods::method::ADMIN_SESSION_RESOLVE,
            serde_json::json!({
                "session_namespace": "codex",
                "session_ref": "sess-x",
            }),
        )
        .unwrap();
        assert!(none["binding"].is_null());

        call(
            &store,
            methods::method::ADMIN_SESSION_AUTO_BIND,
            serde_json::json!({
                "session_namespace": "codex",
                "session_ref": "sess-x",
                "participant_id": pid,
            }),
        )
        .unwrap();

        let res = call(
            &store,
            methods::method::ADMIN_SESSION_RESOLVE,
            serde_json::json!({
                "session_namespace": "codex",
                "session_ref": "sess-x",
            }),
        )
        .unwrap();
        assert_eq!(res["binding"]["session_ref"], "sess-x");
        assert_eq!(
            res["binding"]["participant_id"].as_str().unwrap(),
            pid.to_string()
        );

        // Wrong coordinates do not resolve.
        let miss = call(
            &store,
            methods::method::ADMIN_SESSION_RESOLVE,
            serde_json::json!({
                "session_namespace": "codex",
                "session_ref": "sess-y",
            }),
        )
        .unwrap();
        assert!(miss["binding"].is_null());
    }

    #[test]
    fn evidence_list_filters_by_marker() {
        // Both markers carry a registered verifier and acceptance ref so
        // `evidence.record` validation passes for each (#227 policy checks).
        let create_evidence_marker = |store: &SqliteStore| {
            let res = call(
                store,
                methods::method::ADMIN_MARKER_CREATE,
                serde_json::json!({"marker": {
                    "objective_anchor": {
                        "source_kind": "git",
                        "source_ref": "repo",
                        "revision": "rev-1",
                        "content_digest": format!("sha256:{}", "0".repeat(64)),
                        "acceptance_refs": ["ac:1"]
                    },
                    "policy_ref": "test",
                    "verification_policy": {
                        "max_consecutive_failures": 2,
                        "verifiers": [
                            {"acceptance_ref": "ac:1", "verifier_id": "verifier-1"}
                        ]
                    }
                }}),
            )
            .unwrap();
            serde_json::from_value::<MarkerId>(res["marker_id"].clone()).unwrap()
        };
        let store = SqliteStore::in_memory().unwrap();
        let mid = create_evidence_marker(&store);
        let other = create_evidence_marker(&store);
        let evidence = |mid: MarkerId, run: &str| {
            serde_json::json!({"evidence": {
                "evidence_id": EvidenceId::new(),
                "marker_id": mid,
                "objective_revision": "rev-1",
                "acceptance_ref": "ac:1",
                "verification_run_id": run,
                "verifier_id": "verifier-1",
                "outcome": "pass",
                "summary_ref": "file:summary",
                "verified_at": "2026-01-01T00:00:00Z",
            }})
        };
        call(
            &store,
            methods::method::EVIDENCE_RECORD,
            evidence(mid, "run-a"),
        )
        .unwrap();
        call(
            &store,
            methods::method::EVIDENCE_RECORD,
            evidence(mid, "run-b"),
        )
        .unwrap();
        call(
            &store,
            methods::method::EVIDENCE_RECORD,
            evidence(other, "run-other"),
        )
        .unwrap();

        let res = call(
            &store,
            methods::method::ADMIN_EVIDENCE_LIST,
            serde_json::json!({"marker_id": mid}),
        )
        .unwrap();
        let list = res["evidence"].as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|e| e["marker_id"] == mid.to_string()));
        assert!(list.iter().all(|e| e["outcome"] == "pass"));
        assert!(
            list.iter()
                .all(|e| e["verified_at"] == "2026-01-01T00:00:00Z")
        );

        let empty = call(
            &store,
            methods::method::ADMIN_EVIDENCE_LIST,
            serde_json::json!({"marker_id": MarkerId::new()}),
        )
        .unwrap();
        assert_eq!(empty["evidence"].as_array().unwrap().len(), 0);
    }

    /// `admin.marker.list` with `bearer_execution_id` returns only markers
    /// borne by that execution (#377 governance lookup).
    #[test]
    fn marker_list_filters_by_bearer_execution() {
        let (store, mid_a) = store_with_marker();
        let res = call(
            &store,
            methods::method::ADMIN_MARKER_CREATE,
            serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
        )
        .unwrap();
        let mid_b: MarkerId = serde_json::from_value(res["marker_id"].clone()).unwrap();

        let bearer_a = ExecutionId::new();
        let bearer_b = ExecutionId::new();
        for (mid, bearer) in [(mid_a, bearer_a), (mid_b, bearer_b)] {
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({
                    "marker_id": mid,
                    "event": {"event": "ownership_acquired", "bearer_execution_id": bearer},
                }),
            )
            .unwrap();
        }

        let res = call(
            &store,
            methods::method::ADMIN_MARKER_LIST,
            serde_json::json!({"bearer_execution_id": bearer_a}),
        )
        .unwrap();
        let markers = res["markers"].as_array().unwrap();
        assert_eq!(markers.len(), 1);
        assert_eq!(markers[0].as_str().unwrap(), mid_a.to_string());

        // Unfiltered list still returns both.
        let all = call(
            &store,
            methods::method::ADMIN_MARKER_LIST,
            serde_json::json!({}),
        )
        .unwrap();
        assert_eq!(all["markers"].as_array().unwrap().len(), 2);
    }

    /// `admin.marker.list` `anchor_source_ref` finds markers derived from
    /// the same goal source for idempotent goal entry (#375).
    #[test]
    fn marker_list_filters_by_anchor_source_ref() {
        let (store, _mid) = store_with_marker();
        let anchor = |source_ref: &str| {
            serde_json::json!({
                "source_kind": "goal",
                "source_ref": source_ref,
                "revision": "1",
                "content_digest": format!("sha256:{}", "0".repeat(64)),
                "acceptance_refs": [],
            })
        };
        let mut ids = Vec::new();
        for src in ["goal:aaa", "goal:bbb"] {
            let res = call(
                &store,
                methods::method::ADMIN_MARKER_CREATE,
                serde_json::json!({"marker": {"objective_anchor": anchor(src), "policy_ref": "test"}}),
            )
            .unwrap();
            ids.push(res["marker_id"].as_str().unwrap().to_string());
        }

        let res = call(
            &store,
            methods::method::ADMIN_MARKER_LIST,
            serde_json::json!({"anchor_source_ref": "goal:aaa"}),
        )
        .unwrap();
        let markers = res["markers"].as_array().unwrap();
        assert_eq!(markers.len(), 1);
        assert_eq!(markers[0].as_str().unwrap(), ids[0]);

        // Unknown source_ref matches nothing; unfiltered still returns all.
        let none = call(
            &store,
            methods::method::ADMIN_MARKER_LIST,
            serde_json::json!({"anchor_source_ref": "goal:zzz"}),
        )
        .unwrap();
        assert!(none["markers"].as_array().unwrap().is_empty());
    }

    /// `admin.participant.list` enumerates registered participants (#384).
    #[test]
    fn participant_list_returns_registered() {
        let (store, _mid) = store_with_marker();
        let pid = ParticipantId::new();
        call(
            &store,
            methods::method::ADMIN_PARTICIPANT_REGISTER,
            serde_json::json!({"participant": {
                "participant_id": pid,
                "binding_kinds": ["cli"],
                "wait_refs": [],
                "capability_profile_ref": "default",
                "status": "registered",
            }}),
        )
        .unwrap();
        let res = call(
            &store,
            methods::method::ADMIN_PARTICIPANT_LIST,
            serde_json::json!({}),
        )
        .unwrap();
        let participants = res["participants"].as_array().unwrap();
        assert_eq!(participants.len(), 1);
        assert_eq!(
            participants[0]["participant_id"].as_str().unwrap(),
            pid.to_string()
        );
    }

    /// `admin.execution.get` resolves a stored execution record (#378).
    #[test]
    fn execution_get_resolves_record() {
        let (store, _mid) = store_with_marker();
        let exec = Execution {
            execution_id: ExecutionId::new(),
            marker_id: MarkerId::new(),
            participant_id: ParticipantId::new(),
            target_id: TargetId::new(),
            native_ref: None,
            native_invocation_ref: None,
            initiated_generation: 0,
            state: ExecutionState::Running,
            connectivity: ConnectivityState::Connected,
            current_grant_id: None,
            last_observed_at: None,
        };
        store.upsert_execution(&exec).unwrap();
        let res = call(
            &store,
            methods::method::ADMIN_EXECUTION_GET,
            serde_json::json!({"execution_id": exec.execution_id}),
        )
        .unwrap();
        assert_eq!(res["execution"]["state"], "running");
        assert_eq!(res["execution"]["connectivity"], "connected");
        let none = call(
            &store,
            methods::method::ADMIN_EXECUTION_GET,
            serde_json::json!({"execution_id": ExecutionId::new()}),
        )
        .unwrap();
        assert!(none["execution"].is_null());
    }

    /// Marker with an acquired bearer for execution.prepare tests (#376).
    fn bearer_marker(store: &SqliteStore) -> (MarkerId, ExecutionId) {
        let res = call(
            store,
            methods::method::ADMIN_MARKER_CREATE,
            serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
        )
        .unwrap();
        let mid: MarkerId = serde_json::from_value(res["marker_id"].clone()).unwrap();
        let bearer = ExecutionId::new();
        call(
            store,
            methods::method::ADMIN_MARKER_EVENT,
            serde_json::json!({
                "marker_id": mid,
                "event": {"event": "ownership_acquired", "bearer_execution_id": bearer},
            }),
        )
        .unwrap();
        (mid, bearer)
    }

    fn register(store: &SqliteStore, pid: ParticipantId) {
        call(
            store,
            methods::method::ADMIN_PARTICIPANT_REGISTER,
            serde_json::json!({"participant": {
                "participant_id": pid,
                "binding_kinds": ["cli"],
                "wait_refs": [],
                "capability_profile_ref": "default",
                "status": "registered",
            }}),
        )
        .unwrap();
    }

    fn prepare_params(
        mid: MarkerId,
        pid: ParticipantId,
        requester: ExecutionId,
        op: &str,
    ) -> Value {
        serde_json::json!({
            "operation_id": op,
            "marker_id": mid,
            "participant_id": pid,
            "requester_execution_id": requester,
        })
    }

    /// `admin.execution.prepare`: bearer-only permission, operation_id
    /// idempotency, one live execution per (marker, participant) (#376).
    #[test]
    fn execution_prepare_permission_idempotency_eligibility() {
        let store = SqliteStore::in_memory().unwrap();
        let (mid, bearer) = bearer_marker(&store);
        let pid = ParticipantId::new();
        register(&store, pid);

        // Non-bearer requester is rejected.
        let denied = call(
            &store,
            methods::method::ADMIN_EXECUTION_PREPARE,
            prepare_params(mid, pid, ExecutionId::new(), "op-denied"),
        );
        assert!(denied.is_err());

        // Bearer prepares; replay with the same operation_id dedupes.
        let res = call(
            &store,
            methods::method::ADMIN_EXECUTION_PREPARE,
            prepare_params(mid, pid, bearer, "op-1"),
        )
        .unwrap();
        assert_eq!(res["state"], "preparing");
        assert_eq!(res["deduplicated"], false);
        let exec_id = res["execution_id"].as_str().unwrap().to_string();
        let res2 = call(
            &store,
            methods::method::ADMIN_EXECUTION_PREPARE,
            prepare_params(mid, pid, bearer, "op-1"),
        )
        .unwrap();
        assert_eq!(res2["execution_id"].as_str().unwrap(), exec_id);
        assert_eq!(res2["deduplicated"], true);

        // A different operation for the same participant is rejected while
        // the first execution is still live.
        let dup = call(
            &store,
            methods::method::ADMIN_EXECUTION_PREPARE,
            prepare_params(mid, pid, bearer, "op-2"),
        );
        assert!(dup.is_err());

        // Unregistered participant is rejected.
        let ghost = call(
            &store,
            methods::method::ADMIN_EXECUTION_PREPARE,
            prepare_params(mid, ParticipantId::new(), bearer, "op-3"),
        );
        assert!(ghost.is_err());

        // A different participant prepares fine.
        let pid2 = ParticipantId::new();
        register(&store, pid2);
        let res3 = call(
            &store,
            methods::method::ADMIN_EXECUTION_PREPARE,
            prepare_params(mid, pid2, bearer, "op-4"),
        )
        .unwrap();
        assert_ne!(res3["execution_id"].as_str().unwrap(), exec_id);
    }

    /// `admin.execution.report` records host-observed state (#376).
    #[test]
    fn execution_report_updates_state() {
        let store = SqliteStore::in_memory().unwrap();
        let (mid, bearer) = bearer_marker(&store);
        let pid = ParticipantId::new();
        register(&store, pid);
        let res = call(
            &store,
            methods::method::ADMIN_EXECUTION_PREPARE,
            prepare_params(mid, pid, bearer, "op-r"),
        )
        .unwrap();
        let exec_id = res["execution_id"].clone();

        let rep = call(
            &store,
            methods::method::ADMIN_EXECUTION_REPORT,
            serde_json::json!({"execution_id": exec_id, "state": "running"}),
        )
        .unwrap();
        assert_eq!(rep["state"], "running");

        let got = call(
            &store,
            methods::method::ADMIN_EXECUTION_GET,
            serde_json::json!({"execution_id": exec_id}),
        )
        .unwrap();
        assert_eq!(got["execution"]["state"], "running");
        assert_eq!(got["execution"]["connectivity"], "connected");
        assert!(got["execution"]["last_observed_at"].is_i64());

        // Unknown execution id is rejected.
        let missing = call(
            &store,
            methods::method::ADMIN_EXECUTION_REPORT,
            serde_json::json!({"execution_id": ExecutionId::new(), "state": "running"}),
        );
        assert!(missing.is_err());
    }

    fn submit_mode_exec(
        store: &SqliteStore,
        mid: MarkerId,
        exec: ExecutionId,
        generation: u64,
        mode: &str,
        tag: &str,
    ) -> Result<Value, JsonRpcError> {
        call(
            store,
            methods::method::DELIVERY_SUBMIT,
            serde_json::json!({"delivery": {
                "delivery_id": DeliveryId::new(),
                "marker_id": mid,
                "execution_id": exec,
                "expected_generation": generation,
                "address": {"kind": "participant", "participant_id": ParticipantId::new()},
                "mode": mode,
                "payload_ref": format!("test/{tag}"),
                "payload_digest": format!("sha256:{}", "0".repeat(64))
            }}),
        )
    }

    /// TD 15 hold: while Transferring and after a committed transfer whose
    /// activation has not confirmed, `mode=normal` submissions are accepted
    /// into the mailbox but withheld from await/wake; activation deliveries
    /// stay visible, pre-transfer pending deliveries are preserved, and
    /// post-commit old-generation submits are rejected as stale (#378).
    #[test]
    fn transfer_holds_normal_delivery_until_activation() {
        let (store, mid) = store_with_marker();
        let bearer_a = ExecutionId::new();
        let bearer_b = ExecutionId::new();
        // The old bearer must reach a safe quiesce boundary before commit
        // (F-23); register it idle up front.
        register_execution(&store, mid, bearer_a, ExecutionState::Idle);
        let transfer = TransferId::new();
        let ev = |event: Value| {
            call(
                &store,
                methods::method::ADMIN_MARKER_EVENT,
                serde_json::json!({"marker_id": mid, "event": event}),
            )
            .unwrap()
        };
        // Pre-transfer pending delivery must survive the whole transfer.
        let pending = submit(&store, mid, &ParticipantId::new().to_string());
        let pending_str = pending.to_string();
        ev(serde_json::json!({"event": "ownership_acquired", "bearer_execution_id": bearer_a}));

        // Commit before transfer_selected is rejected (precondition).
        let early_commit = call(
            &store,
            methods::method::ADMIN_MARKER_COMMIT,
            serde_json::json!({
                "marker_id": mid,
                "transfer_id": transfer,
                "new_bearer": bearer_b,
            }),
        );
        assert!(early_commit.is_err());

        ev(serde_json::json!({"event": "reevaluation_required"}));
        ev(serde_json::json!({
            "event": "transfer_selected",
            "transfer_id": transfer,
            "candidate": bearer_b,
        }));

        // While Transferring: normal held, activation allowed.
        assert!(submit_mode_exec(&store, mid, bearer_b, 1, "normal", "held-normal").is_ok());
        assert!(submit_mode_exec(&store, mid, bearer_b, 1, "activation", "act-pre").is_ok());

        // Commit: generation bumps; old-generation submits now stale.
        call(
            &store,
            methods::method::ADMIN_MARKER_COMMIT,
            serde_json::json!({
                "marker_id": mid,
                "transfer_id": transfer,
                "new_bearer": bearer_b,
            }),
        )
        .unwrap();
        let stale = submit_mode_exec(&store, mid, bearer_a, 1, "activation", "stale-gen");
        assert!(stale.is_err(), "old generation must be rejected");
        assert!(submit_mode_exec(&store, mid, bearer_b, 2, "normal", "held-post").is_ok());
        assert!(submit_mode_exec(&store, mid, bearer_b, 2, "activation", "act-post").is_ok());

        // Activation failure -> Evaluating; committed transfer unresolved so
        // the hold persists until activation confirms.
        ev(serde_json::json!({"event": "activation_failed_or_unknown"}));
        assert!(submit_mode_exec(&store, mid, bearer_b, 2, "normal", "held-eval").is_ok());

        // Mailbox preservation: the pre-transfer pending delivery is still listed.
        let listed = call(
            &store,
            methods::method::DELIVERY_LIST,
            serde_json::json!({"marker_id": mid}),
        )
        .unwrap();
        let found = listed["deliveries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["delivery_id"].as_str() == Some(pending_str.as_str()));
        assert!(found, "pre-transfer pending delivery must be preserved");
    }

    fn submit_raw(store: &SqliteStore, marker_id: MarkerId, delivery_id: DeliveryId) -> Value {
        call(
            store,
            methods::method::DELIVERY_SUBMIT,
            serde_json::json!({"delivery": {
                "delivery_id": delivery_id,
                "marker_id": marker_id,
                "execution_id": ExecutionId::new(),
                "expected_generation": 0,
                "address": {"kind": "participant", "participant_id": ParticipantId::new()},
                "mode": "normal",
                "payload_ref": "test/task",
                "payload_digest": format!("sha256:{}", "0".repeat(64))
            }}),
        )
        .unwrap()
    }

    #[test]
    fn submit_replay_preserves_progressed_state() {
        let (store, mid) = store_with_marker();
        let did = DeliveryId::new();
        submit_raw(&store, mid, did);
        call(
            &store,
            methods::method::DELIVERY_TRANSITION,
            serde_json::json!({"delivery_id": did, "event": {"event": "native_accepted"}, "actor": "test"}),
        )
        .unwrap();
        call(
            &store,
            methods::method::DELIVERY_COMPLETE,
            serde_json::json!({"delivery_id": did, "result_ref": "reply:42"}),
        )
        .unwrap();
        // Replaying the same delivery_id must return the recorded
        // terminal state, never regress it to Pending.
        let res = submit_raw(&store, mid, did);
        assert_eq!(res["replayed"], true);
        assert_eq!(res["state"], "consumed");
        let got = call(
            &store,
            methods::method::DELIVERY_GET,
            serde_json::json!({"delivery_id": did}),
        )
        .unwrap();
        assert_eq!(got["delivery"]["result_ref"], "reply:42");
    }

    #[test]
    fn create_marker_rejects_anchor_with_empty_source_ref() {
        let store = SqliteStore::in_memory().unwrap();
        let req = JsonRpcRequest::new(
            methods::method::ADMIN_MARKER_CREATE,
            serde_json::json!({"marker": {
                "objective_anchor": {
                    "source_kind": "git",
                    "source_ref": "",
                    "revision": "abc123",
                    "content_digest": format!("sha256:{}", "1".repeat(64)),
                    "acceptance_refs": ["task:x"]
                },
                "policy_ref": "test"
            }}),
        )
        .with_operation(OperationId::new());
        let err = dispatch(&store, &req).unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::InvalidArgument));
    }

    #[test]
    fn create_marker_accepts_unspecified_sentinel() {
        let store = SqliteStore::in_memory().unwrap();
        // What the CLI sends when --anchor is omitted.
        let req = JsonRpcRequest::new(
            methods::method::ADMIN_MARKER_CREATE,
            serde_json::json!({"marker": {
                "objective_anchor": {
                    "source_kind": "unspecified",
                    "source_ref": "",
                    "revision": "0",
                    "content_digest": format!("sha256:{}", "0".repeat(64)),
                    "acceptance_refs": []
                },
                "policy_ref": "test"
            }}),
        )
        .with_operation(OperationId::new());
        let res = dispatch(&store, &req).unwrap();
        let mid: MarkerId = serde_json::from_value(res["marker_id"].clone()).unwrap();
        let got = call(
            &store,
            methods::method::ADMIN_MARKER_GET,
            serde_json::json!({"marker_id": mid}),
        )
        .unwrap();
        assert_eq!(got["marker"]["objective_anchor"]["source_kind"], "admin");
    }
}
