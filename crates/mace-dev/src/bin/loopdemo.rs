//! loopdemo — minimal coordination loop with real ACP agent execution (#74).
//!
//! Two ACP sessions act as participants of one Marker: participant B posts
//! a durable mailbox message, bearer A is prompted to consume it, the term
//! boundary triggers a mechanical renew/transfer decision, ownership moves
//! A→B, and stale-generation delivery is rejected (INV-03). Unprocessed
//! mailbox entries survive the bearer change (INV-04).
//!
//! Requires `MACE_ACP_AGENT_CMD` (whitespace-split command line launching an
//! ACP agent, same contract as mace-bindings' live test).

use mace_bindings::{AcpClient, AcpClientConfig, PermissionPolicy};
use mace_core::ids::*;
use mace_core::marker::MarkerEvent;
use mace_core::time::Timestamp;
use mace_core::types::*;
use mace_protocol::jsonrpc::JsonRpcRequest;
use mace_protocol::methods;
use mace_runtime::authority;
use mace_runtime::store::SqliteStore;
use serde_json::json;
use std::time::{Duration, Instant};

fn agent_config() -> AcpClientConfig {
    let cmdline = std::env::var("MACE_ACP_AGENT_CMD")
        .expect("MACE_ACP_AGENT_CMD not set (whitespace-split ACP agent command)");
    let mut parts = cmdline.split_whitespace();
    let program = parts.next().expect("empty MACE_ACP_AGENT_CMD").to_string();
    let mut cfg = AcpClientConfig::new(program, std::env::current_dir().unwrap());
    cfg.args = parts.map(str::to_string).collect();
    cfg
}

fn sample_marker() -> Marker {
    Marker {
        marker_id: MarkerId::new(),
        objective_anchor: ObjectiveAnchor {
            source_kind: "loopdemo".into(),
            source_ref: "demo-objective".into(),
            revision: "1".into(),
            content_digest: format!("sha256:{}", "0".repeat(64)),
            acceptance_refs: vec![],
        },
        policy_ref: "loopdemo-policy".into(),
        status: MarkerStatus::Unowned,
        current_generation: 0,
        bearer_execution_id: None,
        current_term_id: None,
        term_seq: 0,
        consecutive_terms: 0,
        lease_state: LeaseState::None,
        term_budget: TermBudget {
            soft_deadline_secs: 3600,
            hard_deadline_secs: 7200,
            max_consecutive_terms: 8,
            total_budget_secs: 86400,
            total_term_budget: 64,
        },
        active_transfer_id: None,
        committed_transfer_id: None,
        transfer_started_at: None,
        current_term: None,
        revision: 0,
    }
}

fn spawn_session(cfg: &AcpClientConfig, label: &str, deadline: Instant) -> (AcpClient, String) {
    let mut client = AcpClient::spawn(cfg, PermissionPolicy::Reject, None)
        .unwrap_or_else(|e| panic!("{label}: spawn failed: {e}"));
    client
        .initialize(deadline)
        .unwrap_or_else(|e| panic!("{label}: initialize: {e}"));
    let sid = client
        .open_session(&cfg.cwd, None, deadline)
        .unwrap_or_else(|e| panic!("{label}: session/new: {e}"));
    eprintln!("[{label}] acp session {sid}");
    (client, sid)
}

fn prompt(client: &mut AcpClient, sid: &str, text: &str, label: &str) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_secs(120);
    match client.prompt(sid, text, deadline) {
        Ok(v) => {
            eprintln!("[{label}] prompt done: {}", v);
            v
        }
        Err(e) => panic!("{label}: prompt failed: {e}"),
    }
}

