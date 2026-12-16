//! M1-01 contract tests (issue #9): table-driven transition matrices for the
//! public domain state machines, ownership/invariant predicates, and boundary
//! trait fixtures. Core stays pure: no I/O, clocks and IDs enter only through
//! the boundary traits (TD sections 3-4, 7-10, 15, 20).

use mace_core::delivery::{DeliveryEvent, DeliveryReject, apply_delivery};
use mace_core::execution::{ExecutionEvent, ExecutionReject};
use mace_core::ids::*;
use mace_core::invariant::*;
use mace_core::marker::{MarkerEvent, MarkerReject};
use mace_core::time::{MonoMillis, Timestamp};
use mace_core::traits::{
    AuthorityStore, CapabilityProfile, CapabilityStatus, Clock, HostTransport, IdGenerator,
    NativeBinding, StoreError, TransitionRecord, TransportError,
};
use mace_core::transfer::{TransferEvent, TransferReject, apply_transfer};
use mace_core::types::*;
use std::collections::{BTreeMap, VecDeque};

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

fn marker_fixture(status: MarkerStatus) -> Marker {
    Marker {
        marker_id: MarkerId::new(),
        objective_anchor: ObjectiveAnchor {
            source_kind: "git".into(),
            source_ref: "repo".into(),
            revision: "abc".into(),
            content_digest: format!("sha256:{}", "0".repeat(64)),
            acceptance_refs: vec![],
        },
        policy_ref: "policy".into(),
        status,
        current_generation: if status == MarkerStatus::Unowned {
            0
        } else {
            1
        },
        bearer_execution_id: if status == MarkerStatus::Unowned {
            None
        } else {
            Some(ExecutionId::new())
        },
        current_term_id: None,
        term_seq: 0,
        consecutive_terms: if status == MarkerStatus::Unowned {
            0
        } else {
            1
        },
        lease_state: LeaseState::None,
        term_budget: TermBudget {
            soft_deadline_secs: 600,
            hard_deadline_secs: 1800,
            max_consecutive_terms: 3,
            total_budget_secs: 7200,
            total_term_budget: 12,
        },
        active_transfer_id: if status == MarkerStatus::Transferring {
            Some(TransferId::new())
        } else {
            None
        },
        committed_transfer_id: None,
        transfer_started_at: None,
        current_term: None,
        revision: 0,
    }
}

fn execution_fixture(state: ExecutionState) -> Execution {
    Execution {
        execution_id: ExecutionId::new(),
        marker_id: MarkerId::new(),
        participant_id: ParticipantId::new(),
        target_id: TargetId::new(),
        native_ref: None,
        native_invocation_ref: None,
        initiated_generation: 1,
        state,
        connectivity: ConnectivityState::Connected,
        current_grant_id: None,
        last_observed_at: None,
    }
}

fn term_ids() -> impl FnMut() -> TermId {
    move || TermId::new()
}

// ---------------------------------------------------------------------------
// Delivery matrix (TD 8.5)
// ---------------------------------------------------------------------------

const DELIVERY_STATES: [DeliveryState; 7] = [
    DeliveryState::Pending,
    DeliveryState::Dispatching,
    DeliveryState::HostAccepted,
    DeliveryState::Delivered,
    DeliveryState::Consumed,
    DeliveryState::Failed,
    DeliveryState::Unknown,
];

fn delivery_events() -> Vec<DeliveryEvent> {
    vec![
        DeliveryEvent::DispatchPersisted,
        DeliveryEvent::HostDurableReceipt,
        DeliveryEvent::NativeAccepted,
        DeliveryEvent::NativeRejected,
        DeliveryEvent::OutcomeUncertain,
        DeliveryEvent::ConnectionLost,
        DeliveryEvent::Reconciled {
            state: DeliveryState::Delivered,
        },
        DeliveryEvent::RetryPermitted,
        DeliveryEvent::CompletionObserved,
    ]
}

fn legal_delivery() -> Vec<(DeliveryState, DeliveryEvent, DeliveryState)> {
    let mut rows = vec![
        (
            DeliveryState::Pending,
            DeliveryEvent::DispatchPersisted,
            DeliveryState::Dispatching,
        ),
        (
            DeliveryState::Dispatching,
            DeliveryEvent::HostDurableReceipt,
            DeliveryState::HostAccepted,
        ),
        (
            DeliveryState::HostAccepted,
            DeliveryEvent::NativeAccepted,
            DeliveryState::Delivered,
        ),
        (
            DeliveryState::HostAccepted,
            DeliveryEvent::NativeRejected,
            DeliveryState::Failed,
        ),
        (
            DeliveryState::HostAccepted,
            DeliveryEvent::OutcomeUncertain,
            DeliveryState::Unknown,
        ),
        (
            DeliveryState::Dispatching,
            DeliveryEvent::ConnectionLost,
            DeliveryState::Unknown,
        ),
        (
            DeliveryState::HostAccepted,
            DeliveryEvent::ConnectionLost,
            DeliveryState::Unknown,
        ),
        (
            DeliveryState::Failed,
            DeliveryEvent::RetryPermitted,
            DeliveryState::Pending,
        ),
        (
            DeliveryState::Delivered,
            DeliveryEvent::CompletionObserved,
            DeliveryState::Consumed,
        ),
    ];
    // Reconciliation may resolve Unknown to any verified non-Unknown state.
    for target in DELIVERY_STATES {
        if target != DeliveryState::Unknown {
            rows.push((
                DeliveryState::Unknown,
                DeliveryEvent::Reconciled { state: target },
                target,
            ));
        }
    }
    rows
}

