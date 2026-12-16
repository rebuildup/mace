//! Advisory proposal contract (TD 10, 10.9).
//!
//! The advisory is a structured LLM proposal evaluated during `Evaluating`.
//! It never grants authority: the mandatory policy stays deterministic and
//! every response is strictly validated against the request's correlation
//! IDs, allowed decisions, eligible candidates, registered waits, deadline
//! and current acceptance evidence. Any rejection — malformed/free-form
//! JSON, stale generation/term/request, unregistered candidate or wait,
//! forbidden re-election, missing finish evidence, timeout — falls back to
//! the deterministic rules (F-19/F-20). At most one re-request is allowed.

use crate::governance::finish_verified;
use crate::ids::{ExecutionId, MarkerId, OperationId, TermId};
use crate::time::Timestamp;
use crate::types::{Marker, VerificationResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

/// TD initial experimental value: initial request + at most one re-request.
pub const MAX_ADVISORY_ATTEMPTS: u8 = 2;

/// Machine-checkable triggers that may fire an advisory (TD 10). Free-form
/// "this seems important" input is never a trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdvisoryTrigger {
    /// Consecutive-term cap reached.
    ConsecutiveTermCap,
    /// Consecutive verification failures reached the policy threshold.
    ConsecutiveVerificationFailures,
    /// Trusted (non-free-text) important notification.
    TrustedNotification,
    /// Finish was requested.
    FinishRequest,
    /// The mandatory policy could not decide mechanically.
    Undecidable,
}

/// Advisory decision vocabulary (TD 10). `Blocked` reports that no safe
/// proposal exists; it does not itself close or stop the marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdvisoryChoice {
    Renew,
    Transfer,
    Await,
    Finish,
    Blocked,
}

/// Host-built advisory request. `eligible_candidates` and
/// `registered_wait_refs` are the only selections the advisor may name;
/// the model never invents IDs (TD 10).
#[derive(Debug, Clone)]
pub struct AdvisoryRequest {
    pub request_id: OperationId,
    pub marker_id: MarkerId,
    pub generation: u64,
    pub term_id: TermId,
    pub trigger: AdvisoryTrigger,
    pub allowed_decisions: BTreeSet<AdvisoryChoice>,
    pub eligible_candidates: Vec<ExecutionId>,
    pub registered_wait_refs: BTreeSet<String>,
    /// Evidence refs the advisor may cite in its response.
    pub citable_evidence_refs: BTreeSet<String>,
    /// Hard deadline; a response arriving after this is rejected.
    pub deadline: Timestamp,
}

/// Structured advisory response. `deny_unknown_fields` plus the explicit
/// per-decision field rules implement the strict schema: partial JSON,
/// free text and smuggled fields are all rejected.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdvisoryResponse {
    pub request_id: OperationId,
    pub marker_id: MarkerId,
    pub generation: u64,
    pub term_id: TermId,
    pub decision: AdvisoryChoice,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate: Option<ExecutionId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_ref: Option<String>,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence_refs: Vec<String>,
}

/// Why an advisory response was refused. Every variant maps to the
/// deterministic fallback path; none are retried indefinitely.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdvisoryReject {
    /// Not strict JSON matching the schema (partial JSON, free text,
    /// unknown fields, wrong types).
    Malformed(String),
    /// Echoed correlation IDs do not match the request (old
    /// request/term/generation).
    StaleCorrelation(&'static str),
    /// Response arrived after the request deadline.
    DeadlineExceeded,
    /// Decision is not in `allowed_decisions` for this request.
    DecisionNotAllowed,
    /// `transfer` without a candidate, or a candidate outside
    /// `eligible_candidates` (includes forbidden re-election of the
    /// current owner, which the host excludes from the eligible set).
    CandidateNotEligible,
    /// `candidate`/`wait_ref` present on a decision that cannot use them.
    UnexpectedField(&'static str),
    /// `await` without a `wait_ref`, or a wait outside the registered set.
    WaitNotRegistered,
    /// `finish` without current Pass evidence for every acceptance ref.
    FinishUnverified,
    /// Cited evidence refs outside the request's citable set.
    EvidenceNotCitable,
    /// Empty reason.
    EmptyReason,
}

impl std::fmt::Display for AdvisoryReject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AdvisoryReject::Malformed(e) => write!(f, "malformed advisory response: {e}"),
            AdvisoryReject::StaleCorrelation(field) => {
                write!(f, "stale advisory correlation: {field}")
            }
            AdvisoryReject::DeadlineExceeded => write!(f, "advisory deadline exceeded"),
            AdvisoryReject::DecisionNotAllowed => {
                write!(f, "advisory decision not allowed for this request")
            }
            AdvisoryReject::CandidateNotEligible => {
                write!(f, "advisory candidate not eligible")
            }
            AdvisoryReject::UnexpectedField(field) => {
                write!(f, "advisory field not allowed for decision: {field}")
            }
            AdvisoryReject::WaitNotRegistered => {
                write!(f, "advisory wait_ref not registered")
            }
            AdvisoryReject::FinishUnverified => {
                write!(f, "advisory finish lacks current acceptance evidence")
            }
            AdvisoryReject::EvidenceNotCitable => {
                write!(f, "advisory cites uncitable evidence")
            }
            AdvisoryReject::EmptyReason => write!(f, "advisory reason is empty"),
        }
    }
}

