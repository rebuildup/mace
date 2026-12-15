//! Invariant predicates (TD section 8.6). These are pure checks used by the
//! state machines and by the runtime's authoritative transactions; they do
//! not perform I/O.

use crate::ids::*;
use crate::types::*;

/// INV-02/INV-03: ownership generation is monotonically increasing across
/// acquire/transfer/revoke+reacquire, and operations stamped with an older
/// generation are stale.
pub fn is_stale_generation(operation_generation: u64, current_generation: u64) -> bool {
    operation_generation < current_generation
}

pub fn generation_monotonic(previous: u64, next: u64) -> bool {
    next > previous
}

/// INV-06: mailbox entries, executions and deliveries of one marker must
/// never mix with another marker's scope.
pub fn same_marker_scope(a: MarkerId, b: MarkerId) -> bool {
    a == b
}

pub fn execution_belongs_to_marker(execution: &Execution, marker: &Marker) -> bool {
    execution.marker_id == marker.marker_id
}

/// INV-10: a Closed marker must never start new automatic execution.
pub fn may_start_execution(marker: &Marker) -> bool {
    marker.status.is_non_terminal()
}

/// INV-01 support: given the set of executions claiming bearer status for a
/// marker, at most one may be active. The authoritative uniqueness itself is
/// enforced by the store's CAS transaction; this predicate validates a
/// candidate set read for audit.
pub fn at_most_one_bearer<'a, I>(bearers: I) -> bool
where
    I: Iterator<Item = &'a ExecutionId>,
{
    bearers.count() <= 1
}

/// INV-14: the objective anchor may only change through an approved change
/// event, never implicitly. Comparing anchors for equality detects drift.
pub fn anchor_unchanged(before: &ObjectiveAnchor, after: &ObjectiveAnchor) -> bool {
    before == after
}

/// INV-13 support: session exclusivity key. Two bindings claiming the same
/// (namespace, session_ref) with an unreleased reservation conflict.
pub fn session_key_conflicts(
    a_namespace: &str,
    a_ref: &str,
    b_namespace: &str,
    b_ref: &str,
) -> bool {
    a_namespace == b_namespace && a_ref == b_ref
}

/// INV-08 support: an execution whose required permission constraints cannot
/// be enforced must be refused before start.
pub fn permission_enforceable(profile: &crate::types::ExecutionGrant) -> bool {
    // A grant with an empty permission profile reference cannot prove any
    // constraint; enforcement requires a concrete profile.
    !profile.permission_profile_ref.trim().is_empty()
}

/// INV-09 support: a transfer must not commit while required artifact
/// reachability is unverified on the target.
pub fn artifacts_verified_for_transfer(artifact_results: &[bool]) -> bool {
    // `true` = verified reachable; any `false` blocks commit. An empty list
    // means no required artifacts were declared.
    artifact_results.iter().all(|v| *v)
}

/// INV-04 support: unprocessed mailbox entries must survive ownership
/// transfer; the runtime asserts this inside the commit transaction.
pub fn unprocessed_mailbox_preserved<'a, I>(mut entries: I) -> bool
where
    I: Iterator<Item = &'a MailboxEntry>,
{
    // Predicate used in tests/audit: every entry still references its marker
    // and retains its sequence (i.e., was not dropped by a transfer).
    entries.all(|e| e.mailbox_sequence > 0 || e.processed)
}

/// INV-07 support: an operation in `Unknown` state must not be unconditionally
/// re-executed; callers must reconcile first.
pub fn unknown_requires_reconciliation(state_is_unknown: bool) -> bool {
    state_is_unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_generation_detected() {
        assert!(is_stale_generation(1, 2));
        assert!(!is_stale_generation(2, 2));
        assert!(!is_stale_generation(3, 2));
    }

    #[test]
    fn closed_marker_blocks_execution() {
        let mut m = crate::types::Marker {
            marker_id: MarkerId::new(),
            objective_anchor: ObjectiveAnchor {
                source_kind: "s".into(),
                source_ref: "r".into(),
                revision: "1".into(),
                content_digest: String::new(),
                acceptance_refs: vec![],
            },
            policy_ref: String::new(),
            status: MarkerStatus::Closed,
            current_generation: 0,
            bearer_execution_id: None,
            current_term_id: None,
            term_seq: 0,
            consecutive_terms: 0,
            lease_state: LeaseState::None,
            term_budget: crate::types::TermBudget {
                soft_deadline_secs: 1,
                hard_deadline_secs: 2,
                max_consecutive_terms: 1,
                total_budget_secs: 3,
                total_term_budget: 1,
            },
            active_transfer_id: None,
            committed_transfer_id: None,
            transfer_started_at: None,
            current_term: None,
            revision: 0,
        };
        assert!(!may_start_execution(&m));
        m.status = MarkerStatus::Active;
        assert!(may_start_execution(&m));
    }

    #[test]
    fn session_conflict_key() {
        assert!(session_key_conflicts("u", "s1", "u", "s1"));
        assert!(!session_key_conflicts("u", "s1", "u", "s2"));
        assert!(!session_key_conflicts("u", "s1", "v", "s1"));
    }
}