#[test]
fn delivery_matrix_covers_every_state_event_pair() {
    let legal = legal_delivery();
    for state in DELIVERY_STATES {
        for event in delivery_events() {
            let expected = legal
                .iter()
                .find(|(s, e, _)| *s == state && *e == event)
                .map(|(_, _, next)| *next);
            match (state, &event, expected) {
                (_, _, Some(next)) => {
                    assert_eq!(
                        apply_delivery(state, &event),
                        Ok(next),
                        "{state:?} + {event:?} must reach {next:?}"
                    );
                }
                (DeliveryState::Consumed, _, None) => {
                    assert_eq!(
                        apply_delivery(state, &event),
                        Err(DeliveryReject::TerminalState),
                        "Consumed is terminal for {event:?}"
                    );
                }
                (_, _, None) => {
                    assert!(
                        apply_delivery(state, &event).is_err(),
                        "{state:?} + {event:?} must be rejected"
                    );
                }
            }
        }
    }
}

#[test]
fn delivery_reconciliation_never_targets_unknown() {
    assert!(matches!(
        apply_delivery(
            DeliveryState::Unknown,
            &DeliveryEvent::Reconciled {
                state: DeliveryState::Unknown
            }
        ),
        Err(DeliveryReject::IllegalTransition { .. })
    ));
}

// ---------------------------------------------------------------------------
// Execution matrix (TD 8.3)
// ---------------------------------------------------------------------------

const EXECUTION_STATES: [ExecutionState; 9] = [
    ExecutionState::Preparing,
    ExecutionState::Starting,
    ExecutionState::Running,
    ExecutionState::Idle,
    ExecutionState::Cancelling,
    ExecutionState::Completed,
    ExecutionState::Failed,
    ExecutionState::Cancelled,
    ExecutionState::Unknown,
];

fn execution_events() -> Vec<ExecutionEvent> {
    vec![
        ExecutionEvent::StartAccepted,
        ExecutionEvent::StartRejected,
        ExecutionEvent::NativeStartObserved,
        ExecutionEvent::StartUncertain,
        ExecutionEvent::SafeIdle,
        ExecutionEvent::ContinuationAccepted,
        ExecutionEvent::CancelRequested,
        ExecutionEvent::Completed,
        ExecutionEvent::Failed,
        ExecutionEvent::CancelConfirmed,
        ExecutionEvent::StateUnknown,
        ExecutionEvent::AuthoritativeObservation {
            state: ExecutionState::Running,
        },
    ]
}

fn legal_execution() -> Vec<(ExecutionState, ExecutionEvent, ExecutionState)> {
    let mut rows = vec![
        (
            ExecutionState::Preparing,
            ExecutionEvent::StartAccepted,
            ExecutionState::Starting,
        ),
        (
            ExecutionState::Preparing,
            ExecutionEvent::StartRejected,
            ExecutionState::Failed,
        ),
        (
            ExecutionState::Starting,
            ExecutionEvent::NativeStartObserved,
            ExecutionState::Running,
        ),
        (
            ExecutionState::Starting,
            ExecutionEvent::StartUncertain,
            ExecutionState::Unknown,
        ),
        (
            ExecutionState::Running,
            ExecutionEvent::SafeIdle,
            ExecutionState::Idle,
        ),
        (
            ExecutionState::Idle,
            ExecutionEvent::ContinuationAccepted,
            ExecutionState::Running,
        ),
        (
            ExecutionState::Running,
            ExecutionEvent::CancelRequested,
            ExecutionState::Cancelling,
        ),
        (
            ExecutionState::Idle,
            ExecutionEvent::CancelRequested,
            ExecutionState::Cancelling,
        ),
        (
            ExecutionState::Running,
            ExecutionEvent::Completed,
            ExecutionState::Completed,
        ),
        (
            ExecutionState::Idle,
            ExecutionEvent::Completed,
            ExecutionState::Completed,
        ),
        (
            ExecutionState::Running,
            ExecutionEvent::Failed,
            ExecutionState::Failed,
        ),
        (
            ExecutionState::Idle,
            ExecutionEvent::Failed,
            ExecutionState::Failed,
        ),
        (
            ExecutionState::Cancelling,
            ExecutionEvent::CancelConfirmed,
            ExecutionState::Cancelled,
        ),
    ];
    for from in [
        ExecutionState::Preparing,
        ExecutionState::Starting,
        ExecutionState::Running,
        ExecutionState::Idle,
        ExecutionState::Cancelling,
        ExecutionState::Unknown,
    ] {
        rows.push((from, ExecutionEvent::StateUnknown, ExecutionState::Unknown));
    }
    rows.push((
        ExecutionState::Unknown,
        ExecutionEvent::AuthoritativeObservation {
            state: ExecutionState::Running,
        },
        ExecutionState::Running,
    ));
    rows
}

