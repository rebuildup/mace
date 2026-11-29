//! Authority request dispatch: maps wire methods to store operations.
//!
//! v0.0.1 implements the local-loop subset of TD §12.3 plus the provisional
//! `admin.*` management surface. Full execution.*/invocation.*/advisory.*
//! methods are M1 scope and return METHOD_NOT_FOUND here.

use crate::store::SqliteStore;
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
            Ok(serde_json::to_value(DeliveryInspectResult {
                delivery_id: d.delivery_id,
                state: d.state,
                last_error: None,
                attempts: d.attempt,
            })
            .unwrap())
        }
        methods::method::DELIVERY_LIST => {
            let p: DeliveryListParams = parse(params)?;
            let deliveries = store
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
                })
                .take(p.limit.unwrap_or(u32::MAX) as usize)
                .collect();
            Ok(serde_json::to_value(DeliveryListResult { deliveries }).unwrap())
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
            let markers = store.list_markers(p.status).map_err(store_err)?;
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
        methods::method::ADMIN_TARGET_GET => {
            let p: AdminTargetGetParams = parse(params)?;
            let target = store.get_target(p.target_id).map_err(store_err)?;
            Ok(serde_json::to_value(AdminTargetGetResult { target }).unwrap())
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
        mace_core::traits::StoreError::CasConflict { .. } => {
            err(ErrorCode::StaleGeneration, "CAS conflict")
        }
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
    };
    store.upsert_delivery(&delivery).map_err(store_err)?;
    Ok(serde_json::to_value(DeliverySubmitResult {
        delivery_id: delivery.delivery_id,
        state: delivery.state,
        replayed: false,
    })
    .unwrap())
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

fn create_marker(store: &SqliteStore, p: AdminMarkerCreateParams) -> Result<Value, JsonRpcError> {
    let w = p.marker;
    let marker_id = mace_core::ids::MarkerId::new();
    let digest = {
        use sha2::Digest;
        sha2::Sha256::digest(w.policy_ref.as_bytes())
    };
    let marker = Marker {
        marker_id,
        objective_anchor: ObjectiveAnchor {
            source_kind: "admin".into(),
            source_ref: w.policy_ref.clone(),
            revision: "0".into(),
            content_digest: format!("sha256:{}", hex_lower(&digest)),
            acceptance_refs: vec![],
        },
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

fn hex_lower(digest: &sha2::digest::Output<sha2::Sha256>) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}