fn main() {
    let cfg = agent_config();
    let db = std::env::temp_dir().join(format!("mace-loopdemo-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&db);
    let store = SqliteStore::open(&db).expect("open store");
    let mut results = Vec::new();
    let check =
        |name: &str, ok: bool, detail: String, results: &mut Vec<(String, bool, String)>| {
            eprintln!(
                "[check] {name}: {} — {detail}",
                if ok { "PASS" } else { "FAIL" }
            );
            results.push((name.to_string(), ok, detail));
        };

    // --- setup: marker + two executions/participants + two ACP sessions ---
    let mut marker = sample_marker();
    store.insert_marker(&marker).expect("insert marker");
    let marker_id = marker.marker_id;

    let exec_a = ExecutionId::new();
    let exec_b = ExecutionId::new();
    let part_a = ParticipantId::new();
    let part_b = ParticipantId::new();
    for (pid, eid) in [(part_a, exec_a), (part_b, exec_b)] {
        store
            .upsert_participant(&Participant {
                participant_id: pid,
                binding_kinds: vec!["acp".into()],
                wait_refs: vec![],
                capability_profile_ref: "acp/claude-agent-acp".into(),
                status: ParticipantStatus::Registered,
            })
            .unwrap();
        store
            .upsert_execution(&Execution {
                execution_id: eid,
                marker_id,
                participant_id: pid,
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
    }

    let deadline = Instant::now() + Duration::from_secs(180);
    let (mut client_a, sid_a) = spawn_session(&cfg, "A", deadline);
    let (mut client_b, sid_b) = spawn_session(&cfg, "B", deadline);

    // Session bindings: native session <-> execution (TD §17).
    for (eid, sid) in [(exec_a, &sid_a), (exec_b, &sid_b)] {
        store
            .reserve_session(SessionBindingId::new(), "acp", sid, eid, None, "t0")
            .expect("reserve session");
    }
    check(
        "session_bindings",
        true,
        format!("A={sid_a} B={sid_b} reserved"),
        &mut results,
    );

    // --- ownership: A acquires (Unowned -> Active, generation 1) ---
    let now = Timestamp(1_700_000_000);
    let mut term_seq_ids = || TermId::new();
    let stored_rev = marker.revision;
    let stored_gen = marker.current_generation;
    marker
        .apply(
            MarkerEvent::OwnershipAcquired {
                bearer_execution_id: exec_a,
            },
            now,
            &mut term_seq_ids,
        )
        .expect("acquire");
    store
        .cas_update_marker(&marker, stored_rev, stored_gen)
        .expect("cas acquire");
    check(
        "ownership_acquire",
        marker.status == MarkerStatus::Active && marker.current_generation == 1,
        format!(
            "status={:?} gen={}",
            marker.status, marker.current_generation
        ),
        &mut results,
    );

    // --- mailbox: B posts durable message to the Marker ---
    let entry = MailboxEntry {
        message_id: MessageId::new(),
        marker_id,
        sender_participant_id: part_b,
        source_event_id: None,
        kind: MailboxKind::Marker,
        native_payload_ref: format!("acp://{sid_b}/msg-handoff"),
        reply_to: None,
        mailbox_sequence: 0,
        created_at: now,
        delivered_generation: None,
        processed: false,
    };
    store.append_mailbox(&entry).expect("mailbox append");

    // --- bearer A consumes via real agent prompt ---
    let v = prompt(
        &mut client_a,
        &sid_a,
        "You are the current bearer of marker M. A durable mailbox message \
         'handoff-request' from participant B is waiting. Acknowledge receipt \
         by replying with exactly: ACK",
        "A",
    );
    check(
        "bearer_prompt",
        v.get("stopReason").is_some(),
        format!("stopReason={}", v["stopReason"]),
        &mut results,
    );

    // --- term boundary: mechanical reevaluation -> transfer A->B ---
    let stored_rev = marker.revision;
    let stored_gen = marker.current_generation;
    marker
        .apply(MarkerEvent::ReevaluationRequired, now, &mut term_seq_ids)
        .expect("reeval");
    store
        .cas_update_marker(&marker, stored_rev, stored_gen)
        .expect("cas reeval");

    let transfer_id = TransferId::new();
    let stored_rev = marker.revision;
    let stored_gen = marker.current_generation;
    marker
        .apply(
            MarkerEvent::TransferSelected {
                transfer_id,
                candidate: exec_b,
            },
            now,
            &mut term_seq_ids,
        )
        .expect("transfer selected");
    store
        .cas_update_marker(&marker, stored_rev, stored_gen)
        .expect("cas transferring");

    // Atomic commit: generation bumps, bearer -> B.
    let stored_rev = marker.revision;
    let stored_gen = marker.current_generation;
    let new_term = TermId::new();
    marker
        .commit_transfer(transfer_id, exec_b, new_term, now)
        .expect("commit transfer");
    store
        .cas_update_marker(&marker, stored_rev, stored_gen)
        .expect("cas commit");
    check(
        "transfer_commit",
        marker.current_generation == 2 && marker.bearer_execution_id == Some(exec_b),
        format!("gen={} bearer=B", marker.current_generation),
        &mut results,
    );

    let stored_rev = marker.revision;
    let stored_gen = marker.current_generation;
    marker
        .apply(MarkerEvent::ActivationConfirmed, now, &mut term_seq_ids)
        .expect("activation");
    store
        .cas_update_marker(&marker, stored_rev, stored_gen)
        .expect("cas activation");
    check(
        "activation",
        marker.status == MarkerStatus::Active,
        format!("status={:?}", marker.status),
        &mut results,
    );

    // --- INV-04: unprocessed mailbox survives bearer change ---
    let pending = store.unprocessed_mailbox(marker_id).expect("mailbox read");
    check(
        "mailbox_survives",
        pending.len() == 1,
        format!("unprocessed={} (bearer changed A->B)", pending.len()),
        &mut results,
    );

    // --- INV-03: stale generation delivery rejected ---
    let req = JsonRpcRequest::new(
        methods::method::DELIVERY_SUBMIT,
        json!({"delivery": {
            "delivery_id": DeliveryId::new(),
            "marker_id": marker_id,
            "execution_id": exec_a,
            "expected_generation": 1,
            "address": {"kind": "marker"},
            "mode": "normal",
            "payload_ref": "demo/stale",
            "payload_digest": format!("sha256:{}", "0".repeat(64))
        }}),
    )
    .with_operation(OperationId::new());
    let stale = authority::dispatch(&store, &req);
    check(
        "stale_generation_rejected",
        stale.is_err(),
        format!(
            "result={:?}",
            stale
                .map(|v| v.to_string())
                .unwrap_or_else(|e| format!("{e:?}"))
        ),
        &mut results,
    );

    // --- new bearer B consumes the mailbox via real agent prompt ---
    prompt(
        &mut client_b,
        &sid_b,
        "You are the new bearer of marker M after ownership transfer. \
         Check your durable mailbox: one unprocessed message from participant A's \
         predecessor is waiting. Reply with exactly: GOT-MAIL",
        "B",
    );
    store.mark_mailbox_processed(entry.message_id).ok();

    // --- summary ---
    let failed = results.iter().filter(|(_, ok, _)| !*ok).count();
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "demo": "loopdemo",
            "db": db.to_string_lossy(),
            "marker_id": marker_id.to_string(),
            "sessions": {"A": sid_a, "B": sid_b},
            "checks": results.iter().map(|(n, ok, d)| json!({"name": n, "ok": ok, "detail": d})).collect::<Vec<_>>(),
            "passed": results.len() - failed,
            "failed": failed,
        }))
        .unwrap()
    );
    if failed > 0 {
        std::process::exit(1);
    }
}