#[test]
fn execution_matrix_covers_every_state_event_pair() {
    let legal = legal_execution();
    for state in EXECUTION_STATES {
        for event in execution_events() {
            let expected = legal
                .iter()
                .find(|(s, e, _)| *s == state && *e == event)
                .map(|(_, _, next)| *next);
            let mut exec = execution_fixture(state);
            match expected {
                Some(next) => {
                    exec.apply(event.clone()).unwrap();
                    assert_eq!(exec.state, next, "{state:?} + {event:?}");
                }
                None => {
                    assert!(
                        exec.apply(event.clone()).is_err(),
                        "{state:?} + {event:?} must be rejected"
                    );
                }
            }
        }
    }
}

#[test]
fn execution_terminal_states_reject_every_event() {
    for state in [
        ExecutionState::Completed,
        ExecutionState::Failed,
        ExecutionState::Cancelled,
    ] {
        for event in execution_events() {
            let mut exec = execution_fixture(state);
            assert_eq!(
                exec.apply(event),
                Err(ExecutionReject::TerminalState),
                "{state:?} must stay terminal"
            );
        }
    }
}

#[test]
fn execution_unknown_never_restarts_unconditionally() {
    let mut exec = execution_fixture(ExecutionState::Unknown);
    assert!(matches!(
        exec.apply(ExecutionEvent::StartAccepted),
        Err(ExecutionReject::IllegalTransition { .. })
    ));
    assert_eq!(
        exec.apply(ExecutionEvent::AuthoritativeObservation {
            state: ExecutionState::Starting
        }),
        Err(ExecutionReject::UnknownRestartForbidden)
    );
    // Terminal observations are still authoritative resolutions.
    exec.apply(ExecutionEvent::AuthoritativeObservation {
        state: ExecutionState::Completed,
    })
    .unwrap();
    assert_eq!(exec.state, ExecutionState::Completed);
}

// ---------------------------------------------------------------------------
// Transfer matrix (TD 15)
// ---------------------------------------------------------------------------

const TRANSFER_STATES: [TransferState; 11] = [
    TransferState::Requested,
    TransferState::Quiescing,
    TransferState::Frozen,
    TransferState::PreparingTarget,
    TransferState::Ready,
    TransferState::Committed,
    TransferState::Activating,
    TransferState::Activated,
    TransferState::ActivationUnknown,
    TransferState::Aborted,
    TransferState::RecoveryRequired,
];

fn transfer_events() -> Vec<TransferEvent> {
    vec![
        TransferEvent::PreconditionsMet,
        TransferEvent::BoundaryVerified,
        TransferEvent::TargetVerified,
        TransferEvent::CommitSucceeded,
        TransferEvent::ActivationConfirmed,
        TransferEvent::ActivationUncertain,
        TransferEvent::PreCommitFailed,
        TransferEvent::PostCommitFailed,
    ]
}

fn legal_transfer() -> Vec<(TransferState, TransferEvent, TransferState)> {
    vec![
        (
            TransferState::Requested,
            TransferEvent::PreconditionsMet,
            TransferState::Quiescing,
        ),
        (
            TransferState::Quiescing,
            TransferEvent::BoundaryVerified,
            TransferState::Frozen,
        ),
        (
            TransferState::Frozen,
            TransferEvent::TargetVerified,
            TransferState::PreparingTarget,
        ),
        (
            TransferState::PreparingTarget,
            TransferEvent::TargetVerified,
            TransferState::Ready,
        ),
        (
            TransferState::Ready,
            TransferEvent::CommitSucceeded,
            TransferState::Committed,
        ),
        (
            TransferState::Committed,
            TransferEvent::ActivationConfirmed,
            TransferState::Activated,
        ),
        (
            TransferState::Committed,
            TransferEvent::ActivationUncertain,
            TransferState::ActivationUnknown,
        ),
        (
            TransferState::ActivationUnknown,
            TransferEvent::ActivationConfirmed,
            TransferState::Activated,
        ),
        (
            TransferState::ActivationUnknown,
            TransferEvent::ActivationUncertain,
            TransferState::ActivationUnknown,
        ),
    ]
    .into_iter()
    .chain(
        [
            TransferState::Requested,
            TransferState::Quiescing,
            TransferState::Frozen,
            TransferState::PreparingTarget,
            TransferState::Ready,
        ]
        .into_iter()
        .map(|s| (s, TransferEvent::PreCommitFailed, TransferState::Aborted)),
    )
    .chain(
        [
            TransferState::Committed,
            TransferState::Activating,
            TransferState::ActivationUnknown,
        ]
        .into_iter()
        .map(|s| {
            (
                s,
                TransferEvent::PostCommitFailed,
                TransferState::RecoveryRequired,
            )
        }),
    )
    .collect()
}

