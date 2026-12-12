//! Delivery state machine (TD section 8.5).
//!
//! Two-hop delivery: Authority DB -> Transport -> Host DB -> Native Harness.
//! Exactly-once to the native side is never claimed (INV-07).

use crate::ids::*;
use crate::types::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum DeliveryEvent {
    /// Dispatch persisted before any external send.
    DispatchPersisted,
    /// Host durably accepted the delivery record.
    HostDurableReceipt,
    /// Native side accepted the input.
    NativeAccepted,
    /// Native side rejected the input.
    NativeRejected,
    /// Send/accept outcome cannot be established.
    OutcomeUncertain,
    /// Connection lost after dispatch.
    ConnectionLost,
    /// Durable reconciliation produced a verified state.
    Reconciled { state: DeliveryState },
    /// Retry permitted from Failed.
    RetryPermitted,
    /// Matching completion observed for a Delivered entry.
    CompletionObserved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryReject {
    IllegalTransition {
        from: DeliveryState,
        event: &'static str,
    },
    TerminalState,
    /// Consumed only means the processing boundary was confirmed, not that
    /// the content was understood (TD 8.5 note).
    ConsumedIsNotUnderstanding,
}

impl std::fmt::Display for DeliveryReject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DeliveryReject::IllegalTransition { from, event } => {
                write!(f, "illegal delivery transition from {from:?} on {event}")
            }
            DeliveryReject::TerminalState => write!(f, "delivery is terminal"),
            DeliveryReject::ConsumedIsNotUnderstanding => {
                write!(f, "consumed does not imply understanding")
            }
        }
    }
}

impl std::error::Error for DeliveryReject {}

impl DeliveryState {
    pub fn is_terminal(self) -> bool {
        matches!(self, DeliveryState::Consumed | DeliveryState::Failed)
    }
}

/// Applies a delivery event to a state value. Returns the next state.
pub fn apply_delivery(
    state: DeliveryState,
    event: &DeliveryEvent,
) -> Result<DeliveryState, DeliveryReject> {
    use DeliveryState as D;
    if matches!(state, D::Consumed) {
        return Err(DeliveryReject::TerminalState);
    }
    let next = match (&state, event) {
        (D::Pending, DeliveryEvent::DispatchPersisted) => D::Dispatching,
        (D::Dispatching, DeliveryEvent::HostDurableReceipt) => D::HostAccepted,
        (D::HostAccepted, DeliveryEvent::NativeAccepted) => D::Delivered,
        (D::HostAccepted, DeliveryEvent::NativeRejected) => D::Failed,
        (D::HostAccepted, DeliveryEvent::OutcomeUncertain) => D::Unknown,
        (D::Dispatching | D::HostAccepted, DeliveryEvent::ConnectionLost) => D::Unknown,
        (D::Unknown, DeliveryEvent::Reconciled { state }) => {
            if *state == D::Unknown {
                return Err(DeliveryReject::IllegalTransition {
                    from: *state,
                    event: "reconciled",
                });
            }
            *state
        }
        (D::Failed, DeliveryEvent::RetryPermitted) => D::Pending,
        (D::Delivered, DeliveryEvent::CompletionObserved) => D::Consumed,
        _ => {
            return Err(DeliveryReject::IllegalTransition {
                from: state,
                event: event_name(event),
            });
        }
    };
    Ok(next)
}

fn event_name(event: &DeliveryEvent) -> &'static str {
    match event {
        DeliveryEvent::DispatchPersisted => "dispatch_persisted",
        DeliveryEvent::HostDurableReceipt => "host_durable_receipt",
        DeliveryEvent::NativeAccepted => "native_accepted",
        DeliveryEvent::NativeRejected => "native_rejected",
        DeliveryEvent::OutcomeUncertain => "outcome_uncertain",
        DeliveryEvent::ConnectionLost => "connection_lost",
        DeliveryEvent::Reconciled { .. } => "reconciled",
        DeliveryEvent::RetryPermitted => "retry_permitted",
        DeliveryEvent::CompletionObserved => "completion_observed",
    }
}

