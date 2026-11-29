//! Transfer state machine (TD section 15). The transfer body never calls an
//! LLM; quiesce freezes inputs, prepare verifies artifacts on the target,
//! commit is a single authoritative transaction, activation confirms.

use crate::ids::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum TransferEvent {
    /// Preconditions met.
    PreconditionsMet,
    /// Safe boundary verified while quiescing.
    BoundaryVerified,
    /// Target preparation verified.
    TargetVerified,
    /// Atomic commit succeeded.
    CommitSucceeded,
    /// Activation confirmed by the new bearer.
    ActivationConfirmed,
    /// Activation outcome uncertain.
    ActivationUncertain,
    /// Pre-commit failure.
    PreCommitFailed,
    /// Post-commit failure or unresolved reconciliation.
    PostCommitFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferReject {
    IllegalTransition {
        from: TransferState,
        event: &'static str,
    },
    TerminalState,
    /// Aborted transfers never extend the term (TD section 15).
    AbortedNoTermExtension,
}

impl std::fmt::Display for TransferReject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TransferReject::IllegalTransition { from, event } => {
                write!(f, "illegal transfer transition from {from:?} on {event}")
            }
            TransferReject::TerminalState => write!(f, "transfer is terminal"),
            TransferReject::AbortedNoTermExtension => {
                write!(f, "aborted transfer must not extend the term")
            }
        }
    }
}

impl std::error::Error for TransferReject {}

use crate::types::TransferState;

/// Applies a transfer event. Returns (next_state, needs_marker_commit):
/// `needs_marker_commit` marks the point where the caller must run the
/// Marker commit_transfer inside the same authoritative transaction.
pub fn apply_transfer(
    state: TransferState,
    event: &TransferEvent,
) -> Result<(TransferState, bool), TransferReject> {
    use TransferState as T;
    if matches!(state, T::Activated | T::Aborted) {
        return Err(TransferReject::TerminalState);
    }
    let (next, commit) = match (&state, event) {
        (T::Requested, TransferEvent::PreconditionsMet) => (T::Quiescing, false),
        (T::Quiescing, TransferEvent::BoundaryVerified) => (T::Frozen, false),
        (T::Frozen, TransferEvent::TargetVerified) => (T::PreparingTarget, false),
        // Prepare completes into Ready; commit is a separate explicit step
        // driven by the authority once Ready is reached.
        (T::PreparingTarget, TransferEvent::TargetVerified) => (T::Ready, false),
        (T::Ready, TransferEvent::CommitSucceeded) => (T::Committed, true),
        (T::Committed, TransferEvent::ActivationConfirmed) => (T::Activated, false),
        (T::Committed, TransferEvent::ActivationUncertain) => (T::ActivationUnknown, false),
        (T::ActivationUnknown, TransferEvent::ActivationConfirmed) => (T::Activated, false),
        (T::ActivationUnknown, TransferEvent::ActivationUncertain) => (T::ActivationUnknown, false),
        (
            T::Requested | T::Quiescing | T::Frozen | T::PreparingTarget | T::Ready,
            TransferEvent::PreCommitFailed,
        ) => (T::Aborted, false),
        (T::Committed | T::Activating | T::ActivationUnknown, TransferEvent::PostCommitFailed) => {
            (T::RecoveryRequired, false)
        }
        _ => {
            return Err(TransferReject::IllegalTransition {
                from: state,
                event: event_name(event),
            });
        }
    };
    Ok((next, commit))
}

fn event_name(event: &TransferEvent) -> &'static str {
    match event {
        TransferEvent::PreconditionsMet => "preconditions_met",
        TransferEvent::BoundaryVerified => "boundary_verified",
        TransferEvent::TargetVerified => "target_verified",
        TransferEvent::CommitSucceeded => "commit_succeeded",
        TransferEvent::ActivationConfirmed => "activation_confirmed",
        TransferEvent::ActivationUncertain => "activation_uncertain",
        TransferEvent::PreCommitFailed => "pre_commit_failed",
        TransferEvent::PostCommitFailed => "post_commit_failed",
    }
}

/// Transfer record held by the authority while `Marker.active_transfer_id`
/// references it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transfer {
    pub transfer_id: TransferId,
    pub marker_id: MarkerId,
    pub from_execution_id: ExecutionId,
    pub to_execution_id: ExecutionId,
    pub state: TransferState,
    /// Frozen artifact references fixed at the Frozen boundary (INV-09:
    /// transfers with unverified required-artifact reachability must not
    /// commit).
    pub artifact_refs: Vec<String>,
    pub created_at: crate::time::Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::TransferState as T;

    #[test]
    fn full_transfer_path() {
        let mut s = T::Requested;
        let path = [
            (TransferEvent::PreconditionsMet, T::Quiescing),
            (TransferEvent::BoundaryVerified, T::Frozen),
            (TransferEvent::TargetVerified, T::PreparingTarget),
            (TransferEvent::TargetVerified, T::Ready),
            (TransferEvent::CommitSucceeded, T::Committed),
        ];
        for (ev, want) in path {
            let (next, _) = apply_transfer(s, &ev).unwrap();
            assert_eq!(next, want);
            s = next;
        }
        let (next, _) = apply_transfer(s, &TransferEvent::ActivationConfirmed).unwrap();
        assert_eq!(next, T::Activated);
    }

    #[test]
    fn pre_commit_failure_aborts_without_term_extension() {
        let (next, _) = apply_transfer(T::Quiescing, &TransferEvent::PreCommitFailed).unwrap();
        assert_eq!(next, T::Aborted);
        assert!(apply_transfer(T::Aborted, &TransferEvent::PreCommitFailed).is_err());
    }

    #[test]
    fn post_commit_failure_requires_recovery() {
        let (next, _) = apply_transfer(T::Committed, &TransferEvent::PostCommitFailed).unwrap();
        assert_eq!(next, T::RecoveryRequired);
    }

    #[test]
    fn activation_unknown_reconciles_to_activated() {
        let (s, _) = apply_transfer(T::Committed, &TransferEvent::ActivationUncertain).unwrap();
        assert_eq!(s, T::ActivationUnknown);
        let (s, _) = apply_transfer(s, &TransferEvent::ActivationConfirmed).unwrap();
        assert_eq!(s, T::Activated);
    }
}