#[test]
fn transfer_matrix_covers_every_state_event_pair() {
    let legal = legal_transfer();
    for state in TRANSFER_STATES {
        for event in transfer_events() {
            let expected = legal
                .iter()
                .find(|(s, e, _)| *s == state && *e == event)
                .map(|(_, _, next)| *next);
            match expected {
                Some(next) => {
                    let (actual, _) = apply_transfer(state, &event).unwrap();
                    assert_eq!(actual, next, "{state:?} + {event:?}");
                }
                None if matches!(state, TransferState::Activated | TransferState::Aborted) => {
                    assert_eq!(
                        apply_transfer(state, &event),
                        Err(TransferReject::TerminalState),
                        "{state:?} is terminal for {event:?}"
                    );
                }
                None => {
                    assert!(
                        apply_transfer(state, &event).is_err(),
                        "{state:?} + {event:?} must be rejected"
                    );
                }
            }
        }
    }
}

#[test]
fn transfer_commit_is_the_only_marker_commit_point() {
    let (state, needs_commit) =
        apply_transfer(TransferState::Ready, &TransferEvent::CommitSucceeded).unwrap();
    assert_eq!(state, TransferState::Committed);
    assert!(needs_commit, "commit must flag the marker commit step");
    for event in transfer_events() {
        if event == TransferEvent::CommitSucceeded {
            continue;
        }
        let (_, flag) =
            apply_transfer(TransferState::Ready, &event).unwrap_or((TransferState::Ready, false));
        assert!(!flag, "{event:?} must not request a marker commit");
    }
}

// ---------------------------------------------------------------------------
// Marker matrix (TD 8.2, 9.4, 15)
// ---------------------------------------------------------------------------

const MARKER_STATUSES: [MarkerStatus; 7] = [
    MarkerStatus::Unowned,
    MarkerStatus::Active,
    MarkerStatus::Awaiting,
    MarkerStatus::Evaluating,
    MarkerStatus::Transferring,
    MarkerStatus::Blocked,
    MarkerStatus::Closed,
];

fn marker_event_bearer(bearer: ExecutionId) -> MarkerEvent {
    MarkerEvent::OwnershipAcquired {
        bearer_execution_id: bearer,
    }
}

fn marker_event_transfer(transfer: TransferId, candidate: ExecutionId) -> MarkerEvent {
    MarkerEvent::TransferSelected {
        transfer_id: transfer,
        candidate,
    }
}

/// (from, event, expected status). Events that need fresh IDs are built by
/// the caller through `event_fn` so the table stays data-driven.
fn legal_marker_rows() -> Vec<(MarkerStatus, MarkerEvent, MarkerStatus)> {
    let bearer = ExecutionId::new();
    let candidate = ExecutionId::new();
    let transfer = TransferId::new();
    let term = TermId::new();
    let mut rows = vec![
        (
            MarkerStatus::Unowned,
            marker_event_bearer(bearer),
            MarkerStatus::Active,
        ),
        (
            MarkerStatus::Unowned,
            MarkerEvent::NoEligibleCandidate,
            MarkerStatus::Blocked,
        ),
        (
            MarkerStatus::Active,
            MarkerEvent::OrdinaryBoundary {
                renew_allowed: true,
            },
            MarkerStatus::Active,
        ),
        (
            MarkerStatus::Active,
            MarkerEvent::VerifiedExternalWait,
            MarkerStatus::Awaiting,
        ),
        (
            MarkerStatus::Active,
            MarkerEvent::ReevaluationRequired,
            MarkerStatus::Evaluating,
        ),
        (
            MarkerStatus::Awaiting,
            MarkerEvent::ReevaluationRequired,
            MarkerStatus::Evaluating,
        ),
        (
            MarkerStatus::Awaiting,
            MarkerEvent::EligibleWake,
            MarkerStatus::Active,
        ),
        (
            MarkerStatus::Evaluating,
            MarkerEvent::RenewAccepted { term_id: term },
            MarkerStatus::Active,
        ),
        (
            MarkerStatus::Evaluating,
            marker_event_transfer(transfer, candidate),
            MarkerStatus::Transferring,
        ),
        (
            MarkerStatus::Evaluating,
            MarkerEvent::WaitAccepted,
            MarkerStatus::Awaiting,
        ),
        (
            MarkerStatus::Evaluating,
            MarkerEvent::FinishVerified,
            MarkerStatus::Closed,
        ),
        (
            MarkerStatus::Transferring,
            MarkerEvent::ActivationConfirmed,
            MarkerStatus::Active,
        ),
        (
            MarkerStatus::Transferring,
            MarkerEvent::PreCommitFailure,
            MarkerStatus::Evaluating,
        ),
        (
            MarkerStatus::Transferring,
            MarkerEvent::ActivationFailedOrUnknown,
            MarkerStatus::Evaluating,
        ),
        (
            MarkerStatus::Blocked,
            MarkerEvent::ConditionResolved,
            MarkerStatus::Evaluating,
        ),
    ];
    // NoSafeTransition and AuthorizedClosure apply to every non-terminal
    // status (TD 8.2 catch-all rows).
    for status in MARKER_STATUSES {
        if status.is_non_terminal() {
            rows.push((status, MarkerEvent::NoSafeTransition, MarkerStatus::Blocked));
            rows.push((status, MarkerEvent::AuthorizedClosure, MarkerStatus::Closed));
        }
    }
    rows
}