/// Delivery record persisted on both Authority and Host sides before any
/// external send (TD section 14).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Delivery {
    pub delivery_id: DeliveryId,
    pub marker_id: MarkerId,
    pub execution_id: ExecutionId,
    /// Bearer generation the delivery is addressed to; stale-generation
    /// deliveries are rejected (INV-03).
    pub expected_generation: u64,
    pub address: DeliveryAddress,
    pub mode: DeliveryMode,
    pub payload_ref: String,
    pub payload_digest: String,
    pub state: DeliveryState,
    /// Attempts already made; retries reuse the same delivery_id (idempotent
    /// receive returns recorded state, INV-07/F-26).
    pub attempt: u32,
    /// Originator participant attribution (wire-level ownership, #110).
    /// Validated at submit: must reference a registered participant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub originator: Option<ParticipantId>,
    /// Delivery this one replies to (native_reply correlation, #110).
    /// Validated at submit: must exist on the same marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<DeliveryId>,
    /// Result reference recorded by `delivery.complete` (CAS-style ref or
    /// inline locator). Absent until the delivery is consumed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_ref: Option<String>,
    /// Digest of the result payload, when supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_digest: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DeliveryAddress {
    /// Marker mailbox attribution.
    Marker,
    /// Specific participant.
    Participant { participant_id: ParticipantId },
    /// Original native invocation address; never retargeted by ownership
    /// change alone (TD 4.1).
    NativeInvocation { invocation_id: InvocationId },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryMode {
    Normal,
    /// Activation-only delivery allowed while Transferring (TD 8.2 note).
    Activation,
    /// Response on the original native invocation path.
    NativeReply,
}

/// Durable wake-dispatch claim (#371): records which native session a
/// binding-side watcher dispatched for a delivery. First claim wins;
/// re-claims by the same session are idempotent and claims by a different
/// session are rejected, so exactly one session is woken per delivery even
/// across watcher restarts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WakeClaim {
    pub delivery_id: DeliveryId,
    pub participant_id: ParticipantId,
    pub session_namespace: String,
    pub session_ref: String,
    /// RFC 3339 timestamp of the first successful claim.
    pub claimed_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn happy_path_to_consumed() {
        let mut s = DeliveryState::Pending;
        for ev in [
            DeliveryEvent::DispatchPersisted,
            DeliveryEvent::HostDurableReceipt,
            DeliveryEvent::NativeAccepted,
            DeliveryEvent::CompletionObserved,
        ] {
            s = apply_delivery(s, &ev).unwrap();
        }
        assert_eq!(s, DeliveryState::Consumed);
    }

    #[test]
    fn uncertain_needs_reconciliation() {
        let s = apply_delivery(
            DeliveryState::HostAccepted,
            &DeliveryEvent::OutcomeUncertain,
        )
        .unwrap();
        assert_eq!(s, DeliveryState::Unknown);
        let s = apply_delivery(
            s,
            &DeliveryEvent::Reconciled {
                state: DeliveryState::Delivered,
            },
        )
        .unwrap();
        assert_eq!(s, DeliveryState::Delivered);
    }

    #[test]
    fn consumed_is_terminal() {
        assert_eq!(
            apply_delivery(DeliveryState::Consumed, &DeliveryEvent::CompletionObserved),
            Err(DeliveryReject::TerminalState)
        );
    }

    #[test]
    fn failed_retry_returns_to_pending() {
        let s =
            apply_delivery(DeliveryState::HostAccepted, &DeliveryEvent::NativeRejected).unwrap();
        assert_eq!(s, DeliveryState::Failed);
        let s = apply_delivery(s, &DeliveryEvent::RetryPermitted).unwrap();
        assert_eq!(s, DeliveryState::Pending);
    }
}
