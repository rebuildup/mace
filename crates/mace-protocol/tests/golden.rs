//! Golden contract tests: canonical serialization and digest stability.
//! Fixture files are the agreed wire bytes; changes require a contract
//! revision (M1-06 owns the full surface).

use mace_protocol::*;
use serde_json::Value;
use std::fs;
use std::path::Path;

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    fs::read_to_string(path).unwrap()
}

/// Decodes every complete JSONL frame in `text`.
fn decode_all(text: &str) -> Vec<Value> {
    let mut buf = text.as_bytes().to_vec();
    let mut out = Vec::new();
    while !buf.is_empty() {
        match decode_frame(&buf).unwrap() {
            Some((v, used)) => {
                buf.drain(..used);
                if !v.is_null() {
                    out.push(v);
                }
            }
            None => break,
        }
    }
    out
}

#[test]
fn session_hello_frames_decode() {
    let frames = decode_all(&fixture("session-hello.jsonl"));
    assert_eq!(frames.len(), 2);
    let req: JsonRpcRequest = serde_json::from_value(frames[0].clone()).unwrap();
    req.validate().unwrap();
    assert_eq!(req.method, "host.hello");
    assert_eq!(
        req.operation_id.unwrap().to_string(),
        "66666666-7777-4888-8999-000000000000"
    );
    let res: JsonRpcResponse = serde_json::from_value(frames[1].clone()).unwrap();
    assert!(res.error.is_none());
    assert!(res.result.is_some());
}

#[test]
fn delivery_submit_roundtrip() {
    let frames = decode_all(&fixture("delivery-submit.jsonl"));
    assert_eq!(frames.len(), 2);
    let req: JsonRpcRequest = serde_json::from_value(frames[0].clone()).unwrap();
    assert_eq!(req.method, "delivery.submit");
    let res: JsonRpcResponse = serde_json::from_value(frames[1].clone()).unwrap();
    let result = res.result.unwrap();
    assert_eq!(result["state"], "host_accepted");
    assert_eq!(result["replayed"], false);
}

#[test]
fn event_envelope_fixture_validates() {
    let text = fixture("event-envelope.json");
    let env: EventEnvelope = serde_json::from_str(&text).unwrap();
    env.validate_shape().unwrap();
    assert_eq!(env.seq, 7);
    assert_eq!(env.observed_at, "2026-11-29T12:00:00Z");
    // Re-serialization must be stable for digest-relevant fields.
    let again = serde_json::to_string(&env).unwrap();
    let env2: EventEnvelope = serde_json::from_str(&again).unwrap();
    assert_eq!(env, env2);
}

#[test]
fn digest_canonical_stability() {
    let payload = br#"{"finish":"stop","text":"OK"}"#;
    let d = content_digest(payload);
    assert!(d.starts_with("sha256:"));
    assert_eq!(d.len(), 71);
    assert!(d[7..].chars().all(|c| c.is_ascii_hexdigit()));
    assert!(verify_digest(&d, payload));
    assert!(!verify_digest(&d, b"different"));
}

#[test]
fn encode_frame_is_stable() {
    let v: Value = serde_json::from_str(&fixture("event-envelope.json")).unwrap();
    let f1 = encode_frame(&v).unwrap();
    let f2 = encode_frame(&v).unwrap();
    assert_eq!(f1, f2);
    assert!(f1.ends_with(b"\n"));
}

// ---------------------------------------------------------------------------
// M1-06: full TD 12.3 surface golden fixtures
// ---------------------------------------------------------------------------

fn fixture_neg(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/negative")
        .join(name);
    fs::read_to_string(path).unwrap()
}

fn request_params(frame: &Value) -> Value {
    let req: JsonRpcRequest = serde_json::from_value(frame.clone()).unwrap();
    req.validate().unwrap();
    req.params
}

fn response_result(frame: &Value) -> Value {
    let res: JsonRpcResponse = serde_json::from_value(frame.clone()).unwrap();
    assert!(res.error.is_none(), "fixture response must not error");
    res.result.unwrap()
}

