//! Marker state machine (TD section 8.2) and ownership invariants.
//!
//! Transitions are explicit: invalid events are rejected, never repaired by
//! guesswork (TD section 8.6).

use crate::ids::*;
use crate::types::*;
use serde::{Deserialize, Serialize};

/// Events that drive the Marker machine. Each variant maps to a row (or
/// guard) of the TD section 8.2 table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum MarkerEvent {
    /// Ownership acquired and active confirmed (from Unowned).
    OwnershipAcquired { bearer_execution_id: ExecutionId },
    /// No eligible candidate exists (from Unowned).
    NoEligibleCandidate,
    /// Ordinary term boundary with renew allowed (Active only).
    OrdinaryBoundary { renew_allowed: bool },
    /// Verified external wait condition (Active only).
    VerifiedExternalWait,
    /// Reevaluation required: term end, budget, important event, loss.
    ReevaluationRequired,
    /// Eligible wake event while Awaiting.
    EligibleWake,
    /// Renew decision accepted while Evaluating.
    RenewAccepted { term_id: TermId },
    /// Transfer selected while Evaluating.
    TransferSelected {
        transfer_id: TransferId,
        candidate: ExecutionId,
    },
    /// Wait accepted or finish verification pending while Evaluating.
    WaitAccepted,
    /// Finish verified while Evaluating (all mandatory acceptance refs have
    /// current evidence; see TD 7.7).
    FinishVerified,
    /// Activation confirmed while Transferring.
    ActivationConfirmed,
    /// Pre-commit failure while Transferring.
    PreCommitFailure,
    /// Activation failed or unknown while Transferring.
    ActivationFailedOrUnknown,
    /// No safe transition exists.
    NoSafeTransition,
    /// Recoverable blocking condition resolved while Blocked.
    ConditionResolved,
    /// Authorized closure from any non-terminal state.
    AuthorizedClosure,
}

/// Result of a rejected transition; carries the reason for audit (INV-11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkerReject {
    IllegalTransition {
        from: MarkerStatus,
        event: &'static str,
    },
    StaleGeneration {
        expected: u64,
        actual: u64,
    },
    ClosedTerminal,
    MissingBearer,
    BudgetExhausted,
    TransferInProgress,
}

impl std::fmt::Display for MarkerReject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MarkerReject::IllegalTransition { from, event } => {
                write!(f, "illegal marker transition from {from:?} on {event}")
            }
            MarkerReject::StaleGeneration { expected, actual } => {
                write!(f, "stale generation: expected {expected}, got {actual}")
            }
            MarkerReject::ClosedTerminal => write!(f, "marker is closed"),
            MarkerReject::MissingBearer => write!(f, "no active bearer"),
            MarkerReject::BudgetExhausted => write!(f, "term budget exhausted"),
            MarkerReject::TransferInProgress => write!(f, "transfer already in progress"),
        }
    }
}

impl std::error::Error for MarkerReject {}

/// Side effects produced by a transition, applied by the caller (runtime)
/// inside the same authoritative transaction where persistence is required.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MarkerEffects {
    /// New term to persist when a renew/new term begins.
    pub new_term: Option<Term>,
    /// Whether the lease must be released/fenced.
    pub release_lease: bool,
    /// Whether normal mailbox delivery is held (activation pending).
    pub hold_normal_delivery: bool,
}

impl Marker {
    pub fn is_terminal(&self) -> bool {
        self.status.is_terminal()
    }

    /// Whether normal mailbox delivery is held (TD section 15): while a
    /// transfer is Transferring, and after any commit until activation
    /// confirms (`committed_transfer_id` is only cleared by
    /// `ActivationConfirmed`). Activation/native-reply deliveries and
    /// deadline monitoring stay allowed.
    pub fn normal_delivery_held(&self) -> bool {
        self.status == MarkerStatus::Transferring || self.committed_transfer_id.is_some()
    }