fn illegal_marker_rows() -> Vec<(MarkerStatus, MarkerEvent)> {
    let bearer = ExecutionId::new();
    vec![
        (
            MarkerStatus::Active,
            MarkerEvent::OrdinaryBoundary {
                renew_allowed: false,
            },
        ),
        (MarkerStatus::Active, MarkerEvent::EligibleWake),
        (MarkerStatus::Active, MarkerEvent::FinishVerified),
        (MarkerStatus::Active, marker_event_bearer(bearer)),
        (
            MarkerStatus::Unowned,
            MarkerEvent::OrdinaryBoundary {
                renew_allowed: true,
            },
        ),
        (MarkerStatus::Unowned, MarkerEvent::EligibleWake),
        (MarkerStatus::Awaiting, marker_event_bearer(bearer)),
        (MarkerStatus::Awaiting, MarkerEvent::FinishVerified),
        (MarkerStatus::Evaluating, marker_event_bearer(bearer)),
        (
            MarkerStatus::Evaluating,
            MarkerEvent::OrdinaryBoundary {
                renew_allowed: true,
            },
        ),
        (MarkerStatus::Evaluating, MarkerEvent::EligibleWake),
        (MarkerStatus::Transferring, MarkerEvent::FinishVerified),
        (MarkerStatus::Transferring, MarkerEvent::EligibleWake),
        (MarkerStatus::Blocked, MarkerEvent::EligibleWake),
        (MarkerStatus::Blocked, MarkerEvent::FinishVerified),
    ]
}

#[test]
fn marker_matrix_accepts_exactly_the_legal_rows() {
    for (from, event, want) in legal_marker_rows() {
        let mut m = marker_fixture(from);
        m.apply(event.clone(), Timestamp(1), &mut term_ids())
            .unwrap_or_else(|e| panic!("{from:?} + {event:?} must be legal: {e}"));
        assert_eq!(m.status, want, "{from:?} + {event:?}");
    }
}

#[test]
fn marker_matrix_rejects_illegal_rows() {
    for (from, event) in illegal_marker_rows() {
        let mut m = marker_fixture(from);
        assert!(
            m.apply(event.clone(), Timestamp(1), &mut term_ids())
                .is_err(),
            "{from:?} + {event:?} must be rejected"
        );
    }
}

#[test]
fn marker_closed_is_terminal_for_every_event() {
    let mut m = marker_fixture(MarkerStatus::Closed);
    let revision = m.revision;
    for event in [
        MarkerEvent::AuthorizedClosure,
        MarkerEvent::NoSafeTransition,
        marker_event_bearer(ExecutionId::new()),
        MarkerEvent::FinishVerified,
    ] {
        assert_eq!(
            m.apply(event, Timestamp(1), &mut term_ids()),
            Err(MarkerReject::ClosedTerminal)
        );
    }
    assert_eq!(m.revision, revision, "rejected events must not mutate");
    assert!(
        !may_start_execution(&m),
        "Closed must block execution start"
    );
}

// ---------------------------------------------------------------------------
// Ownership, term and delivery-hold contracts (TD 8.2, 9.4, 15)
// ---------------------------------------------------------------------------

#[test]
fn renew_same_bearer_is_term_only() {
    let mut m = marker_fixture(MarkerStatus::Unowned);
    let bearer = ExecutionId::new();
    m.apply(marker_event_bearer(bearer), Timestamp(0), &mut term_ids())
        .unwrap();
    let generation = m.current_generation;
    let term_seq = m.term_seq;
    let fx = m
        .renew_same_bearer(TermId::new(), bearer, Timestamp(10))
        .unwrap();
    assert_eq!(
        m.current_generation, generation,
        "renew must not bump generation"
    );
    assert_eq!(m.term_seq, term_seq + 1);
    assert_eq!(m.consecutive_terms, 2);
    let term = fx.new_term.expect("renew must issue a term");
    assert_eq!(term.generation, generation);
    assert_eq!(term.bearer_execution_id, bearer);
}

