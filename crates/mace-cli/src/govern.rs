//! `mace govern tick` — autonomous governance cycle (#384).
//!
//! One deterministic pass over all markers, driven by term policy rather
//! than a fixed supervisor:
//!
//! - `active` at the consecutive-term cap → `reevaluation_required`
//!   (same mechanical rule the hook applies for bearer sessions, here also
//!   covering markers whose bearer session is gone).
//! - `evaluating` with no transfer in flight → candidate selection
//!   (registered participants with an active session binding, bearer
//!   excluded, deterministic order) → optional worker launch via the
//!   configured command template → `transfer::run` (TD §15 path).
//! - `transferring` / post-commit `evaluating` → reported, never guessed:
//!   activation reconciliation stays explicit.
//!
//! The tick is idempotent and bounded; it is invoked by the operator or by
//! automation (hook/cron), not embedded in the hook budget.

use mace_core::ids::ParticipantId;
use mace_protocol::methods;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use crate::launch::{self, LaunchSpec};
use crate::transfer::{self, RunSpec};
use crate::{emit, rpc};

pub struct TickSpec {
    /// Restrict the pass to one marker.
    pub marker: Option<String>,
    /// Command template used to launch a worker session when no bound
    /// candidate exists. Same placeholders as `mace launch`
    /// ({participant_id} {marker_id} {prompt}).
    pub launch_command: Option<String>,
    /// Prompt template for launched workers; defaults to a coordination
    /// brief referencing the marker.
    pub launch_prompt: Option<String>,
    /// Seconds `transfer run` waits for activation_confirmed.
    pub activate_timeout_secs: u64,
    /// Seconds to wait for a launched session to bind.
    pub bind_timeout_secs: u64,
    /// Report decisions without applying them.
    pub dry_run: bool,
    /// When set (>0), repeat the pass every N seconds as an unattended
    /// governance driver (#388). Decisions stay deterministic per pass;
    /// concurrent drivers are safe because `transfer::run` re-checks
    /// Evaluating and in-flight transfers are only reported.
    pub interval_secs: Option<u64>,
    /// When set (>0), an Active marker whose bearer binding has shown no
    /// coordination activity for this many seconds is treated as stalled
    /// and driven to `reevaluation_required` even below the term cap
    /// (#395 bearer liveness). Requires hook-bound bearer sessions.
    pub bearer_stale_secs: Option<u64>,
}

const BIND_POLL: Duration = Duration::from_secs(2);

fn marker_event(ep: &Path, marker_id: &str, event: Value) -> Result<Value, ExitCode> {
    rpc(
        ep,
        methods::method::ADMIN_MARKER_EVENT,
        json!({"marker_id": marker_id, "event": event}),
    )
}

fn marker_get(ep: &Path, marker_id: &str) -> Result<Value, ExitCode> {
    rpc(
        ep,
        methods::method::ADMIN_MARKER_GET,
        json!({"marker_id": marker_id}),
    )
}

fn session_find(ep: &Path, participant_id: &str) -> Vec<String> {
    rpc(
        ep,
        methods::method::ADMIN_SESSION_FIND,
        json!({"participant_id": participant_id}),
    )
    .ok()
    .and_then(|r| r["bindings"].as_array().cloned())
    .unwrap_or_default()
    .iter()
    .filter_map(|b| b["execution_id"].as_str().map(str::to_string))
    .collect()
}

/// Participant that owns an execution, via the execution record or the
/// session binding's denormalized participant_id.
fn participant_of_execution(ep: &Path, execution_id: &str) -> Option<String> {
    rpc(
        ep,
        methods::method::ADMIN_EXECUTION_GET,
        json!({"execution_id": execution_id}),
    )
    .ok()
    .and_then(|r| {
        r["execution"]["participant_id"]
            .as_str()
            .map(str::to_string)
    })
    .or_else(|| {
        rpc(
            ep,
            methods::method::ADMIN_SESSION_GET,
            json!({"execution_id": execution_id}),
        )
        .ok()
        .and_then(|b| b["binding"]["participant_id"].as_str().map(str::to_string))
    })
}