    /// Applies an event, mutating status/bearer/generation/term fields and
    /// returning side effects. Rejects illegal transitions explicitly.
    ///
    /// `now` is supplied by the caller's Clock boundary; `new_term_id` by the
    /// IdGenerator boundary so core stays deterministic.
    pub fn apply(
        &mut self,
        event: MarkerEvent,
        now: crate::time::Timestamp,
        new_term_id: &mut dyn FnMut() -> TermId,
    ) -> Result<MarkerEffects, MarkerReject> {
        if self.status == MarkerStatus::Closed {
            // Closed is terminal; only nothing may happen (INV-10 covers
            // execution starts, which are rejected separately).
            return Err(MarkerReject::ClosedTerminal);
        }

        let mut fx = MarkerEffects::default();
        match (&self.status, &event) {
            (
                MarkerStatus::Unowned,
                MarkerEvent::OwnershipAcquired {
                    bearer_execution_id,
                },
            ) => {
                if self.term_seq >= u64::from(self.term_budget.total_term_budget) {
                    return Err(MarkerReject::BudgetExhausted);
                }
                // Ownership epoch increments on acquisition (TD 9.4).
                self.current_generation = self
                    .current_generation
                    .checked_add(1)
                    .ok_or(MarkerReject::BudgetExhausted)?;
                self.bearer_execution_id = Some(*bearer_execution_id);
                self.status = MarkerStatus::Active;
                self.consecutive_terms = 1;
                let term_id = new_term_id();
                self.current_term_id = Some(term_id);
                self.term_seq = self.term_seq.saturating_add(1);
                fx.new_term = Some(self.make_term(term_id, *bearer_execution_id, now));
            }
            (MarkerStatus::Unowned, MarkerEvent::NoEligibleCandidate) => {
                self.status = MarkerStatus::Blocked;
            }
            (MarkerStatus::Active, MarkerEvent::OrdinaryBoundary { renew_allowed }) => {
                if !renew_allowed {
                    return Err(MarkerReject::IllegalTransition {
                        from: self.status,
                        event: "ordinary_boundary",
                    });
                }
                self.start_new_term(&mut fx, now, new_term_id)?;
            }
            (MarkerStatus::Active, MarkerEvent::VerifiedExternalWait) => {
                self.status = MarkerStatus::Awaiting;
                fx.release_lease = true;
            }
            (MarkerStatus::Active | MarkerStatus::Awaiting, MarkerEvent::ReevaluationRequired) => {
                self.status = MarkerStatus::Evaluating;
            }
            (MarkerStatus::Awaiting, MarkerEvent::EligibleWake) => {
                self.status = MarkerStatus::Active;
            }
            (MarkerStatus::Evaluating, MarkerEvent::RenewAccepted { term_id }) => {
                if self.consecutive_terms >= self.term_budget.max_consecutive_terms
                    || self.term_seq >= u64::from(self.term_budget.total_term_budget)
                {
                    return Err(MarkerReject::BudgetExhausted);
                }
                // Old advisory/term IDs are rejected by the caller before this
                // event is constructed; here we bind the accepted term.
                self.current_term_id = Some(*term_id);
                self.status = MarkerStatus::Active;
                self.consecutive_terms = self.consecutive_terms.saturating_add(1);
                if let Some(bearer) = self.bearer_execution_id {
                    fx.new_term = Some(self.make_term(*term_id, bearer, now));
                } else {
                    return Err(MarkerReject::MissingBearer);
                }
            }
            (
                MarkerStatus::Evaluating,
                MarkerEvent::TransferSelected {
                    transfer_id,
                    candidate,
                },
            ) => {
                if self.active_transfer_id.is_some() {
                    return Err(MarkerReject::TransferInProgress);
                }
                self.status = MarkerStatus::Transferring;
                self.active_transfer_id = Some(*transfer_id);
                self.transfer_started_at = Some(now);
                // Bearer remains the old execution until commit; the candidate
                // is recorded via the transfer record, not bearer_execution_id.
                let _ = candidate;
                fx.hold_normal_delivery = true;
            }
            (MarkerStatus::Evaluating, MarkerEvent::WaitAccepted) => {
                self.status = MarkerStatus::Awaiting;
            }
            (MarkerStatus::Evaluating, MarkerEvent::FinishVerified) => {
                // Finish is a request verified against current acceptance
                // evidence; the caller must have checked TD 7.7 first.
                self.status = MarkerStatus::Closed;
                fx.release_lease = true;
                fx.hold_normal_delivery = false;
            }
            (MarkerStatus::Transferring, MarkerEvent::ActivationConfirmed) => {
                // Commit already bumped the generation; activation only moves
                // status and clears the transfer hold.
                self.status = MarkerStatus::Active;
                self.active_transfer_id = None;
                self.committed_transfer_id = None;
                self.transfer_started_at = None;
                fx.hold_normal_delivery = false;
            }
            (MarkerStatus::Transferring, MarkerEvent::PreCommitFailure) => {
                self.status = MarkerStatus::Evaluating;
                self.active_transfer_id = None;
                self.transfer_started_at = None;
                fx.hold_normal_delivery = false;
            }
            (MarkerStatus::Transferring, MarkerEvent::ActivationFailedOrUnknown) => {
                // Post-commit failure must reconcile; never return to the old
                // generation silently (TD section 15).
                self.status = MarkerStatus::Evaluating;
                self.active_transfer_id = None;
                self.transfer_started_at = None;
                fx.hold_normal_delivery = true;
            }
            (status, MarkerEvent::NoSafeTransition) if status.is_non_terminal() => {
                self.status = MarkerStatus::Blocked;
            }
            (MarkerStatus::Blocked, MarkerEvent::ConditionResolved) => {
                self.status = MarkerStatus::Evaluating;
            }
            (status, MarkerEvent::AuthorizedClosure) if status.is_non_terminal() => {
                self.status = MarkerStatus::Closed;
                fx.release_lease = true;
            }
            _ => {
                return Err(MarkerReject::IllegalTransition {
                    from: self.status,
                    event: event_name(&event),
                });
            }
        }

        if let Some(term) = &fx.new_term {
            self.current_term = Some(term.clone());
        }
        self.revision = self.revision.saturating_add(1);
        Ok(fx)
    }

