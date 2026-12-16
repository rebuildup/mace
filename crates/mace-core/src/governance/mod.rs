//! Mandatory governance policy and verification evidence rules (TD 7.7, 9, 10).
//!
//! This module is pure: clocks, identifiers and persistence stay outside.
//! It implements the deterministic evaluation order, finite term/budget
//! limits, candidate selection, and the evidence acceptance rules that the
//! runtime applies inside authoritative transactions.

pub mod advisory;

use crate::ids::*;
use crate::time::Timestamp;
use crate::traits::CapabilityStatus;
use crate::types::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Initial experimental value from TD 9 (not a product default).
pub const DEFAULT_MAX_CONSECUTIVE_VERIFICATION_FAILURES: u32 = 2;

fn default_max_consecutive_failures() -> u32 {
    DEFAULT_MAX_CONSECUTIVE_VERIFICATION_FAILURES
}

/// One pre-registered verifier allowed to produce evidence for an
/// acceptance reference (TD 7.7). Optional artifact/commit constraints pin
/// the exact subject the verifier is registered for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationVerifier {
    pub acceptance_ref: String,
    pub verifier_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_ref: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_oid: Option<String>,
}

/// Verification policy fixed for a marker: the failure threshold and the
/// registered verifier set. Stored per marker; an absent policy means no
/// verifier is registered and all evidence is rejected (fail-closed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationPolicy {
    #[serde(default = "default_max_consecutive_failures")]
    pub max_consecutive_failures: u32,
    #[serde(default)]
    pub verifiers: Vec<VerificationVerifier>,
}

impl Default for VerificationPolicy {
    fn default() -> Self {
        Self {
            max_consecutive_failures: DEFAULT_MAX_CONSECUTIVE_VERIFICATION_FAILURES,
            verifiers: Vec::new(),
        }
    }
}

/// Why evidence was refused before persistence (TD 7.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceReject {
    /// Evidence names a different marker than the one being validated.
    MarkerMismatch,
    /// The marker is already Closed; new evidence is not authoritative.
    MarkerClosed,
    /// Evidence pins an objective revision other than the anchor's current one.
    RevisionMismatch { expected: String, actual: String },
    /// The acceptance reference is not part of the objective anchor.
    UnregisteredAcceptanceRef(String),
    /// No registered verifier matches this acceptance/subject/verifier triple.
    UnregisteredVerifier(String),
    /// The bearer participant reported its own pass.
    SelfReported,
}

impl fmt::Display for EvidenceReject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EvidenceReject::MarkerMismatch => write!(f, "evidence marker mismatch"),
            EvidenceReject::MarkerClosed => write!(f, "marker is closed"),
            EvidenceReject::RevisionMismatch { expected, actual } => {
                write!(
                    f,
                    "stale evidence revision: expected {expected}, got {actual}"
                )
            }
            EvidenceReject::UnregisteredAcceptanceRef(r) => {
                write!(f, "unregistered acceptance ref: {r}")
            }
            EvidenceReject::UnregisteredVerifier(v) => {
                write!(f, "unregistered verifier: {v}")
            }
            EvidenceReject::SelfReported => write!(f, "self-reported verification is not evidence"),
        }
    }
}

impl std::error::Error for EvidenceReject {}

fn verifier_registration_matches(
    reg: &VerificationVerifier,
    evidence: &VerificationResult,
) -> bool {
    if reg.acceptance_ref != evidence.acceptance_ref || reg.verifier_id != evidence.verifier_id {
        return false;
    }
    if let Some(expected) = &reg.artifact_ref {
        if evidence.artifact_ref.as_deref() != Some(expected.as_str()) {
            return false;
        }
    }
    if let Some(expected) = &reg.commit_oid {
        if evidence.commit_oid.as_deref() != Some(expected.as_str()) {
            return false;
        }
    }
    true
}