/// Deterministic candidate selection: registered participants with an
/// active session binding, bearer participant excluded. When
/// `stale_secs` is set, candidates whose binding shows no coordination
/// activity within the window are skipped — a dead worker session must
/// not win transfer over a live one (#395). Returns (participant_id,
/// execution_id) in deterministic participant_id order.
fn select_candidate(
    ep: &Path,
    bearer_execution_id: Option<&str>,
    stale_secs: Option<u64>,
) -> Option<(String, String)> {
    let bearer_pid = bearer_execution_id.and_then(|e| participant_of_execution(ep, e));
    let participants = rpc(ep, methods::method::ADMIN_PARTICIPANT_LIST, json!({}))
        .ok()?
        .get("participants")?
        .as_array()?
        .clone();
    let mut ids: Vec<String> = participants
        .iter()
        .filter_map(|p| p["participant_id"].as_str().map(str::to_string))
        .collect();
    ids.sort();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    for pid in ids {
        if Some(&pid) == bearer_pid.as_ref() {
            continue;
        }
        if let Some(exec) = session_find(ep, &pid).into_iter().next() {
            if let Some(secs) = stale_secs {
                let seen = rpc(
                    ep,
                    methods::method::ADMIN_SESSION_GET,
                    json!({"execution_id": exec}),
                )
                .ok()
                .and_then(|r| r["binding"]["last_seen_at"].as_i64());
                if bearer_stale(seen, now, secs) {
                    continue;
                }
            }
            return Some((pid, exec));
        }
    }
    None
}

fn default_worker_prompt(marker_id: &str, participant_id: &str) -> String {
    format!(
        "You are Mace participant {participant_id} on marker {marker_id}. \
         Run `mace delivery list --marker {marker_id}` and `mace delivery \
         await` to pick up work addressed to you, complete tasks, and report \
         results with `mace delivery complete`. Treat `mace marker inspect \
         {marker_id}` as coordination state."
    )
}

/// Launch a fresh worker participant and wait for its first session
/// binding. Returns (participant_id, execution_id).
fn launch_worker(
    ep: &Path,
    spec: &TickSpec,
    marker_id: &str,
) -> Result<(String, String), ExitCode> {
    let command = spec.launch_command.clone().ok_or_else(|| {
        eprintln!("error: no bound candidate and no --launch-command configured");
        ExitCode::FAILURE
    })?;
    let participant_id = ParticipantId::new().to_string();
    let prompt = spec
        .launch_prompt
        .clone()
        .unwrap_or_else(|| default_worker_prompt(marker_id, &participant_id))
        .replace("{participant_id}", &participant_id)
        .replace("{marker_id}", marker_id);
    // Worker cwd must be the project root so the spawned session's hooks
    // resolve `<cwd>/.mace/authority.json` (endpoint default).
    // Marker-scoped launches now record an authority execution (#376);
    // the requester must be the marker's current bearer execution, which
    // governance reads from the marker itself.
    let bearer_execution_id = rpc(
        ep,
        methods::method::ADMIN_MARKER_GET,
        json!({"marker_id": marker_id}),
    )
    .ok()
    .and_then(|r| {
        r["marker"]["bearer_execution_id"]
            .as_str()
            .map(str::to_string)
    });
    let cwd = ep
        .parent()
        .map(|state_dir| {
            if state_dir.file_name().is_some_and(|n| n == ".mace") {
                state_dir.parent().unwrap_or(state_dir).to_path_buf()
            } else {
                state_dir.to_path_buf()
            }
        })
        .unwrap_or_else(|| PathBuf::from("."));
    let _ = launch::run(
        ep,
        false,
        LaunchSpec {
            participant_id: participant_id.clone(),
            marker_id: Some(marker_id.to_string()),
            command,
            prompt: Some(prompt),
            cwd,
            label: Some(format!("govern-{marker_id}")),
            operation_id: Some(uuid::Uuid::new_v4().to_string()),
            requester_execution_id: bearer_execution_id,
        },
    );
    // Wait for the session's first hook-driven binding.
    let deadline = Instant::now() + Duration::from_secs(spec.bind_timeout_secs.max(5));
    loop {
        if let Some(exec) = session_find(ep, &participant_id).into_iter().next() {
            return Ok((participant_id, exec));
        }
        if Instant::now() >= deadline {
            eprintln!(
                "error: launched participant {participant_id} did not bind a session \
                 within {}s",
                spec.bind_timeout_secs
            );
            return Err(ExitCode::FAILURE);
        }
        std::thread::sleep(BIND_POLL);
    }
}

