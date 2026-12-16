//! Advisory execution path (TD 10, 10.9; M1-10).
//!
//! The authority builds a bounded [`AdvisoryRequest`] from authoritative
//! store state, offers it to an [`AdvisoryRunner`] (the host-side binding
//! executing an isolated read-only advisory session), strictly validates
//! the structured response, and falls back to the deterministic mandatory
//! policy on every failure mode: no runner, unenforceable isolation,
//! timeout, malformed/stale/disallowed responses, or exhausted attempts.
//!
//! This module is transport- and binding-agnostic: runners are injected.
//! It produces the validated proposal or the fallback decision plus the
//! marker event each outcome maps to; the authority commits that event
//! through the same CAS-guarded path as `admin.marker.event` when the
//! caller passes `apply`.

use crate::authority::governance_snapshot;
use crate::store::SqliteStore;
use mace_core::advisory::{
    self, AdvisoryChoice, AdvisoryRequest, AdvisoryResponse, AdvisoryTrigger, MAX_ADVISORY_ATTEMPTS,
};
pub use mace_core::advisory::{AdvisoryAttempt, AdvisoryIsolation, AdvisoryRunner};
use mace_core::governance::{self, GovernanceDecision, GovernanceSnapshot};
use mace_core::ids::{OperationId, TermId, TransferId};
use mace_core::marker::MarkerEvent;
use mace_core::time::Timestamp;
use mace_core::traits::Clock;
use mace_core::types::MarkerStatus;
use mace_protocol::error::ErrorCode;
use mace_protocol::jsonrpc::JsonRpcError;
use serde_json::Value;
use std::collections::BTreeSet;
use std::time::Duration;

/// TD initial experimental value: advisory timeout 120s.
pub const ADVISORY_TIMEOUT: Duration = Duration::from_secs(120);

/// Result of one advisory evaluation cycle.
#[derive(Debug)]
pub enum AdvisoryExecution {
    /// A strictly validated proposal; `attempts` counts runner calls used.
    Proposed {
        response: AdvisoryResponse,
        attempts: u8,
    },
    /// Deterministic fallback engaged; `reason` names why the advisory
    /// path did not produce a usable proposal.
    Fallback {
        reason: String,
        decision: GovernanceDecision,
    },
}

/// Marker event a validated advisory proposal maps to. `Transfer` and
/// `Finish` are reported but not auto-applied here: transfer needs the
/// commit/activation flow (M1-11) and finish is gated by evidence on the
/// event path already.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdvisoryAction {
    Renew,
    Transfer {
        candidate: mace_core::ids::ExecutionId,
    },
    Await {
        wait_ref: String,
    },
    Finish,
    Blocked,
}

/// Maps a validated proposal to the marker-event vocabulary. `None` for
/// decisions that need the transfer/finish flows.
pub fn advisory_action(response: &AdvisoryResponse) -> AdvisoryAction {
    match response.decision {
        AdvisoryChoice::Renew => AdvisoryAction::Renew,
        AdvisoryChoice::Transfer => AdvisoryAction::Transfer {
            candidate: response.candidate.unwrap_or_default(),
        },
        AdvisoryChoice::Await => AdvisoryAction::Await {
            wait_ref: response.wait_ref.clone().unwrap_or_default(),
        },
        AdvisoryChoice::Finish => AdvisoryAction::Finish,
        AdvisoryChoice::Blocked => AdvisoryAction::Blocked,
    }
}

/// Marker events the mandatory policy can express today; used to describe
/// the fallback outcome without mutating state.
fn fallback_decision(snapshot: &GovernanceSnapshot) -> GovernanceDecision {
    governance::evaluate(snapshot)
}