#[test]
fn invocation_request_fixture() {
    let frames = decode_all(&fixture("methods/invocation-request.jsonl"));
    assert_eq!(frames.len(), 2);
    let req = request_params(&frames[0]);
    let params: InvocationRequestParams = serde_json::from_value(req).unwrap();
    params.validate_shape().unwrap();
    // payload_digest covers the canonical bytes of the inline payload.
    let canonical = serde_json::to_vec(params.payload.as_ref().unwrap()).unwrap();
    assert_eq!(params.payload_digest, content_digest(&canonical));
    let result: InvocationRequestResult =
        serde_json::from_value(response_result(&frames[1])).unwrap();
    assert!(matches!(result.outcome, InvocationOutcome::Accepted { .. }));
}

#[test]
fn invocation_payload_union_is_exclusive() {
    let mut params = InvocationRequestParams {
        invocation_id: mace_core::ids::InvocationId::new(),
        parent_execution_id: mace_core::ids::ExecutionId::new(),
        target: TargetSelector::Target {
            target_id: mace_core::ids::TargetId::new(),
        },
        payload: Some(serde_json::json!({"a": 1})),
        payload_ref: Some(PayloadRef {
            reference: "r".into(),
            digest: "d".into(),
            size_bytes: None,
        }),
        payload_digest: "sha256:x".into(),
    };
    assert!(params.validate_shape().is_err());
    params.payload_ref = None;
    assert!(params.validate_shape().is_ok());
}

#[test]
fn execution_lifecycle_fixture() {
    let frames = decode_all(&fixture("methods/execution-lifecycle.jsonl"));
    assert_eq!(frames.len(), 12);
    let methods = [
        method::EXECUTION_PREPARE,
        method::EXECUTION_START,
        method::EXECUTION_INSPECT,
        method::EXECUTION_QUIESCE,
        method::EXECUTION_CANCEL,
        method::EXECUTION_GRANT,
    ];
    for (i, m) in methods.iter().enumerate() {
        let req: JsonRpcRequest = serde_json::from_value(frames[i * 2].clone()).unwrap();
        assert_eq!(&req.method, m);
        // State-changing methods must carry operation_id (TD 12.3);
        // read-only queries like execution.inspect do not.
        if *m != method::EXECUTION_INSPECT {
            assert!(req.operation_id.is_some(), "{m} must carry operation_id");
        }
        let res: JsonRpcResponse = serde_json::from_value(frames[i * 2 + 1].clone()).unwrap();
        assert!(res.error.is_none());
        assert!(res.result.is_some());
    }
    let p: ExecutionPrepareParams = serde_json::from_value(request_params(&frames[0])).unwrap();
    assert_eq!(p.required_artifacts.len(), 1);
    let r: ExecutionPrepareResult = serde_json::from_value(response_result(&frames[1])).unwrap();
    assert!(matches!(r.readiness, PrepareReadiness::Ready));
    let _: ExecutionStartParams = serde_json::from_value(request_params(&frames[2])).unwrap();
    let _: ExecutionStartResult = serde_json::from_value(response_result(&frames[3])).unwrap();
    let _: ExecutionInspectParams = serde_json::from_value(request_params(&frames[4])).unwrap();
    let ri: ExecutionInspectResult = serde_json::from_value(response_result(&frames[5])).unwrap();
    assert_eq!(ri.state, mace_core::types::ExecutionState::Running);
    let _: ExecutionQuiesceParams = serde_json::from_value(request_params(&frames[6])).unwrap();
    let rq: ExecutionQuiesceResult = serde_json::from_value(response_result(&frames[7])).unwrap();
    assert!(matches!(rq.boundary, QuiesceBoundary::Safe { .. }));
    let _: ExecutionCancelParams = serde_json::from_value(request_params(&frames[8])).unwrap();
    let rc: ExecutionCancelResult = serde_json::from_value(response_result(&frames[9])).unwrap();
    assert_eq!(rc.observation, CancelObservation::Confirmed);
    let g: ExecutionGrantParams = serde_json::from_value(request_params(&frames[10])).unwrap();
    assert_eq!(g.grant.grant_seq, 3);
    let rg: ExecutionGrantResult = serde_json::from_value(response_result(&frames[11])).unwrap();
    assert!(rg.accepted);
}

