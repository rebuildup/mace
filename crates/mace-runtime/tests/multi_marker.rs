//! M1-13 (#21) local integration fixture: two markers with independent
//! ownership, deliveries, transfers and scoped stop — proving scope
//! isolation (scope混入0), single ownership (二重所有0), old-epoch
//! rejection and undelivered-result retention over the real dispatch
//! surface (`authority::dispatch` + `SqliteStore`).

use mace_core::ids::{
    ExecutionId, InvocationId, MarkerId, OperationId, ParticipantId, TargetId, TransferId,
};
use mace_core::types::{ConnectivityState, Execution, ExecutionState, NativeRef};
use mace_protocol::jsonrpc::JsonRpcRequest;
use mace_protocol::methods;
use mace_runtime::authority::{dispatch, requires_operation_id};
use mace_runtime::store::SqliteStore;
use serde_json::{Value, json};

fn call(store: &SqliteStore, method: &str, params: Value) -> Result<Value, String> {
    let req = JsonRpcRequest::new(method, params);
    let req = if requires_operation_id(method) {
        req.with_operation(OperationId::new())
    } else {
        req
    };
    dispatch(store, &req).map_err(|e| format!("{e:?}"))
}

fn create_marker_with_anchor(store: &SqliteStore, project: &str, name: &str) -> MarkerId {
    let r = call(
        store,
        methods::method::ADMIN_MARKER_CREATE,
        json!({"marker": {
            "objective_anchor": {
                "source_kind": "test",
                "source_ref": format!("{project}/{name}"),
                "revision": "0",
                "content_digest": format!("sha256:{}", "0".repeat(64)),
                "acceptance_refs": [format!("ac:{project}/{name}")]
            },
            "policy_ref": "policy",
            "budget": null
        }}),
    )
    .unwrap();
    r["marker_id"].as_str().unwrap().parse().unwrap()
}

fn create_marker(store: &SqliteStore) -> MarkerId {
    create_marker_with_anchor(store, "fixture", "marker")
}

fn marker_event(store: &SqliteStore, mid: MarkerId, event: Value) {
    call(
        store,
        methods::method::ADMIN_MARKER_EVENT,
        json!({"marker_id": mid, "event": event}),
    )
    .unwrap();
}