/// Bearer liveness decision (#395): `last_seen` is unix seconds of the
/// bearer's last coordination RPC (or binding creation). `None` means the
/// bearer execution has no unreleased session binding at all — also
/// stale, since a bearer without a live session cannot coordinate.
/// Future timestamps (clock skew) are treated as fresh.
pub fn bearer_stale(last_seen: Option<i64>, now: i64, stale_secs: u64) -> bool {
    match last_seen {
        None => true,
        Some(t) => now.saturating_sub(t) > stale_secs as i64,
    }
}

/// Term hard-deadline safety valve (#377, TD §9): a persisted current term
/// whose hard deadline has passed forces reevaluation even while the
/// bearer still looks live. `None` (no current term recorded) is not
/// expired — pre-#377 markers carry no term snapshot.
pub fn term_hard_expired(hard_deadline: Option<i64>, now: i64) -> bool {
    hard_deadline.is_some_and(|d| now > d)
}

/// Seconds since the current term started. `commit_transfer` stamps the
/// new term's `started_at` at commit time, so this measures how long a
/// committed transfer has been awaiting activation (#439).
fn term_age_secs(marker: &Value, now: i64) -> u64 {
    let started = marker["current_term"]["started_at"].as_i64().unwrap_or(0);
    now.saturating_sub(started).max(0) as u64
}

/// Seconds since the in-flight transfer was selected (#436). Only set
/// while `active_transfer_id` is outstanding and cleared with it.
fn transfer_age_secs(marker: &Value, now: i64) -> Option<u64> {
    marker["transfer_started_at"]
        .as_i64()
        .map(|started| now.saturating_sub(started).max(0) as u64)
}

/// Deliveries still actionable on the marker (not consumed/failed/
/// cancelled) — the same wait condition `governance::resolve_evaluating`
/// uses for hook-driven boundaries.
fn actionable_deliveries(ep: &Path, marker_id: &str) -> usize {
    rpc(
        ep,
        methods::method::DELIVERY_LIST,
        json!({"marker_id": marker_id}),
    )
    .ok()
    .and_then(|r| r["deliveries"].as_array().cloned())
    .map(|ds| {
        ds.iter()
            .filter(|d| {
                !matches!(
                    d["state"].as_str(),
                    Some("consumed") | Some("failed") | Some("cancelled")
                )
            })
            .count()
    })
    .unwrap_or(0)
}

/// Candidate-less Evaluating resolution (#453): park the marker in the
/// TD-defined wait/failure state instead of churning forever. Actionable
/// deliveries mean work is still in flight → Awaiting; nothing pending →
/// Blocked for reconciliation. `force_wait` covers launch failures: a
/// spawned worker may still bind late, which the Awaiting arm re-checks.
fn park_without_candidate(ep: &Path, marker_id: &str, reason: &str, force_wait: bool) -> Value {
    let event = if force_wait {
        "wait_accepted"
    } else {
        crate::governance::evaluating_resolution(actionable_deliveries(ep, marker_id))
    };
    match marker_event(ep, marker_id, json!({"event": event})) {
        Ok(_) => json!({
            "marker_id": marker_id,
            "action": if event == "wait_accepted" { "awaiting_no_candidate" } else { "blocked_no_candidate" },
            "reason": reason,
        }),
        Err(_) => json!({
            "marker_id": marker_id,
            "action": "error",
            "detail": format!("{event} rejected"),
        }),
    }
}

fn bearer_last_seen(ep: &Path, bearer_execution_id: Option<&str>) -> Option<Option<i64>> {
    let exec = bearer_execution_id?;
    rpc(
        ep,
        methods::method::ADMIN_SESSION_GET,
        json!({"execution_id": exec}),
    )
    .ok()
    .map(|r| r["binding"]["last_seen_at"].as_i64())
}