/// Validates one `VerificationResult` against the marker, its objective
/// anchor, the registered verifier policy and the bearer participant
/// (self-report rejection). Persistence-level uniqueness is enforced by the
/// store; this is the domain acceptance check (TD 7.7).
pub fn validate_evidence(
    marker: &Marker,
    evidence: &VerificationResult,
    policy: &VerificationPolicy,
    bearer_participant_id: Option<&str>,
) -> Result<(), EvidenceReject> {
    if evidence.marker_id != marker.marker_id {
        return Err(EvidenceReject::MarkerMismatch);
    }
    if marker.status.is_terminal() {
        return Err(EvidenceReject::MarkerClosed);
    }
    if evidence.objective_revision != marker.objective_anchor.revision {
        return Err(EvidenceReject::RevisionMismatch {
            expected: marker.objective_anchor.revision.clone(),
            actual: evidence.objective_revision.clone(),
        });
    }
    if !marker
        .objective_anchor
        .acceptance_refs
        .iter()
        .any(|r| r == &evidence.acceptance_ref)
    {
        return Err(EvidenceReject::UnregisteredAcceptanceRef(
            evidence.acceptance_ref.clone(),
        ));
    }
    if evidence.verifier_id.trim().is_empty()
        || !policy
            .verifiers
            .iter()
            .any(|reg| verifier_registration_matches(reg, evidence))
    {
        return Err(EvidenceReject::UnregisteredVerifier(
            evidence.verifier_id.clone(),
        ));
    }
    if bearer_participant_id == Some(evidence.verifier_id.as_str()) {
        return Err(EvidenceReject::SelfReported);
    }
    Ok(())
}

/// Identifies the exact verification scope used for consecutive-failure
/// counting: same acceptance ref, objective revision and subject artifact /
/// commit (TD 7.7 "同じ受入参照・適用対象").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerificationScope<'a> {
    pub acceptance_ref: &'a str,
    pub objective_revision: &'a str,
    pub artifact_ref: Option<&'a str>,
    pub commit_oid: Option<&'a str>,
}

fn evidence_in_scope(e: &VerificationResult, scope: &VerificationScope<'_>) -> bool {
    e.acceptance_ref == scope.acceptance_ref
        && e.objective_revision == scope.objective_revision
        && e.artifact_ref.as_deref() == scope.artifact_ref
        && e.commit_oid.as_deref() == scope.commit_oid
}

fn ordered_evidence<'a>(
    evidence: &'a [VerificationResult],
    scope: &VerificationScope<'_>,
) -> Vec<&'a VerificationResult> {
    let mut rows: Vec<&VerificationResult> = evidence
        .iter()
        .filter(|e| evidence_in_scope(e, scope))
        .collect();
    rows.sort_by_key(|e| (e.verified_at, e.evidence_id));
    rows
}

/// Counts consecutive `Fail` outcomes for one scope across independent valid
/// runs. `Pass` resets the streak; `Error` is unverified and neither counts
/// nor resets (TD 7.7, TD 9 initial value 2).
pub fn consecutive_failures(evidence: &[VerificationResult], scope: &VerificationScope<'_>) -> u32 {
    let mut count = 0u32;
    for e in ordered_evidence(evidence, scope).into_iter().rev() {
        match e.outcome {
            VerificationOutcome::Fail => count = count.saturating_add(1),
            VerificationOutcome::Pass => break,
            VerificationOutcome::Error => continue,
        }
    }
    count
}

/// Highest consecutive-failure count over every evidence scope for the
/// marker's current objective revision.
pub fn max_consecutive_failures(marker: &Marker, evidence: &[VerificationResult]) -> u32 {
    let mut scopes: BTreeMap<(String, Option<String>, Option<String>), ()> = BTreeMap::new();
    for e in evidence {
        if e.marker_id == marker.marker_id
            && e.objective_revision == marker.objective_anchor.revision
        {
            scopes.insert(
                (
                    e.acceptance_ref.clone(),
                    e.artifact_ref.clone(),
                    e.commit_oid.clone(),
                ),
                (),
            );
        }
    }
    scopes
        .into_keys()
        .map(|(acceptance_ref, artifact_ref, commit_oid)| {
            consecutive_failures(
                evidence,
                &VerificationScope {
                    acceptance_ref: &acceptance_ref,
                    objective_revision: &marker.objective_anchor.revision,
                    artifact_ref: artifact_ref.as_deref(),
                    commit_oid: commit_oid.as_deref(),
                },
            )
        })
        .max()
        .unwrap_or(0)
}

