//! loadcheck — reproducible simulated-load measurement for M1-14 (#22).
//!
//! This is a T3 synthetic authority-store load, not a B0-B3 product
//! comparison: it creates the TD §23.6 initial shape of 100 Markers and
//! 1000 simulated Participants, then records phase timings and durable
//! counts. It does not launch real harnesses or claim product value.
//!
//! Usage: loadcheck [--markers N] [--participants N]
//!   [--executions-per-marker N] [--deliveries-per-marker N]
//!   [--mailbox-per-marker N] [--db PATH] [--out PATH]
//!   [--candidate-sha SHA] [--keep-db]

use mace_core::delivery::{Delivery, DeliveryAddress, DeliveryEvent, DeliveryMode};
use mace_core::ids::*;
use mace_core::marker::MarkerEvent;
use mace_core::time::Timestamp;
use mace_core::types::*;
use mace_runtime::store::SqliteStore;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::Instant;

#[derive(Debug)]
struct Args {
    markers: usize,
    participants: usize,
    executions_per_marker: usize,
    deliveries_per_marker: usize,
    mailbox_per_marker: usize,
    db: Option<PathBuf>,
    out: Option<PathBuf>,
    candidate_sha: Option<String>,
    keep_db: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        markers: 100,
        participants: 1000,
        executions_per_marker: 10,
        deliveries_per_marker: 1,
        mailbox_per_marker: 1,
        db: None,
        out: None,
        candidate_sha: None,
        keep_db: false,
    };
    let mut it = env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| -> Result<String, String> {
            it.next().ok_or_else(|| format!("{name} requires a value"))
        };
        match arg.as_str() {
            "--markers" => {
                args.markers = value("--markers")?
                    .parse()
                    .map_err(|_| "--markers must be an integer".to_string())?
            }
            "--participants" => {
                args.participants = value("--participants")?
                    .parse()
                    .map_err(|_| "--participants must be an integer".to_string())?
            }
            "--executions-per-marker" => {
                args.executions_per_marker = value("--executions-per-marker")?
                    .parse()
                    .map_err(|_| "--executions-per-marker must be an integer".to_string())?
            }
            "--deliveries-per-marker" => {
                args.deliveries_per_marker = value("--deliveries-per-marker")?
                    .parse()
                    .map_err(|_| "--deliveries-per-marker must be an integer".to_string())?
            }
            "--mailbox-per-marker" => {
                args.mailbox_per_marker = value("--mailbox-per-marker")?
                    .parse()
                    .map_err(|_| "--mailbox-per-marker must be an integer".to_string())?
            }
            "--db" => args.db = Some(PathBuf::from(value("--db")?)),
            "--out" => args.out = Some(PathBuf::from(value("--out")?)),
            "--candidate-sha" => args.candidate_sha = Some(value("--candidate-sha")?),
            "--keep-db" => args.keep_db = true,
            "--help" | "-h" => {
                println!("loadcheck — simulated authority-store load for M1-14 (#22)");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if args.markers == 0 || args.participants == 0 || args.executions_per_marker == 0 {
        return Err("markers, participants and executions-per-marker must be > 0".into());
    }
    Ok(args)
}

fn elapsed_ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

fn sha256(text: &str) -> String {
    format!("sha256:{:x}", Sha256::digest(text.as_bytes()))
}

fn rustc_version() -> String {
    Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}

fn sample_marker(index: usize) -> Marker {
    Marker {
        marker_id: MarkerId::new(),
        objective_anchor: ObjectiveAnchor {
            source_kind: "loadcheck".into(),
            source_ref: format!("loadcheck/marker-{index}"),
            revision: "1".into(),
            content_digest: sha256(&format!("loadcheck/marker-{index}")),
            acceptance_refs: vec![format!("loadcheck/{index}")],
        },
        policy_ref: "loadcheck-policy".into(),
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

fn remove_db_files(db: &std::path::Path) {
    let _ = fs::remove_file(db);
    let _ = fs::remove_file(db.with_extension("db-wal"));
    let _ = fs::remove_file(db.with_extension("db-shm"));
}

fn db_bytes(db: &std::path::Path) -> u64 {
    let mut total = 0;
    for path in [
        db.to_path_buf(),
        db.with_extension("db-wal"),
        db.with_extension("db-shm"),
    ] {
        total += fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    total
}

fn run(args: &Args) -> Result<Value, String> {
    let total = Instant::now();
    let db = match &args.db {
        Some(path) => path.clone(),
        None => env::temp_dir().join(format!("mace-loadcheck-{}.db", std::process::id())),
    };
    if let Some(parent) = db.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create db parent: {e}"))?;
    }
    remove_db_files(&db);

    let mut timings = serde_json::Map::new();
    let store = SqliteStore::open(&db).map_err(|e| e.to_string())?;

    let t = Instant::now();
    let target = Target {
        target_id: TargetId::new(),
        identity_fingerprint: "loadcheck-target".into(),
        transport_config: json!({"kind": "simulated"}),
        capability_profile_ref: "simulated".into(),
    };
    store.upsert_target(&target).map_err(|e| e.to_string())?;
    timings.insert("target_register_ms".into(), json!(elapsed_ms(t)));

    let t = Instant::now();
    let mut participants = Vec::with_capacity(args.participants);
    for _ in 0..args.participants {
        let participant = Participant {
            participant_id: ParticipantId::new(),
            binding_kinds: vec!["simulated".into()],
            wait_refs: vec![],
            capability_profile_ref: "simulated".into(),
            status: ParticipantStatus::Registered,
        };
        store
            .upsert_participant(&participant)
            .map_err(|e| e.to_string())?;
        participants.push(participant.participant_id);
    }
    timings.insert("participants_ms".into(), json!(elapsed_ms(t)));

    let t = Instant::now();
    let mut markers = Vec::with_capacity(args.markers);
    for index in 0..args.markers {
        let marker = sample_marker(index);
        store.insert_marker(&marker).map_err(|e| e.to_string())?;
        markers.push(marker);
    }
    timings.insert("markers_ms".into(), json!(elapsed_ms(t)));

    let t = Instant::now();
    let mut executions = Vec::with_capacity(args.markers * args.executions_per_marker);
    for (marker_index, marker) in markers.iter().enumerate() {
        for execution_index in 0..args.executions_per_marker {
            let participant_id = participants[(marker_index * args.executions_per_marker
                + execution_index)
                % participants.len()];
            let execution = Execution {
                execution_id: ExecutionId::new(),
                marker_id: marker.marker_id,
                participant_id,
                target_id: target.target_id,
                native_ref: None,
                native_invocation_ref: None,
                initiated_generation: 0,
                state: ExecutionState::Idle,
                connectivity: ConnectivityState::Connected,
                current_grant_id: None,
                last_observed_at: None,
            };
            store
                .upsert_execution(&execution)
                .map_err(|e| e.to_string())?;
            store
                .reserve_session(
                    SessionBindingId::new(),
                    "simulated",
                    &format!("sess-{marker_index}-{execution_index}"),
                    execution.execution_id,
                    Some(participant_id),
                    "loadcheck",
                )
                .map_err(|e| e.to_string())?;
            executions.push(execution);
        }
    }
    timings.insert("executions_sessions_ms".into(), json!(elapsed_ms(t)));

    let t = Instant::now();
    let now = Timestamp(1_700_000_000);
    let mut new_term_id = || TermId::new();
    for (marker_index, marker) in markers.iter_mut().enumerate() {
        let bearer = executions[marker_index * args.executions_per_marker].execution_id;
        let expected_revision = marker.revision;
        let expected_generation = marker.current_generation;
        let effects = marker
            .apply(
                MarkerEvent::OwnershipAcquired {
                    bearer_execution_id: bearer,
                },
                now,
                &mut new_term_id,
            )
            .map_err(|e| e.to_string())?;
        store
            .cas_update_marker_with_term(
                marker,
                expected_revision,
                expected_generation,
                effects.new_term.as_ref(),
            )
            .map_err(|e| e.to_string())?;
    }
    timings.insert("ownership_ms".into(), json!(elapsed_ms(t)));

    let t = Instant::now();
    for (marker_index, marker) in markers.iter().enumerate() {
        for entry_index in 0..args.mailbox_per_marker {
            store
                .append_mailbox(&MailboxEntry {
                    message_id: MessageId::new(),
                    marker_id: marker.marker_id,
                    sender_participant_id: participants
                        [(marker_index + entry_index) % participants.len()],
                    source_event_id: None,
                    kind: MailboxKind::Marker,
                    native_payload_ref: format!("loadcheck/{marker_index}/{entry_index}"),
                    reply_to: None,
                    mailbox_sequence: 0,
                    created_at: now,
                    delivered_generation: None,
                    processed: false,
                })
                .map_err(|e| e.to_string())?;
        }
    }
    timings.insert("mailbox_ms".into(), json!(elapsed_ms(t)));

    let t = Instant::now();
    let delivery_steps: [(DeliveryEvent, Option<&str>); 2] = [
        (DeliveryEvent::DispatchPersisted, Some("loadcheck")),
        (DeliveryEvent::HostDurableReceipt, Some("loadcheck")),
    ];
    for (marker_index, marker) in markers.iter().enumerate() {
        let bearer_execution = &executions[marker_index * args.executions_per_marker];
        for delivery_index in 0..args.deliveries_per_marker {
            let delivery = Delivery {
                delivery_id: DeliveryId::new(),
                marker_id: marker.marker_id,
                execution_id: bearer_execution.execution_id,
                expected_generation: 1,
                address: DeliveryAddress::Participant {
                    participant_id: bearer_execution.participant_id,
                },
                mode: DeliveryMode::Normal,
                payload_ref: format!("loadcheck/{marker_index}/{delivery_index}"),
                payload_digest: sha256(&format!("loadcheck/{marker_index}/{delivery_index}")),
                state: DeliveryState::Pending,
                attempt: 0,
                originator: Some(participants[0]),
                reply_to: None,
                result_ref: None,
                result_digest: None,
            };
            store
                .create_delivery(&delivery, &delivery_steps)
                .map_err(|e| e.to_string())?;
        }
    }
    timings.insert("deliveries_ms".into(), json!(elapsed_ms(t)));

    let t = Instant::now();
    let listed_markers = store
        .list_markers(None, None, None)
        .map_err(|e| e.to_string())?;
    let listed_participants = store.list_participants().map_err(|e| e.to_string())?;
    let listed_deliveries = store.list_deliveries(None).map_err(|e| e.to_string())?;
    let mut unprocessed_mailbox = 0usize;
    for marker in &markers {
        unprocessed_mailbox += store
            .unprocessed_mailbox(marker.marker_id)
            .map_err(|e| e.to_string())?
            .len();
    }
    let mut active_markers = 0usize;
    for marker in &markers {
        let stored = store
            .get_marker(marker.marker_id)
            .map_err(|e| e.to_string())?;
        if stored
            .as_ref()
            .is_some_and(|m| m.status == MarkerStatus::Active && m.current_generation == 1)
        {
            active_markers += 1;
        }
    }
    timings.insert("queries_ms".into(), json!(elapsed_ms(t)));

    let expected_deliveries = args.markers * args.deliveries_per_marker;
    let expected_mailbox = args.markers * args.mailbox_per_marker;
    let expected_executions = args.markers * args.executions_per_marker;
    if listed_markers.len() != args.markers
        || listed_participants.len() != args.participants
        || listed_deliveries.len() != expected_deliveries
        || unprocessed_mailbox != expected_mailbox
        || active_markers != args.markers
        || executions.len() != expected_executions
    {
        return Err(format!(
            "loadcheck invariant failed: markers={} participants={} deliveries={} mailbox={} active={} executions={}",
            listed_markers.len(),
            listed_participants.len(),
            listed_deliveries.len(),
            unprocessed_mailbox,
            active_markers,
            executions.len(),
        ));
    }

    let t = Instant::now();
    drop(store);
    let store = SqliteStore::open(&db).map_err(|e| e.to_string())?;
    let reopened_markers = store
        .list_markers(None, None, None)
        .map_err(|e| e.to_string())?
        .len();
    let reopened_deliveries = store
        .list_deliveries(None)
        .map_err(|e| e.to_string())?
        .len();
    timings.insert("reopen_ms".into(), json!(elapsed_ms(t)));
    if reopened_markers != args.markers || reopened_deliveries != expected_deliveries {
        return Err("loadcheck reopen invariant failed".into());
    }
    drop(store);

    let final_db_bytes = db_bytes(&db);
    if !args.keep_db {
        remove_db_files(&db);
    }

    Ok(json!({
        "schema_version": 1,
        "tool": "mace-dev/loadcheck",
        "scope": "T3 simulated authority-store load; not a B0-B3 product comparison",
        "candidate_sha": args.candidate_sha,
        "environment": {
            "os": env::consts::OS,
            "arch": env::consts::ARCH,
            "rustc": rustc_version(),
        },
        "parameters": {
            "markers": args.markers,
            "participants": args.participants,
            "executions_per_marker": args.executions_per_marker,
            "deliveries_per_marker": args.deliveries_per_marker,
            "mailbox_per_marker": args.mailbox_per_marker,
        },
        "counts": {
            "markers": listed_markers.len(),
            "participants": listed_participants.len(),
            "executions": executions.len(),
            "session_bindings": executions.len(),
            "deliveries": listed_deliveries.len(),
            "mailbox_entries": unprocessed_mailbox,
            "active_markers_generation_1": active_markers,
        },
        "timings_ms": timings,
        "total_ms": elapsed_ms(total),
        "db_bytes": final_db_bytes,
        "db_path": args.keep_db.then(|| db.to_string_lossy().to_string()),
        "reopen": {
            "markers": reopened_markers,
            "deliveries": reopened_deliveries,
        },
        "unknowns": [
            "real harness inference usage",
            "human intervention",
            "completion time on real tasks",
            "CPU/RSS under live harness load"
        ],
    }))
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(e) => {
            eprintln!("loadcheck: {e}");
            return ExitCode::FAILURE;
        }
    };
    match run(&args) {
        Ok(summary) => {
            let text = serde_json::to_string_pretty(&summary).unwrap();
            if let Some(out) = &args.out {
                if let Some(parent) = out.parent() {
                    if let Err(e) = fs::create_dir_all(parent) {
                        eprintln!("loadcheck: create output parent: {e}");
                        return ExitCode::FAILURE;
                    }
                }
                if let Err(e) = fs::write(out, format!("{text}\n")) {
                    eprintln!("loadcheck: write output: {e}");
                    return ExitCode::FAILURE;
                }
                println!("wrote {}", out.display());
            } else {
                println!("{text}");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("loadcheck: {e}");
            ExitCode::FAILURE
        }
    }
}