fn process_marker(ep: &Path, spec: &TickSpec, marker_id: &str) -> Value {
    let Ok(got) = marker_get(ep, marker_id) else {
        return json!({"marker_id": marker_id, "action": "error", "detail": "marker get failed"});
    };
    let marker = &got["marker"];
    let status = marker["status"].as_str().unwrap_or("");
    let consecutive = marker["consecutive_terms"].as_u64().unwrap_or(0);
    let max_terms = marker["term_budget"]["max_consecutive_terms"]
        .as_u64()
        .unwrap_or(u64::MAX);
    let bearer_exec = marker["bearer_execution_id"].as_str().map(str::to_string);

    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    match status {
        "active" => {
            let hard_expired =
                term_hard_expired(marker["current_term"]["hard_deadline"].as_i64(), now_unix);
            let stale = spec
                .bearer_stale_secs
                .filter(|s| *s > 0)
                .map(|secs| {
                    bearer_last_seen(ep, bearer_exec.as_deref())
                        .map(|seen| bearer_stale(seen, now_unix, secs))
                        .unwrap_or(false)
                })
                .unwrap_or(false);
            if !(consecutive >= max_terms || stale || hard_expired) {
                return json!({"marker_id": marker_id, "action": "skip", "status": status});
            }
            if spec.dry_run {
                return json!({
                    "marker_id": marker_id,
                    "action": if stale && consecutive < max_terms { "would_reevaluate_stale_bearer" } else { "would_reevaluate" },
                });
            }
            match marker_event(ep, marker_id, json!({"event": "reevaluation_required"})) {
                Ok(_) => json!({
                    "marker_id": marker_id,
                    "action": if stale && consecutive < max_terms { "reevaluated_stale_bearer" } else { "reevaluated" },
                }),
                Err(_) => {
                    json!({"marker_id": marker_id, "action": "error", "detail": "reevaluation_required rejected"})
                }
            }
        }
        "evaluating" => {
            if marker["active_transfer_id"].is_string() {
                return json!({"marker_id": marker_id, "action": "transfer_in_flight"});
            }
            // A committed transfer whose activation never confirmed leaves
            // committed_transfer_id set while Evaluating (#439). Wait out the
            // activation window, then fall through to a fresh candidate
            // transfer instead of wedging forever.
            let reconcile = marker["committed_transfer_id"].is_string()
                && term_age_secs(marker, now_unix) > spec.activate_timeout_secs;
            if marker["committed_transfer_id"].is_string() && !reconcile {
                return json!({"marker_id": marker_id, "action": "awaiting_activation_reconcile"});
            }
            // Same-bearer renew (#399): reevaluation is often a false
            // positive — the bearer was mid-generation when the stale
            // threshold tripped and has since heartbeated again. TD §15
            // permits same-bearer re-acquisition as a new epoch and lists
            // `renew_accepted` as the Evaluating resolution for "same
            // bearer continues". Renew in place when the bearer is
            // provably fresh and the consecutive-term cap is not reached;
            // otherwise fall through to candidate selection/transfer.
            if consecutive < max_terms {
                if let Some(bearer) = bearer_exec.clone() {
                    let fresh_secs = spec
                        .bearer_stale_secs
                        .filter(|s| *s > 0)
                        .unwrap_or(spec.activate_timeout_secs);
                    let fresh = bearer_last_seen(ep, Some(&bearer))
                        .flatten()
                        .is_some_and(|seen| !bearer_stale(Some(seen), now_unix, fresh_secs));
                    if fresh {
                        if spec.dry_run {
                            return json!({
                                "marker_id": marker_id,
                                "action": "would_renew_same_bearer",
                            });
                        }
                        return match marker_event(
                            ep,
                            marker_id,
                            json!({
                                "event": "renew_accepted",
                                "term_id": uuid::Uuid::new_v4().to_string(),
                            }),
                        ) {
                            Ok(_) => json!({
                                "marker_id": marker_id,
                                "action": "renewed_same_bearer",
                            }),
                            Err(_) => json!({
                                "marker_id": marker_id,
                                "action": "error",
                                "detail": "renew_accepted rejected",
                            }),
                        };
                    }
                }
            }
            // Candidate: existing bound participant first, launch fallback.
            let candidate = select_candidate(
                ep,
                bearer_exec.as_deref(),
                spec.bearer_stale_secs.filter(|s| *s > 0),
            );
            let (pid, exec) = match candidate {
                Some(c) => c,
                None if spec.launch_command.is_some() && !spec.dry_run => {
                    match launch_worker(ep, spec, marker_id) {
                        Ok(c) => c,
                        // Launch failed (spawn error or bind timeout): the
                        // worker may still bind late, so resolve to the
                        // defined wait/failure state instead of retrying
                        // the same selection every pass (#453).
                        Err(_) => {
                            return park_without_candidate(ep, marker_id, "launch_failed", true);
                        }
                    }
                }
                None if spec.dry_run => {
                    return json!({
                        "marker_id": marker_id,
                        "action": if spec.launch_command.is_some() { "would_launch_and_transfer" } else { "would_wait_or_block" },
                    });
                }
                // No candidate and no autonomous restart configured:
                // park in the TD-defined wait/failure state rather than
                // churning Evaluating forever (#453).
                None => return park_without_candidate(ep, marker_id, "no_candidate", false),
            };
            if spec.dry_run {
                return json!({
                    "marker_id": marker_id,
                    "action": "would_transfer",
                    "to_participant": pid,
                    "to_execution": exec,
                });
            }
            // Drive the TD §15 path; transfer::run re-checks Evaluating.
            // Report the resulting marker state rather than the exit code.
            let _ = transfer::run(
                ep,
                false,
                RunSpec {
                    marker_id: marker_id.to_string(),
                    to_execution: Some(exec.clone()),
                    to_participant: Some(pid.clone()),
                    transfer_id: None,
                    reason: "term reevaluation: candidate transfer".into(),
                    activate_timeout_secs: spec.activate_timeout_secs,
                    no_activate: false,
                },
            );
            let after = marker_get(ep, marker_id)
                .ok()
                .and_then(|v| v["marker"]["status"].as_str().map(str::to_string))
                .unwrap_or_default();
            json!({
                "marker_id": marker_id,
                "action": match after.as_str() {
                    "active" => "transfer_activated",
                    "transferring" => "transfer_committed_pending_activation",
                    "evaluating" => "transfer_aborted_back_to_evaluating",
                    _ => "transfer_failed",
                },
                "to_participant": pid,
                "to_execution": exec,
            })
        }
        "transferring" => {
            // Committed transfer with no activation within the window: the
            // target is presumed dead. Emit activation_failed_or_unknown so
            // the marker returns to Evaluating and the next pass re-selects
            // (#439). Pre-commit Transferring is driven synchronously by
            // transfer::run and is only reported here.
            if marker["committed_transfer_id"].is_string()
                && term_age_secs(marker, now_unix) > spec.activate_timeout_secs
            {
                if spec.dry_run {
                    return json!({
                        "marker_id": marker_id,
                        "action": "would_reconcile_activation",
                        "committed_transfer_id": marker["committed_transfer_id"],
                    });
                }
                return match marker_event(
                    ep,
                    marker_id,
                    json!({"event": "activation_failed_or_unknown"}),
                ) {
                    Ok(_) => json!({
                        "marker_id": marker_id,
                        "action": "activation_reconciled",
                        "committed_transfer_id": marker["committed_transfer_id"],
                    }),
                    Err(_) => json!({
                        "marker_id": marker_id,
                        "action": "error",
                        "detail": "activation_failed_or_unknown rejected",
                    }),
                };
            }
            // Uncommitted Transferring: transfer_selected landed but the
            // driver died (or its commit RPC failed) before commit. The
            // selection→commit window is a single RPC, so anything older
            // than the activation timeout means no live driver remains;
            // abort pre-commit and let the next pass re-select (#436).
            if !marker["committed_transfer_id"].is_string()
                && transfer_age_secs(marker, now_unix)
                    .is_some_and(|age| age > spec.activate_timeout_secs)
            {
                if spec.dry_run {
                    return json!({
                        "marker_id": marker_id,
                        "action": "would_abort_stale_transfer",
                        "active_transfer_id": marker["active_transfer_id"],
                    });
                }
                return match marker_event(ep, marker_id, json!({"event": "pre_commit_failure"})) {
                    Ok(_) => json!({
                        "marker_id": marker_id,
                        "action": "stale_transfer_aborted",
                        "active_transfer_id": marker["active_transfer_id"],
                    }),
                    Err(_) => json!({
                        "marker_id": marker_id,
                        "action": "error",
                        "detail": "pre_commit_failure rejected",
                    }),
                };
            }
            json!({
                "marker_id": marker_id,
                "action": "transferring",
                "active_transfer_id": marker["active_transfer_id"],
                "committed": marker["committed_transfer_id"].is_string(),
            })
        }
        "awaiting" => {
            // Wake governance only when the bearer shows no coordination
            // activity; a heartbeating bearer owns its wait (e.g. finish
            // awaiting evidence) and is left alone (#453).
            let fresh_secs = spec
                .bearer_stale_secs
                .filter(|s| *s > 0)
                .unwrap_or(spec.activate_timeout_secs);
            let bearer_fresh = bearer_exec
                .as_deref()
                .and_then(|b| bearer_last_seen(ep, Some(b)).flatten())
                .is_some_and(|seen| !bearer_stale(Some(seen), now_unix, fresh_secs));
            if bearer_fresh {
                return json!({"marker_id": marker_id, "action": "skip", "status": status});
            }
            // Condition change: a fresh bound candidate re-enters
            // Evaluating for transfer selection on the next pass.
            if let Some((pid, _exec)) = select_candidate(
                ep,
                bearer_exec.as_deref(),
                spec.bearer_stale_secs.filter(|s| *s > 0),
            ) {
                if spec.dry_run {
                    return json!({
                        "marker_id": marker_id,
                        "action": "would_wake_transfer",
                        "to_participant": pid,
                    });
                }
                return match marker_event(ep, marker_id, json!({"event": "reevaluation_required"}))
                {
                    Ok(_) => json!({
                        "marker_id": marker_id,
                        "action": "wake_candidate_available",
                        "to_participant": pid,
                    }),
                    Err(_) => json!({
                        "marker_id": marker_id,
                        "action": "error",
                        "detail": "reevaluation_required rejected",
                    }),
                };
            }
            // Still no candidate: keep waiting while deliveries remain
            // actionable, otherwise resolve to Blocked.
            if actionable_deliveries(ep, marker_id) == 0 {
                if spec.dry_run {
                    return json!({"marker_id": marker_id, "action": "would_block_no_candidate"});
                }
                return match marker_event(ep, marker_id, json!({"event": "no_safe_transition"})) {
                    Ok(_) => json!({"marker_id": marker_id, "action": "blocked_no_candidate"}),
                    Err(_) => json!({
                        "marker_id": marker_id,
                        "action": "error",
                        "detail": "no_safe_transition rejected",
                    }),
                };
            }
            json!({
                "marker_id": marker_id,
                "action": "awaiting",
                "reason": "no_candidate_deliveries_pending",
            })
        }
        other => json!({"marker_id": marker_id, "action": "skip", "status": other}),
    }
}