/// Builds the wire payload offered to the advisory runner: the request
/// plus the read-only context the isolated session needs (objective ref,
/// trigger, allowed vocabulary). No authority write capability is implied.
fn advisory_payload(request: &AdvisoryRequest, snapshot: &GovernanceSnapshot) -> Value {
    serde_json::json!({
        "request": {
            "request_id": request.request_id,
            "marker_id": request.marker_id,
            "generation": request.generation,
            "term_id": request.term_id,
            "trigger": request.trigger,
            "allowed_decisions": request.allowed_decisions,
            "eligible_candidates": request.eligible_candidates,
            "registered_wait_refs": request.registered_wait_refs,
            "citable_evidence_refs": request.citable_evidence_refs,
            "deadline": request.deadline,
        },
        "context": {
            "objective_anchor": snapshot.marker.objective_anchor,
            "status": snapshot.marker.status,
            "term_seq": snapshot.marker.term_seq,
            "consecutive_terms": snapshot.marker.consecutive_terms,
            "constraints": [
                "judgement_only",
                "no_writes",
                "no_delegation",
                "no_permission_changes",
            ],
        },
    })
}

fn err(code: ErrorCode, msg: impl Into<String>) -> JsonRpcError {
    JsonRpcError::from_code(code, msg.into())
}

/// Runs one advisory cycle for a marker in `Evaluating`.
///
/// Preconditions: marker exists, lease not fenced, status is `Evaluating`,
/// a current term exists (advisory responses must echo `term_id`). Any
/// precondition failure is `InvalidArgument`/`PreconditionFailed`; advisory
/// *content* failures always degrade to [`AdvisoryExecution::Fallback`].
pub fn execute_advisory(
    store: &SqliteStore,
    clock: &dyn Clock,
    runner: Option<&dyn AdvisoryRunner>,
    marker_id: mace_core::ids::MarkerId,
    trigger: AdvisoryTrigger,
) -> Result<AdvisoryExecution, JsonRpcError> {
    let marker = store
        .get_marker(marker_id)
        .map_err(|e| err(ErrorCode::InternalError, e.to_string()))?
        .ok_or_else(|| err(ErrorCode::InvalidArgument, "marker not found"))?;
    if marker.status != MarkerStatus::Evaluating {
        return Err(err(
            ErrorCode::PreconditionFailed,
            "advisory requires an Evaluating marker",
        ));
    }
    let term_id = marker
        .current_term_id
        .ok_or_else(|| err(ErrorCode::PreconditionFailed, "marker has no current term"))?;

    let snapshot = governance_snapshot(store, &marker, true, clock)?;
    let fallback = || AdvisoryExecution::Fallback {
        reason: String::new(),
        decision: fallback_decision(&snapshot),
    };

    // No usable isolation -> deterministic rules only (TD 10.9).
    let Some(runner) = runner.filter(|r| r.isolation().usable()) else {
        let mut f = fallback();
        if let AdvisoryExecution::Fallback { reason, .. } = &mut f {
            *reason = "advisory_isolation_unsupported".into();
        }
        return Ok(f);
    };

    // Allowed vocabulary mirrors what the mandatory policy could express.
    let mut allowed_decisions = BTreeSet::from([AdvisoryChoice::Blocked]);
    if governance::renew_budget_ok(&snapshot) {
        allowed_decisions.insert(AdvisoryChoice::Renew);
    }
    let exclude_current =
        snapshot.marker.consecutive_terms >= snapshot.marker.term_budget.max_consecutive_terms;
    let eligible = governance::ranked_candidates(&snapshot, exclude_current);
    if !eligible.is_empty() {
        allowed_decisions.insert(AdvisoryChoice::Transfer);
    }
    if !snapshot.registered_wait_refs.is_empty() {
        allowed_decisions.insert(AdvisoryChoice::Await);
    }
    // Finish stays evidence-gated; it is allowed only when the mandatory
    // finish check already passes.
    if governance::finish_verified(&snapshot.marker, &snapshot.evidence) {
        allowed_decisions.insert(AdvisoryChoice::Finish);
    }

    let citable_evidence_refs: BTreeSet<String> = snapshot
        .evidence
        .iter()
        .map(|e| format!("{}:{}", e.evidence_id, e.verification_run_id))
        .collect();

    let request = AdvisoryRequest {
        request_id: OperationId::new(),
        marker_id: marker.marker_id,
        generation: marker.current_generation,
        term_id,
        trigger,
        allowed_decisions,
        eligible_candidates: eligible,
        registered_wait_refs: snapshot.registered_wait_refs.clone(),
        citable_evidence_refs,
        deadline: Timestamp(clock.now().0 + ADVISORY_TIMEOUT.as_millis() as i64),
    };
    let payload = advisory_payload(&request, &snapshot);

    let mut last_reject: Option<String> = None;
    for attempt in 1..=MAX_ADVISORY_ATTEMPTS {
        match runner.advise(&payload, ADVISORY_TIMEOUT) {
            AdvisoryAttempt::Responded(raw) => {
                match advisory::validate_advisory(
                    &request,
                    &raw,
                    &snapshot.marker,
                    &snapshot.evidence,
                    Timestamp(clock.now().0),
                ) {
                    Ok(response) => {
                        return Ok(AdvisoryExecution::Proposed {
                            response,
                            attempts: attempt,
                        });
                    }
                    Err(reject) => {
                        last_reject = Some(reject.to_string());
                        // One re-request is permitted; the payload is
                        // identical (same request_id) per TD retry rules.
                        continue;
                    }
                }
            }
            AdvisoryAttempt::Unavailable => {
                last_reject = Some("advisory_unavailable".into());
                continue;
            }
            AdvisoryAttempt::Timeout => {
                last_reject = Some("advisory_timeout".into());
                continue;
            }
        }
    }

    let mut f = fallback();
    if let AdvisoryExecution::Fallback { reason, .. } = &mut f {
        *reason = last_reject.unwrap_or_else(|| "advisory_attempts_exhausted".into());
    }
    Ok(f)
}