    /// Renews within the same bearer: new term_seq/term_id and budget updates,
    /// generation unchanged (TD 9.4). Caller must enforce consecutive-term
    /// limits before calling.
    pub fn renew_same_bearer(
        &mut self,
        term_id: TermId,
        bearer: ExecutionId,
        now: crate::time::Timestamp,
    ) -> Result<MarkerEffects, MarkerReject> {
        if self.status != MarkerStatus::Active {
            return Err(MarkerReject::IllegalTransition {
                from: self.status,
                event: "renew_same_bearer",
            });
        }
        if self.bearer_execution_id != Some(bearer) {
            return Err(MarkerReject::MissingBearer);
        }
        if self.consecutive_terms >= self.term_budget.max_consecutive_terms
            || self.term_seq >= u64::from(self.term_budget.total_term_budget)
        {
            return Err(MarkerReject::BudgetExhausted);
        }
        self.current_term_id = Some(term_id);
        self.term_seq = self.term_seq.saturating_add(1);
        self.consecutive_terms = self.consecutive_terms.saturating_add(1);
        let fx = MarkerEffects {
            new_term: Some(self.make_term(term_id, bearer, now)),
            ..Default::default()
        };
        if let Some(term) = &fx.new_term {
            self.current_term = Some(term.clone());
        }
        self.revision = self.revision.saturating_add(1);
        Ok(fx)
    }