fn register_execution(store: &SqliteStore, mid: MarkerId, id: ExecutionId) {
    store
        .upsert_execution(&Execution {
            execution_id: id,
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
}

fn marker(store: &SqliteStore, mid: MarkerId) -> Value {
    call(
        store,
        methods::method::ADMIN_MARKER_GET,
        json!({"marker_id": mid}),
    )
    .unwrap()["marker"]
        .clone()
}

fn submit_delivery_value(store: &SqliteStore, delivery: Value) -> Result<Value, String> {
    call(
        store,
        methods::method::DELIVERY_SUBMIT,
        json!({"delivery": delivery}),
    )
}

fn submit_delivery(
    store: &SqliteStore,
    delivery_id: &str,
    mid: MarkerId,
    exec: ExecutionId,
    generation: u64,
    payload: &str,
) -> Result<Value, String> {
    submit_delivery_value(
        store,
        json!({
            "delivery_id": delivery_id,
            "marker_id": mid,
            "execution_id": exec,
            "expected_generation": generation,
            "address": {"kind": "marker"},
            "mode": "normal",
            "payload_ref": payload,
            "payload_digest": format!("sha256:{}", "0".repeat(64))
        }),
    )
}

#[derive(Clone, Copy)]
struct HarnessIds {
    owner_a: ParticipantId,
    owner_b: ParticipantId,
    responder_c: ParticipantId,
    claude_target: TargetId,
    opencode_target: TargetId,
}

fn harness_ids() -> HarnessIds {
    HarnessIds {
        owner_a: ParticipantId::new(),
        owner_b: ParticipantId::new(),
        responder_c: ParticipantId::new(),
        claude_target: TargetId::new(),
        opencode_target: TargetId::new(),
    }
}

fn register_participant_binding(store: &SqliteStore, id: ParticipantId, binding_kind: &str) {
    call(
        store,
        methods::method::ADMIN_PARTICIPANT_REGISTER,
        json!({"participant": {
            "participant_id": id,
            "binding_kinds": [binding_kind],
            "wait_refs": [],
            "capability_profile_ref": format!("cap-{binding_kind}"),
            "status": "registered"
        }}),
    )
    .unwrap();
}

fn register_target_binding(store: &SqliteStore, id: TargetId, binding_kind: &str) {
    call(
        store,
        methods::method::ADMIN_TARGET_REGISTER,
        json!({"target": {
            "target_id": id,
            "identity_fingerprint": format!("fp-{binding_kind}"),
            "transport_config": {},
            "capability_profile_ref": format!("cap-{binding_kind}")
        }}),
    )
    .unwrap();
}

fn register_harnesses(store: &SqliteStore, ids: &HarnessIds) {
    register_participant_binding(store, ids.owner_a, "claude-code");
    register_participant_binding(store, ids.owner_b, "opencode");
    register_participant_binding(store, ids.responder_c, "claude-code");
    register_target_binding(store, ids.claude_target, "claude-code");
    register_target_binding(store, ids.opencode_target, "opencode");
}

fn bind_session(
    store: &SqliteStore,
    execution_id: ExecutionId,
    namespace: &str,
    session_ref: &str,
    participant_id: ParticipantId,
) {
    call(
        store,
        methods::method::ADMIN_SESSION_BIND,
        json!({
            "session_namespace": namespace,
            "session_ref": session_ref,
            "execution_id": execution_id,
            "participant_id": participant_id
        }),
    )
    .unwrap();
}

fn register_execution_for(
    store: &SqliteStore,
    mid: MarkerId,
    execution_id: ExecutionId,
    participant_id: ParticipantId,
    target_id: TargetId,
    binding_kind: &str,
    session_ref: &str,
) {
    store
        .upsert_execution(&Execution {
            execution_id,
            marker_id: mid,
            participant_id,
            target_id,
            native_ref: Some(NativeRef {
                binding_kind: binding_kind.into(),
                session_namespace: binding_kind.into(),
                session_ref: session_ref.into(),
                run_ref: None,
                process_identity: None,
            }),
            native_invocation_ref: Some(InvocationId::new()),
            initiated_generation: 0,
            state: ExecutionState::Idle,
            connectivity: ConnectivityState::Connected,
            current_grant_id: None,
            last_observed_at: None,
        })
        .unwrap();
    bind_session(
        store,
        execution_id,
        binding_kind,
        session_ref,
        participant_id,
    );
}

fn register_ab_executions(
    store: &SqliteStore,
    mid: MarkerId,
    label: &str,
    ids: &HarnessIds,
) -> (ExecutionId, ExecutionId) {
    let a = ExecutionId::new();
    let b = ExecutionId::new();
    register_execution_for(
        store,
        mid,
        a,
        ids.owner_a,
        ids.claude_target,
        "claude-code",
        &format!("sess-{label}-a"),
    );
    register_execution_for(
        store,
        mid,
        b,
        ids.owner_b,
        ids.opencode_target,
        "opencode",
        &format!("sess-{label}-b"),
    );
    (a, b)
}

fn delivery_transition(store: &SqliteStore, delivery_id: &str, event: Value) {
    call(
        store,
        methods::method::DELIVERY_TRANSITION,
        json!({
            "delivery_id": delivery_id,
            "event": event,
            "actor": "multi-marker-fixture"
        }),
    )
    .unwrap();
}

fn delivery_complete(store: &SqliteStore, delivery_id: &str, result_ref: &str) -> Value {
    call(
        store,
        methods::method::DELIVERY_COMPLETE,
        json!({
            "delivery_id": delivery_id,
            "result_ref": result_ref,
            "actor": "multi-marker-fixture"
        }),
    )
    .unwrap()
}

fn await_delivery(store: &SqliteStore, params: Value) -> Value {
    call(store, methods::method::DELIVERY_AWAIT, params).unwrap()
}

fn evaluate_marker(store: &SqliteStore, mid: MarkerId, forced_reevaluation: bool) -> Value {
    call(
        store,
        methods::method::ADMIN_MARKER_EVALUATE,
        json!({"marker_id": mid, "forced_reevaluation": forced_reevaluation}),
    )
    .unwrap()
}

fn marker_ids(store: &SqliteStore) -> Vec<MarkerId> {
    call(store, methods::method::ADMIN_MARKER_LIST, json!({})).unwrap()["markers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m.as_str().unwrap().parse().unwrap())
        .collect()
}

#[test]
fn multi_marker_isolation_transfer_and_scoped_stop() {
    let store = SqliteStore::in_memory().unwrap();
    let a = create_marker(&store);
    let b = create_marker(&store);
    assert_ne!(a, b);

    // --- Marker A: full ownership transfer A1 -> A2 (single bearer). ---
    let a1 = ExecutionId::new();
    let a2 = ExecutionId::new();
    let b1 = ExecutionId::new();
    register_execution(&store, a, a1);
    register_execution(&store, b, b1);

    marker_event(
        &store,
        a,
        json!({"event": "ownership_acquired", "bearer_execution_id": a1}),
    );
    marker_event(&store, a, json!({"event": "reevaluation_required"}));
    let transfer = TransferId::new();
    marker_event(
        &store,
        a,
        json!({
            "event": "transfer_selected",
            "transfer_id": transfer,
            "candidate": a2,
        }),
    );
    let commit = call(
        &store,
        methods::method::ADMIN_MARKER_COMMIT,
        json!({
            "marker_id": a,
            "transfer_id": transfer,
            "new_bearer": a2,
        }),
    )
    .unwrap();
    assert_eq!(commit["generation"], 2);
    marker_event(&store, a, json!({"event": "activation_confirmed"}));

    // Scope isolation: marker B never saw A's transfer — still unowned,
    // no bearer, generation untouched (二重所有0 / scope混入0).
    let bm = marker(&store, b);
    assert!(bm["bearer_execution_id"].is_null());
    assert_eq!(bm["current_generation"], 0);

    // --- Deliveries on the current epoch; duplicates replay. ---
    let d1 = submit_delivery(
        &store,
        "11111111-1111-4111-8111-111111111111",
        a,
        a2,
        2,
        "payload-a",
    )
    .unwrap();
    assert_eq!(d1["state"], "host_accepted");
    // Pseudo-transport duplicate: same delivery_id replays idempotently.
    let dup = submit_delivery(
        &store,
        "11111111-1111-4111-8111-111111111111",
        a,
        a2,
        2,
        "payload-a",
    )
    .unwrap();
    assert_eq!(dup["replayed"], true);

    // Old-epoch rejection: generation 1 is fenced after the commit (INV-03).
    let stale = submit_delivery(
        &store,
        "22222222-2222-4222-8222-222222222222",
        a,
        a2,
        1,
        "payload-stale",
    );
    assert!(stale.is_err());

    // Undelivered result retention: B's delivery stays durable even
    // though nobody awaits it, and survives A's lifecycle.
    submit_delivery(
        &store,
        "33333333-3333-4333-8333-333333333333",
        b,
        b1,
        0,
        "payload-b",
    )
    .unwrap();
    let listed = call(
        &store,
        methods::method::DELIVERY_LIST,
        json!({"marker_id": b}),
    )
    .unwrap();
    assert_eq!(listed["deliveries"].as_array().unwrap().len(), 1);

    // Scoped stop: closing B leaves A active with its bearer.
    call(
        &store,
        methods::method::ADMIN_MARKER_STOP,
        json!({"marker_id": b, "reason": "integration fixture"}),
    )
    .unwrap();
    assert_eq!(marker(&store, b)["status"], "closed");
    let am = marker(&store, a);
    assert_eq!(am["status"], "active");
    assert_eq!(am["bearer_execution_id"].as_str().unwrap(), a2.to_string());
    // Post-stop submissions to B are refused (terminal marker).
    assert!(
        submit_delivery(
            &store,
            "44444444-4444-4444-8444-444444444444",
            b,
            b1,
            0,
            "payload-after-stop",
        )
        .is_err()
    );
}

fn register_participant(store: &SqliteStore) -> ParticipantId {
    let id = ParticipantId::new();
    call(
        store,
        methods::method::ADMIN_PARTICIPANT_REGISTER,
        json!({"participant": {
            "participant_id": id,
            "binding_kinds": ["test"],
            "wait_refs": [],
            "capability_profile_ref": "test",
            "status": "registered"
        }}),
    )
    .unwrap();
    id
}

#[test]
fn native_reply_correlation_and_reconnect_resume() {
    let store = SqliteStore::in_memory().unwrap();
    let mid = create_marker(&store);
    let responder = register_participant(&store);
    let exec = ExecutionId::new();
    register_execution(&store, mid, exec);
    marker_event(
        &store,
        mid,
        json!({"event": "ownership_acquired", "bearer_execution_id": exec}),
    );

    // A->B request: normal delivery addressed to the marker mailbox.
    let req = submit_delivery(
        &store,
        "55555555-5555-4555-8555-555555555555",
        mid,
        exec,
        1,
        "req-a-to-b",
    )
    .unwrap();
    assert_eq!(req["state"], "host_accepted");

    // C result: native_reply correlated to the request via reply_to and
    // attributed to the responder participant.
    let result = call(
        &store,
        methods::method::DELIVERY_SUBMIT,
        json!({"delivery": {
            "delivery_id": "66666666-6666-4666-8666-666666666666",
            "marker_id": mid,
            "execution_id": exec,
            "expected_generation": 1,
            "address": {"kind": "marker"},
            "mode": "native_reply",
            "payload_ref": "result-c",
            "payload_digest": format!("sha256:{}", "0".repeat(64)),
            "originator": responder,
            "reply_to": "55555555-5555-4555-8555-555555555555"
        }}),
    )
    .unwrap();
    assert_eq!(result["state"], "host_accepted");

    // Requester-side wait: an unfiltered await surfaces the request first
    // (insertion order); the reply_to filter surfaces only the C result.
    let head = call(
        &store,
        methods::method::DELIVERY_AWAIT,
        json!({"marker_id": mid, "timeout_ms": 1}),
    )
    .unwrap();
    assert_eq!(
        head["delivery"]["delivery_id"].as_str().unwrap(),
        "55555555-5555-4555-8555-555555555555"
    );
    let reply = call(
        &store,
        methods::method::DELIVERY_AWAIT,
        json!({
            "reply_to": "55555555-5555-4555-8555-555555555555",
            "timeout_ms": 1
        }),
    )
    .unwrap();
    assert_eq!(reply["timed_out"], false);
    assert_eq!(
        reply["delivery"]["delivery_id"].as_str().unwrap(),
        "66666666-6666-4666-8666-666666666666"
    );
    assert_eq!(
        reply["delivery"]["originator"].as_str().unwrap(),
        responder.to_string()
    );

    // Reconnect/resume: await is stateless — a fresh await after a
    // "disconnect" returns the same durable delivery immediately.
    let resume = call(
        &store,
        methods::method::DELIVERY_AWAIT,
        json!({"delivery_id": "66666666-6666-4666-8666-666666666666", "timeout_ms": 1}),
    )
    .unwrap();
    assert_eq!(resume["timed_out"], false);
    assert_eq!(
        resume["delivery"]["delivery_id"].as_str().unwrap(),
        "66666666-6666-4666-8666-666666666666"
    );

    // Cross-marker reply correlation is refused.
    let other = create_marker(&store);
    let cross = call(
        &store,
        methods::method::DELIVERY_SUBMIT,
        json!({"delivery": {
            "delivery_id": "77777777-7777-4777-8777-777777777777",
            "marker_id": other,
            "execution_id": exec,
            "expected_generation": 0,
            "address": {"kind": "marker"},
            "mode": "native_reply",
            "payload_ref": "cross",
            "payload_digest": format!("sha256:{}", "0".repeat(64)),
            "reply_to": "55555555-5555-4555-8555-555555555555"
        }}),
    );
    assert!(cross.is_err());
}

#[test]
fn undelivered_results_survive_authority_restart() {
    // Pseudo transport loss / authority restart: durable deliveries and
    // marker state must be re-awaitable from the reopened store (F-04/F-05).
    let dir = std::env::temp_dir().join(format!("mace-m13-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("authority.db");

    let mid;
    {
        let store = SqliteStore::open(&db).unwrap();
        mid = create_marker(&store);
        let exec = ExecutionId::new();
        register_execution(&store, mid, exec);
        marker_event(
            &store,
            mid,
            json!({"event": "ownership_acquired", "bearer_execution_id": exec}),
        );
        submit_delivery(
            &store,
            "88888888-8888-4888-8888-888888888888",
            mid,
            exec,
            1,
            "payload-restart",
        )
        .unwrap();
    }

    {
        let store = SqliteStore::open(&db).unwrap();
        let resumed = call(
            &store,
            methods::method::DELIVERY_AWAIT,
            json!({
                "delivery_id": "88888888-8888-4888-8888-888888888888",
                "timeout_ms": 1
            }),
        )
        .unwrap();
        assert_eq!(resumed["timed_out"], false);
        assert_eq!(
            resumed["delivery"]["payload_ref"].as_str().unwrap(),
            "payload-restart"
        );
        // Marker ownership state also survives the restart.
        let m = marker(&store, mid);
        assert_eq!(m["status"], "active");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_project_harness_fixture_covers_transfer_reevaluation_and_faults() {
    // Project has no domain entity yet; the persisted boundary is the
    // project-local authority store (`.mace/authority.db`). Two stores model
    // the issue's two projects without inventing a fixture-only grouping.
    let dir = std::env::temp_dir().join(format!("mace-m13-projects-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("project-a")).unwrap();
    std::fs::create_dir_all(dir.join("project-b")).unwrap();
    let store_a = SqliteStore::open(&dir.join("project-a").join("authority.db")).unwrap();
    let store_b = SqliteStore::open(&dir.join("project-b").join("authority.db")).unwrap();
    let ids = harness_ids();
    register_harnesses(&store_a, &ids);
    register_harnesses(&store_b, &ids);

    // Project A: two markers. PA1 carries term reevaluation, A->B transfer,
    // independent C native_reply retention and the normal-path checks.
    let pa1 = create_marker_with_anchor(&store_a, "project-a", "pa1");
    let pa2 = create_marker_with_anchor(&store_a, "project-a", "pa2");
    let (pa1_a, pa1_b) = register_ab_executions(&store_a, pa1, "pa1", &ids);
    let pa1_c = ExecutionId::new();
    register_execution_for(
        &store_a,
        pa1,
        pa1_c,
        ids.responder_c,
        ids.claude_target,
        "claude-code",
        "sess-pa1-c",
    );
    let (pa2_a, _pa2_b) = register_ab_executions(&store_a, pa2, "pa2", &ids);
    assert_eq!(marker_ids(&store_a).len(), 2);

    marker_event(
        &store_a,
        pa1,
        json!({"event": "ownership_acquired", "bearer_execution_id": pa1_a}),
    );
    let renew_eval = evaluate_marker(&store_a, pa1, false);
    assert_eq!(renew_eval["decision"], "renew");
    assert_eq!(renew_eval["reason"], "ordinary_boundary");
    marker_event(
        &store_a,
        pa1,
        json!({"event": "ordinary_boundary", "renew_allowed": true}),
    );
    let forced = evaluate_marker(&store_a, pa1, true);
    assert_eq!(forced["decision"], "evaluate");
    assert_eq!(forced["reason"], "forced_reevaluation");
    let pa1_term = marker(&store_a, pa1);
    assert_eq!(pa1_term["status"], "active");
    assert_eq!(pa1_term["current_generation"], 1);
    assert_eq!(pa1_term["term_seq"], 2);

    // PA2 stays an independent second marker in the same project.
    marker_event(
        &store_a,
        pa2,
        json!({"event": "ownership_acquired", "bearer_execution_id": pa2_a}),
    );
    submit_delivery(
        &store_a,
        "a2000000-0000-4000-8000-000000000001",
        pa2,
        pa2_a,
        1,
        "project-a/pa2/input",
    )
    .unwrap();

    // PA1 request plus C's independent native_reply; duplicate submit and a
    // pseudo-transport disconnect/reconcile are folded into the same epoch.
    let req_id = "a1000000-0000-4000-8000-000000000001";
    let res_id = "a1000000-0000-4000-8000-000000000002";
    let req = json!({
        "delivery_id": req_id,
        "marker_id": pa1,
        "execution_id": pa1_a,
        "expected_generation": 1,
        "address": {"kind": "marker"},
        "mode": "normal",
        "payload_ref": "project-a/pa1/request",
        "payload_digest": format!("sha256:{}", "0".repeat(64)),
        "originator": ids.owner_a
    });
    let req_res = submit_delivery_value(&store_a, req.clone()).unwrap();
    assert_eq!(req_res["state"], "host_accepted");
    assert_eq!(req_res["replayed"], false);
    let dup = submit_delivery_value(&store_a, req).unwrap();
    assert_eq!(dup["replayed"], true);

    submit_delivery_value(
        &store_a,
        json!({
            "delivery_id": res_id,
            "marker_id": pa1,
            "execution_id": pa1_c,
            "expected_generation": 1,
            "address": {"kind": "marker"},
            "mode": "native_reply",
            "payload_ref": "project-a/pa1/result-c",
            "payload_digest": format!("sha256:{}", "0".repeat(64)),
            "originator": ids.responder_c,
            "reply_to": req_id
        }),
    )
    .unwrap();

    delivery_transition(&store_a, req_id, json!({"event": "connection_lost"}));
    let lost = await_delivery(&store_a, json!({"delivery_id": req_id, "timeout_ms": 1}));
    assert_eq!(lost["delivery"]["state"], "unknown");
    delivery_transition(
        &store_a,
        req_id,
        json!({"event": "reconciled", "state": "host_accepted"}),
    );

    // Reevaluation selects the transfer; C's reply remains awaitable while
    // normal mailbox delivery is held, then survives the epoch commit.
    marker_event(&store_a, pa1, json!({"event": "reevaluation_required"}));
    let transfer = TransferId::new();
    marker_event(
        &store_a,
        pa1,
        json!({
            "event": "transfer_selected",
            "transfer_id": transfer,
            "candidate": pa1_b
        }),
    );
    let held_reply = await_delivery(&store_a, json!({"reply_to": req_id, "timeout_ms": 1}));
    assert_eq!(held_reply["delivery"]["delivery_id"], res_id);
    let commit = call(
        &store_a,
        methods::method::ADMIN_MARKER_COMMIT,
        json!({
            "marker_id": pa1,
            "transfer_id": transfer,
            "new_bearer": pa1_b
        }),
    )
    .unwrap();
    assert_eq!(commit["generation"], 2);
    marker_event(&store_a, pa1, json!({"event": "activation_confirmed"}));
    let pa1_after = marker(&store_a, pa1);
    assert_eq!(pa1_after["status"], "active");
    assert_eq!(
        pa1_after["bearer_execution_id"].as_str().unwrap(),
        pa1_b.to_string()
    );
    assert_eq!(pa1_after["current_generation"], 2);
    assert_eq!(pa1_after["term_seq"], 3);

    // The normal native path still works on the new epoch: submit, await,
    // native_accepted, complete.
    let req2_id = "a1000000-0000-4000-8000-000000000003";
    submit_delivery_value(
        &store_a,
        json!({
            "delivery_id": req2_id,
            "marker_id": pa1,
            "execution_id": pa1_b,
            "expected_generation": 2,
            "address": {"kind": "participant", "participant_id": ids.owner_b},
            "mode": "normal",
            "payload_ref": "project-a/pa1/gen2",
            "payload_digest": format!("sha256:{}", "0".repeat(64)),
            "originator": ids.owner_a
        }),
    )
    .unwrap();
    let surfaced = await_delivery(
        &store_a,
        json!({"participant_id": ids.owner_b, "timeout_ms": 1}),
    );
    assert_eq!(surfaced["delivery"]["delivery_id"], req2_id);
    delivery_transition(&store_a, req2_id, json!({"event": "native_accepted"}));
    let completed = delivery_complete(&store_a, req2_id, "result://pa1-b");
    assert_eq!(completed["state"], "consumed");

    // Old-epoch fencing: generation 1 is rejected for new owner work, and
    // the pre-transfer normal delivery stays masked instead of leaking to B.
    let stale = submit_delivery(
        &store_a,
        "a1000000-0000-4000-8000-000000000004",
        pa1,
        pa1_b,
        1,
        "project-a/pa1/stale",
    );
    assert!(stale.is_err());
    let masked = await_delivery(
        &store_a,
        json!({
            "marker_id": pa1,
            "states": ["host_accepted"],
            "exclude_delivery_ids": [res_id, req2_id],
            "timeout_ms": 1
        }),
    );
    assert_eq!(masked["timed_out"], true);

    // C's undelivered result is still retained and correlatable at the end.
    let retained = await_delivery(&store_a, json!({"reply_to": req_id, "timeout_ms": 1}));
    assert_eq!(retained["delivery"]["delivery_id"], res_id);
    assert_eq!(retained["delivery"]["mode"], "native_reply");
    assert_eq!(
        retained["delivery"]["originator"].as_str().unwrap(),
        ids.responder_c.to_string()
    );

    // Project B: a second authority store with its own two markers, the same
    // two harness identities, term renewal and an individually stopped marker.
    let pb1 = create_marker_with_anchor(&store_b, "project-b", "pb1");
    let pb2 = create_marker_with_anchor(&store_b, "project-b", "pb2");
    let (pb1_a, _pb1_b) = register_ab_executions(&store_b, pb1, "pb1", &ids);
    let (_pb2_a, pb2_b) = register_ab_executions(&store_b, pb2, "pb2", &ids);
    assert_eq!(marker_ids(&store_b).len(), 2);

    marker_event(
        &store_b,
        pb1,
        json!({"event": "ownership_acquired", "bearer_execution_id": pb1_a}),
    );
    marker_event(
        &store_b,
        pb1,
        json!({"event": "ordinary_boundary", "renew_allowed": true}),
    );
    submit_delivery(
        &store_b,
        "b1000000-0000-4000-8000-000000000001",
        pb1,
        pb1_a,
        1,
        "project-b/pb1/input",
    )
    .unwrap();

    marker_event(
        &store_b,
        pb2,
        json!({"event": "ownership_acquired", "bearer_execution_id": pb2_b}),
    );
    submit_delivery(
        &store_b,
        "b2000000-0000-4000-8000-000000000001",
        pb2,
        pb2_b,
        1,
        "project-b/pb2/input",
    )
    .unwrap();
    call(
        &store_b,
        methods::method::ADMIN_MARKER_STOP,
        json!({"marker_id": pb2, "reason": "project-b scoped stop"}),
    )
    .unwrap();
    assert_eq!(marker(&store_b, pb2)["status"], "closed");
    assert!(
        submit_delivery(
            &store_b,
            "b2000000-0000-4000-8000-000000000002",
            pb2,
            pb2_b,
            1,
            "project-b/pb2/after-stop",
        )
        .is_err()
    );
    let pb1_after = marker(&store_b, pb1);
    assert_eq!(pb1_after["status"], "active");
    assert_eq!(pb1_after["current_generation"], 1);
    assert_eq!(pb1_after["term_seq"], 2);

    // Cross-project scope checks: project B cannot address project A's
    // marker, cannot correlate project A's reply target, and cannot await it.
    let cross_marker = submit_delivery_value(
        &store_b,
        json!({
            "delivery_id": "c0000000-0000-4000-8000-000000000001",
            "marker_id": pa1,
            "execution_id": pb1_a,
            "expected_generation": 2,
            "address": {"kind": "marker"},
            "mode": "normal",
            "payload_ref": "cross-project",
            "payload_digest": format!("sha256:{}", "0".repeat(64))
        }),
    );
    assert!(cross_marker.is_err());
    let cross_reply = submit_delivery_value(
        &store_b,
        json!({
            "delivery_id": "c0000000-0000-4000-8000-000000000002",
            "marker_id": pb1,
            "execution_id": pb1_a,
            "expected_generation": 1,
            "address": {"kind": "marker"},
            "mode": "native_reply",
            "payload_ref": "cross-project-reply",
            "payload_digest": format!("sha256:{}", "0".repeat(64)),
            "reply_to": req_id
        }),
    );
    assert!(cross_reply.is_err());
    let cross_await = await_delivery(&store_b, json!({"delivery_id": res_id, "timeout_ms": 1}));
    assert_eq!(cross_await["timed_out"], true);

    // Final-state proof: exactly two markers per project, one bearer each,
    // no pre-transfer bearer left on PA1, and deliveries stay marker-scoped.
    assert_eq!(marker_ids(&store_a).len(), 2);
    assert_eq!(marker_ids(&store_b).len(), 2);
    for m in [
        marker(&store_a, pa2),
        marker(&store_b, pb1),
        marker(&store_b, pb2),
    ] {
        assert!(m["bearer_execution_id"].is_string());
    }
    assert_ne!(
        pa1_after["bearer_execution_id"].as_str().unwrap(),
        pa1_a.to_string()
    );
    let pa1_list = call(
        &store_a,
        methods::method::DELIVERY_LIST,
        json!({"marker_id": pa1}),
    )
    .unwrap();
    let pa1_deliveries = pa1_list["deliveries"].as_array().unwrap();
    assert_eq!(pa1_deliveries.len(), 3);
    assert!(
        pa1_deliveries
            .iter()
            .all(|d| d["marker_id"].as_str().unwrap() == pa1.to_string())
    );
    let pb1_list = call(
        &store_b,
        methods::method::DELIVERY_LIST,
        json!({"marker_id": pb1}),
    )
    .unwrap();
    assert_eq!(pb1_list["deliveries"].as_array().unwrap().len(), 1);

    // Two harness identities are real bindings, not labels: participants
    // carry distinct binding kinds and native sessions resolve per harness.
    let owner_a_participant = call(
        &store_a,
        methods::method::ADMIN_PARTICIPANT_GET,
        json!({"participant_id": ids.owner_a}),
    )
    .unwrap();
    assert_eq!(
        owner_a_participant["participant"]["binding_kinds"][0],
        "claude-code"
    );
    let owner_b_participant = call(
        &store_a,
        methods::method::ADMIN_PARTICIPANT_GET,
        json!({"participant_id": ids.owner_b}),
    )
    .unwrap();
    assert_eq!(
        owner_b_participant["participant"]["binding_kinds"][0],
        "opencode"
    );
    let owner_b_sessions = call(
        &store_a,
        methods::method::ADMIN_SESSION_FIND,
        json!({"participant_id": ids.owner_b}),
    )
    .unwrap();
    assert!(
        owner_b_sessions["bindings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["session_namespace"] == "opencode" && b["session_ref"] == "sess-pa1-b")
    );
    let owner_a_sessions = call(
        &store_a,
        methods::method::ADMIN_SESSION_FIND,
        json!({"participant_id": ids.owner_a}),
    )
    .unwrap();
    assert!(
        owner_a_sessions["bindings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["session_namespace"] == "claude-code" && b["session_ref"] == "sess-pa1-a")
    );

    let _ = std::fs::remove_dir_all(&dir);
}