#[test]
fn renew_rejects_wrong_bearer_status_and_budget() {
    let mut m = marker_fixture(MarkerStatus::Active);
    let bearer = m.bearer_execution_id.unwrap();
    assert_eq!(
        m.renew_same_bearer(TermId::new(), ExecutionId::new(), Timestamp(1)),
        Err(MarkerReject::MissingBearer)
    );
    m.status = MarkerStatus::Awaiting;
    assert!(matches!(
        m.renew_same_bearer(TermId::new(), bearer, Timestamp(1)),
        Err(MarkerReject::IllegalTransition { .. })
    ));
    m.status = MarkerStatus::Active;
    m.term_budget.max_consecutive_terms = 1;
    assert_eq!(
        m.renew_same_bearer(TermId::new(), bearer, Timestamp(1)),
        Err(MarkerReject::BudgetExhausted)
    );
}

#[test]
fn normal_delivery_is_held_from_commit_until_activation() {
    let mut m = marker_fixture(MarkerStatus::Unowned);
    let old = ExecutionId::new();
    let new = ExecutionId::new();
    m.apply(marker_event_bearer(old), Timestamp(0), &mut term_ids())
        .unwrap();
    m.apply(
        MarkerEvent::ReevaluationRequired,
        Timestamp(1),
        &mut term_ids(),
    )
    .unwrap();
    let transfer = TransferId::new();
    let candidate = ExecutionId::new();
    let fx = m
        .apply(
            marker_event_transfer(transfer, candidate),
            Timestamp(2),
            &mut term_ids(),
        )
        .unwrap();
    assert!(
        fx.hold_normal_delivery,
        "transfer selection holds normal delivery"
    );

    let term = TermId::new();
    let generation_before = m.current_generation;
    let fx = m
        .commit_transfer(transfer, new, term, Timestamp(3))
        .unwrap();
    assert!(
        fx.hold_normal_delivery,
        "post-commit still holds normal delivery"
    );
    assert_eq!(m.current_generation, generation_before + 1);
    assert_eq!(m.bearer_execution_id, Some(new));

    // Idempotent replay: same transfer + same content is a no-op.
    let fx = m
        .commit_transfer(transfer, new, term, Timestamp(4))
        .unwrap();
    assert_eq!(m.current_generation, generation_before + 1);
    assert!(!fx.hold_normal_delivery && fx.new_term.is_none());
    // Same transfer id with different content is an integrity violation.
    assert!(
        m.commit_transfer(transfer, new, TermId::new(), Timestamp(5))
            .is_err()
    );

    let fx = m
        .apply(
            MarkerEvent::ActivationConfirmed,
            Timestamp(6),
            &mut term_ids(),
        )
        .unwrap();
    assert!(!fx.hold_normal_delivery, "activation releases the hold");
    assert_eq!(m.status, MarkerStatus::Active);
    assert_eq!(m.active_transfer_id, None);
}

#[test]
fn commit_transfer_requires_the_active_transfer() {
    let mut m = marker_fixture(MarkerStatus::Transferring);
    let other = TransferId::new();
    assert!(matches!(
        m.commit_transfer(other, ExecutionId::new(), TermId::new(), Timestamp(1)),
        Err(MarkerReject::IllegalTransition { .. })
    ));
    let mut m = marker_fixture(MarkerStatus::Active);
    assert!(
        m.commit_transfer(
            TransferId::new(),
            ExecutionId::new(),
            TermId::new(),
            Timestamp(1)
        )
        .is_err()
    );
}

#[test]
fn transfer_selection_is_single_flight() {
    let mut m = marker_fixture(MarkerStatus::Evaluating);
    let first = TransferId::new();
    m.apply(
        marker_event_transfer(first, ExecutionId::new()),
        Timestamp(1),
        &mut term_ids(),
    )
    .unwrap();
    assert_eq!(m.status, MarkerStatus::Transferring);
    // Return to Evaluating via pre-commit failure, keep a stale active id is
    // impossible through the machine; instead verify a second selection while
    // Transferring is rejected outright.
    assert!(matches!(
        m.apply(
            marker_event_transfer(TransferId::new(), ExecutionId::new()),
            Timestamp(2),
            &mut term_ids()
        ),
        Err(MarkerReject::IllegalTransition { .. })
    ));
}

// ---------------------------------------------------------------------------
// Invariant predicates (TD 8.6)
// ---------------------------------------------------------------------------