/// Marker event a validated advisory proposal commits when the caller
/// applies the outcome. `term_id`/`transfer_id` are minted by the
/// authority: `response.term_id` echoes the *evaluated* term and must
/// never be reused as the renewed term's id (term rows are insert-only).
pub fn advisory_event(
    response: &AdvisoryResponse,
    term_id: TermId,
    transfer_id: TransferId,
) -> MarkerEvent {
    match advisory_action(response) {
        AdvisoryAction::Renew => MarkerEvent::RenewAccepted { term_id },
        AdvisoryAction::Transfer { candidate } => MarkerEvent::TransferSelected {
            transfer_id,
            candidate,
        },
        AdvisoryAction::Await { .. } => MarkerEvent::WaitAccepted,
        AdvisoryAction::Finish => MarkerEvent::FinishVerified,
        AdvisoryAction::Blocked => MarkerEvent::NoSafeTransition,
    }
}

/// Marker event the deterministic fallback decision commits under
/// `apply`, when the decision has a direct marker-event equivalent.
/// `Deliver`/`Evaluate`/`NoAction`/`Reconcile` are delivery or
/// re-evaluation directives with no marker event; they report
/// `applied = false` rather than forcing a transition.
pub fn fallback_marker_event(
    decision: &GovernanceDecision,
    term_id: TermId,
    transfer_id: TransferId,
) -> Option<MarkerEvent> {
    match decision {
        GovernanceDecision::Stop { .. } => Some(MarkerEvent::AuthorizedClosure),
        GovernanceDecision::Close { reason } => Some(if *reason == "finish_verified" {
            MarkerEvent::FinishVerified
        } else {
            MarkerEvent::AuthorizedClosure
        }),
        // A permission violation or exhausted budget fails closed into
        // Blocked; it never silently closes the marker.
        GovernanceDecision::Revoke { .. } | GovernanceDecision::Block { .. } => {
            Some(MarkerEvent::NoSafeTransition)
        }
        GovernanceDecision::Await { .. } => Some(MarkerEvent::WaitAccepted),
        GovernanceDecision::SelectOwner { candidate, .. } => Some(MarkerEvent::TransferSelected {
            transfer_id,
            candidate: *candidate,
        }),
        GovernanceDecision::Renew { .. } => Some(MarkerEvent::RenewAccepted { term_id }),
        GovernanceDecision::Evaluate { .. }
        | GovernanceDecision::Deliver { .. }
        | GovernanceDecision::NoAction { .. }
        | GovernanceDecision::Reconcile { .. } => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mace_core::ids::*;
    use mace_core::types::*;
    use std::sync::Mutex;

    struct FakeRunner {
        isolation: AdvisoryIsolation,
        responses: Mutex<Vec<AdvisoryAttempt>>,
        calls: Mutex<u32>,
    }

    impl FakeRunner {
        fn new(isolation: AdvisoryIsolation, responses: Vec<AdvisoryAttempt>) -> Self {
            Self {
                isolation,
                responses: Mutex::new(responses),
                calls: Mutex::new(0),
            }
        }
    }

    impl AdvisoryRunner for FakeRunner {
        fn isolation(&self) -> AdvisoryIsolation {
            self.isolation
        }
        fn advise(&self, _payload: &Value, _deadline: Duration) -> AdvisoryAttempt {
            *self.calls.lock().unwrap() += 1;
            self.responses
                .lock()
                .unwrap()
                .pop()
                .unwrap_or(AdvisoryAttempt::Unavailable)
        }
    }

    struct TestClock;
    impl Clock for TestClock {
        fn now(&self) -> Timestamp {
            Timestamp(1_700_000_000)
        }
        fn mono_now(&self) -> mace_core::time::MonoMillis {
            mace_core::time::MonoMillis(0)
        }
    }

    fn marker_with_status(status: MarkerStatus) -> Marker {
        Marker {
            marker_id: MarkerId::new(),
            objective_anchor: ObjectiveAnchor {
                source_kind: "git".into(),
                source_ref: "repo".into(),
                revision: "rev-1".into(),
                content_digest: format!("sha256:{}", "0".repeat(64)),
                acceptance_refs: vec!["ac:1".into()],
            },
            policy_ref: "policy".into(),
            status,
            current_generation: 2,
            bearer_execution_id: Some(ExecutionId::new()),
            current_term_id: Some(TermId::new()),
            term_seq: 1,
            consecutive_terms: 1,
            lease_state: LeaseState::None,
            term_budget: TermBudget {
                soft_deadline_secs: 600,
                hard_deadline_secs: 1800,
                max_consecutive_terms: 3,
                total_budget_secs: 7200,
                total_term_budget: 12,
            },
            active_transfer_id: None,
            committed_transfer_id: None,
            transfer_started_at: None,
            current_term: None,
            revision: 0,
        }
    }

    fn store_with_marker(status: MarkerStatus) -> (SqliteStore, mace_core::ids::MarkerId) {
        let store = SqliteStore::in_memory().unwrap();
        let marker = marker_with_status(status);
        store.insert_marker(&marker).unwrap();
        (store, marker.marker_id)
    }

    fn store_with_evaluating_marker() -> (SqliteStore, mace_core::ids::MarkerId) {
        store_with_marker(MarkerStatus::Evaluating)
    }

    #[test]
    fn unsupported_isolation_falls_back_without_calling_runner() {
        let (store, mid) = store_with_evaluating_marker();
        let runner = FakeRunner::new(AdvisoryIsolation::Unsupported, vec![]);
        let res = execute_advisory(
            &store,
            &TestClock,
            Some(&runner),
            mid,
            AdvisoryTrigger::Undecidable,
        )
        .unwrap();
        match res {
            AdvisoryExecution::Fallback { reason, .. } => {
                assert_eq!(reason, "advisory_isolation_unsupported")
            }
            _ => panic!("expected fallback"),
        }
        assert_eq!(*runner.calls.lock().unwrap(), 0);
    }

    #[test]
    fn no_runner_falls_back() {
        let (store, mid) = store_with_evaluating_marker();
        let res =
            execute_advisory(&store, &TestClock, None, mid, AdvisoryTrigger::Undecidable).unwrap();
        assert!(matches!(res, AdvisoryExecution::Fallback { .. }));
    }

    #[test]
    fn valid_response_is_proposed() {
        let (store, mid) = store_with_evaluating_marker();
        let marker = store.get_marker(mid).unwrap().unwrap();
        // Pre-build a response matching what the executor will request: we
        // cannot know request_id ahead, so the fake runner echoes the
        // payload's request_id back.
        struct EchoRunner;
        impl AdvisoryRunner for EchoRunner {
            fn isolation(&self) -> AdvisoryIsolation {
                AdvisoryIsolation::EnforcedReadOnly
            }
            fn advise(&self, payload: &Value, _d: Duration) -> AdvisoryAttempt {
                let req = &payload["request"];
                AdvisoryAttempt::Responded(serde_json::json!({
                    "request_id": req["request_id"],
                    "marker_id": req["marker_id"],
                    "generation": req["generation"],
                    "term_id": req["term_id"],
                    "decision": "blocked",
                    "reason": "deterministic-looking proposal",
                }))
            }
        }
        let res = execute_advisory(
            &store,
            &TestClock,
            Some(&EchoRunner),
            mid,
            AdvisoryTrigger::Undecidable,
        )
        .unwrap();
        match res {
            AdvisoryExecution::Proposed { response, attempts } => {
                assert_eq!(attempts, 1);
                assert_eq!(response.decision, AdvisoryChoice::Blocked);
                assert_eq!(response.marker_id, marker.marker_id);
            }
            _ => panic!("expected proposal"),
        }
    }

    #[test]
    fn malformed_then_valid_uses_single_retry() {
        let (store, mid) = store_with_evaluating_marker();
        struct FlakyRunner {
            calls: Mutex<u32>,
        }
        impl AdvisoryRunner for FlakyRunner {
            fn isolation(&self) -> AdvisoryIsolation {
                AdvisoryIsolation::EnforcedReadOnly
            }
            fn advise(&self, payload: &Value, _d: Duration) -> AdvisoryAttempt {
                let mut c = self.calls.lock().unwrap();
                *c += 1;
                if *c == 1 {
                    return AdvisoryAttempt::Responded(Value::String("not json".into()));
                }
                let req = &payload["request"];
                AdvisoryAttempt::Responded(serde_json::json!({
                    "request_id": req["request_id"],
                    "marker_id": req["marker_id"],
                    "generation": req["generation"],
                    "term_id": req["term_id"],
                    "decision": "blocked",
                    "reason": "ok",
                }))
            }
        }
        let runner = FlakyRunner {
            calls: Mutex::new(0),
        };
        let res = execute_advisory(
            &store,
            &TestClock,
            Some(&runner),
            mid,
            AdvisoryTrigger::Undecidable,
        )
        .unwrap();
        match res {
            AdvisoryExecution::Proposed { attempts, .. } => assert_eq!(attempts, 2),
            _ => panic!("expected proposal after retry"),
        }
        assert_eq!(*runner.calls.lock().unwrap(), 2);
    }

    #[test]
    fn persistent_failure_falls_back_after_max_attempts() {
        let (store, mid) = store_with_evaluating_marker();
        let runner = FakeRunner::new(
            AdvisoryIsolation::EnforcedReadOnly,
            vec![
                AdvisoryAttempt::Timeout,
                AdvisoryAttempt::Unavailable,
                AdvisoryAttempt::Timeout,
            ],
        );
        let res = execute_advisory(
            &store,
            &TestClock,
            Some(&runner),
            mid,
            AdvisoryTrigger::Undecidable,
        )
        .unwrap();
        match res {
            AdvisoryExecution::Fallback { reason, .. } => {
                assert!(reason.contains("timeout") || reason.contains("unavailable"))
            }
            _ => panic!("expected fallback"),
        }
        assert_eq!(*runner.calls.lock().unwrap(), MAX_ADVISORY_ATTEMPTS as u32);
    }

    #[test]
    fn non_evaluating_marker_rejected() {
        let (store, mid) = store_with_marker(MarkerStatus::Active);
        let err = execute_advisory(&store, &TestClock, None, mid, AdvisoryTrigger::Undecidable)
            .unwrap_err();
        assert_eq!(err.mace_code, Some(ErrorCode::PreconditionFailed));
    }
}