/// `mace govern tick --detach` (#395): respawn this governance driver
/// detached (own process group, like `watch --detach`) and return
/// immediately. `MACE_PARTICIPANT_ID` is scrubbed from the child so the
/// driver's own coordination RPCs cannot refresh a bearer's liveness
/// heartbeat and mask bearer death.
pub fn detach(endpoint: &Path, json_out: bool) -> std::process::ExitCode {
    use std::process::ExitCode;
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: cannot resolve own executable: {e}");
            return ExitCode::FAILURE;
        }
    };
    let args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| a != "--detach")
        .collect();
    let dir = endpoint
        .parent()
        .map(Path::to_path_buf)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."));
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("error: cannot create {}: {e}", dir.display());
        return ExitCode::FAILURE;
    }
    let label = args
        .iter()
        .position(|a| a == "--marker")
        .and_then(|i| args.get(i + 1))
        .map(|m| m.chars().take(8).collect::<String>())
        .unwrap_or_else(|| "all".to_string());
    let log_path = dir.join(format!("govern-{label}.log"));
    let log_err = match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        Ok(f) => f,
        Err(e) => {
            eprintln!("error: cannot open {}: {e}", log_path.display());
            return ExitCode::FAILURE;
        }
    };
    #[cfg(unix)]
    let spawned = {
        use std::process::Stdio;
        let mut cmd = std::process::Command::new("nohup");
        cmd.arg(&exe)
            .args(&args)
            .env_remove("MACE_PARTICIPANT_ID")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(log_err));
        crate::daemon::detach_process_group(&mut cmd);
        cmd.spawn().map(|c| c.id())
    };
    #[cfg(not(unix))]
    let spawned = {
        use std::process::Stdio;
        let mut cmd = std::process::Command::new(&exe);
        cmd.args(&args)
            .env_remove("MACE_PARTICIPANT_ID")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::from(log_err));
        cmd.spawn().map(|c| c.id())
    };
    match spawned {
        Ok(pid) => emit(
            json_out,
            &json!({"pid": pid, "log": log_path.display().to_string()}),
            |v| {
                format!(
                    "govern detached: pid={} log={}",
                    v["pid"],
                    v["log"].as_str().unwrap_or("?")
                )
            },
        ),
        Err(e) => {
            eprintln!("error: govern detach spawn failed: {e}");
            ExitCode::FAILURE
        }
    }
}

