//! M1-13 (#21) local integration fixture: two markers with independent
//! ownership, deliveries, transfers and scoped stop — proving scope
//! isolation (scope混入0), single ownership (二重所有0), old-epoch
//! rejection and undelivered-result retention over the real dispatch
//! surface (`authority::dispatch` + `SqliteStore`).

use mace_core::ids::{ExecutionId, MarkerId, ParticipantId, TargetId, TransferId};
use mace_core::types::{ConnectivityState, Execution, ExecutionState};
use mace_protocol::jsonrpc::JsonRpcRequest;
use mace_protocol::methods;
use mace_runtime::authority::dispatch;
use mace_runtime::store::SqliteStore;
use serde_json::{Value, json};

fn call(store: &SqliteStore, method: &str, params: Value) -> Result<Value, String> {
    let req = JsonRpcRequest::new(method, params);
    dispatch(store, &req).map_err(|e| format!("{e:?}"))
}

fn create_marker(store: &SqliteStore) -> MarkerId {
    let r = call(
        store,
        methods::method::ADMIN_MARKER_CREATE,
        json!({"marker": {
            "objective_anchor": {
                "source_kind": "test",
                "source_ref": "src",
                "revision": "0",
                "content_digest": format!("sha256:{}", "0".repeat(64)),
                "acceptance_refs": []
            },
            "policy_ref": "policy",
            "budget": null
        }}),
    )
    .unwrap();
    r["marker_id"].as_str().unwrap().parse().unwrap()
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

fn submit_delivery(
    store: &SqliteStore,
    delivery_id: &str,
    mid: MarkerId,
    exec: ExecutionId,
    generation: u64,
    payload: &str,
) -> Result<Value, String> {
    call(
        store,
        methods::method::DELIVERY_SUBMIT,
        json!({"delivery": {
            "delivery_id": delivery_id,
            "marker_id": mid,
            "execution_id": exec,
            "expected_generation": generation,
            "address": {"kind": "marker"},
            "mode": "normal",
            "payload_ref": payload,
            "payload_digest": format!("sha256:{}", "0".repeat(64))
        }}),
    )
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