/// Whether the runner can enforce the TD 10.9 isolation requirement.
/// `Unsupported` means advisory must not be used at all — the deterministic
/// rules handle the evaluation instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvisoryIsolation {
    /// Judgement-only session with writes/delegation/permission changes
    /// enforced off.
    EnforcedReadOnly,
    /// Formal fork / independent read-only judgement session.
    IndependentFork,
    /// Isolation cannot be enforced: advisory is unavailable.
    Unsupported,
}

impl AdvisoryIsolation {
    pub fn usable(self) -> bool {
        !matches!(self, AdvisoryIsolation::Unsupported)
    }
}

/// One advisory attempt outcome as seen by the authority.
#[derive(Debug)]
pub enum AdvisoryAttempt {
    /// Runner returned a raw JSON response body.
    Responded(Value),
    /// Runner could not produce a response (session failure, refusal).
    Unavailable,
    /// Runner exceeded the request deadline.
    Timeout,
}

/// Host-side advisory executor boundary (TD 10.9). Implementations run the
/// isolated session (binding fork/read-only mode) and return the model's
/// raw JSON; all validation happens authority-side. Runners are injected —
/// the core never spawns harness processes.
pub trait AdvisoryRunner: Send + Sync {
    fn isolation(&self) -> AdvisoryIsolation;
    /// `payload` is the serialized [`AdvisoryRequest`] plus read-only
    /// context; `deadline` bounds the whole attempt.
    fn advise(&self, payload: &Value, deadline: std::time::Duration) -> AdvisoryAttempt;
}