#[test]
fn artifact_advisory_fixture() {
    let frames = decode_all(&fixture("methods/artifact-advisory.jsonl"));
    assert_eq!(frames.len(), 4);
    let av: ArtifactVerifyParams = serde_json::from_value(request_params(&frames[0])).unwrap();
    assert_eq!(av.required_artifacts.len(), 1);
    let arv: ArtifactVerifyResult = serde_json::from_value(response_result(&frames[1])).unwrap();
    assert!(arv.results[0].reachable);
    let ad: AdvisoryRequestParams = serde_json::from_value(request_params(&frames[2])).unwrap();
    assert_eq!(ad.kind, "wait_condition");
    let adr: AdvisoryRequestResult = serde_json::from_value(response_result(&frames[3])).unwrap();
    assert!(matches!(adr.acceptance, AdvisoryAcceptance::Accepted));
}

#[test]
fn host_ops_fixture() {
    let frames = decode_all(&fixture("methods/host-ops.jsonl"));
    assert_eq!(frames.len(), 4);
    let ha: HostAttachParams = serde_json::from_value(request_params(&frames[0])).unwrap();
    assert_eq!(ha.identity.protocol_version, PROTOCOL_VERSION);
    let har: HostAttachResult = serde_json::from_value(response_result(&frames[1])).unwrap();
    assert_eq!(har.connection_generation, 8);
    let hs: HostStatusParams = serde_json::from_value(request_params(&frames[2])).unwrap();
    let _ = hs;
    let hsr: HostStatusResult = serde_json::from_value(response_result(&frames[3])).unwrap();
    assert_eq!(hsr.active_executions, 2);
}

#[test]
fn hello_compatibility_is_explicit() {
    let offered = VersionInfo {
        protocol_version: PROTOCOL_VERSION,
        host_version: "0.0.2".into(),
    };
    let caps = vec!["delivery.submit".to_string()];
    assert!(check_hello_compatibility(&offered, &caps, &[]).is_ok());
    assert!(check_hello_compatibility(&offered, &caps, &["delivery.submit".to_string()]).is_ok());
    // Unknown protocol version is refused, never negotiated down.
    let bad = VersionInfo {
        protocol_version: PROTOCOL_VERSION + 1,
        host_version: "0.0.2".into(),
    };
    assert!(matches!(
        check_hello_compatibility(&bad, &caps, &[]),
        Err(ProtocolError::ProtocolMismatch { .. })
    ));
    // Missing required capability is an explicit refusal.
    assert!(matches!(
        check_hello_compatibility(&offered, &caps, &["artifact.verify".to_string()]),
        Err(ProtocolError::UnsupportedCapability(_))
    ));
}