    /// Atomic commit of an ownership transfer (TD section 15 step 3):
    /// revokes old authority, bumps generation, installs the new bearer and
    /// term. Normal mailbox delivery stays held until activation confirms.
    pub fn commit_transfer(
        &mut self,
        transfer_id: TransferId,
        new_bearer: ExecutionId,
        term_id: TermId,
        now: crate::time::Timestamp,
    ) -> Result<MarkerEffects, MarkerReject> {
        if self.status != MarkerStatus::Transferring || self.active_transfer_id != Some(transfer_id)
        {
            return Err(MarkerReject::IllegalTransition {
                from: self.status,
                event: "commit_transfer",
            });
        }
        // Idempotent replay: a duplicated commit for the same transfer must
        // return the recorded outcome without bumping the generation again.
        // Same operation ID with different content is an integrity violation
        // (F-26), not a silent success.
        if self.committed_transfer_id == Some(transfer_id) {
            if self.bearer_execution_id == Some(new_bearer) && self.current_term_id == Some(term_id)
            {
                return Ok(MarkerEffects::default());
            }
            return Err(MarkerReject::IllegalTransition {
                from: self.status,
                event: "commit_transfer_replay_mismatch",
            });
        }
        if self.term_seq >= u64::from(self.term_budget.total_term_budget) {
            return Err(MarkerReject::BudgetExhausted);
        }
        self.current_generation = self
            .current_generation
            .checked_add(1)
            .ok_or(MarkerReject::BudgetExhausted)?;
        self.bearer_execution_id = Some(new_bearer);
        self.current_term_id = Some(term_id);
        self.term_seq = self.term_seq.saturating_add(1);
        self.consecutive_terms = 1;
        self.committed_transfer_id = Some(transfer_id);
        let fx = MarkerEffects {
            new_term: Some(self.make_term(term_id, new_bearer, now)),
            hold_normal_delivery: true,
            ..Default::default()
        };
        if let Some(term) = &fx.new_term {
            self.current_term = Some(term.clone());
        }
        self.revision = self.revision.saturating_add(1);
        Ok(fx)
    }