/// Latest recorded outcome for one acceptance ref at the marker's current
/// objective revision. `Error` is returned as `Error` (unverified), never
/// coerced to pass.
fn latest_outcome(
    marker: &Marker,
    evidence: &[VerificationResult],
    acceptance_ref: &str,
) -> Option<VerificationOutcome> {
    // Scope-less lookup: the latest evidence for the ref wins regardless
    // of artifact/commit subject; a pass on one artifact cannot mask a
    // newer failure on another.
    let mut rows: Vec<&VerificationResult> = evidence
        .iter()
        .filter(|e| {
            e.marker_id == marker.marker_id
                && e.acceptance_ref == acceptance_ref
                && e.objective_revision == marker.objective_anchor.revision
        })
        .collect();
    rows.sort_by_key(|e| (e.verified_at, e.evidence_id));
    rows.last().map(|e| e.outcome)
}

/// TD 7.7 Finish gate: every mandatory acceptance ref must have current
/// evidence whose latest outcome is `Pass`. Missing refs, `Fail` or `Error`
/// all keep Finish unverified.
pub fn finish_verified(marker: &Marker, evidence: &[VerificationResult]) -> bool {
    marker
        .objective_anchor
        .acceptance_refs
        .iter()
        .all(|r| latest_outcome(marker, evidence, r) == Some(VerificationOutcome::Pass))
}

/// Acceptance refs still lacking current `Pass` evidence (for Awaiting /
/// diagnostics).
pub fn missing_finish_evidence<'a>(
    marker: &'a Marker,
    evidence: &[VerificationResult],
) -> Vec<&'a str> {
    marker
        .objective_anchor
        .acceptance_refs
        .iter()
        .filter(|r| latest_outcome(marker, evidence, r) != Some(VerificationOutcome::Pass))
        .map(String::as_str)
        .collect()
}

// ---------------------------------------------------------------------------
// Mandatory policy evaluation (TD 9-10)
// ---------------------------------------------------------------------------

/// A registered execution candidate considered by deterministic selection.
/// Eligibility booleans are supplied by the caller from capability,
/// permission, environment, budget, term, session-exclusivity and
/// safe-coexistence checks (TD 10.9); core only orders and filters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GovernanceCandidate {
    pub execution_id: ExecutionId,
    pub participant_id: ParticipantId,
    /// Lower values are preferred (configured priority).
    pub priority: u32,
    pub capability: CapabilityStatus,
    /// Machine-checkable condition result for `conditional` capabilities.
    pub condition_met: bool,
    pub permissions_ok: bool,
    pub env_ok: bool,
    pub budget_ok: bool,
    pub term_ok: bool,
    pub session_exclusive_ok: bool,
    pub safe_coexistence_ok: bool,
}

impl GovernanceCandidate {
    fn eligible(&self) -> bool {
        let capability_ok = matches!(self.capability, CapabilityStatus::Verified)
            || (self.capability == CapabilityStatus::Conditional && self.condition_met);
        capability_ok
            && self.permissions_ok
            && self.env_ok
            && self.budget_ok
            && self.term_ok
            && self.session_exclusive_ok
            && self.safe_coexistence_ok
    }
}

/// Snapshot of authoritative state plus the bounded inputs the mandatory
/// policy is allowed to inspect. No LLM output is represented here.
#[derive(Debug, Clone)]
pub struct GovernanceSnapshot {
    pub marker: Marker,
    pub now: Timestamp,
    pub term: Option<Term>,
    /// Anchor time for the marker-wide total budget; `None` means the budget
    /// start is unknown and only term/term-count limits apply.
    pub budget_started_at: Option<Timestamp>,
    pub candidates: Vec<GovernanceCandidate>,
    pub current_participant_id: Option<ParticipantId>,
    pub failed_candidates: BTreeSet<ExecutionId>,
    pub stop_confirmed: bool,
    pub close_confirmed: bool,
    pub finish_requested: bool,
    pub permission_violation: bool,
    pub old_side_effect_unknown: bool,
    pub owner_unusable: bool,
    pub forced_reevaluation: bool,
    /// A verified external wait reference; must also be registered.
    pub verified_wait_ref: Option<String>,
    pub registered_wait_refs: BTreeSet<String>,
    /// Executable unprocessed inputs (deliverable work) count.
    pub executable_inputs: usize,
    /// Caller asserts this is a safe ordinary boundary where renew is allowed.
    pub renew_allowed: bool,
    pub evidence: Vec<VerificationResult>,
    pub verification_policy: VerificationPolicy,
}