#[test]
fn delivery_ops_fixture() {
    let frames = decode_all(&fixture("methods/delivery-ops.jsonl"));
    assert_eq!(frames.len(), 12);
    let methods = [
        method::DELIVERY_INSPECT,
        method::DELIVERY_LIST,
        method::DELIVERY_GET,
        method::DELIVERY_AWAIT,
        method::DELIVERY_TRANSITION,
        method::DELIVERY_COMPLETE,
    ];
    for (i, m) in methods.iter().enumerate() {
        let req: JsonRpcRequest = serde_json::from_value(frames[i * 2].clone()).unwrap();
        assert_eq!(&req.method, m);
    }
    let di: DeliveryInspectParams = serde_json::from_value(request_params(&frames[0])).unwrap();
    let dir: DeliveryInspectResult = serde_json::from_value(response_result(&frames[1])).unwrap();
    assert_eq!(dir.delivery_id, di.delivery_id);
    let dl: DeliveryListParams = serde_json::from_value(request_params(&frames[2])).unwrap();
    assert!(dl.marker_id.is_some());
    let dlr: DeliveryListResult = serde_json::from_value(response_result(&frames[3])).unwrap();
    assert_eq!(dlr.deliveries.len(), 1);
    let dg: DeliveryGetParams = serde_json::from_value(request_params(&frames[4])).unwrap();
    let dgr: DeliveryGetResult = serde_json::from_value(response_result(&frames[5])).unwrap();
    assert_eq!(dgr.delivery.delivery_id, dg.delivery_id);
    let da: DeliveryAwaitParams = serde_json::from_value(request_params(&frames[6])).unwrap();
    assert!(da.participant_id.is_some());
    let dar: DeliveryAwaitResult = serde_json::from_value(response_result(&frames[7])).unwrap();
    assert!(!dar.timed_out);
    let dt: DeliveryTransitionParams = serde_json::from_value(request_params(&frames[8])).unwrap();
    assert!(dt.actor.is_some());
    let _: DeliveryTransitionResult = serde_json::from_value(response_result(&frames[9])).unwrap();
    let dc: DeliveryCompleteParams = serde_json::from_value(request_params(&frames[10])).unwrap();
    assert!(dc.result_digest.is_some());
    let dcr: DeliveryCompleteResult = serde_json::from_value(response_result(&frames[11])).unwrap();
    assert_eq!(dcr.state, mace_core::types::DeliveryState::Consumed);
}

#[test]
fn events_streams_fixture() {
    let frames = decode_all(&fixture("methods/events-streams.jsonl"));
    assert_eq!(frames.len(), 7);
    // First frame is a notification: no id, no response.
    let note: JsonRpcNotification = serde_json::from_value(frames[0].clone()).unwrap();
    assert_eq!(note.method, method::EVENTS_AVAILABLE);
    let np: EventsAvailableParams = serde_json::from_value(note.params).unwrap();
    assert_eq!(np.latest_seq, 42);

    let er: EventsReadParams = serde_json::from_value(request_params(&frames[1])).unwrap();
    assert_eq!(er.limit, 10);
    let err: EventsReadResult = serde_json::from_value(response_result(&frames[2])).unwrap();
    assert_eq!(err.events.len(), 1);
    err.events[0].validate_shape().unwrap();
    let ea: EventsAckParams = serde_json::from_value(request_params(&frames[3])).unwrap();
    let ear: EventsAckResult = serde_json::from_value(response_result(&frames[4])).unwrap();
    assert_eq!(ear.acked_seq, ea.last_contiguous_seq);
    let sl: StreamsListParams = serde_json::from_value(request_params(&frames[5])).unwrap();
    assert!(sl.target_id.is_some());
    let slr: StreamsListResult = serde_json::from_value(response_result(&frames[6])).unwrap();
    assert_eq!(slr.streams.len(), 1);
}

#[test]
fn evidence_record_fixture() {
    let frames = decode_all(&fixture("methods/evidence-record.jsonl"));
    assert_eq!(frames.len(), 2);
    let ep: EvidenceRecordParams = serde_json::from_value(request_params(&frames[0])).unwrap();
    assert_eq!(
        ep.evidence.outcome,
        mace_core::types::VerificationOutcome::Pass
    );
    let er: EvidenceRecordResult = serde_json::from_value(response_result(&frames[1])).unwrap();
    assert!(!er.replayed);
}

