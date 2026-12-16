//! execseed — seed execution rows into an authority.db for evaluation
//! harnesses (M1-14 round 2). Not a product surface: it writes through the
//! same `SqliteStore` upsert path the authority uses, so seeded records are
//! indistinguishable from protocol-created ones. Intended for trial setup
//! and fault injection only; every call is logged by the caller.
//!
//! Usage:
//!   execseed add --db <authority.db> --execution-id <uuid> \
//!     --marker-id <uuid> --participant-id <uuid> --target-id <uuid> \
//!     [--state <snake_case>] [--connectivity <snake_case>]
//!   execseed set-state --db <authority.db> --execution-id <uuid> \
//!     --state <snake_case>
//!
//! States: preparing|starting|running|idle|cancelling|completed|failed|
//! cancelled|unknown. Connectivity: connected|disconnected|unreachable.

use mace_core::ids::{ExecutionId, MarkerId, ParticipantId, TargetId};
use mace_core::types::{ConnectivityState, Execution, ExecutionState};
use mace_runtime::store::SqliteStore;
use std::path::PathBuf;
use std::process::ExitCode;

fn parse_state(s: &str) -> Result<ExecutionState, String> {
    match s {
        "preparing" => Ok(ExecutionState::Preparing),
        "starting" => Ok(ExecutionState::Starting),
        "running" => Ok(ExecutionState::Running),
        "idle" => Ok(ExecutionState::Idle),
        "cancelling" => Ok(ExecutionState::Cancelling),
        "completed" => Ok(ExecutionState::Completed),
        "failed" => Ok(ExecutionState::Failed),
        "cancelled" => Ok(ExecutionState::Cancelled),
        "unknown" => Ok(ExecutionState::Unknown),
        other => Err(format!("unknown execution state: {other}")),
    }
}

fn parse_connectivity(s: &str) -> Result<ConnectivityState, String> {
    match s {
        "connected" => Ok(ConnectivityState::Connected),
        "disconnected" => Ok(ConnectivityState::Disconnected),
        "unreachable" => Ok(ConnectivityState::Unreachable),
        other => Err(format!("unknown connectivity: {other}")),
    }
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn require(args: &[String], name: &str) -> Result<String, String> {
    arg_value(args, name).ok_or_else(|| format!("missing {name}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: execseed <add|set-state> --db <path> ...");
        return ExitCode::from(2);
    }
    let cmd = args[0].as_str();
    let rest = &args[1..];
    let db = match require(rest, "--db") {
        Ok(v) => PathBuf::from(v),
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let store = match SqliteStore::open(&db) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("open {}: {e}", db.display());
            return ExitCode::from(1);
        }
    };
    let result: Result<(), String> = match cmd {
        "add" => (|| {
            let execution_id: ExecutionId = require(rest, "--execution-id")?
                .parse()
                .map_err(|e| format!("bad --execution-id: {e}"))?;
            let marker_id: MarkerId = require(rest, "--marker-id")?
                .parse()
                .map_err(|e| format!("bad --marker-id: {e}"))?;
            let participant_id: ParticipantId = require(rest, "--participant-id")?
                .parse()
                .map_err(|e| format!("bad --participant-id: {e}"))?;
            let target_id: TargetId = require(rest, "--target-id")?
                .parse()
                .map_err(|e| format!("bad --target-id: {e}"))?;
            let state = arg_value(rest, "--state")
                .map(|s| parse_state(&s))
                .transpose()?
                .unwrap_or(ExecutionState::Running);
            let connectivity = arg_value(rest, "--connectivity")
                .map(|s| parse_connectivity(&s))
                .transpose()?
                .unwrap_or(ConnectivityState::Connected);
            let e = Execution {
                execution_id,
                marker_id,
                participant_id,
                target_id,
                native_ref: None,
                native_invocation_ref: None,
                initiated_generation: 0,
                state,
                connectivity,
                current_grant_id: None,
                last_observed_at: None,
            };
            store.upsert_execution(&e).map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::json!({
                    "execution_id": execution_id.to_string(),
                    "state": format!("{state:?}").to_lowercase(),
                })
            );
            Ok(())
        })(),
        "set-state" => (|| {
            let execution_id: ExecutionId = require(rest, "--execution-id")?
                .parse()
                .map_err(|e| format!("bad --execution-id: {e}"))?;
            let state_s = require(rest, "--state")?;
            let state = parse_state(&state_s)?;
            let mut e = store
                .get_execution(execution_id)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| "execution not found".to_string())?;
            e.state = state;
            store.upsert_execution(&e).map_err(|e| e.to_string())?;
            println!(
                "{}",
                serde_json::json!({
                    "execution_id": execution_id.to_string(),
                    "state": format!("{state:?}").to_lowercase(),
                })
            );
            Ok(())
        })(),
        other => {
            eprintln!("unknown command: {other}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("execseed {cmd}: {e}");
            ExitCode::from(1)
        }
    }
}