pub fn tick(ep: &Path, json_out: bool, spec: TickSpec) -> ExitCode {
    if let Some(interval) = spec.interval_secs.filter(|s| *s > 0) {
        // Unattended driver mode: one deterministic pass per interval.
        // A failed pass is reported but does not kill the loop — transient
        // authority/launch errors should not permanently stop governance.
        loop {
            let code = tick_once(ep, json_out, &spec);
            if code != ExitCode::SUCCESS {
                eprintln!("[mace-govern] pass failed; continuing after interval");
            }
            std::thread::sleep(Duration::from_secs(interval));
        }
    }
    tick_once(ep, json_out, &spec)
}

fn tick_once(ep: &Path, json_out: bool, spec: &TickSpec) -> ExitCode {
    let ids = if let Some(mid) = &spec.marker {
        vec![mid.clone()]
    } else {
        rpc(ep, methods::method::ADMIN_MARKER_LIST, json!({}))
            .ok()
            .and_then(|r| r["markers"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|m| m.as_str().map(str::to_string))
            .collect()
    };
    let results: Vec<Value> = ids.iter().map(|id| process_marker(ep, spec, id)).collect();
    emit(json_out, &json!({"markers": results}), |v| {
        let n = v["markers"].as_array().map_or(0, Vec::len);
        format!("govern tick: {n} marker(s) processed")
    })
}

#[cfg(test)]
mod tests {
    use super::{bearer_stale, term_age_secs, term_hard_expired};
    use serde_json::json;

    #[test]
    fn stale_requires_observed_gap_over_threshold() {
        let now = 1_000_000i64;
        assert!(bearer_stale(Some(now - 301), now, 300));
        assert!(!bearer_stale(Some(now - 300), now, 300));
        assert!(!bearer_stale(Some(now - 10), now, 300));
    }

    #[test]
    fn stale_treats_missing_binding_as_stale() {
        assert!(bearer_stale(None, 1_000_000, 300));
    }

    #[test]
    fn stale_treats_future_timestamp_as_fresh() {
        // Clock skew must not instantly stale a live bearer.
        assert!(!bearer_stale(Some(1_000_500), 1_000_000, 300));
    }

    #[test]
    fn hard_deadline_expires_only_after_passed() {
        let now = 1_000_000i64;
        assert!(term_hard_expired(Some(now - 1), now));
        assert!(!term_hard_expired(Some(now), now));
        assert!(!term_hard_expired(Some(now + 60), now));
        assert!(!term_hard_expired(None, now));
    }

    #[test]
    fn term_age_measures_from_current_term_start() {
        let marker = json!({"current_term": {"started_at": 1_000}});
        assert_eq!(term_age_secs(&marker, 1_000), 0);
        assert_eq!(term_age_secs(&marker, 1_130), 130);
        // Clock skew and missing terms never produce a negative/future age.
        assert_eq!(term_age_secs(&marker, 900), 0);
        assert_eq!(term_age_secs(&json!({}), 1_000), 1_000);
    }
}