#[test]
fn admin_ops_fixture_covers_provisional_surface() {
    let frames = decode_all(&fixture("methods/admin-ops.jsonl"));
    assert_eq!(frames.len(), 26);
    for pair in frames.chunks_exact(2) {
        let req: JsonRpcRequest = serde_json::from_value(pair[0].clone()).unwrap();
        assert!(req.method.starts_with("admin."), "{}", req.method);
        // Every admin params payload must deserialize into its typed form.
        match req.method.as_str() {
            method::ADMIN_MARKER_CREATE => {
                let _: AdminMarkerCreateParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_MARKER_GET => {
                let _: AdminMarkerGetParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_MARKER_LIST => {
                let _: AdminMarkerListParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_MARKER_STOP => {
                let _: AdminMarkerStopParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_PARTICIPANT_REGISTER => {
                let _: AdminParticipantRegisterParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_TARGET_REGISTER => {
                let _: AdminTargetRegisterParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_PARTICIPANT_GET => {
                let _: AdminParticipantGetParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_TARGET_GET => {
                let _: AdminTargetGetParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_SESSION_BIND => {
                let _: AdminSessionBindParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_SESSION_GET => {
                let _: AdminSessionGetParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_SESSION_FIND => {
                let _: AdminSessionFindParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_MARKER_EVENT => {
                let _: AdminMarkerEventParams = serde_json::from_value(req.params).unwrap();
            }
            method::ADMIN_MARKER_COMMIT => {
                let _: AdminMarkerCommitParams = serde_json::from_value(req.params).unwrap();
            }
            other => panic!("unexpected admin method {other}"),
        }
        let res: JsonRpcResponse = serde_json::from_value(pair[1].clone()).unwrap();
        assert!(res.error.is_none(), "{} errored", req.method);
    }
    // Spot-check typed results for the stateful admin methods.
    let get_res: JsonRpcResponse = serde_json::from_value(frames[3].clone()).unwrap();
    let _: AdminMarkerGetResult = serde_json::from_value(get_res.result.unwrap()).unwrap();
    let commit_res: JsonRpcResponse = serde_json::from_value(frames[25].clone()).unwrap();
    let cr: AdminMarkerCommitResult = serde_json::from_value(commit_res.result.unwrap()).unwrap();
    assert_eq!(cr.generation, 4);
}

// ---------------------------------------------------------------------------
// Negative golden fixtures (TD 12 canonical rules)
// ---------------------------------------------------------------------------

#[test]
fn negative_fixtures_are_rejected() {
    // Batch arrays are forbidden (TD 12).
    let batch = fixture_neg("batch.jsonl");
    assert!(decode_frame(batch.as_bytes()).is_err());

    // JSON-RPC id must be canonical lowercase UUID.
    let upper = fixture_neg("uppercase-id.jsonl");
    let (v, _) = decode_frame(upper.as_bytes()).unwrap().unwrap();
    assert!(serde_json::from_value::<JsonRpcRequest>(v).is_err());

    // Non-negative counters reject negatives at deserialization.
    let neg = fixture_neg("counter.json");
    let (v, _) = decode_frame(neg.as_bytes()).unwrap().unwrap();
    assert!(serde_json::from_value::<NonNegativeI64>(v).is_err());

    // Unknown enum variants are rejected.
    let bad_enum = fixture_neg("unknown-enum.json");
    let (v, _) = decode_frame(bad_enum.as_bytes()).unwrap().unwrap();
    let req: JsonRpcRequest = serde_json::from_value(v).unwrap();
    assert!(serde_json::from_value::<DeliveryListParams>(req.params).is_err());

    // RFC 3339 timestamps reject non-timestamps.
    let bad_ts = fixture_neg("bad-timestamp.json");
    let (v, _) = decode_frame(bad_ts.as_bytes()).unwrap().unwrap();
    assert!(serde_json::from_value::<WireTimestamp>(v).is_err());

    // Invalid UTF-8 is a malformed frame.
    assert!(decode_frame(&[0xff, 0xfe, b'\n']).is_err());
}

#[test]
fn snake_case_enums_and_digest_format_hold() {
    // snake_case is the wire enum form; SCREAMING or camelCase must fail.
    assert!(
        serde_json::from_value::<mace_core::types::DeliveryState>(serde_json::json!(
            "host_accepted"
        ))
        .is_ok()
    );
    assert!(
        serde_json::from_value::<mace_core::types::DeliveryState>(serde_json::json!(
            "HostAccepted"
        ))
        .is_err()
    );
    // sha256 digest canonical form.
    assert!(verify_digest(
        "sha256:b13bf05c81ba9c9a940c7e3f9817993e75e04d2bc4e6c8afb61347d71776d95e",
        br#"{"task":"review diff"}"#
    ));
    assert!(!verify_digest("sha256:XYZ", b"x"));
}
