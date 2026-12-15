//! `mace transfer run` — product path for ownership transfer (TD §15,
//! issue #378).
//!
//! Drives the marker-level transfer sequence over the authority RPCs:
//! reach Evaluating → verify candidate + quiesce old bearer →
//! `transfer_selected` → `admin.marker.commit` → activation delivery to the
//! new bearer → wait for `activation_confirmed`. The transfer body never
//! calls an LLM; pre-commit failures return the marker to Evaluating via
//! `pre_commit_failure`, post-commit uncertainty is left for reconciliation
//! (`activation_failed_or_unknown` → Evaluating with the delivery hold kept
//! by `Marker::normal_delivery_held`).

use mace_core::ids::{DeliveryId, ExecutionId, MarkerId, ParticipantId, TransferId};
use mace_protocol::methods;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use crate::{emit, rpc};

pub struct RunSpec {
    pub marker_id: String,
    /// Candidate execution UUID; alternative to `to_participant`.
    pub to_execution: Option<String>,
    /// Candidate participant UUID resolved via `admin.session.find`.
    pub to_participant: Option<String>,
    /// Transfer UUID when resuming a marker already Transferring.
    pub transfer_id: Option<String>,
    pub reason: String,
    /// Seconds to wait for `activation_confirmed` after the activation
    /// delivery; 0 skips the wait.
    pub activate_timeout_secs: u64,
    /// Commit only: skip the activation delivery and confirmation wait.
    pub no_activate: bool,
}

const TERMINAL_EXEC_STATES: [&str; 3] = ["completed", "failed", "cancelled"];

fn marker_status(v: &Value) -> &str {
    v["marker"]["status"].as_str().unwrap_or("")
}

fn marker_get(ep: &Path, marker_id: &str) -> Result<Value, ExitCode> {
    rpc(
        ep,
        methods::method::ADMIN_MARKER_GET,
        json!({"marker_id": marker_id}),
    )
}

fn marker_event(ep: &Path, marker_id: &str, event: Value) -> Result<Value, ExitCode> {
    rpc(
        ep,
        methods::method::ADMIN_MARKER_EVENT,
        json!({"marker_id": marker_id, "event": event}),
    )
}

fn execution_get(ep: &Path, execution_id: &str) -> Result<Option<Value>, ExitCode> {
    let r = rpc(
        ep,
        methods::method::ADMIN_EXECUTION_GET,
        json!({"execution_id": execution_id}),
    )?;
    Ok(r["execution"].as_object().map(|_| r["execution"].clone()))
}

/// Resolve the candidate execution: explicit `--to-execution`, or the
/// newest session binding of `--to-participant`.
fn resolve_candidate(ep: &Path, spec: &RunSpec) -> Result<ExecutionId, ExitCode> {
    if let Some(raw) = &spec.to_execution {
        return raw.parse::<ExecutionId>().map_err(|_| {
            eprintln!("error: invalid --to-execution uuid: {raw}");
            ExitCode::from(2)
        });
    }
    let pid_raw = spec
        .to_participant
        .clone()
        .or_else(|| std::env::var("MACE_PARTICIPANT_ID").ok())
        .unwrap_or_default();
    let pid: ParticipantId = pid_raw.parse().map_err(|_| {
        eprintln!("error: candidate required — pass --to-execution or --to-participant <uuid>");
        ExitCode::from(2)
    })?;
    let found = rpc(
        ep,
        methods::method::ADMIN_SESSION_FIND,
        json!({"participant_id": pid}),
    )?;
    found["bindings"]
        .as_array()
        .and_then(|bs| bs.first())
        .and_then(|b| b["execution_id"].as_str())
        .and_then(|s| s.parse::<ExecutionId>().ok())
        .ok_or_else(|| {
            eprintln!("error: participant {pid} has no active session binding");
            ExitCode::FAILURE
        })
}

/// TD 15 prepare-target check. Execution records are populated by M1+
/// paths; when absent, a live session binding is the available evidence
/// that the candidate session exists. A recorded execution must be
/// non-terminal and reachable.
fn verify_candidate(ep: &Path, exec: ExecutionId) -> Result<(), ExitCode> {
    if let Some(e) = execution_get(ep, &exec.to_string())? {
        let state = e["state"].as_str().unwrap_or("");
        if TERMINAL_EXEC_STATES.contains(&state) {
            eprintln!("error: candidate execution {exec} is {state}");
            return Err(ExitCode::FAILURE);
        }
        if e["connectivity"].as_str() == Some("unreachable") {
            eprintln!("error: candidate execution {exec} is unreachable");
            return Err(ExitCode::FAILURE);
        }
        return Ok(());
    }
    let bound = rpc(
        ep,
        methods::method::ADMIN_SESSION_GET,
        json!({"execution_id": exec}),
    )?;
    if bound["binding"].is_null() {
        eprintln!(
            "error: candidate execution {exec} has neither an execution record              nor a session binding"
        );
        return Err(ExitCode::FAILURE);
    }
    Ok(())
}