/// Deterministic outcome of one mandatory-policy evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GovernanceDecision {
    Stop {
        reason: &'static str,
    },
    Close {
        reason: &'static str,
    },
    Revoke {
        reason: &'static str,
    },
    Block {
        reason: &'static str,
    },
    Reconcile {
        reason: &'static str,
    },
    SelectOwner {
        candidate: ExecutionId,
        reason: &'static str,
    },
    Evaluate {
        reason: &'static str,
    },
    Await {
        wait_ref: String,
        reason: &'static str,
    },
    Deliver {
        reason: &'static str,
    },
    Renew {
        reason: &'static str,
    },
    NoAction {
        reason: &'static str,
    },
}

impl GovernanceDecision {
    pub fn reason(&self) -> &'static str {
        match self {
            GovernanceDecision::Stop { reason }
            | GovernanceDecision::Close { reason }
            | GovernanceDecision::Revoke { reason }
            | GovernanceDecision::Block { reason }
            | GovernanceDecision::Reconcile { reason }
            | GovernanceDecision::SelectOwner { reason, .. }
            | GovernanceDecision::Evaluate { reason }
            | GovernanceDecision::Await { reason, .. }
            | GovernanceDecision::Deliver { reason }
            | GovernanceDecision::Renew { reason }
            | GovernanceDecision::NoAction { reason } => reason,
        }
    }
}

fn valid_wait(snapshot: &GovernanceSnapshot) -> Option<String> {
    snapshot
        .verified_wait_ref
        .as_ref()
        .filter(|r| snapshot.registered_wait_refs.contains(*r))
        .cloned()
}

fn budget_exceeded(snapshot: &GovernanceSnapshot) -> bool {
    let marker = &snapshot.marker;
    if marker.term_seq >= u64::from(marker.term_budget.total_term_budget) {
        return true;
    }
    if let Some(start) = snapshot.budget_started_at {
        if let Some(elapsed) = snapshot.now.elapsed_since(start) {
            if elapsed.as_secs() >= marker.term_budget.total_budget_secs {
                return true;
            }
        }
    }
    false
}

fn hard_deadline_reached(snapshot: &GovernanceSnapshot) -> bool {
    snapshot
        .term
        .as_ref()
        .is_some_and(|t| snapshot.now >= t.hard_deadline)
}

/// TD 9: a passed soft deadline makes the next safe boundary an evaluation
/// point; it does not itself forbid the current owner from acting.
fn soft_deadline_reached(snapshot: &GovernanceSnapshot) -> bool {
    snapshot
        .term
        .as_ref()
        .is_some_and(|t| snapshot.now >= t.soft_deadline)
}

fn at_consecutive_term_cap(snapshot: &GovernanceSnapshot) -> bool {
    snapshot.marker.consecutive_terms >= snapshot.marker.term_budget.max_consecutive_terms
}

/// Renew budget gate shared by the mandatory policy and advisory request
/// construction (the advisor may only be offered decisions the policy
/// could express).
pub fn renew_budget_ok(snapshot: &GovernanceSnapshot) -> bool {
    let marker = &snapshot.marker;
    marker.bearer_execution_id.is_some()
        && !at_consecutive_term_cap(snapshot)
        && marker.term_seq < u64::from(marker.term_budget.total_term_budget)
        && !budget_exceeded(snapshot)
        && !hard_deadline_reached(snapshot)
}

fn can_renew(snapshot: &GovernanceSnapshot) -> bool {
    snapshot.marker.status == MarkerStatus::Active && renew_budget_ok(snapshot)
}

fn verification_threshold_exceeded(snapshot: &GovernanceSnapshot) -> bool {
    max_consecutive_failures(&snapshot.marker, &snapshot.evidence)
        >= snapshot.verification_policy.max_consecutive_failures
}