#[test]
fn ownership_invariants_hold() {
    let one = ExecutionId::new();
    let two = ExecutionId::new();
    assert!(at_most_one_bearer([&one].into_iter()));
    assert!(!at_most_one_bearer([&one, &two].into_iter()));

    let m = marker_fixture(MarkerStatus::Active);
    let mut e = execution_fixture(ExecutionState::Running);
    e.marker_id = m.marker_id;
    assert!(execution_belongs_to_marker(&e, &m));
    e.marker_id = MarkerId::new();
    assert!(!execution_belongs_to_marker(&e, &m));
    assert!(same_marker_scope(m.marker_id, m.marker_id));
    assert!(!same_marker_scope(m.marker_id, MarkerId::new()));

    assert!(is_stale_generation(1, 2));
    assert!(!is_stale_generation(2, 2));
    assert!(generation_monotonic(1, 2));
    assert!(!generation_monotonic(2, 1));

    let anchor = m.objective_anchor.clone();
    assert!(anchor_unchanged(&anchor, &anchor));
    let mut drifted = anchor.clone();
    drifted.revision = "changed".into();
    assert!(!anchor_unchanged(&anchor, &drifted));
}

#[test]
fn unknown_and_scope_predicates_fail_closed() {
    assert!(unknown_requires_reconciliation(true));
    assert!(!unknown_requires_reconciliation(false));
    assert!(!may_start_execution(&marker_fixture(MarkerStatus::Closed)));
    for status in MARKER_STATUSES {
        if status != MarkerStatus::Closed {
            assert!(may_start_execution(&marker_fixture(status)), "{status:?}");
        }
    }
    assert!(session_key_conflicts("user", "sess", "user", "sess"));
    assert!(!session_key_conflicts("user", "sess", "user", "other"));
    assert!(!session_key_conflicts("user", "sess", "other", "sess"));
}

#[test]
fn revision_increments_only_on_accepted_events() {
    let mut m = marker_fixture(MarkerStatus::Active);
    let before = m.revision;
    m.apply(
        MarkerEvent::ReevaluationRequired,
        Timestamp(1),
        &mut term_ids(),
    )
    .unwrap();
    assert_eq!(m.revision, before + 1);
    let before = m.revision;
    assert!(
        m.apply(MarkerEvent::EligibleWake, Timestamp(2), &mut term_ids())
            .is_err()
    );
    assert_eq!(m.revision, before, "rejected events preserve revision");
}

// ---------------------------------------------------------------------------
// Boundary trait fixtures (TD 3): deterministic doubles for tests.
// ---------------------------------------------------------------------------

struct FixedClock;

impl Clock for FixedClock {
    fn now(&self) -> Timestamp {
        Timestamp(1_700_000_000)
    }
    fn mono_now(&self) -> MonoMillis {
        MonoMillis(42)
    }
}

struct SeqIds(std::sync::atomic::AtomicU64);

impl IdGenerator for SeqIds {
    fn next_uuid(&self) -> uuid::Uuid {
        let n = self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        uuid::Uuid::from_u128(n as u128 + 1)
    }
}

struct LoopbackTransport {
    incoming: VecDeque<Vec<u8>>,
    outgoing: Vec<Vec<u8>>,
}

impl HostTransport for LoopbackTransport {
    fn send(&mut self, frame: &[u8]) -> Result<(), TransportError> {
        if frame.len() > 1024 {
            return Err(TransportError::FrameTooLarge);
        }
        self.outgoing.push(frame.to_vec());
        Ok(())
    }
    fn recv(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        Ok(self.incoming.pop_front())
    }
}

struct StubBinding {
    namespace: String,
    profile: CapabilityProfile,
}

impl NativeBinding for StubBinding {
    fn capability_profile(&self) -> CapabilityProfile {
        self.profile.clone()
    }
    fn can_enforce_permissions(&self, profile_ref: &str) -> bool {
        profile_ref == "enforceable"
    }
    fn session_namespace(&self) -> &str {
        &self.namespace
    }
}

struct MemStore {
    marker: Option<Marker>,
    mailbox: Vec<MailboxEntry>,
    transitions: Vec<TransitionRecord>,
}

impl AuthorityStore for MemStore {
    fn load_marker(&self, id: MarkerId) -> Result<Option<Marker>, StoreError> {
        Ok(self.marker.as_ref().filter(|m| m.marker_id == id).cloned())
    }
    fn compare_and_swap_marker(
        &mut self,
        marker: &Marker,
        expected_revision: u64,
        expected_generation: u64,
    ) -> Result<(), StoreError> {
        match &self.marker {
            Some(current)
                if current.marker_id == marker.marker_id
                    && current.revision == expected_revision
                    && current.current_generation == expected_generation =>
            {
                self.marker = Some(marker.clone());
                Ok(())
            }
            Some(current) if current.marker_id == marker.marker_id => {
                Err(StoreError::CasConflict {
                    expected: expected_revision,
                    actual: current.revision,
                })
            }
            _ => Err(StoreError::NotFound),
        }
    }
    fn append_mailbox(&mut self, entry: &MailboxEntry) -> Result<u64, StoreError> {
        let seq = self.mailbox.len() as u64 + 1;
        self.mailbox.push(entry.clone());
        Ok(seq)
    }
    fn unprocessed_mailbox(&self, marker: MarkerId) -> Result<Vec<MailboxEntry>, StoreError> {
        Ok(self
            .mailbox
            .iter()
            .filter(|e| e.marker_id == marker && !e.processed)
            .cloned()
            .collect())
    }
    fn record_transition(&mut self, entry: TransitionRecord) -> Result<(), StoreError> {
        self.transitions.push(entry);
        Ok(())
    }
}