/// TD 15 quiesce decision (#378): commit may proceed only when the old
/// bearer is absent/terminal or still reachable. A recorded live but
/// unreachable bearer cannot be confirmed quiesced — its safe boundary
/// is unproven, so the transfer must not commit.
pub fn quiesce_commit_allowed(execution_state: Option<&str>, connectivity: Option<&str>) -> bool {
    match execution_state {
        Some(state) if TERMINAL_EXEC_STATES.contains(&state) => true,
        _ => connectivity != Some("unreachable"),
    }
}

/// TD 15 quiesce & freeze (local): the old bearer's safe boundary is
/// confirmed when its execution is already terminal/gone or still
/// connected — the Transferring hold then freezes new owner operations.
/// An unreachable live bearer cannot be confirmed quiesced.
fn verify_quiesce(ep: &Path, old_bearer: Option<ExecutionId>) -> Result<(), ExitCode> {
    let Some(old) = old_bearer else {
        return Ok(());
    };
    // A recorded live-but-unreachable bearer cannot be confirmed quiesced.
    // Otherwise the Transferring hold (`normal_delivery_held`) is the safe
    // boundary for the mailbox plane until activation confirms.
    if let Some(e) = execution_get(ep, &old.to_string())? {
        if !quiesce_commit_allowed(e["state"].as_str(), e["connectivity"].as_str()) {
            eprintln!("error: old bearer {old} is unreachable; safe boundary cannot be confirmed");
            return Err(ExitCode::FAILURE);
        }
    }
    Ok(())
}

fn pending_mailbox(ep: &Path, marker_id: &str) -> Vec<Value> {
    rpc(
        ep,
        methods::method::DELIVERY_LIST,
        json!({"marker_id": marker_id}),
    )
    .ok()
    .and_then(|r| r["deliveries"].as_array().cloned())
    .unwrap_or_default()
    .into_iter()
    .filter(|d| {
        !matches!(
            d["state"].as_str(),
            Some("consumed") | Some("failed") | Some("cancelled")
        )
    })
    .map(|d| {
        json!({
            "delivery_id": d["delivery_id"],
            "payload_ref": d["payload_ref"],
            "mode": d["mode"],
            "state": d["state"],
        })
    })
    .collect()
}