fn forced_reevaluation(snapshot: &GovernanceSnapshot) -> bool {
    snapshot.forced_reevaluation
        || soft_deadline_reached(snapshot)
        || hard_deadline_reached(snapshot)
        || at_consecutive_term_cap(snapshot)
        || snapshot.marker.term_seq >= u64::from(snapshot.marker.term_budget.total_term_budget)
        || verification_threshold_exceeded(snapshot)
}

/// Eligible candidates in deterministic selection order (TD 10.9):
/// configured priority first, then independence from the current
/// responsible participant, then stable execution-id order. Failed
/// candidates are never repeated; `exclude_current` removes the current
/// owner participant/execution at the consecutive-term cap. Advisory
/// requests present exactly this set as `eligible_candidates`.
pub fn ranked_candidates(snapshot: &GovernanceSnapshot, exclude_current: bool) -> Vec<ExecutionId> {
    let mut rows: Vec<&GovernanceCandidate> = snapshot
        .candidates
        .iter()
        .filter(|c| c.eligible())
        .filter(|c| !snapshot.failed_candidates.contains(&c.execution_id))
        .filter(|c| {
            !(exclude_current
                && (Some(c.participant_id) == snapshot.current_participant_id
                    || Some(c.execution_id) == snapshot.marker.bearer_execution_id))
        })
        .collect();
    rows.sort_by_key(|c| {
        let independent = Some(c.participant_id) != snapshot.current_participant_id;
        (c.priority, !independent, c.execution_id)
    });
    rows.into_iter().map(|c| c.execution_id).collect()
}

fn select_candidate(snapshot: &GovernanceSnapshot, exclude_current: bool) -> Option<ExecutionId> {
    ranked_candidates(snapshot, exclude_current)
        .into_iter()
        .next()
}

