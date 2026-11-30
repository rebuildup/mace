//! Execution state machine (TD section 8.3) and connectivity separation.

use crate::types::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum ExecutionEvent {
    /// Start accepted by the host.
    StartAccepted,
    /// Start rejected by the host.
    StartRejected,
    /// Native start observed.
    NativeStartObserved,
    /// Start outcome cannot be established.
    StartUncertain,
    /// Safe idle boundary observed while Running.
    SafeIdle,
    /// Native continuation accepted while Idle.
    ContinuationAccepted,
    /// Cancel requested while Running/Idle.
    CancelRequested,
    /// Completion observed.
    Completed,
    /// Failure observed.
    Failed,
    /// Cancellation confirmed.
    CancelConfirmed,
    /// State cannot be established.
    StateUnknown,
    /// Authoritative observation resolves an Unknown state.
    AuthoritativeObservation { state: ExecutionState },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutionReject {
    IllegalTransition {
        from: ExecutionState,
        event: &'static str,
    },
    TerminalState,
    /// Unknown -> Starting is forbidden (TD 8.3).
    UnknownRestartForbidden,
    /// A new run of the same external action requires a new execution ID.
    RequiresNewExecutionId,
}

impl std::fmt::Display for ExecutionReject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExecutionReject::IllegalTransition { from, event } => {
                write!(f, "illegal execution transition from {from:?} on {event}")
            }
            ExecutionReject::TerminalState => write!(f, "execution is terminal"),
            ExecutionReject::UnknownRestartForbidden => {
                write!(f, "unknown cannot transition to starting")
            }
            ExecutionReject::RequiresNewExecutionId => {
                write!(f, "new run requires a new execution id")
            }
        }
    }
}

impl std::error::Error for ExecutionReject {}

impl Execution {
    pub fn apply(&mut self, event: ExecutionEvent) -> Result<(), ExecutionReject> {
        use ExecutionState as S;
        if self.state.is_terminal() {
            return Err(ExecutionReject::TerminalState);
        }
        let next = match (&self.state, &event) {
            (S::Preparing, ExecutionEvent::StartAccepted) => S::Starting,
            (S::Preparing, ExecutionEvent::StartRejected) => S::Failed,
            (S::Starting, ExecutionEvent::NativeStartObserved) => S::Running,
            (S::Starting, ExecutionEvent::StartUncertain) => S::Unknown,
            (S::Running, ExecutionEvent::SafeIdle) => S::Idle,
            (S::Idle, ExecutionEvent::ContinuationAccepted) => S::Running,
            (S::Running | S::Idle, ExecutionEvent::CancelRequested) => S::Cancelling,
            (S::Running | S::Idle, ExecutionEvent::Completed) => S::Completed,
            (S::Running | S::Idle, ExecutionEvent::Failed) => S::Failed,
            (S::Cancelling, ExecutionEvent::CancelConfirmed) => S::Cancelled,
            (
                S::Preparing | S::Starting | S::Running | S::Idle | S::Cancelling,
                ExecutionEvent::StateUnknown,
            )
            | (S::Unknown, ExecutionEvent::StateUnknown) => S::Unknown,
            (S::Unknown, ExecutionEvent::AuthoritativeObservation { state }) => {
                if *state == S::Starting {
                    return Err(ExecutionReject::UnknownRestartForbidden);
                }
                if state.is_terminal() {
                    // Terminal observations are still authoritative results.
                }
                *state
            }
            _ => {
                return Err(ExecutionReject::IllegalTransition {
                    from: self.state,
                    event: event_name(&event),
                });
            }
        };
        self.state = next;
        Ok(())
    }
}

fn event_name(event: &ExecutionEvent) -> &'static str {
    match event {
        ExecutionEvent::StartAccepted => "start_accepted",
        ExecutionEvent::StartRejected => "start_rejected",
        ExecutionEvent::NativeStartObserved => "native_start_observed",
        ExecutionEvent::StartUncertain => "start_uncertain",
        ExecutionEvent::SafeIdle => "safe_idle",
        ExecutionEvent::ContinuationAccepted => "continuation_accepted",
        ExecutionEvent::CancelRequested => "cancel_requested",
        ExecutionEvent::Completed => "completed",
        ExecutionEvent::Failed => "failed",
        ExecutionEvent::CancelConfirmed => "cancel_confirmed",
        ExecutionEvent::StateUnknown => "state_unknown",
        ExecutionEvent::AuthoritativeObservation { .. } => "authoritative_observation",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::*;

    fn exec() -> Execution {
        Execution {
            execution_id: ExecutionId::new(),
            marker_id: MarkerId::new(),
            participant_id: ParticipantId::new(),
            target_id: TargetId::new(),
            native_ref: None,
            native_invocation_ref: None,
            initiated_generation: 1,
            state: ExecutionState::Preparing,
            connectivity: ConnectivityState::Connected,
            current_grant_id: None,
            last_observed_at: None,
        }
    }

    #[test]
    fn happy_path_preparing_to_completed() {
        let mut e = exec();
        e.apply(ExecutionEvent::StartAccepted).unwrap();
        e.apply(ExecutionEvent::NativeStartObserved).unwrap();
        e.apply(ExecutionEvent::SafeIdle).unwrap();
        e.apply(ExecutionEvent::ContinuationAccepted).unwrap();
        e.apply(ExecutionEvent::Completed).unwrap();
        assert_eq!(e.state, ExecutionState::Completed);
    }

    #[test]
    fn unknown_cannot_restart() {
        let mut e = exec();
        e.apply(ExecutionEvent::StartAccepted).unwrap();
        e.apply(ExecutionEvent::StartUncertain).unwrap();
        assert_eq!(e.state, ExecutionState::Unknown);
        assert_eq!(
            e.apply(ExecutionEvent::AuthoritativeObservation {
                state: ExecutionState::Starting
            }),
            Err(ExecutionReject::UnknownRestartForbidden)
        );
        e.apply(ExecutionEvent::AuthoritativeObservation {
            state: ExecutionState::Running,
        })
        .unwrap();
        assert_eq!(e.state, ExecutionState::Running);
    }

    #[test]
    fn terminal_rejects_everything() {
        let mut e = exec();
        e.state = ExecutionState::Failed;
        assert_eq!(
            e.apply(ExecutionEvent::StartAccepted),
            Err(ExecutionReject::TerminalState)
        );
    }

    #[test]
    fn cancel_path() {
        let mut e = exec();
        e.state = ExecutionState::Running;
        e.apply(ExecutionEvent::CancelRequested).unwrap();
        assert_eq!(e.state, ExecutionState::Cancelling);
        e.apply(ExecutionEvent::CancelConfirmed).unwrap();
        assert_eq!(e.state, ExecutionState::Cancelled);
    }
}