fn hex(digest: &sha2::digest::Output<Sha256>) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn run(ep: &Path, json_out: bool, spec: RunSpec) -> ExitCode {
    let marker_id = match spec.marker_id.parse::<MarkerId>() {
        Ok(m) => m,
        Err(_) => {
            eprintln!("error: invalid --marker uuid: {}", spec.marker_id);
            return ExitCode::from(2);
        }
    };
    let mid_str = marker_id.to_string();

    let got = match marker_get(ep, &mid_str) {
        Ok(v) => v,
        Err(c) => return c,
    };
    if got["marker"].is_null() {
        eprintln!("error: marker {mid_str} not found");
        return ExitCode::FAILURE;
    }

    let status = marker_status(&got).to_string();

    let (tid, new_bearer) = if status == "transferring" {
        // Resume path: commit + activate for the in-flight transfer.
        let active = got["marker"]["active_transfer_id"]
            .as_str()
            .unwrap_or("")
            .to_string();
        match (&spec.transfer_id, &spec.to_execution) {
            (Some(t), Some(e)) if *t == active => {
                let tid: TransferId = match t.parse() {
                    Ok(v) => v,
                    Err(_) => {
                        eprintln!("error: invalid --transfer uuid: {t}");
                        return ExitCode::from(2);
                    }
                };
                let exec: ExecutionId = match e.parse() {
                    Ok(v) => v,
                    Err(_) => {
                        eprintln!("error: invalid --to-execution uuid: {e}");
                        return ExitCode::from(2);
                    }
                };
                (tid, exec)
            }
            _ => {
                eprintln!(
                    "error: marker is Transferring (transfer {active}); resume with \
                     --transfer {active} --to-execution <uuid>"
                );
                return ExitCode::FAILURE;
            }
        }
    } else {
        // Reach Evaluating: Active/Awaiting -> reevaluation_required.
        match status.as_str() {
            "evaluating" => {}
            "active" | "awaiting" => {
                if let Err(c) =
                    marker_event(ep, &mid_str, json!({"event": "reevaluation_required"}))
                {
                    return c;
                }
            }
            other => {
                eprintln!("error: marker {mid_str} is {other}; transfer needs evaluating");
                return ExitCode::FAILURE;
            }
        }
        let got = match marker_get(ep, &mid_str) {
            Ok(v) => v,
            Err(c) => return c,
        };
        if marker_status(&got) != "evaluating" {
            eprintln!(
                "error: marker {mid_str} is {} after reevaluation; expected evaluating",
                marker_status(&got)
            );
            return ExitCode::FAILURE;
        }

        // Candidate + quiesce preflight (TD 15 steps 1-2).
        let candidate = match resolve_candidate(ep, &spec) {
            Ok(c) => c,
            Err(c) => return c,
        };
        if let Err(c) = verify_candidate(ep, candidate) {
            return c;
        }
        let old_bearer = got["marker"]["bearer_execution_id"]
            .as_str()
            .and_then(|s| s.parse::<ExecutionId>().ok());
        if let Err(c) = verify_quiesce(ep, old_bearer) {
            // Still Evaluating (transfer_selected not yet applied): nothing
            // to abort; governance will re-evaluate.
            return c;
        }

        let tid = spec
            .transfer_id
            .clone()
            .unwrap_or_else(|| TransferId::new().to_string());
        if let Err(c) = marker_event(
            ep,
            &mid_str,
            json!({
                "event": "transfer_selected",
                "transfer_id": tid,
                "candidate": candidate,
            }),
        ) {
            return c;
        }
        let tid: TransferId = match tid.parse() {
            Ok(v) => v,
            Err(_) => {
                eprintln!("error: invalid transfer id: {tid}");
                return ExitCode::FAILURE;
            }
        };
        (tid, candidate)
    };

    // Commit (TD 15 step 3): CAS inside the authority; generation bumps and
    // normal delivery stays held until activation confirms.
    let committed = match rpc(
        ep,
        methods::method::ADMIN_MARKER_COMMIT,
        json!({
            "marker_id": mid_str,
            "transfer_id": tid,
            "new_bearer": new_bearer,
        }),
    ) {
        Ok(v) => v,
        Err(c) => {
            // The commit may or may not have landed; never guess. The
            // marker stays Transferring and can be resumed with
            // --transfer <id> --to-execution <uuid>.
            eprintln!(
                "error: commit failed; if the marker is Transferring, resume with                  --transfer {} --to-execution {}",
                tid, new_bearer
            );
            return c;
        }
    };
    let generation = committed["generation"].as_u64().unwrap_or(0);

    if spec.no_activate {
        return emit(
            json_out,
            &json!({
                "marker_id": mid_str,
                "transfer_id": tid,
                "new_bearer": new_bearer,
                "generation": generation,
                "status": "committed",
            }),
            |v| {
                format!(
                    "transfer {} committed: marker {} gen={} bearer={}",
                    v["transfer_id"].as_str().unwrap_or("?"),
                    v["marker_id"].as_str().unwrap_or("?"),
                    v["generation"],
                    v["new_bearer"].as_str().unwrap_or("?")
                )
            },
        );
    }

    // Activate (TD 15 step 4): write the activation brief next to the
    // authority state and deliver it to the new bearer's participant with
    // mode=activation (allowed through the hold).
    // Activation delivery is addressed to a participant: prefer the
    // execution record, then the session binding, then --to-participant.
    let to_pid = execution_get(ep, &new_bearer.to_string())
        .ok()
        .flatten()
        .and_then(|e| e["participant_id"].as_str().map(str::to_string))
        .or_else(|| {
            spec.to_participant
                .clone()
                .or_else(|| std::env::var("MACE_PARTICIPANT_ID").ok())
        })
        .or_else(|| {
            rpc(
                ep,
                methods::method::ADMIN_SESSION_GET,
                json!({"execution_id": new_bearer}),
            )
            .ok()
            .and_then(|b| b["binding"]["participant_id"].as_str().map(str::to_string))
        })
        .unwrap_or_default();
    if to_pid.is_empty() {
        eprintln!(
            "error: cannot resolve participant for candidate {new_bearer};              pass --to-participant <uuid>"
        );
        return ExitCode::FAILURE;
    }

    let got = match marker_get(ep, &mid_str) {
        Ok(v) => v,
        Err(c) => return c,
    };
    let brief = format!(
        "# Mace Activation {tid}\n\n\
         - marker_id: {mid_str}\n\
         - transfer_id: {tid}\n\
         - reason: {}\n\
         - new_bearer_execution_id: {new_bearer}\n\
         - objective_anchor: {}\n\
         - policy_ref: {}\n\
         - unprocessed_mailbox: {}\n\n\
         You are the new bearer of this marker (ownership generation \
         {generation}). Read `mace marker inspect {mid_str}` for live state, \
         pick up the unprocessed mailbox with `mace delivery list --marker \
         {mid_str}`, then confirm activation with `mace marker event \
         {mid_str} --event '{{\"event\":\"activation_confirmed\"}}'`. Normal \
         deliveries stay held until you confirm.\n",
        spec.reason,
        serde_json::to_string(&got["marker"]["objective_anchor"]).unwrap_or_default(),
        got["marker"]["policy_ref"].as_str().unwrap_or(""),
        serde_json::to_string(&pending_mailbox(ep, &mid_str)).unwrap_or_default(),
    );
    let dir = ep
        .parent()
        .map(Path::to_path_buf)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    let brief_path = dir.join(format!("activation-{tid}.md"));
    if let Err(e) = std::fs::write(&brief_path, &brief) {
        eprintln!(
            "error: cannot write activation brief {}: {e}",
            brief_path.display()
        );
        return ExitCode::FAILURE;
    }
    let digest = hex(&Sha256::digest(brief.as_bytes()));
    let delivery = match rpc(
        ep,
        methods::method::DELIVERY_SUBMIT,
        json!({"delivery": {
            "delivery_id": DeliveryId::new(),
            "marker_id": mid_str,
            "execution_id": new_bearer,
            "expected_generation": generation,
            "address": {"kind": "participant", "participant_id": to_pid},
            "mode": "activation",
            "payload_ref": format!("file:{}", brief_path.display()),
            "payload_digest": format!("sha256:{digest}"),
        }}),
    ) {
        Ok(v) => v,
        Err(c) => return c,
    };

    // Wait for activation_confirmed (bounded); the marker stays Transferring
    // meanwhile, which is the safe state per TD 15.
    let mut activated = false;
    if spec.activate_timeout_secs > 0 {
        let deadline = Instant::now() + Duration::from_secs(spec.activate_timeout_secs);
        while Instant::now() < deadline {
            if let Ok(v) = marker_get(ep, &mid_str) {
                match marker_status(&v) {
                    "active" => {
                        activated = true;
                        break;
                    }
                    "evaluating" | "blocked" | "closed" => break,
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    emit(
        json_out,
        &json!({
            "marker_id": mid_str,
            "transfer_id": tid,
            "new_bearer": new_bearer,
            "generation": generation,
            "activation_delivery_id": delivery["delivery_id"],
            "activation_state": if activated { "confirmed" } else { "pending" },
            "brief_path": brief_path.display().to_string(),
        }),
        |v| {
            format!(
                "transfer {}: gen={} bearer={} activation {}",
                v["transfer_id"].as_str().unwrap_or("?"),
                v["generation"],
                v["new_bearer"].as_str().unwrap_or("?"),
                v["activation_state"].as_str().unwrap_or("?")
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::quiesce_commit_allowed;

    /// #378 contract: commit is refused while the old bearer's safe
    /// boundary is unconfirmed (live but unreachable). Terminal or
    /// reachable executions, and a missing state field treated as
    /// non-terminal, follow the same rule as before the extraction.
    #[test]
    fn quiesce_refuses_unreachable_live_bearer() {
        assert!(!quiesce_commit_allowed(
            Some("running"),
            Some("unreachable")
        ));
        assert!(!quiesce_commit_allowed(
            Some("spawned"),
            Some("unreachable")
        ));
        assert!(!quiesce_commit_allowed(None, Some("unreachable")));
    }

    #[test]
    fn quiesce_allows_terminal_or_reachable() {
        for state in ["completed", "failed", "cancelled"] {
            assert!(quiesce_commit_allowed(Some(state), Some("unreachable")));
            assert!(quiesce_commit_allowed(Some(state), Some("connected")));
        }
        assert!(quiesce_commit_allowed(Some("running"), Some("connected")));
        assert!(quiesce_commit_allowed(Some("running"), Some("unknown")));
        assert!(quiesce_commit_allowed(Some("running"), None));
    }
}
