//! Governance driver (#377): mechanical term-boundary handling.
//!
//! Concept §3 / TD §10: at natural term boundaries the deterministic rules
//! alone renew, continue, wait, or block — no advisory inference. The pure
//! decisions live here so they are contract-testable; `mace hook stop`
//! applies them for markers the calling session's execution bears.
//!
//! Scope of this increment: boundary → `ordinary_boundary` renew while
//! under the consecutive-term cap, `reevaluation_required` at the cap, and
//! the deterministic Evaluating resolution (wait when work is pending,
//! otherwise block). Candidate selection / transfer activation stays with
//! #18 (advisory) and #378 (transfer path).

use mace_protocol::methods;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// Per-RPC cap inside the hook budget; the shared deadline still bounds
/// the whole pass.
const GOVERN_RPC_CAP: Duration = Duration::from_secs(2);

fn rpc(method: &str, params: Value, deadline: Instant) -> Option<Value> {
    crate::hook::try_rpc(method, params, deadline, GOVERN_RPC_CAP)
}

/// What the boundary pass should do for one marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryAction {
    /// `ordinary_boundary` with renew allowed — mechanical renew/continue.
    Renew,
    /// Consecutive-term cap reached: force re-evaluation.
    Reevaluate,
    /// Not an Active bearer marker — nothing to do.
    Skip,
}

/// Decision for one Active marker at a term boundary. `status` is the
/// wire form (snake_case); non-active markers are skipped. TD §9: past
/// the soft deadline the boundary evaluates instead of mechanically
/// renewing; the hard deadline is enforced by `mace govern tick`.
pub fn boundary_action(
    status: &str,
    consecutive_terms: u64,
    max_consecutive_terms: u64,
    soft_deadline_passed: bool,
) -> BoundaryAction {
    if status != "active" {
        return BoundaryAction::Skip;
    }
    if consecutive_terms >= max_consecutive_terms || soft_deadline_passed {
        BoundaryAction::Reevaluate
    } else {
        BoundaryAction::Renew
    }
}

/// Deterministic Evaluating resolution when no advisory/transfer path is
/// available yet: wait while deliveries are still actionable, otherwise
/// block for reconciliation (TD §10 candidate-less fallback).
pub fn evaluating_resolution(actionable_deliveries: usize) -> &'static str {
    if actionable_deliveries > 0 {
        "wait_accepted"
    } else {
        "no_safe_transition"
    }
}

fn apply_event(marker_id: &str, event: Value, deadline: Instant) {
    let _ = rpc(
        methods::method::ADMIN_MARKER_EVENT,
        json!({"marker_id": marker_id, "event": event}),
        deadline,
    );
}

/// Apply mechanical term-boundary events for every marker this
/// participant's executions bear. Bounded: at most `MAX_EXECUTIONS`
/// executions, `MAX_MARKERS_PER_EXECUTION` markers each. Never fails the
/// caller — governance is best-effort inside the hook budget.
pub fn apply_bearer_boundaries(participant_id: &str, deadline: Instant) {
    const MAX_EXECUTIONS: usize = 4;
    const MAX_MARKERS_PER_EXECUTION: usize = 5;

    let Some(found) = rpc(
        methods::method::ADMIN_SESSION_FIND,
        json!({"participant_id": participant_id}),
        deadline,
    ) else {
        return;
    };
    let mut executions: Vec<String> = found["bindings"]
        .as_array()
        .map(|bs| {
            bs.iter()
                .filter_map(|b| b["execution_id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    executions.dedup();
    executions.truncate(MAX_EXECUTIONS);

    for execution_id in executions {
        if Instant::now() >= deadline {
            return;
        }
        let Some(listed) = rpc(
            methods::method::ADMIN_MARKER_LIST,
            json!({"bearer_execution_id": execution_id}),
            deadline,
        ) else {
            continue;
        };
        let marker_ids: Vec<String> = listed["markers"]
            .as_array()
            .map(|ms| {
                ms.iter()
                    .filter_map(|m| m.as_str().map(str::to_string))
                    .take(MAX_MARKERS_PER_EXECUTION)
                    .collect()
            })
            .unwrap_or_default();
        for marker_id in marker_ids {
            if Instant::now() >= deadline {
                return;
            }
            apply_marker_boundary(&marker_id, deadline);
        }
    }
}

fn apply_marker_boundary(marker_id: &str, deadline: Instant) {
    let Some(got) = rpc(
        methods::method::ADMIN_MARKER_GET,
        json!({"marker_id": marker_id}),
        deadline,
    ) else {
        return;
    };
    let marker = &got["marker"];
    let status = marker["status"].as_str().unwrap_or("");
    let consecutive_terms = marker["consecutive_terms"].as_u64().unwrap_or(0);
    let max_terms = marker["term_budget"]["max_consecutive_terms"]
        .as_u64()
        .unwrap_or(u64::MAX);
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let soft_deadline_passed = marker["current_term"]["soft_deadline"]
        .as_i64()
        .is_some_and(|d| now_unix > d);
    match boundary_action(status, consecutive_terms, max_terms, soft_deadline_passed) {
        BoundaryAction::Skip => {}
        BoundaryAction::Renew => apply_event(
            marker_id,
            json!({"event": "ordinary_boundary", "renew_allowed": true}),
            deadline,
        ),
        BoundaryAction::Reevaluate => {
            apply_event(
                marker_id,
                json!({"event": "reevaluation_required"}),
                deadline,
            );
            resolve_evaluating(marker_id, deadline);
        }
    }
}

/// Deterministic Evaluating resolution: count still-actionable deliveries
/// on the marker; pending work → Awaiting, none → Blocked.
fn resolve_evaluating(marker_id: &str, deadline: Instant) {
    let actionable = rpc(
        methods::method::DELIVERY_LIST,
        json!({"marker_id": marker_id}),
        deadline,
    )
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
    .unwrap_or(0);
    apply_event(
        marker_id,
        json!({"event": evaluating_resolution(actionable)}),
        deadline,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundary_renews_active_under_cap() {
        assert_eq!(
            boundary_action("active", 1, 8, false),
            BoundaryAction::Renew
        );
        assert_eq!(
            boundary_action("active", 7, 8, false),
            BoundaryAction::Renew
        );
    }

    #[test]
    fn boundary_forces_reevaluation_at_cap() {
        assert_eq!(
            boundary_action("active", 8, 8, false),
            BoundaryAction::Reevaluate
        );
        assert_eq!(
            boundary_action("active", 9, 8, false),
            BoundaryAction::Reevaluate
        );
    }

    #[test]
    fn boundary_forces_reevaluation_past_soft_deadline() {
        assert_eq!(
            boundary_action("active", 1, 8, true),
            BoundaryAction::Reevaluate
        );
    }

    #[test]
    fn boundary_skips_non_active() {
        for status in [
            "unowned",
            "awaiting",
            "evaluating",
            "transferring",
            "blocked",
            "closed",
        ] {
            assert_eq!(
                boundary_action(status, 1, 8, true),
                BoundaryAction::Skip,
                "status={status}"
            );
        }
    }

    #[test]
    fn evaluating_waits_on_pending_work_else_blocks() {
        assert_eq!(evaluating_resolution(3), "wait_accepted");
        assert_eq!(evaluating_resolution(0), "no_safe_transition");
    }
}