/// Parses and validates one advisory response against its request.
/// `marker`/`evidence` supply the authoritative state for the finish gate;
/// `now` is the authority clock at receipt time.
pub fn validate_advisory(
    request: &AdvisoryRequest,
    raw: &Value,
    marker: &Marker,
    evidence: &[VerificationResult],
    now: Timestamp,
) -> Result<AdvisoryResponse, AdvisoryReject> {
    let response: AdvisoryResponse = serde_json::from_value(raw.clone())
        .map_err(|e| AdvisoryReject::Malformed(e.to_string()))?;

    if response.request_id != request.request_id {
        return Err(AdvisoryReject::StaleCorrelation("request_id"));
    }
    if response.marker_id != request.marker_id {
        return Err(AdvisoryReject::StaleCorrelation("marker_id"));
    }
    if response.generation != request.generation {
        return Err(AdvisoryReject::StaleCorrelation("generation"));
    }
    if response.term_id != request.term_id {
        return Err(AdvisoryReject::StaleCorrelation("term_id"));
    }
    if now > request.deadline {
        return Err(AdvisoryReject::DeadlineExceeded);
    }
    if !request.allowed_decisions.contains(&response.decision) {
        return Err(AdvisoryReject::DecisionNotAllowed);
    }
    if response.reason.trim().is_empty() {
        return Err(AdvisoryReject::EmptyReason);
    }
    for r in &response.evidence_refs {
        if !request.citable_evidence_refs.contains(r) {
            return Err(AdvisoryReject::EvidenceNotCitable);
        }
    }

    match response.decision {
        AdvisoryChoice::Transfer => {
            let candidate = response
                .candidate
                .ok_or(AdvisoryReject::CandidateNotEligible)?;
            if !request.eligible_candidates.contains(&candidate) {
                return Err(AdvisoryReject::CandidateNotEligible);
            }
            if response.wait_ref.is_some() {
                return Err(AdvisoryReject::UnexpectedField("wait_ref"));
            }
        }
        AdvisoryChoice::Await => {
            if response.candidate.is_some() {
                return Err(AdvisoryReject::UnexpectedField("candidate"));
            }
            let wait_ref = response
                .wait_ref
                .as_ref()
                .ok_or(AdvisoryReject::WaitNotRegistered)?;
            if !request.registered_wait_refs.contains(wait_ref) {
                return Err(AdvisoryReject::WaitNotRegistered);
            }
        }
        AdvisoryChoice::Finish => {
            if response.candidate.is_some() {
                return Err(AdvisoryReject::UnexpectedField("candidate"));
            }
            if response.wait_ref.is_some() {
                return Err(AdvisoryReject::UnexpectedField("wait_ref"));
            }
            if !finish_verified(marker, evidence) {
                return Err(AdvisoryReject::FinishUnverified);
            }
        }
        AdvisoryChoice::Renew | AdvisoryChoice::Blocked => {
            if response.candidate.is_some() {
                return Err(AdvisoryReject::UnexpectedField("candidate"));
            }
            if response.wait_ref.is_some() {
                return Err(AdvisoryReject::UnexpectedField("wait_ref"));
            }
        }
    }

    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::*;
    use crate::types::*;

    fn marker() -> Marker {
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
            status: MarkerStatus::Evaluating,
            current_generation: 3,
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

    fn request(m: &Marker) -> AdvisoryRequest {
        AdvisoryRequest {
            request_id: OperationId::new(),
            marker_id: m.marker_id,
            generation: m.current_generation,
            term_id: m.current_term_id.unwrap(),
            trigger: AdvisoryTrigger::Undecidable,
            allowed_decisions: [
                AdvisoryChoice::Renew,
                AdvisoryChoice::Transfer,
                AdvisoryChoice::Await,
                AdvisoryChoice::Blocked,
            ]
            .into_iter()
            .collect(),
            eligible_candidates: vec![ExecutionId::new(), ExecutionId::new()],
            registered_wait_refs: ["wait:ci".to_string()].into_iter().collect(),
            citable_evidence_refs: ["ev:1".to_string()].into_iter().collect(),
            deadline: Timestamp(1_000),
        }
    }

    fn response(r: &AdvisoryRequest, decision: AdvisoryChoice) -> Value {
        serde_json::json!({
            "request_id": r.request_id,
            "marker_id": r.marker_id,
            "generation": r.generation,
            "term_id": r.term_id,
            "decision": decision,
            "reason": "advisory rationale",
        })
    }

    fn validate(
        r: &AdvisoryRequest,
        raw: Value,
        m: &Marker,
        now: i64,
    ) -> Result<AdvisoryResponse, AdvisoryReject> {
        validate_advisory(r, &raw, m, &[], Timestamp(now))
    }

    #[test]
    fn accepts_valid_renew_and_blocked() {
        let m = marker();
        let r = request(&m);
        assert!(validate(&r, response(&r, AdvisoryChoice::Renew), &m, 500).is_ok());
        assert!(validate(&r, response(&r, AdvisoryChoice::Blocked), &m, 500).is_ok());
    }

    #[test]
    fn rejects_malformed_and_free_form() {
        let m = marker();
        let r = request(&m);
        assert!(matches!(
            validate(&r, Value::String("renew please".into()), &m, 500),
            Err(AdvisoryReject::Malformed(_))
        ));
        let mut partial = response(&r, AdvisoryChoice::Renew);
        partial.as_object_mut().unwrap().remove("reason");
        assert!(matches!(
            validate(&r, partial, &m, 500),
            Err(AdvisoryReject::Malformed(_))
        ));
        let mut extra = response(&r, AdvisoryChoice::Renew);
        extra["confidence"] = Value::from(0.9);
        assert!(matches!(
            validate(&r, extra, &m, 500),
            Err(AdvisoryReject::Malformed(_))
        ));
    }

    #[test]
    fn rejects_stale_correlation_and_deadline() {
        let m = marker();
        let r = request(&m);
        let mut stale = response(&r, AdvisoryChoice::Renew);
        stale["generation"] = Value::from(2);
        assert_eq!(
            validate(&r, stale, &m, 500),
            Err(AdvisoryReject::StaleCorrelation("generation"))
        );
        let mut stale_term = response(&r, AdvisoryChoice::Renew);
        stale_term["term_id"] = serde_json::to_value(TermId::new()).unwrap();
        assert_eq!(
            validate(&r, stale_term.clone(), &m, 500),
            Err(AdvisoryReject::StaleCorrelation("term_id"))
        );
        // Sanity: the same response validates once correlation matches.
        stale_term["term_id"] = serde_json::to_value(r.term_id).unwrap();
        assert!(validate(&r, stale_term, &m, 500).is_ok());
        assert_eq!(
            validate(&r, response(&r, AdvisoryChoice::Renew), &m, 1_001),
            Err(AdvisoryReject::DeadlineExceeded)
        );
    }

    #[test]
    fn rejects_disallowed_decision_and_bad_fields() {
        let m = marker();
        let mut r = request(&m);
        r.allowed_decisions.remove(&AdvisoryChoice::Finish);
        let mut finish = response(&r, AdvisoryChoice::Finish);
        finish["decision"] = Value::from("finish");
        assert_eq!(
            validate(&r, finish, &m, 500),
            Err(AdvisoryReject::DecisionNotAllowed)
        );

        // Renew carrying a candidate is rejected.
        let mut sneaky = response(&r, AdvisoryChoice::Renew);
        sneaky["candidate"] = serde_json::to_value(r.eligible_candidates[0]).unwrap();
        assert_eq!(
            validate(&r, sneaky, &m, 500),
            Err(AdvisoryReject::UnexpectedField("candidate"))
        );

        // Empty reason rejected.
        let mut empty = response(&r, AdvisoryChoice::Renew);
        empty["reason"] = Value::from("   ");
        assert_eq!(
            validate(&r, empty, &m, 500),
            Err(AdvisoryReject::EmptyReason)
        );
    }

    #[test]
    fn transfer_requires_eligible_candidate() {
        let m = marker();
        let r = request(&m);
        let mut t = response(&r, AdvisoryChoice::Transfer);
        t["decision"] = Value::from("transfer");
        // No candidate -> reject.
        assert_eq!(
            validate(&r, t.clone(), &m, 500),
            Err(AdvisoryReject::CandidateNotEligible)
        );
        // Unregistered candidate -> reject (forbidden re-election lands here
        // because the host excludes the current owner from the eligible set).
        t["candidate"] = serde_json::to_value(ExecutionId::new()).unwrap();
        assert_eq!(
            validate(&r, t.clone(), &m, 500),
            Err(AdvisoryReject::CandidateNotEligible)
        );
        // Eligible candidate -> accept.
        t["candidate"] = serde_json::to_value(r.eligible_candidates[0]).unwrap();
        assert!(validate(&r, t, &m, 500).is_ok());
    }

    #[test]
    fn await_requires_registered_wait() {
        let m = marker();
        let r = request(&m);
        let mut a = response(&r, AdvisoryChoice::Await);
        a["decision"] = Value::from("await");
        assert_eq!(
            validate(&r, a.clone(), &m, 500),
            Err(AdvisoryReject::WaitNotRegistered)
        );
        a["wait_ref"] = Value::from("wait:unregistered");
        assert_eq!(
            validate(&r, a.clone(), &m, 500),
            Err(AdvisoryReject::WaitNotRegistered)
        );
        a["wait_ref"] = Value::from("wait:ci");
        assert!(validate(&r, a, &m, 500).is_ok());
    }

    #[test]
    fn finish_requires_current_pass_evidence() {
        let mut m = marker();
        let mut r = request(&m);
        r.allowed_decisions.insert(AdvisoryChoice::Finish);
        let f = {
            let mut v = response(&r, AdvisoryChoice::Renew);
            v["decision"] = Value::from("finish");
            v
        };
        // No evidence -> FinishUnverified.
        assert_eq!(
            validate(&r, f.clone(), &m, 500),
            Err(AdvisoryReject::FinishUnverified)
        );
        // Current Pass evidence for the only acceptance ref -> accept.
        let evidence = vec![VerificationResult {
            evidence_id: EvidenceId::new(),
            marker_id: m.marker_id,
            objective_revision: m.objective_anchor.revision.clone(),
            acceptance_ref: "ac:1".into(),
            artifact_ref: None,
            commit_oid: None,
            verification_run_id: "run-1".into(),
            verifier_id: "verifier-1".into(),
            outcome: VerificationOutcome::Pass,
            summary_ref: "s".into(),
            verified_at: Timestamp(1),
        }];
        assert!(validate_advisory(&r, &f, &m, &evidence, Timestamp(500)).is_ok());
        // Stale revision evidence does not count.
        m.objective_anchor.revision = "rev-2".into();
        assert_eq!(
            validate_advisory(&r, &f, &m, &evidence, Timestamp(500)),
            Err(AdvisoryReject::FinishUnverified)
        );
    }

    #[test]
    fn uncitable_evidence_refs_rejected() {
        let m = marker();
        let r = request(&m);
        let mut v = response(&r, AdvisoryChoice::Renew);
        v["evidence_refs"] = serde_json::json!(["ev:unregistered"]);
        assert_eq!(
            validate(&r, v, &m, 500),
            Err(AdvisoryReject::EvidenceNotCitable)
        );
    }
}