#[test]
fn boundary_fixtures_satisfy_their_contracts() {
    let clock = FixedClock;
    assert_eq!(clock.now(), Timestamp(1_700_000_000));
    assert_eq!(clock.mono_now(), MonoMillis(42));

    let ids = SeqIds(std::sync::atomic::AtomicU64::new(0));
    let a = ids.next_uuid();
    let b = ids.next_uuid();
    assert_ne!(a, b, "IdGenerator must be deterministic and unique");

    let mut transport = LoopbackTransport {
        incoming: VecDeque::from(vec![b"{\"ok\":true}".to_vec()]),
        outgoing: Vec::new(),
    };
    transport.send(b"ping").unwrap();
    assert_eq!(transport.outgoing, vec![b"ping".to_vec()]);
    assert_eq!(transport.recv().unwrap(), Some(b"{\"ok\":true}".to_vec()));
    assert_eq!(transport.recv().unwrap(), None, "stream end is orderly");
    assert_eq!(
        transport.send(&[0u8; 2048]),
        Err(TransportError::FrameTooLarge)
    );

    let binding = StubBinding {
        namespace: "acp".into(),
        profile: CapabilityProfile {
            binding_kind: "acp".into(),
            harness: "claude".into(),
            harness_version: "1.0".into(),
            capabilities: BTreeMap::from([(
                "permission_enforcement".to_string(),
                CapabilityStatus::Verified,
            )]),
        },
    };
    assert_eq!(binding.session_namespace(), "acp");
    assert!(binding.can_enforce_permissions("enforceable"));
    assert!(!binding.can_enforce_permissions("optional"));
    assert_eq!(
        binding.capability_profile().capabilities["permission_enforcement"],
        CapabilityStatus::Verified
    );
}

#[test]
fn authority_store_fixture_enforces_cas_and_mailbox_order() {
    let mut store = MemStore {
        marker: Some(marker_fixture(MarkerStatus::Active)),
        mailbox: Vec::new(),
        transitions: Vec::new(),
    };
    let marker = store.marker.clone().unwrap();
    let mut updated = marker.clone();
    updated.revision += 1;
    store
        .compare_and_swap_marker(&updated, marker.revision, marker.current_generation)
        .unwrap();
    // Stale revision is a CAS conflict, never a silent overwrite.
    assert_eq!(
        store.compare_and_swap_marker(&updated, marker.revision, marker.current_generation),
        Err(StoreError::CasConflict {
            expected: marker.revision,
            actual: updated.revision
        })
    );

    let entry = MailboxEntry {
        message_id: MessageId::new(),
        marker_id: marker.marker_id,
        sender_participant_id: ParticipantId::new(),
        source_event_id: None,
        kind: MailboxKind::Marker,
        native_payload_ref: "ref".into(),
        reply_to: None,
        mailbox_sequence: 0,
        created_at: Timestamp(1),
        delivered_generation: None,
        processed: false,
    };
    assert_eq!(store.append_mailbox(&entry).unwrap(), 1);
    assert_eq!(store.append_mailbox(&entry).unwrap(), 2);
    assert_eq!(
        store.unprocessed_mailbox(marker.marker_id).unwrap().len(),
        2
    );
    store
        .record_transition(TransitionRecord {
            marker_id: Some(marker.marker_id),
            entity: "marker".into(),
            entity_id: marker.marker_id.to_string(),
            from_state: None,
            to_state: "active".into(),
            at: Timestamp(1),
            detail: serde_json::json!({}),
        })
        .unwrap();
    assert_eq!(store.transitions.len(), 1);
}

// ---------------------------------------------------------------------------
// Boundary dependency check: mace-core must stay I/O-free (TD 3, NFR-01).
// ---------------------------------------------------------------------------

#[test]
fn core_manifest_has_no_io_dependencies() {
    let manifest = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"))
        .expect("mace-core Cargo.toml must be readable");
    for forbidden in [
        "rusqlite",
        "sqlx",
        "tokio",
        "async-std",
        "reqwest",
        "hyper",
        "ssh2",
        "russh",
        "std::net",
        "std::process",
    ] {
        assert!(
            !manifest.contains(forbidden),
            "mace-core must not depend on {forbidden}"
        );
    }
}