/// Evaluates the mandatory policy in the TD 10 order. Pure and
/// deterministic: the same snapshot always yields the same decision, and no
/// advisory/LLM input participates.
pub fn evaluate(snapshot: &GovernanceSnapshot) -> GovernanceDecision {
    let marker = &snapshot.marker;

    // 1. Stop/close confirmed.
    if snapshot.stop_confirmed {
        return GovernanceDecision::Stop {
            reason: "stop_confirmed",
        };
    }
    if snapshot.close_confirmed {
        return GovernanceDecision::Close {
            reason: "close_confirmed",
        };
    }

    // 2. Permission violation / total budget exceeded.
    if snapshot.permission_violation {
        return GovernanceDecision::Revoke {
            reason: "permission_violation",
        };
    }
    if budget_exceeded(snapshot) {
        return GovernanceDecision::Block {
            reason: "total_budget_exceeded",
        };
    }

    // 3. Old side-effect unknown.
    if snapshot.old_side_effect_unknown {
        return GovernanceDecision::Reconcile {
            reason: "old_side_effect_unknown",
        };
    }

    // Finish is verified only by current acceptance evidence (TD 7.7); an
    // unverified finish request becomes Await when a registered wait exists,
    // otherwise it forces reevaluation rather than closing.
    if snapshot.finish_requested {
        if finish_verified(marker, &snapshot.evidence) {
            return GovernanceDecision::Close {
                reason: "finish_verified",
            };
        }
        if let Some(wait_ref) = valid_wait(snapshot) {
            return GovernanceDecision::Await {
                wait_ref,
                reason: "finish_evidence_pending",
            };
        }
        return GovernanceDecision::Evaluate {
            reason: "finish_unverified",
        };
    }

    // 4. Owner unusable -> deterministic selection.
    if snapshot.owner_unusable {
        if let Some(candidate) = select_candidate(snapshot, false) {
            return GovernanceDecision::SelectOwner {
                candidate,
                reason: "owner_unusable",
            };
        }
        if let Some(wait_ref) = valid_wait(snapshot) {
            return GovernanceDecision::Await {
                wait_ref,
                reason: "owner_unusable_no_candidate",
            };
        }
        return GovernanceDecision::Block {
            reason: "owner_unusable_no_candidate",
        };
    }

    // 5. Forced reevaluation condition.
    if marker.status != MarkerStatus::Evaluating && forced_reevaluation(snapshot) {
        return GovernanceDecision::Evaluate {
            reason: "forced_reevaluation",
        };
    }

    // 6. Valid external wait.
    if let Some(wait_ref) = valid_wait(snapshot) {
        return GovernanceDecision::Await {
            wait_ref,
            reason: "verified_external_wait",
        };
    }

    // 7. Executable unprocessed input.
    if snapshot.executable_inputs > 0 {
        return GovernanceDecision::Deliver {
            reason: "executable_input",
        };
    }

    if marker.status == MarkerStatus::Evaluating {
        // Inside Evaluating the mandatory choice is renew / transfer /
        // wait / finish / block (TD 10.9). Renew is only available while the
        // consecutive-term cap has not been reached; at the cap the current
        // owner is excluded from candidacy.
        if renew_budget_ok(snapshot) && snapshot.renew_allowed {
            return GovernanceDecision::Renew {
                reason: "renew_accepted",
            };
        }
        if let Some(candidate) = select_candidate(snapshot, at_consecutive_term_cap(snapshot)) {
            return GovernanceDecision::SelectOwner {
                candidate,
                reason: "reevaluation_selected",
            };
        }
        return GovernanceDecision::Block {
            reason: "no_eligible_candidate",
        };
    }

    // 8. Ordinary boundary with renew allowed.
    if snapshot.renew_allowed && can_renew(snapshot) {
        return GovernanceDecision::Renew {
            reason: "ordinary_boundary",
        };
    }

    // 9. Insufficient basis.
    GovernanceDecision::Evaluate {
        reason: "insufficient_basis",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marker(status: MarkerStatus) -> Marker {
        Marker {
            marker_id: MarkerId::new(),
            objective_anchor: ObjectiveAnchor {
                source_kind: "git".into(),
                source_ref: "repo".into(),
                revision: "rev-1".into(),
                content_digest: format!("sha256:{}", "0".repeat(64)),
                acceptance_refs: vec!["ac:1".into(), "ac:2".into()],
            },
            policy_ref: "policy".into(),
            status,
            current_generation: 1,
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

    fn evidence(
        marker: &Marker,
        acceptance_ref: &str,
        outcome: VerificationOutcome,
    ) -> VerificationResult {
        VerificationResult {
            evidence_id: EvidenceId::new(),
            marker_id: marker.marker_id,
            objective_revision: marker.objective_anchor.revision.clone(),
            acceptance_ref: acceptance_ref.into(),
            artifact_ref: None,
            commit_oid: None,
            verification_run_id: format!("run-{}", EvidenceId::new()),
            verifier_id: "verifier-1".into(),
            outcome,
            summary_ref: "summary".into(),
            verified_at: Timestamp(100),
        }
    }

    fn policy() -> VerificationPolicy {
        VerificationPolicy {
            max_consecutive_failures: 2,
            verifiers: vec![
                VerificationVerifier {
                    acceptance_ref: "ac:1".into(),
                    verifier_id: "verifier-1".into(),
                    artifact_ref: None,
                    commit_oid: None,
                },
                VerificationVerifier {
                    acceptance_ref: "ac:2".into(),
                    verifier_id: "verifier-1".into(),
                    artifact_ref: None,
                    commit_oid: None,
                },
            ],
        }
    }

    #[test]
    fn evidence_accepts_registered_current_revision() {
        let m = marker(MarkerStatus::Active);
        let e = evidence(&m, "ac:1", VerificationOutcome::Pass);
        assert!(validate_evidence(&m, &e, &policy(), Some("participant-x")).is_ok());
    }

    #[test]
    fn evidence_rejects_stale_unregistered_and_self_report() {
        let m = marker(MarkerStatus::Active);
        let mut stale = evidence(&m, "ac:1", VerificationOutcome::Pass);
        stale.objective_revision = "old".into();
        assert!(matches!(
            validate_evidence(&m, &stale, &policy(), None),
            Err(EvidenceReject::RevisionMismatch { .. })
        ));

        let mut unregistered = evidence(&m, "ac:9", VerificationOutcome::Pass);
        unregistered.verifier_id = "verifier-1".into();
        assert!(matches!(
            validate_evidence(&m, &unregistered, &policy(), None),
            Err(EvidenceReject::UnregisteredAcceptanceRef(_))
        ));

        let mut self_report = evidence(&m, "ac:1", VerificationOutcome::Pass);
        self_report.verifier_id = "participant-x".into();
        // Not registered -> unregistered verifier fires before self-report;
        // register the same id to prove the self-report guard itself.
        let mut p = policy();
        p.verifiers.push(VerificationVerifier {
            acceptance_ref: "ac:1".into(),
            verifier_id: "participant-x".into(),
            artifact_ref: None,
            commit_oid: None,
        });
        assert!(matches!(
            validate_evidence(&m, &self_report, &p, Some("participant-x")),
            Err(EvidenceReject::SelfReported)
        ));
    }

    #[test]
    fn finish_requires_current_pass_for_every_ref() {
        let m = marker(MarkerStatus::Evaluating);
        let mut ev = vec![evidence(&m, "ac:1", VerificationOutcome::Pass)];
        assert!(!finish_verified(&m, &ev));
        ev.push(evidence(&m, "ac:2", VerificationOutcome::Pass));
        assert!(finish_verified(&m, &ev));

        let mut fail = evidence(&m, "ac:2", VerificationOutcome::Fail);
        fail.verified_at = Timestamp(200);
        ev.push(fail);
        assert!(!finish_verified(&m, &ev));
    }

    #[test]
    fn consecutive_failures_count_same_scope_only() {
        let m = marker(MarkerStatus::Active);
        let scope = VerificationScope {
            acceptance_ref: "ac:1",
            objective_revision: "rev-1",
            artifact_ref: None,
            commit_oid: None,
        };
        let mut ev = vec![
            evidence(&m, "ac:1", VerificationOutcome::Fail),
            evidence(&m, "ac:1", VerificationOutcome::Error),
            evidence(&m, "ac:1", VerificationOutcome::Fail),
            evidence(&m, "ac:2", VerificationOutcome::Fail),
        ];
        // verified_at ties make ordering evidence-id dependent; force order.
        for (i, e) in ev.iter_mut().enumerate() {
            e.verified_at = Timestamp(100 + i as i64);
        }
        assert_eq!(consecutive_failures(&ev, &scope), 2);
        ev.push(evidence(&m, "ac:1", VerificationOutcome::Pass));
        ev.last_mut().unwrap().verified_at = Timestamp(200);
        assert_eq!(consecutive_failures(&ev, &scope), 0);
    }

    fn candidate(id: ExecutionId, priority: u32) -> GovernanceCandidate {
        GovernanceCandidate {
            execution_id: id,
            participant_id: ParticipantId::new(),
            priority,
            capability: CapabilityStatus::Verified,
            condition_met: false,
            permissions_ok: true,
            env_ok: true,
            budget_ok: true,
            term_ok: true,
            session_exclusive_ok: true,
            safe_coexistence_ok: true,
        }
    }

    fn snapshot(status: MarkerStatus) -> GovernanceSnapshot {
        GovernanceSnapshot {
            marker: marker(status),
            now: Timestamp(1000),
            term: None,
            budget_started_at: Some(Timestamp(0)),
            candidates: vec![],
            current_participant_id: None,
            failed_candidates: BTreeSet::new(),
            stop_confirmed: false,
            close_confirmed: false,
            finish_requested: false,
            permission_violation: false,
            old_side_effect_unknown: false,
            owner_unusable: false,
            forced_reevaluation: false,
            verified_wait_ref: None,
            registered_wait_refs: BTreeSet::new(),
            executable_inputs: 0,
            renew_allowed: false,
            evidence: vec![],
            verification_policy: VerificationPolicy::default(),
        }
    }

    #[test]
    fn evaluation_order_precedence() {
        let mut s = snapshot(MarkerStatus::Active);
        s.stop_confirmed = true;
        s.permission_violation = true;
        assert!(matches!(evaluate(&s), GovernanceDecision::Stop { .. }));

        s.stop_confirmed = false;
        s.permission_violation = true;
        s.old_side_effect_unknown = true;
        assert!(matches!(evaluate(&s), GovernanceDecision::Revoke { .. }));

        s.permission_violation = false;
        s.old_side_effect_unknown = true;
        assert!(matches!(evaluate(&s), GovernanceDecision::Reconcile { .. }));
    }

    #[test]
    fn soft_deadline_forces_reevaluation_at_next_boundary() {
        let mut s = snapshot(MarkerStatus::Active);
        s.renew_allowed = true;
        s.term = Some(Term {
            term_id: TermId::new(),
            marker_id: s.marker.marker_id,
            term_seq: 1,
            bearer_execution_id: s.marker.bearer_execution_id.unwrap(),
            generation: 1,
            started_at: Timestamp(0),
            soft_deadline: Timestamp(500),
            hard_deadline: Timestamp(900),
            budget: s.marker.term_budget,
        });
        // Before the soft deadline an ordinary boundary may renew.
        s.now = Timestamp(400);
        assert!(matches!(evaluate(&s), GovernanceDecision::Renew { .. }));
        // Past soft (still before hard) the boundary becomes an evaluation.
        s.now = Timestamp(600);
        assert!(matches!(evaluate(&s), GovernanceDecision::Evaluate { .. }));
        // Past hard the same forced evaluation applies and renew is denied
        // even inside Evaluating.
        s.marker.status = MarkerStatus::Evaluating;
        s.now = Timestamp(1000);
        assert!(matches!(
            evaluate(&s),
            GovernanceDecision::SelectOwner { .. } | GovernanceDecision::Block { .. }
        ));
    }

    #[test]
    fn finish_unverified_waits_or_evaluates_never_closes() {
        let mut s = snapshot(MarkerStatus::Evaluating);
        s.finish_requested = true;
        assert!(matches!(evaluate(&s), GovernanceDecision::Evaluate { .. }));

        s.verified_wait_ref = Some("wait:ci".into());
        s.registered_wait_refs.insert("wait:ci".into());
        assert!(matches!(
            evaluate(&s),
            GovernanceDecision::Await { wait_ref, .. } if wait_ref == "wait:ci"
        ));

        s.evidence = vec![
            evidence(&s.marker, "ac:1", VerificationOutcome::Pass),
            evidence(&s.marker, "ac:2", VerificationOutcome::Pass),
        ];
        assert!(matches!(
            evaluate(&s),
            GovernanceDecision::Close {
                reason: "finish_verified"
            }
        ));
    }

    #[test]
    fn consecutive_term_cap_excludes_current_owner() {
        let mut s = snapshot(MarkerStatus::Evaluating);
        s.marker.consecutive_terms = s.marker.term_budget.max_consecutive_terms;
        s.current_participant_id = Some(ParticipantId::new());
        let bearer = s.marker.bearer_execution_id.unwrap();
        let mut current = candidate(ExecutionId::new(), 1);
        current.participant_id = s.current_participant_id.unwrap();
        current.execution_id = bearer;
        let other = candidate(ExecutionId::new(), 5);
        s.candidates = vec![current, other];
        match evaluate(&s) {
            GovernanceDecision::SelectOwner { candidate, .. } => {
                assert_eq!(candidate, s.candidates[1].execution_id)
            }
            other => panic!("expected owner selection, got {other:?}"),
        }
    }

    #[test]
    fn deterministic_selection_prefers_priority_then_independence_then_id() {
        let mut s = snapshot(MarkerStatus::Evaluating);
        let current_pid = ParticipantId::new();
        s.current_participant_id = Some(current_pid);
        let mut dependent = candidate(ExecutionId::new(), 1);
        dependent.participant_id = current_pid;
        let independent_low = candidate(ExecutionId::new(), 1);
        let independent_high = candidate(ExecutionId::new(), 1);
        // Force stable id order by picking the smaller execution id first.
        let (a, b) = if independent_low.execution_id < independent_high.execution_id {
            (independent_low, independent_high)
        } else {
            (independent_high, independent_low)
        };
        let expected = a.execution_id;
        s.candidates = vec![b, dependent, a];
        match evaluate(&s) {
            GovernanceDecision::SelectOwner { candidate, .. } => {
                // Same priority: the independent candidate beats the dependent
                // one, and the stable smaller execution id wins between the
                // independent candidates.
                assert_eq!(candidate, expected)
            }
            other => panic!("expected owner selection, got {other:?}"),
        }
    }
}
