//! Authority request dispatch: maps wire methods to store operations.
//!
//! v0.0.1 implements the local-loop subset of TD §12.3 plus the provisional
//! `admin.*` management surface. Full execution.*/invocation.*/advisory.*
//! methods are M1 scope and return METHOD_NOT_FOUND here.

use crate::store::{DeliveryCreate, SqliteStore};
use mace_core::delivery::{Delivery, DeliveryAddress, DeliveryMode};
use mace_core::ids::*;
use mace_core::marker::MarkerEvent;
use mace_core::time::Timestamp;
use mace_core::types::*;
use mace_protocol::error::ErrorCode;
use mace_protocol::jsonrpc::{JsonRpcError, JsonRpcRequest};
use mace_protocol::methods::{self, *};
use serde_json::Value;

/// Dispatch one validated request against the store.
pub fn dispatch(store: &SqliteStore, req: &JsonRpcRequest) -> Result<Value, JsonRpcError> {
    req.validate()
        .map_err(|e| JsonRpcError::from_code(ErrorCode::InvalidRequest, e.to_string()))?;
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
            let replayed = !store.record_evidence(&e).map_err(store_err)?;
            Ok(serde_json::to_value(EvidenceRecordResult {
                evidence_id: e.evidence_id,
                replayed,
            })
            .unwrap())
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
            stop_marker(store, p)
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
            apply_marker_event(store, p)
        }
        methods::method::ADMIN_MARKER_COMMIT => {
            let p: AdminMarkerCommitParams = parse(params)?;
            commit_marker_transfer(store, p)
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
            let now = time::OffsetDateTime::now_utc()
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_else(|_| "now".into());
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
    // TD 15: while a transfer holds normal delivery (Transferring, or any
    // committed transfer awaiting activation), only activation/native-reply
    // deliveries may enter the mailbox.
    if w.mode == WireDeliveryMode::Normal && marker.normal_delivery_held() {
        return Err(err(
            ErrorCode::PreconditionFailed,
            "normal delivery held: transfer activation pending",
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
    // the harness (ADR-0009).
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

fn stop_marker(store: &SqliteStore, p: AdminMarkerStopParams) -> Result<Value, JsonRpcError> {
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
    let expected_rev = marker.revision;
    let expected_gen = marker.current_generation;
    let now = Timestamp(time::OffsetDateTime::now_utc().unix_timestamp());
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

fn apply_marker_event(
    store: &SqliteStore,
    p: AdminMarkerEventParams,
) -> Result<Value, JsonRpcError> {
    let mut marker = store
        .get_marker(p.marker_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
    let expected_rev = marker.revision;
    let expected_gen = marker.current_generation;
    let now = Timestamp(time::OffsetDateTime::now_utc().unix_timestamp());
    marker
        .apply(p.event, now, &mut || TermId::new())
        .map_err(|e| err(ErrorCode::PreconditionFailed, e.to_string()))?;
    store
        .cas_update_marker(&marker, expected_rev, expected_gen)
        .map_err(store_err)?;
    Ok(serde_json::to_value(AdminMarkerEventResult {
        marker_id: marker.marker_id,
        status: marker.status,
    })
    .unwrap())
}

fn commit_marker_transfer(
    store: &SqliteStore,
    p: AdminMarkerCommitParams,
) -> Result<Value, JsonRpcError> {
    let mut marker = store
        .get_marker(p.marker_id)
        .map_err(store_err)?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
    let expected_rev = marker.revision;
    let expected_gen = marker.current_generation;
    let now = Timestamp(time::OffsetDateTime::now_utc().unix_timestamp());
    marker
        .commit_transfer(p.transfer_id, p.new_bearer, TermId::new(), now)
        .map_err(|e| err(ErrorCode::PreconditionFailed, e.to_string()))?;
    store
        .cas_update_marker(&marker, expected_rev, expected_gen)
        .map_err(store_err)?;
    Ok(serde_json::to_value(AdminMarkerCommitResult {
        marker_id: marker.marker_id,
        status: marker.status,
        generation: marker.current_generation,
    })
    .unwrap())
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
        );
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
        );
        let res = dispatch(store, &req).unwrap();
        serde_json::from_value(res["delivery_id"].clone()).unwrap()
    }

    fn call(store: &SqliteStore, method: &str, params: Value) -> Result<Value, JsonRpcError> {
        dispatch(store, &JsonRpcRequest::new(method, params))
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
        );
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
        );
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
        );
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

    #[test]
    fn evidence_list_filters_by_marker() {
        let (store, mid) = store_with_marker();
        let other: MarkerId = serde_json::from_value(
            call(
                &store,
                methods::method::ADMIN_MARKER_CREATE,
                serde_json::json!({"marker": {"objective_anchor": {}, "policy_ref": "test"}}),
            )
            .unwrap()["marker_id"]
                .clone(),
        )
        .unwrap();
        let evidence = |mid: MarkerId, run: &str| {
            serde_json::json!({"evidence": {
                "evidence_id": EvidenceId::new(),
                "marker_id": mid,
                "objective_revision": "1",
                "acceptance_ref": "task:x",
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

    fn submit_mode(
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
    /// activation has not confirmed, `mode=normal` submissions are rejected;
    /// activation deliveries still enter the mailbox, pre-transfer pending
    /// deliveries are preserved, and post-commit old-generation submits are
    /// rejected as stale (#378).
    #[test]
    fn transfer_holds_normal_delivery_until_activation() {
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
        assert!(submit_mode(&store, mid, bearer_b, 1, "normal", "held-normal").is_err());
        assert!(submit_mode(&store, mid, bearer_b, 1, "activation", "act-pre").is_ok());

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
        let stale = submit_mode(&store, mid, bearer_a, 1, "activation", "stale-gen");
        assert!(stale.is_err(), "old generation must be rejected");
        assert!(submit_mode(&store, mid, bearer_b, 2, "normal", "held-post").is_err());
        assert!(submit_mode(&store, mid, bearer_b, 2, "activation", "act-post").is_ok());

        // Activation failure -> Evaluating; committed transfer unresolved so
        // the hold persists until activation confirms.
        ev(serde_json::json!({"event": "activation_failed_or_unknown"}));
        assert!(submit_mode(&store, mid, bearer_b, 2, "normal", "held-eval").is_err());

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
        );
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
        );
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