    /// Acquires the technical exclusivity lease (TD 9.4). Requires a live
    /// bearer on a non-terminal marker; the ownership generation is
    /// unchanged — lease and epoch are separate fences. Acquiring after a
    /// [`LeaseState::Fenced`] state is the explicit revalidation path.
    pub fn acquire_lease(
        &mut self,
        lease_id: LeaseId,
        ttl: std::time::Duration,
        now: crate::time::MonoMillis,
    ) -> Result<(), MarkerReject> {
        if self.status.is_terminal() || self.bearer_execution_id.is_none() {
            return Err(MarkerReject::MissingBearer);
        }
        self.lease_state = LeaseState::Active {
            lease_id,
            expires_at: now
                .0
                .checked_add(ttl.as_millis() as u64)
                .map(crate::time::MonoMillis)
                .unwrap_or(now),
        };
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    /// Extends the active lease. The lease id must match the recorded one
    /// and the lease must not have expired; a fenced or absent lease cannot
    /// be renewed — re-acquire instead. Generation is unchanged (TD 9.4:
    /// lease updates never move the ownership epoch).
    pub fn renew_lease(
        &mut self,
        lease_id: LeaseId,
        ttl: std::time::Duration,
        now: crate::time::MonoMillis,
    ) -> Result<(), MarkerReject> {
        match &self.lease_state {
            LeaseState::Active {
                lease_id: held,
                expires_at,
            } if *held == lease_id && *expires_at > now => {
                self.lease_state = LeaseState::Active {
                    lease_id,
                    expires_at: now
                        .0
                        .checked_add(ttl.as_millis() as u64)
                        .map(crate::time::MonoMillis)
                        .unwrap_or(now),
                };
                self.revision = self.revision.saturating_add(1);
                Ok(())
            }
            _ => Err(MarkerReject::IllegalTransition {
                from: self.status,
                event: "renew_lease",
            }),
        }
    }

    /// Fences the lease when its monotonic deadline has passed (TD 9.4:
    /// suspend/clock discontinuity requires revalidation, never inferred
    /// renewal). Returns `true` when the state actually changed.
    pub fn fence_expired_lease(&mut self, now: crate::time::MonoMillis) -> bool {
        let expired = matches!(
            &self.lease_state,
            LeaseState::Active { expires_at, .. } if *expires_at <= now
        );
        if expired {
            self.lease_state = LeaseState::Fenced;
            self.revision = self.revision.saturating_add(1);
        }
        expired
    }

    fn start_new_term(
        &mut self,
        fx: &mut MarkerEffects,
        now: crate::time::Timestamp,
        new_term_id: &mut dyn FnMut() -> TermId,
    ) -> Result<(), MarkerReject> {
        if self.consecutive_terms >= self.term_budget.max_consecutive_terms
            || self.term_seq >= u64::from(self.term_budget.total_term_budget)
        {
            return Err(MarkerReject::BudgetExhausted);
        }
        let bearer = self
            .bearer_execution_id
            .ok_or(MarkerReject::MissingBearer)?;
        let term_id = new_term_id();
        self.current_term_id = Some(term_id);
        self.term_seq = self.term_seq.saturating_add(1);
        self.consecutive_terms = self.consecutive_terms.saturating_add(1);
        fx.new_term = Some(self.make_term(term_id, bearer, now));
        Ok(())
    }

    fn make_term(&self, term_id: TermId, bearer: ExecutionId, now: crate::time::Timestamp) -> Term {
        Term {
            term_id,
            marker_id: self.marker_id,
            term_seq: self.term_seq,
            bearer_execution_id: bearer,
            generation: self.current_generation,
            started_at: now,
            soft_deadline: now
                .checked_add(std::time::Duration::from_secs(
                    self.term_budget.soft_deadline_secs,
                ))
                .unwrap_or(now),
            hard_deadline: now
                .checked_add(std::time::Duration::from_secs(
                    self.term_budget.hard_deadline_secs,
                ))
                .unwrap_or(now),
            budget: self.term_budget,
        }
    }
}

fn event_name(event: &MarkerEvent) -> &'static str {
    match event {
        MarkerEvent::OwnershipAcquired { .. } => "ownership_acquired",
        MarkerEvent::NoEligibleCandidate => "no_eligible_candidate",
        MarkerEvent::OrdinaryBoundary { .. } => "ordinary_boundary",
        MarkerEvent::VerifiedExternalWait => "verified_external_wait",
        MarkerEvent::ReevaluationRequired => "reevaluation_required",
        MarkerEvent::EligibleWake => "eligible_wake",
        MarkerEvent::RenewAccepted { .. } => "renew_accepted",
        MarkerEvent::TransferSelected { .. } => "transfer_selected",
        MarkerEvent::WaitAccepted => "wait_accepted",
        MarkerEvent::FinishVerified => "finish_verified",
        MarkerEvent::ActivationConfirmed => "activation_confirmed",
        MarkerEvent::PreCommitFailure => "pre_commit_failure",
        MarkerEvent::ActivationFailedOrUnknown => "activation_failed_or_unknown",
        MarkerEvent::NoSafeTransition => "no_safe_transition",
        MarkerEvent::ConditionResolved => "condition_resolved",
        MarkerEvent::AuthorizedClosure => "authorized_closure",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::Timestamp;

    fn marker() -> Marker {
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
            status: MarkerStatus::Unowned,
            current_generation: 0,
            bearer_execution_id: None,
            current_term_id: None,
            term_seq: 0,
            consecutive_terms: 0,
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

    fn ids() -> impl FnMut() -> TermId {
        move || TermId::new()
    }

    #[test]
    fn unowned_to_active_on_acquire() {
        let mut m = marker();
        let bearer = ExecutionId::new();
        let fx = m
            .apply(
                MarkerEvent::OwnershipAcquired {
                    bearer_execution_id: bearer,
                },
                Timestamp(1000),
                &mut ids(),
            )
            .unwrap();
        assert_eq!(m.status, MarkerStatus::Active);
        assert_eq!(m.current_generation, 1);
        assert_eq!(m.bearer_execution_id, Some(bearer));
        assert!(fx.new_term.is_some());
        // The term snapshot (with deadlines) persists on the marker so
        // deadline enforcement survives restarts (#377).
        let t = m.current_term.as_ref().unwrap();
        assert_eq!(t.term_seq, m.term_seq);
        assert_eq!(t.hard_deadline.0, 1000 + 1800);
    }

    #[test]
    fn closed_is_terminal() {
        let mut m = marker();
        m.status = MarkerStatus::Closed;
        assert_eq!(
            m.apply(MarkerEvent::AuthorizedClosure, Timestamp(1), &mut ids()),
            Err(MarkerReject::ClosedTerminal)
        );
    }

    #[test]
    fn active_renew_keeps_generation() {
        let mut m = marker();
        let bearer = ExecutionId::new();
        m.apply(
            MarkerEvent::OwnershipAcquired {
                bearer_execution_id: bearer,
            },
            Timestamp(0),
            &mut ids(),
        )
        .unwrap();
        let term = TermId::new();
        let fx = m.renew_same_bearer(term, bearer, Timestamp(10)).unwrap();
        assert_eq!(m.current_generation, 1);
        assert!(fx.new_term.is_some());
        assert_eq!(m.consecutive_terms, 2);
        assert_eq!(m.current_term.as_ref().unwrap().term_id, term);
        assert_eq!(m.current_term.as_ref().unwrap().started_at, Timestamp(10));
    }

    #[test]
    fn consecutive_term_cap_blocks_renew() {
        let mut m = marker();
        m.term_budget.max_consecutive_terms = 1;
        let bearer = ExecutionId::new();
        m.apply(
            MarkerEvent::OwnershipAcquired {
                bearer_execution_id: bearer,
            },
            Timestamp(0),
            &mut ids(),
        )
        .unwrap();
        assert_eq!(
            m.renew_same_bearer(TermId::new(), bearer, Timestamp(10)),
            Err(MarkerReject::BudgetExhausted)
        );
    }

    #[test]
    fn transfer_commit_bumps_generation_and_holds_delivery() {
        let mut m = marker();
        let old = ExecutionId::new();
        let new = ExecutionId::new();
        m.apply(
            MarkerEvent::OwnershipAcquired {
                bearer_execution_id: old,
            },
            Timestamp(0),
            &mut ids(),
        )
        .unwrap();
        m.apply(MarkerEvent::ReevaluationRequired, Timestamp(1), &mut ids())
            .unwrap();
        let tid = TransferId::new();
        m.apply(
            MarkerEvent::TransferSelected {
                transfer_id: tid,
                candidate: new,
            },
            Timestamp(2),
            &mut ids(),
        )
        .unwrap();
        assert_eq!(m.status, MarkerStatus::Transferring);
        let fx = m
            .commit_transfer(tid, new, TermId::new(), Timestamp(3))
            .unwrap();
        assert_eq!(m.current_generation, 2);
        assert_eq!(m.bearer_execution_id, Some(new));
        assert!(fx.hold_normal_delivery);
        // Old generation operations are now stale: a second commit fails.
        assert!(
            m.commit_transfer(tid, old, TermId::new(), Timestamp(4))
                .is_err()
        );
    }

    #[test]
    fn activation_confirms_transfer() {
        let mut m = marker();
        let old = ExecutionId::new();
        let new = ExecutionId::new();
        m.apply(
            MarkerEvent::OwnershipAcquired {
                bearer_execution_id: old,
            },
            Timestamp(0),
            &mut ids(),
        )
        .unwrap();
        m.apply(MarkerEvent::ReevaluationRequired, Timestamp(1), &mut ids())
            .unwrap();
        let tid = TransferId::new();
        m.apply(
            MarkerEvent::TransferSelected {
                transfer_id: tid,
                candidate: new,
            },
            Timestamp(2),
            &mut ids(),
        )
        .unwrap();
        m.commit_transfer(tid, new, TermId::new(), Timestamp(3))
            .unwrap();
        m.apply(MarkerEvent::ActivationConfirmed, Timestamp(4), &mut ids())
            .unwrap();
        assert_eq!(m.status, MarkerStatus::Active);
        assert_eq!(m.active_transfer_id, None);
    }

    #[test]
    fn illegal_transition_rejected() {
        let mut m = marker();
        // Awaiting->RenewAccepted is not a valid row.
        m.status = MarkerStatus::Awaiting;
        assert!(matches!(
            m.apply(
                MarkerEvent::RenewAccepted {
                    term_id: TermId::new()
                },
                Timestamp(0),
                &mut ids()
            ),
            Err(MarkerReject::IllegalTransition { .. })
        ));
    }

    #[test]
    fn generation_is_monotonic_across_reacquire() {
        let mut m = marker();
        let b = ExecutionId::new();
        m.apply(
            MarkerEvent::OwnershipAcquired {
                bearer_execution_id: b,
            },
            Timestamp(0),
            &mut ids(),
        )
        .unwrap();
        m.apply(MarkerEvent::AuthorizedClosure, Timestamp(1), &mut ids())
            .unwrap();
        assert_eq!(m.status, MarkerStatus::Closed);
        // closed marker rejects everything; simulate revoke+reacquire by
        // constructing a fresh unowned marker at generation 1.
        let mut m2 = marker();
        m2.current_generation = 1;
        m2.apply(
            MarkerEvent::OwnershipAcquired {
                bearer_execution_id: ExecutionId::new(),
            },
            Timestamp(0),
            &mut ids(),
        )
        .unwrap();
        assert_eq!(m2.current_generation, 2);
    }

    fn active_marker() -> Marker {
        let mut m = marker();
        let bearer = ExecutionId::new();
        m.apply(
            MarkerEvent::OwnershipAcquired {
                bearer_execution_id: bearer,
            },
            Timestamp(0),
            &mut ids(),
        )
        .unwrap();
        m
    }

    #[test]
    fn lease_acquire_sets_active_without_moving_generation() {
        let mut m = active_marker();
        let generation = m.current_generation;
        let lease = LeaseId::new();
        m.acquire_lease(
            lease,
            std::time::Duration::from_secs(60),
            crate::time::MonoMillis(0),
        )
        .unwrap();
        match m.lease_state {
            LeaseState::Active {
                lease_id,
                expires_at,
            } => {
                assert_eq!(lease_id, lease);
                assert_eq!(expires_at, crate::time::MonoMillis(60_000));
            }
            ref other => panic!("expected active lease, got {other:?}"),
        }
        assert_eq!(m.current_generation, generation);
    }

    #[test]
    fn lease_acquire_requires_bearer() {
        let mut m = marker(); // Unowned, no bearer
        assert_eq!(
            m.acquire_lease(
                LeaseId::new(),
                std::time::Duration::from_secs(60),
                crate::time::MonoMillis(0)
            ),
            Err(MarkerReject::MissingBearer)
        );
    }

    #[test]
    fn lease_renew_extends_deadline_and_rejects_mismatch() {
        let mut m = active_marker();
        let lease = LeaseId::new();
        let ttl = std::time::Duration::from_secs(60);
        m.acquire_lease(lease, ttl, crate::time::MonoMillis(0))
            .unwrap();
        let generation = m.current_generation;
        // Wrong lease id cannot renew.
        assert!(matches!(
            m.renew_lease(LeaseId::new(), ttl, crate::time::MonoMillis(10_000)),
            Err(MarkerReject::IllegalTransition { .. })
        ));
        // Correct id at t=30s extends to t=90s; generation unchanged.
        m.renew_lease(lease, ttl, crate::time::MonoMillis(30_000))
            .unwrap();
        match m.lease_state {
            LeaseState::Active { expires_at, .. } => {
                assert_eq!(expires_at, crate::time::MonoMillis(90_000))
            }
            _ => panic!("lease must stay active"),
        }
        assert_eq!(m.current_generation, generation);
        // At t=95s the lease is expired: renew is refused, fencing applies.
        assert!(matches!(
            m.renew_lease(lease, ttl, crate::time::MonoMillis(95_000)),
            Err(MarkerReject::IllegalTransition { .. })
        ));
        assert!(m.fence_expired_lease(crate::time::MonoMillis(95_000)));
        assert_eq!(m.lease_state, LeaseState::Fenced);
        // Fenced lease cannot be renewed; re-acquire is the recovery path.
        assert!(matches!(
            m.renew_lease(lease, ttl, crate::time::MonoMillis(96_000)),
            Err(MarkerReject::IllegalTransition { .. })
        ));
        m.acquire_lease(LeaseId::new(), ttl, crate::time::MonoMillis(96_000))
            .unwrap();
        assert!(matches!(m.lease_state, LeaseState::Active { .. }));
        assert_eq!(m.current_generation, generation);
    }

    #[test]
    fn fence_expired_lease_is_idempotent() {
        let mut m = active_marker();
        m.acquire_lease(
            LeaseId::new(),
            std::time::Duration::from_secs(60),
            crate::time::MonoMillis(0),
        )
        .unwrap();
        assert!(!m.fence_expired_lease(crate::time::MonoMillis(30_000)));
        assert!(m.fence_expired_lease(crate::time::MonoMillis(60_000)));
        assert!(!m.fence_expired_lease(crate::time::MonoMillis(60_000)));
        assert_eq!(m.lease_state, LeaseState::Fenced);
    }
}
