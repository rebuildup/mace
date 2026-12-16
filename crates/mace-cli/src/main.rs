//! mace — Mace management CLI (TD §11/§19).
//!
//! v0.0.1 scope: local authority serve + marker/participant/target/delivery/
//! evidence/events management + doctor. Exit codes: 0 ok, 1 error,
//! 2 usage (clap), 3 authority unreachable/stale endpoint.

use clap::{Parser, Subcommand};
use mace_core::ids::{DeliveryId, ExecutionId, MarkerId, TransferId};
use mace_protocol::jsonrpc::JsonRpcRequest;
use mace_protocol::methods;
use mace_runtime::net;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

mod daemon;
mod govern;
mod governance;
mod hook;
mod launch;
mod mcp;
mod plugin;
mod service;
mod transfer;
mod watch;

#[derive(Parser)]
#[command(name = "mace", version, about = "Mace coordination tool")]
struct Cli {
    /// Machine-readable JSON output.
    #[arg(long, global = true)]
    json: bool,
    /// Endpoint file override (default: $MACE_STATE_DIR/authority.json or ./.mace/authority.json).
    #[arg(long, global = true)]
    endpoint: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Authority / host lifecycle.
    Authority {
        #[command(subcommand)]
        cmd: AuthorityCmd,
    },
    /// Marker management.
    Marker {
        #[command(subcommand)]
        cmd: MarkerCmd,
    },
    /// Participant management.
    Participant {
        #[command(subcommand)]
        cmd: ParticipantCmd,
    },
    /// Target management.
    Target {
        #[command(subcommand)]
        cmd: TargetCmd,
    },
    /// Delivery inspection.
    Delivery {
        #[command(subcommand)]
        cmd: DeliveryCmd,
    },
    /// Event streams.
    Events {
        #[command(subcommand)]
        cmd: EventsCmd,
    },
    /// Streams listing.
    Streams {
        #[command(subcommand)]
        cmd: StreamsCmd,
    },
    /// Verification evidence.
    Evidence {
        #[command(subcommand)]
        cmd: EvidenceCmd,
    },
    /// Execution state inspection (Unknown means unverified, never guessed).
    Execution {
        #[command(subcommand)]
        cmd: ExecutionCmd,
    },
    /// Native session bindings (resume linkage).
    Session {
        #[command(subcommand)]
        cmd: SessionCmd,
    },
    /// Environment diagnostics.
    Doctor,
    /// Harness lifecycle hook handlers (invoked by plugin hooks).
    Hook {
        #[command(subcommand)]
        cmd: HookCmd,
    },
    /// Harness-native plugin packaging and lifecycle (ADR-0008).
    Plugin {
        #[command(subcommand)]
        cmd: plugin::PluginCmd,
    },
    /// MCP stdio server exposing Mace coordination tools to MCP-capable
    /// harnesses (claude-code `.mcp.json`, codex MCP config) (#158).
    Mcp,
    /// Binding-side watcher: long-poll deliveries per participant→session
    /// binding and dispatch a wake command on arrival (#216).
    Watch {
        /// Wake target: <participant_id>:<namespace>:<session_ref>.
        /// Repeatable.
        #[arg(long = "bind")]
        binds: Vec<String>,
        /// Participant whose active session bindings are resolved via
        /// admin.session.find at startup and added to the watch set.
        /// Repeatable. At least one of --bind/--auto-bind is required.
        #[arg(long = "auto-bind")]
        auto_binds: Vec<String>,
        /// Wake command template. Placeholders: {participant_id}
        /// {session_namespace} {session_ref} {delivery_id} {marker_id}
        /// {payload_ref} {mode}.
        #[arg(long = "wake-command", required = true)]
        wake_command: String,
        /// Per-await server-side wait in milliseconds (default 30000, max 300000).
        #[arg(long, default_value_t = 30_000)]
        await_timeout_ms: u64,
        /// Run a single await cycle per binding and exit (smoke/test mode).
        #[arg(long)]
        once: bool,
        /// Spawn the watcher detached (own session) and return immediately
        /// (#390). For agent harnesses that reap the calling process group.
        #[arg(long)]
        detach: bool,
    },
    /// Goal lifecycle: normal-session entry that bootstraps a Marker (#375).
    Goal {
        #[command(subcommand)]
        cmd: GoalCmd,
    },
    /// Launch a participant session via a configured command template (#376).
    Launch {
        /// Participant UUID the new session joins (auto-registered if absent).
        #[arg(long)]
        participant: String,
        /// Command template; {participant_id}, {marker_id}, {prompt} placeholders.
        #[arg(long)]
        command: String,
        /// Task prompt substituted into {prompt}.
        #[arg(long)]
        prompt: Option<String>,
        /// Prompt file (alternative to --prompt).
        #[arg(long)]
        prompt_file: Option<PathBuf>,
        /// Marker UUID for {marker_id} substitution and the launch record.
        #[arg(long)]
        marker: Option<String>,
        /// Working directory for the spawned session (default: current dir).
        #[arg(long)]
        cwd: Option<PathBuf>,
        /// Log label (default: participant id prefix).
        #[arg(long)]
        label: Option<String>,
        /// Idempotency key for the authority-side spawn record; reuse it
        /// to reconcile a retried launch (default: fresh UUID).
        #[arg(long)]
        operation_id: Option<String>,
        /// Bearer execution issuing the launch (default: resolved from
        /// $MACE_PARTICIPANT_ID's session binding).
        #[arg(long)]
        requester_execution: Option<String>,
    },
    /// Ownership transfer lifecycle (TD §15, #378).
    Transfer {
        #[command(subcommand)]
        cmd: TransferCmd,
    },
    /// Governance tick: mechanical term-boundary + candidate transfer drive (#384).
    Govern {
        #[command(subcommand)]
        cmd: GovernCmd,
    },
}

#[derive(Subcommand)]
enum GovernCmd {
    /// Run one governance pass over markers (or --marker only).
    Tick {
        /// Restrict to one marker UUID.
        #[arg(long)]
        marker: Option<String>,
        /// Command template for launching a worker when no bound candidate
        /// exists ({participant_id} {marker_id} {prompt} placeholders).
        #[arg(long)]
        launch_command: Option<String>,
        /// Prompt template for launched workers.
        #[arg(long)]
        launch_prompt: Option<String>,
        /// Seconds to wait for activation_confirmed per transfer.
        #[arg(long, default_value_t = 120)]
        activate_timeout_secs: u64,
        /// Seconds to wait for a launched session to bind.
        #[arg(long, default_value_t = 60)]
        bind_timeout_secs: u64,
        /// Report decisions without applying them.
        #[arg(long)]
        dry_run: bool,
        /// Repeat the pass every N seconds instead of running once
        /// (unattended governance driver, #388). 0 = single pass.
        #[arg(long)]
        interval_secs: Option<u64>,
        /// Seconds without bearer coordination activity before an Active
        /// marker is driven to reevaluation (#395). 0 = disabled.
        #[arg(long, default_value_t = 0)]
        bearer_stale_secs: u64,
        /// Spawn the governance driver detached (own process group,
        /// MACE_PARTICIPANT_ID scrubbed) and return immediately (#395).
        #[arg(long)]
        detach: bool,
    },
}

#[derive(Subcommand)]
enum TransferCmd {
    /// Run the transfer path: reach Evaluating → quiesce/candidate checks →
    /// transfer_selected → commit → activation delivery → await confirm.
    /// Resume a Transferring marker with --transfer + --to-execution.
    Run {
        /// Marker UUID.
        #[arg(long)]
        marker: String,
        /// Candidate bearer execution UUID.
        #[arg(long)]
        to_execution: Option<String>,
        /// Candidate participant UUID (resolved via admin.session.find).
        #[arg(long)]
        to_participant: Option<String>,
        /// In-flight transfer UUID (required when resuming Transferring).
        #[arg(long)]
        transfer: Option<String>,
        /// Transfer reason recorded in the activation brief.
        #[arg(long, default_value = "ownership transfer")]
        reason: String,
        /// Seconds to wait for activation_confirmed (0 = report pending).
        #[arg(long, default_value_t = 120)]
        activate_timeout_secs: u64,
        /// Commit only; skip the activation delivery.
        #[arg(long)]
        no_activate: bool,
    },
}

#[derive(Subcommand)]
enum GoalCmd {
    /// Start a goal: create the Marker + ObjectiveAnchor, acquire ownership
    /// for the caller's bound session (bearer), and deliver the goal brief.
    Start {
        /// Goal text given in the normal development session.
        #[arg(long)]
        goal: String,
        /// Policy reference.
        #[arg(long, default_value = "default")]
        policy: String,
        /// Bearer participant UUID (default: $MACE_PARTICIPANT_ID).
        #[arg(long)]
        participant: Option<String>,
        /// Acceptance reference (repeatable).
        #[arg(long = "acceptance")]
        acceptances: Vec<String>,
        /// Explicit objective anchor JSON (overrides the derived anchor).
        #[arg(long)]
        anchor: Option<String>,
        /// Verification policy JSON ({max_consecutive_failures, verifiers:[{acceptance_ref, verifier_id, artifact_ref?, commit_oid?}]}).
        #[arg(long)]
        verification_policy: Option<String>,
        /// Skip the initial goal-brief delivery to the bearer.
        #[arg(long)]
        no_brief: bool,
    },
    /// Finish a goal: drive the marker through Evaluating and close it when
    /// every mandatory acceptance ref has current passing evidence (#386).
    Finish {
        /// Marker UUID to finish.
        marker: String,
    },
}

#[derive(Subcommand)]
enum HookCmd {
    /// SessionStart hook.
    SessionStart {
        /// Harness namespace used for automatic session attribution.
        #[arg(long)]
        namespace: Option<String>,
    },
    /// UserPromptSubmit hook.
    PromptSubmit {
        /// Harness namespace used for session coordinate reporting.
        #[arg(long)]
        namespace: Option<String>,
    },
    /// Stop hook.
    Stop {
        /// Harness namespace used for session coordinate reporting.
        #[arg(long)]
        namespace: Option<String>,
    },
}

#[derive(Subcommand)]
enum AuthorityCmd {
    /// Run the authority + host loop on loopback until stopped.
    Serve {
        /// SQLite database path.
        #[arg(long, default_value = ".mace/authority.db")]
        db: PathBuf,
        /// Endpoint file path.
        #[arg(long)]
        endpoint: Option<PathBuf>,
        /// Fixed loopback port (default: ephemeral). Pinning a port keeps
        /// endpoint copies valid across authority restarts (#170).
        #[arg(long)]
        port: Option<u16>,
        /// Advisory runner kind for `admin.marker.advise` (M1-10):
        /// `claude-code` or `opencode`; absent means deterministic fallback only.
        #[arg(long)]
        advisory_runner: Option<String>,
        /// Program for the advisory runner (default: `claude`; pass
        /// `--advisory-program opencode` with `--advisory-runner opencode`).
        #[arg(long, default_value = "claude")]
        advisory_program: String,
        /// Extra leading args for the advisory program (e.g. a credential
        /// wrapper route), placed before the binding-owned run flags.
        #[arg(long = "advisory-arg")]
        advisory_args: Vec<String>,
        /// Working directory for advisory sessions (default: current dir).
        #[arg(long)]
        advisory_cwd: Option<PathBuf>,
    },
    /// Report authority endpoint status (running pid/port or stopped reason).
    Status,
    /// Start the authority if the endpoint is missing or stale (idempotent).
    Ensure,
    /// Register OS autostart for this project's authority (login start).
    Install {
        /// Print the service definition without applying it.
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove the OS autostart registration for this project's authority.
    Uninstall {
        /// Print what would be removed without applying it.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum MarkerCmd {
    /// Create a marker.
    Create {
        /// Policy reference.
        #[arg(long)]
        policy: String,
        /// Objective anchor JSON ({source_kind, source_ref, revision, content_digest, acceptance_refs}).
        #[arg(long)]
        anchor: Option<String>,
        /// Verification policy JSON ({max_consecutive_failures, verifiers:[{acceptance_ref, verifier_id, artifact_ref?, commit_oid?}]}).
        #[arg(long)]
        verification_policy: Option<String>,
    },
    /// Inspect a marker.
    Inspect { marker_id: String },
    /// List markers, optionally filtered by status.
    List {
        #[arg(long)]
        status: Option<String>,
    },
    /// Stop (authorized closure of) a marker.
    Stop {
        marker_id: String,
        #[arg(long, default_value = "closed via mace cli")]
        reason: String,
    },
    /// Apply one MarkerEvent through the domain transition (Stage-1 feasibility, #98).
    /// Event JSON uses the domain tag, e.g. {"event":"ordinary_boundary","renew_allowed":true}
    Event {
        marker_id: String,
        /// MarkerEvent JSON.
        #[arg(long)]
        event: String,
    },
    /// Commit an ownership transfer while Transferring (TD 15 step 3).
    Commit {
        marker_id: String,
        /// Transfer UUID from the transfer_selected event.
        #[arg(long)]
        transfer: String,
        /// New bearer execution UUID.
        #[arg(long)]
        bearer: String,
    },
    /// Run the deterministic mandatory-policy evaluation (read-only;
    /// reports the decision and reason, e.g. Blocked cause).
    Evaluate {
        marker_id: String,
        /// Assert an external reevaluation trigger the store cannot see.
        #[arg(long)]
        forced: bool,
    },
    /// Run one advisory cycle (TD 10). Without --apply this is read-only
    /// and reports the proposal or deterministic fallback.
    Advise {
        marker_id: String,
        /// Advisory trigger: consecutive_term_cap|
        /// consecutive_verification_failures|trusted_notification|
        /// finish_request|undecidable (default: undecidable).
        #[arg(long, default_value = "undecidable")]
        trigger: String,
        /// Commit the outcome's marker event through the CAS-guarded path.
        #[arg(long)]
        apply: bool,
    },
}

#[derive(Subcommand)]
enum ParticipantCmd {
    /// Register a participant from a JSON file.
    Register { file: PathBuf },
    /// Inspect a participant.
    Inspect { participant_id: String },
    /// List registered participants.
    List,
    /// Identify the participant this session serves (#399). Resolves the
    /// caller's session coordinates from hook-written pointer files (or
    /// --session) and looks up the active session binding. When the
    /// session is not yet bound, --participant binds it via
    /// admin.session.auto_bind — the path for harnesses that sanitize
    /// MACE_PARTICIPANT_ID out of the agent's shell.
    Current {
        /// Session coordinates as <namespace>:<session_ref>. Auto-detected
        /// from hook pointer files when exactly one session is recorded.
        #[arg(long)]
        session: Option<String>,
        /// Participant UUID to bind this session to.
        #[arg(long)]
        participant: Option<String>,
    },
}

#[derive(Subcommand)]
enum TargetCmd {
    /// Register a target from a JSON file.
    Add { file: PathBuf },
    /// Inspect a target.
    Inspect { target_id: String },
}

#[derive(Subcommand)]
enum DeliveryCmd {
    /// Submit a delivery from a JSON file (WireDelivery shape).
    Submit { file: PathBuf },
    /// Send a delivery without hand-writing WireDelivery JSON: ids and the
    /// expected marker generation are resolved automatically (#103).
    Send {
        /// Marker UUID the delivery is attributed to.
        #[arg(long)]
        marker: String,
        /// Addressed participant UUID.
        #[arg(long)]
        participant: Option<String>,
        /// Address the marker mailbox instead of a participant.
        #[arg(long)]
        mailbox: bool,
        /// Delivery mode: normal|activation|native_reply.
        #[arg(long, default_value = "normal")]
        mode: String,
        /// Payload reference.
        #[arg(long)]
        payload_ref: String,
        /// Execution UUID (default: generated).
        #[arg(long)]
        execution: Option<String>,
        /// Expected marker generation (default: current generation).
        #[arg(long)]
        generation: Option<u64>,
        /// Payload digest override (default: sha256 of payload_ref).
        #[arg(long)]
        payload_digest: Option<String>,
        /// Originator participant UUID (recorded for ownership attribution).
        #[arg(long)]
        from: Option<String>,
        /// Delivery UUID this reply answers (native_reply correlation).
        #[arg(long)]
        reply_to: Option<String>,
    },
    /// Inspect a delivery.
    Inspect { delivery_id: String },
    /// List deliveries (receiver-side mailbox discovery).
    List {
        /// Filter by marker id.
        #[arg(long)]
        marker: Option<String>,
        /// Filter by participant address.
        #[arg(long)]
        participant: Option<String>,
        /// Filter by state (pending|dispatching|host_accepted|delivered|consumed|failed|unknown).
        #[arg(long)]
        state: Option<String>,
        /// Only deliveries replying to this delivery id.
        #[arg(long)]
        reply_to: Option<String>,
        /// Max results.
        #[arg(long)]
        limit: Option<u32>,
    },
    /// Show the full durable delivery record.
    Get { delivery_id: String },
    /// Wait (server-side long-poll) for a matching delivery.
    Await {
        /// Wait for one specific delivery id (e.g. --delivery <id> --states consumed).
        #[arg(long)]
        delivery: Option<String>,
        /// Filter by participant address.
        #[arg(long)]
        participant: Option<String>,
        /// Filter by marker id.
        #[arg(long)]
        marker: Option<String>,
        /// Comma-separated states to wait for.
        #[arg(long)]
        states: Option<String>,
        /// Only deliveries replying to this delivery id.
        #[arg(long)]
        reply_to: Option<String>,
        /// Max wait in milliseconds.
        #[arg(long, default_value_t = 30000)]
        timeout_ms: u64,
    },
    /// Report a delivery state-machine event (host/binding driver).
    Transition {
        delivery_id: String,
        /// Event: dispatch_persisted|host_durable_receipt|native_accepted|
        /// native_rejected|outcome_uncertain|connection_lost|reconciled|retry_permitted|completion_observed
        #[arg(long)]
        event: String,
        /// Optional actor label for the transition log.
        #[arg(long)]
        actor: Option<String>,
        /// For reconciled events: target state.
        #[arg(long)]
        to: Option<String>,
    },
    /// Complete a delivered delivery with an optional result reference.
    Complete {
        delivery_id: String,
        /// Result reference (CAS ref or inline locator).
        #[arg(long)]
        result_ref: Option<String>,
        /// Result payload digest.
        #[arg(long)]
        result_digest: Option<String>,
        #[arg(long)]
        actor: Option<String>,
    },
}

#[derive(Subcommand)]
enum EventsCmd {
    /// Read events after a sequence.
    Read {
        stream_id: String,
        #[arg(long, default_value_t = 0)]
        after: u64,
        #[arg(long, default_value_t = 200)]
        limit: u32,
    },
    /// Acknowledge contiguous events.
    Ack {
        stream_id: String,
        last_contiguous_seq: u64,
    },
}

#[derive(Subcommand)]
enum StreamsCmd {
    /// List event streams.
    List,
}

#[derive(Subcommand)]
enum EvidenceCmd {
    /// Record verification evidence from a JSON file (WireVerificationResult shape).
    Record {
        /// Print a WireVerificationResult JSON template and exit.
        #[arg(long)]
        example: bool,
        /// Path to the evidence JSON file. Required unless --example is given.
        file: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum ExecutionCmd {
    /// Inspect execution state; `unknown` means unverified, never guessed.
    Inspect {
        /// Execution UUID.
        execution_id: String,
    },
}

#[derive(Subcommand)]
enum SessionCmd {
    /// Reserve a native session binding for an execution (resume linkage).
    Bind {
        /// Session namespace (e.g. acp, claude-code, opencode, cli).
        #[arg(long)]
        namespace: String,
        /// Native session reference (harness-specific resume id).
        #[arg(long)]
        session_ref: String,
        /// Execution UUID the session belongs to.
        #[arg(long)]
        execution: String,
        /// Participant ID for admin.session.find resolution when no
        /// executions row exists yet (#240). Optional.
        #[arg(long)]
        participant: Option<String>,
    },
    /// Resolve the active native session for an execution.
    Get {
        /// Execution UUID.
        #[arg(long)]
        execution: String,
    },
    /// Resolve active session bindings for a participant (#234).
    Find {
        /// Participant ID (e.g. pid-xxx).
        #[arg(long)]
        participant: String,
    },
    /// Record a liveness heartbeat for this session's participant (#399).
    /// Resolves caller identity from MACE_PARTICIPANT_ID or the single
    /// hook-written session pointer, so sanitized harness shells can
    /// heartbeat during long generation bursts without a coordination RPC.
    Touch,
}

fn endpoint(cli: &Cli) -> PathBuf {
    cli.endpoint
        .clone()
        .or_else(|| std::env::var_os("MACE_ENDPOINT").map(PathBuf::from))
        .unwrap_or_else(net::default_endpoint_path)
}

pub(crate) fn emit(
    json_out: bool,
    value: &Value,
    human: impl FnOnce(&Value) -> String,
) -> ExitCode {
    if json_out {
        println!("{}", serde_json::to_string_pretty(value).unwrap());
    } else {
        println!("{}", human(value));
    }
    ExitCode::SUCCESS
}

/// Methods that must NOT refresh participant liveness (#395): wake-claim
/// calls are watcher-internal machinery (watchers bypass `crate::rpc`
/// entirely, but denylisting keeps a future CLI surface safe), and a
/// surviving detached watcher must not mask its bearer's death. Agent
/// `delivery await` DOES count — a bearer blocked in await is alive.
fn liveness_touch_denied(method: &str) -> bool {
    matches!(
        method,
        m if m == methods::method::DELIVERY_WAKE_CLAIM
            || m == methods::method::DELIVERY_WAKE_RELEASE
            || m == methods::method::DELIVERY_WAKE_CLAIMS
            || m == methods::method::HOST_STATUS
            || m == methods::method::ADMIN_SESSION_TOUCH_PARTICIPANT
    )
}

/// `delivery await --participant <id>` is a self-serve receive: the
/// awaiting process acts as that participant, so the parameter also proves
/// liveness when the harness strips MACE_PARTICIPANT_ID from tool-call
/// environments (e.g. `codex exec` shell tools, #397).
fn liveness_participant_fallback(method: &str, params: &Value) -> Option<String> {
    if method != methods::method::DELIVERY_AWAIT {
        return None;
    }
    params
        .get("participant_id")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Best-effort bearer/participant heartbeat (#395): any successful
/// coordination RPC from a session carrying MACE_PARTICIPANT_ID marks its
/// bindings as observed. Detached governance drivers scrub the variable
/// so they cannot impersonate liveness.
fn touch_liveness(ep: &Path, method: &str, params: &Value) {
    if liveness_touch_denied(method) {
        return;
    }
    let pid = std::env::var("MACE_PARTICIPANT_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| liveness_participant_fallback(method, params));
    let Some(pid) = pid else {
        return;
    };
    let req = JsonRpcRequest::new(
        methods::method::ADMIN_SESSION_TOUCH_PARTICIPANT,
        json!({"participant_id": pid}),
    );
    // Fire-and-forget with a short cap; liveness must never slow or fail
    // the caller's actual command.
    let _ = net::rpc_timeout(ep, &req, std::time::Duration::from_millis(1500));
}

pub(crate) fn rpc(ep: &Path, method: &str, params: Value) -> Result<Value, ExitCode> {
    let req = JsonRpcRequest::new(method, params.clone());
    // TD 12.3: state-changing methods are journaled by operation_id; mint
    // one per invocation so transport retries replay instead of duplicating.
    let req = if mace_runtime::authority::requires_operation_id(method) {
        req.with_operation(mace_core::ids::OperationId::new())
    } else {
        req
    };
    // Long-poll methods need a client read timeout beyond the server wait.
    let read_timeout = if method == methods::method::DELIVERY_AWAIT {
        let wait_ms = params
            .get("timeout_ms")
            .and_then(Value::as_u64)
            .unwrap_or(30_000)
            .min(300_000);
        std::time::Duration::from_millis(wait_ms + 15_000)
    } else {
        std::time::Duration::from_secs(30)
    };
    match net::rpc_failover(ep, &req, read_timeout) {
        Ok(v) => {
            touch_liveness(ep, method, &params);
            Ok(v)
        }
        Err(e) => {
            // Authority not running: try one on-demand spawn, then retry.
            if matches!(&e, net::RpcError::Connect(_)) && !daemon::autostart_disabled() {
                let _ = daemon::ensure(ep, daemon::READY_TIMEOUT);
                if let Ok(v) = net::rpc_failover(ep, &req, read_timeout) {
                    touch_liveness(ep, method, &params);
                    return Ok(v);
                }
            }
            eprintln!("error: {e}");
            Err(match e {
                net::RpcError::Connect(_) => ExitCode::from(3),
                _ => ExitCode::FAILURE,
            })
        }
    }
}

/// `mace participant current` — identify the participant this session
/// serves (#399). Session coordinates come from `--session` or the
/// hook-written pointer files next to the endpoint; the participant
/// itself always comes from the authority's active session binding, or
/// is established via `admin.session.auto_bind` when `--participant` is
/// given (the env-sanitized harness bootstrap path).
fn participant_current(
    ep: &Path,
    json_out: bool,
    session: Option<String>,
    participant: Option<String>,
) -> ExitCode {
    let (namespace, session_ref) = match session {
        Some(spec) => match hook::session_pointer::parse_coords(&spec) {
            Some(coords) => coords,
            None => {
                eprintln!("error: --session must be <namespace>:<session_ref>");
                return ExitCode::from(2);
            }
        },
        None => match resolve_session_pointer(ep) {
            PointerResolution::Unique(ns, sr) => (ns, sr),
            PointerResolution::NoPointers | PointerResolution::Unmatched => {
                eprintln!(
                    "error: cannot identify this session — no hook session pointer proves the caller; run inside a hooked harness session or pass --session <namespace>:<session_ref>"
                );
                return ExitCode::from(2);
            }
            PointerResolution::Ambiguous(candidates) => {
                eprintln!(
                    "error: cannot prove which session is yours — several sessions share this harness process; pass --session <namespace>:<session_ref>:"
                );
                for (ns, sr) in candidates {
                    eprintln!("  {ns}:{sr}");
                }
                return ExitCode::from(2);
            }
        },
    };
    let coords_label = hook::session_pointer::format_coords(&namespace, &session_ref);

    if let Some(pid) = participant {
        let pid_typed: mace_core::ids::ParticipantId = match pid.parse() {
            Ok(id) => id,
            Err(e) => {
                eprintln!("error: invalid --participant UUID: {e}");
                return ExitCode::from(2);
            }
        };
        return match rpc(
            ep,
            methods::method::ADMIN_SESSION_AUTO_BIND,
            json!({
                "session_namespace": namespace,
                "session_ref": session_ref,
                "participant_id": pid_typed,
            }),
        ) {
            Ok(r) => emit(json_out, &r, |_| {
                format!("participant {pid} bound to session {coords_label}")
            }),
            Err(c) => c,
        };
    }

    match rpc(
        ep,
        methods::method::ADMIN_SESSION_RESOLVE,
        json!({
            "session_namespace": namespace,
            "session_ref": session_ref,
        }),
    ) {
        Ok(r) => {
            let binding = &r["binding"];
            if binding.is_null() {
                eprintln!(
                    "error: session {coords_label} has no active binding; pass --participant <uuid> to bind it"
                );
                return ExitCode::FAILURE;
            }
            match binding["participant_id"].as_str() {
                Some(pid) => emit(json_out, &r, |_| format!("participant {pid}")),
                None => {
                    eprintln!(
                        "error: session {coords_label} is bound but its participant is unknown; pass --participant <uuid>"
                    );
                    ExitCode::FAILURE
                }
            }
        }
        Err(c) => c,
    }
}

/// Outcome of resolving the caller's own session from hook-written
/// pointers (#432).
enum PointerResolution {
    /// No pointer files recorded at all.
    NoPointers,
    /// Pointers exist but none prove this caller's ancestry — the caller
    /// is outside every recorded session (plain shell, dead session, or
    /// pre-upgrade pointer without ancestry).
    Unmatched,
    /// Several sessions share the caller's harness ancestry; any choice
    /// would mis-attribute, so callers must refuse or take an explicit
    /// --session/--participant.
    Ambiguous(Vec<(String, String)>),
    /// Exactly one session's hook ancestry proves the caller.
    Unique(String, String),
}

/// Resolve which recorded session the calling process belongs to. Proof
/// is descent from the recorded session host process (pid + start
/// timestamp), never recency or ancestor counting: shared server/root
/// pids are infrastructure and cannot identify a session (#432).
/// Timestamps, binding order and "first seen" are not identity.
fn resolve_session_pointer(ep: &Path) -> PointerResolution {
    let pointers = hook::session_pointer::scan(ep);
    if pointers.is_empty() {
        return PointerResolution::NoPointers;
    }
    let matched =
        hook::session_pointer::resolve_caller(&pointers, &hook::session_pointer::ancestor_procs());
    // Collapse pointers that describe the SAME session: identical
    // session host + native session ref under different namespace
    // labels (e.g. codex and claude-code plugins both enabled). Those
    // are one session, not an ambiguity; coords are disambiguated by
    // which namespace actually holds a binding.
    let winners: Vec<usize> = match matched {
        hook::session_pointer::CallerMatch::NoMatch => return PointerResolution::Unmatched,
        hook::session_pointer::CallerMatch::Unique(i) => vec![i],
        hook::session_pointer::CallerMatch::Ambiguous(idxs) => idxs,
    };
    let mut groups: Vec<Vec<usize>> = Vec::new();
    'outer: for i in winners {
        let p = &pointers[i];
        for g in groups.iter_mut() {
            let q = &pointers[g[0]];
            if q.session_pid == p.session_pid
                && q.session_started == p.session_started
                && q.session_ref == p.session_ref
            {
                g.push(i);
                continue 'outer;
            }
        }
        groups.push(vec![i]);
    }
    if groups.len() > 1 {
        return PointerResolution::Ambiguous(
            groups
                .iter()
                .map(|g| {
                    let p = &pointers[g[0]];
                    (p.session_namespace.clone(), p.session_ref.clone())
                })
                .collect(),
        );
    }
    // Prefer coords whose namespace already holds a binding; fall back
    // to the first recorded coords so auto_bind can establish one.
    let mut fallback = None;
    let mut bound: Vec<(String, String)> = Vec::new();
    for &i in &groups[0] {
        let p = &pointers[i];
        let coords = (p.session_namespace.clone(), p.session_ref.clone());
        if fallback.is_none() {
            fallback = Some(coords.clone());
        }
        let resolved = rpc(
            ep,
            methods::method::ADMIN_SESSION_RESOLVE,
            json!({
                "session_namespace": coords.0,
                "session_ref": coords.1,
            }),
        )
        .ok()
        .filter(|r| r["binding"]["participant_id"].is_string());
        if resolved.is_some() {
            bound.push(coords);
        }
    }
    match bound.first().or(fallback.as_ref()) {
        Some((ns, sr)) => PointerResolution::Unique(ns.clone(), sr.clone()),
        None => PointerResolution::Unmatched,
    }
}

/// Bearer participant for `goal start` when neither `--participant` nor
/// `MACE_PARTICIPANT_ID` is present (#346 audit): resolve the caller's
/// hook-written session pointer. A bound session reuses its participant;
/// an unbound session auto-binds a fresh participant id, so normal goal
/// entry needs no manual identity step. Returns the participant and the
/// session coordinates for binding disambiguation.
fn bearer_from_session_pointer(
    ep: &Path,
) -> Result<(mace_core::ids::ParticipantId, Option<(String, String)>), ExitCode> {
    let (namespace, session_ref) = match resolve_session_pointer(ep) {
        PointerResolution::Unique(ns, sr) => (ns, sr),
        PointerResolution::NoPointers | PointerResolution::Unmatched => {
            eprintln!(
                "error: bearer participant required — pass --participant <uuid>, set MACE_PARTICIPANT_ID, or run inside a hooked harness session"
            );
            return Err(ExitCode::from(2));
        }
        PointerResolution::Ambiguous(candidates) => {
            eprintln!(
                "error: cannot prove which session is yours — several sessions share this harness process; pass --participant <uuid>:"
            );
            for (ns, sr) in candidates {
                eprintln!("  {ns}:{sr}");
            }
            return Err(ExitCode::from(2));
        }
    };
    let coords = Some((namespace.clone(), session_ref.clone()));
    match rpc(
        ep,
        methods::method::ADMIN_SESSION_RESOLVE,
        json!({
            "session_namespace": namespace.clone(),
            "session_ref": session_ref.clone(),
        }),
    ) {
        Ok(r) => {
            let binding = &r["binding"];
            if binding.is_null() {
                let pid = mace_core::ids::ParticipantId::new();
                rpc(
                    ep,
                    methods::method::ADMIN_SESSION_AUTO_BIND,
                    json!({
                        "session_namespace": namespace,
                        "session_ref": session_ref,
                        "participant_id": pid,
                    }),
                )?;
                Ok((pid, coords))
            } else {
                match binding["participant_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                {
                    Some(pid) => Ok((pid, coords)),
                    None => {
                        eprintln!(
                            "error: session is bound but its participant is unknown; pass --participant <uuid>"
                        );
                        Err(ExitCode::FAILURE)
                    }
                }
            }
        }
        Err(c) => Err(c),
    }
}

/// `mace session touch` (#399): explicit liveness heartbeat. Identity
/// resolution mirrors `participant current`: MACE_PARTICIPANT_ID first,
/// then the single hook-written session pointer (the sanitized-harness
/// path). Touching via the pointer keeps working mid-generation when no
/// coordination RPC is flowing.
fn session_touch(ep: &Path, json_out: bool) -> ExitCode {
    let pid = std::env::var("MACE_PARTICIPANT_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| match resolve_session_pointer(ep) {
            PointerResolution::Unique(namespace, session_ref) => rpc(
                ep,
                methods::method::ADMIN_SESSION_RESOLVE,
                json!({
                    "session_namespace": namespace,
                    "session_ref": session_ref,
                }),
            )
            .ok()
            .and_then(|r| r["binding"]["participant_id"].as_str().map(str::to_string)),
            _ => None,
        });
    let Some(pid) = pid else {
        eprintln!(
            "error: cannot resolve caller participant; run inside a hooked session or set MACE_PARTICIPANT_ID"
        );
        return ExitCode::from(2);
    };
    match rpc(
        ep,
        methods::method::ADMIN_SESSION_TOUCH_PARTICIPANT,
        json!({"participant_id": pid}),
    ) {
        Ok(r) => emit(json_out, &r, |_| {
            format!("heartbeat recorded for participant {pid}")
        }),
        Err(c) => c,
    }
}

fn read_json_file(path: &PathBuf) -> Result<Value, ExitCode> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        eprintln!("error: cannot read {}: {e}", path.display());
        ExitCode::FAILURE
    })?;
    serde_json::from_str(&text).map_err(|e| {
        eprintln!("error: invalid JSON in {}: {e}", path.display());
        ExitCode::FAILURE
    })
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let ep = endpoint(&cli);
    let json_out = cli.json;
    match cli.command {
        Command::Authority { cmd } => authority_cmd(&ep, json_out, cmd),
        Command::Marker { cmd } => marker_cmd(&ep, json_out, cmd),
        Command::Participant { cmd } => match cmd {
            ParticipantCmd::Register { file } => {
                let v = match read_json_file(&file) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                match rpc(
                    &ep,
                    methods::method::ADMIN_PARTICIPANT_REGISTER,
                    json!({"participant": v}),
                ) {
                    Ok(r) => emit(json_out, &r, |_| "participant registered".into()),
                    Err(c) => c,
                }
            }
            ParticipantCmd::List => {
                match rpc(&ep, methods::method::ADMIN_PARTICIPANT_LIST, json!({})) {
                    Ok(r) => emit(json_out, &r, |v| {
                        let n = v["participants"].as_array().map_or(0, Vec::len);
                        format!("{n} participant(s)")
                    }),
                    Err(c) => c,
                }
            }
            ParticipantCmd::Current {
                session,
                participant,
            } => participant_current(&ep, json_out, session, participant),
            ParticipantCmd::Inspect { participant_id } => {
                match rpc(
                    &ep,
                    methods::method::ADMIN_PARTICIPANT_GET,
                    json!({"participant_id": participant_id}),
                ) {
                    Ok(r) => emit(json_out, &r, |v| {
                        v.pointer("/participant/status")
                            .and_then(Value::as_str)
                            .map(|s| {
                                format!("participant {}: {}", v["participant"]["participant_id"], s)
                            })
                            .unwrap_or_else(|| serde_json::to_string_pretty(v).unwrap())
                    }),
                    Err(c) => c,
                }
            }
        },
        Command::Target { cmd } => match cmd {
            TargetCmd::Add { file } => {
                let v = match read_json_file(&file) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                match rpc(
                    &ep,
                    methods::method::ADMIN_TARGET_REGISTER,
                    json!({"target": v}),
                ) {
                    Ok(r) => emit(json_out, &r, |_| "target registered".into()),
                    Err(c) => c,
                }
            }
            TargetCmd::Inspect { target_id } => {
                match rpc(
                    &ep,
                    methods::method::ADMIN_TARGET_GET,
                    json!({"target_id": target_id}),
                ) {
                    Ok(r) => emit(json_out, &r, |v| {
                        v.pointer("/target/identity_fingerprint")
                            .and_then(Value::as_str)
                            .map(|s| {
                                format!("target {}: fingerprint {s}", v["target"]["target_id"])
                            })
                            .unwrap_or_else(|| serde_json::to_string_pretty(v).unwrap())
                    }),
                    Err(c) => c,
                }
            }
        },
        Command::Delivery { cmd } => match cmd {
            DeliveryCmd::Submit { file } => {
                let v = match read_json_file(&file) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                match rpc(
                    &ep,
                    methods::method::DELIVERY_SUBMIT,
                    json!({"delivery": v}),
                ) {
                    Ok(r) => emit(json_out, &r, |v| {
                        format!(
                            "delivery {}: {}{}",
                            v["delivery_id"].as_str().unwrap_or("?"),
                            v["state"].as_str().unwrap_or("?"),
                            if v["replayed"].as_bool() == Some(true) {
                                " (replayed)"
                            } else {
                                ""
                            }
                        )
                    }),
                    Err(c) => c,
                }
            }
            DeliveryCmd::Send {
                marker,
                participant,
                mailbox,
                mode,
                payload_ref,
                execution,
                generation,
                payload_digest,
                from,
                reply_to,
            } => {
                let marker_id: MarkerId = match marker.parse() {
                    Ok(id) => id,
                    Err(e) => {
                        eprintln!("error: invalid --marker UUID: {e}");
                        return ExitCode::from(2);
                    }
                };
                let address = match (participant, mailbox) {
                    (Some(p), false) => match p.parse::<mace_core::ids::ParticipantId>() {
                        Ok(pid) => json!({"kind": "participant", "participant_id": pid}),
                        Err(e) => {
                            eprintln!("error: invalid --participant UUID: {e}");
                            return ExitCode::from(2);
                        }
                    },
                    (None, true) => json!({"kind": "marker"}),
                    (Some(_), true) => {
                        eprintln!("error: --participant and --mailbox are mutually exclusive");
                        return ExitCode::from(2);
                    }
                    (None, false) => {
                        eprintln!("error: one of --participant <uuid> or --mailbox is required");
                        return ExitCode::from(2);
                    }
                };
                let mode = match mode.as_str() {
                    "normal" => "normal",
                    "activation" => "activation",
                    "native_reply" => "native_reply",
                    other => {
                        eprintln!(
                            "error: unknown --mode '{other}' (normal|activation|native_reply)"
                        );
                        return ExitCode::from(2);
                    }
                };
                let expected_generation = match generation {
                    Some(g) => g,
                    None => match rpc(
                        &ep,
                        methods::method::ADMIN_MARKER_GET,
                        json!({"marker_id": marker_id}),
                    ) {
                        Ok(r) => r["marker"]["current_generation"].as_u64().unwrap_or(0),
                        Err(c) => return c,
                    },
                };
                let execution_id = match execution {
                    Some(e) => match e.parse::<ExecutionId>() {
                        Ok(id) => id,
                        Err(err) => {
                            eprintln!("error: invalid --execution UUID: {err}");
                            return ExitCode::from(2);
                        }
                    },
                    None => ExecutionId::new(),
                };
                let digest = payload_digest.unwrap_or_else(|| {
                    let h = Sha256::digest(payload_ref.as_bytes());
                    format!(
                        "sha256:{}",
                        h.iter().map(|b| format!("{b:02x}")).collect::<String>()
                    )
                });
                // Default originator attribution to the harness participant
                // identity injected by `mace hook` (MACE_PARTICIPANT_ID),
                // then to the session pointer's bound participant when the
                // caller's session is provably unique (#432). Ambiguous or
                // unmatched pointers leave originator unset rather than
                // mis-attribute the delivery to another session.
                let from = from
                    .or_else(|| std::env::var("MACE_PARTICIPANT_ID").ok())
                    .or_else(|| match resolve_session_pointer(&ep) {
                        PointerResolution::Unique(ns, sr) => rpc(
                            &ep,
                            methods::method::ADMIN_SESSION_RESOLVE,
                            json!({
                                "session_namespace": ns,
                                "session_ref": sr,
                            }),
                        )
                        .ok()
                        .and_then(|r| r["binding"]["participant_id"].as_str().map(str::to_string)),
                        _ => None,
                    });
                let originator = match from {
                    Some(f) => match f.parse::<mace_core::ids::ParticipantId>() {
                        Ok(pid) => Some(json!(pid)),
                        Err(e) => {
                            eprintln!("error: invalid --from/MACE_PARTICIPANT_ID UUID: {e}");
                            return ExitCode::from(2);
                        }
                    },
                    None => None,
                };
                let mut delivery = json!({
                    "delivery_id": DeliveryId::new(),
                    "marker_id": marker_id,
                    "execution_id": execution_id,
                    "expected_generation": expected_generation,
                    "address": address,
                    "mode": mode,
                    "payload_ref": payload_ref,
                    "payload_digest": digest,
                });
                if let Some(o) = originator {
                    delivery["originator"] = o;
                }
                if let Some(rt) = reply_to {
                    match rt.parse::<DeliveryId>() {
                        Ok(id) => delivery["reply_to"] = json!(id),
                        Err(e) => {
                            eprintln!("error: invalid --reply-to UUID: {e}");
                            return ExitCode::from(2);
                        }
                    }
                }
                match rpc(
                    &ep,
                    methods::method::DELIVERY_SUBMIT,
                    json!({"delivery": delivery}),
                ) {
                    Ok(r) => emit(json_out, &r, |v| {
                        format!(
                            "delivery {}: {}{}",
                            v["delivery_id"].as_str().unwrap_or("?"),
                            v["state"].as_str().unwrap_or("?"),
                            if v["replayed"].as_bool() == Some(true) {
                                " (replayed)"
                            } else {
                                ""
                            }
                        )
                    }),
                    Err(c) => c,
                }
            }
            DeliveryCmd::Inspect { delivery_id } => {
                match rpc(
                    &ep,
                    methods::method::DELIVERY_INSPECT,
                    json!({"delivery_id": delivery_id}),
                ) {
                    Ok(r) => emit(json_out, &r, |v| {
                        format!(
                            "delivery {}: {}",
                            v["delivery_id"].as_str().unwrap_or("?"),
                            v["state"]
                        )
                    }),
                    Err(c) => c,
                }
            }
            DeliveryCmd::List {
                marker,
                participant,
                state,
                reply_to,
                limit,
            } => {
                let mut params = serde_json::Map::new();
                if let Some(m) = marker {
                    params.insert("marker_id".into(), json!(m));
                }
                if let Some(p) = participant {
                    params.insert("participant_id".into(), json!(p));
                }
                if let Some(s) = state {
                    params.insert("state".into(), json!(s));
                }
                if let Some(rt) = reply_to {
                    params.insert("reply_to".into(), json!(rt));
                }
                if let Some(l) = limit {
                    params.insert("limit".into(), json!(l));
                }
                match rpc(&ep, methods::method::DELIVERY_LIST, Value::Object(params)) {
                    Ok(r) => emit(json_out, &r, |v| {
                        let n = v["deliveries"].as_array().map_or(0, Vec::len);
                        format!("{n} delivery(ies)")
                    }),
                    Err(c) => c,
                }
            }
            DeliveryCmd::Get { delivery_id } => match rpc(
                &ep,
                methods::method::DELIVERY_GET,
                json!({"delivery_id": delivery_id}),
            ) {
                Ok(r) => emit(json_out, &r, |v| {
                    format!(
                        "delivery {}: {}",
                        v["delivery"]["delivery_id"], v["delivery"]["state"]
                    )
                }),
                Err(c) => c,
            },
            DeliveryCmd::Await {
                delivery,
                participant,
                marker,
                states,
                reply_to,
                timeout_ms,
            } => {
                let mut params = serde_json::Map::new();
                params.insert("timeout_ms".into(), json!(timeout_ms));
                if let Some(d) = delivery {
                    params.insert("delivery_id".into(), json!(d));
                }
                if let Some(p) = participant {
                    params.insert("participant_id".into(), json!(p));
                }
                if let Some(m) = marker {
                    params.insert("marker_id".into(), json!(m));
                }
                if let Some(rt) = reply_to {
                    params.insert("reply_to".into(), json!(rt));
                }
                if let Some(s) = states {
                    params.insert(
                        "states".into(),
                        json!(s.split(',').map(str::trim).collect::<Vec<_>>()),
                    );
                }
                match rpc(&ep, methods::method::DELIVERY_AWAIT, Value::Object(params)) {
                    Ok(r) => emit(json_out, &r, |v| {
                        if v["timed_out"].as_bool() == Some(true) {
                            "await timed out".to_string()
                        } else {
                            format!("delivery {}", v["delivery"]["delivery_id"])
                        }
                    }),
                    Err(c) => c,
                }
            }
            DeliveryCmd::Transition {
                delivery_id,
                event,
                actor,
                to,
            } => {
                let mut ev = serde_json::Map::new();
                ev.insert("event".into(), json!(event));
                if event == "reconciled" {
                    match to {
                        Some(t) => {
                            ev.insert("state".into(), json!(t));
                        }
                        None => {
                            eprintln!("--to <state> is required for reconciled events");
                            return ExitCode::from(2);
                        }
                    }
                }
                let mut params = serde_json::Map::new();
                params.insert("delivery_id".into(), json!(delivery_id));
                params.insert("event".into(), Value::Object(ev));
                if let Some(a) = actor {
                    params.insert("actor".into(), json!(a));
                }
                match rpc(
                    &ep,
                    methods::method::DELIVERY_TRANSITION,
                    Value::Object(params),
                ) {
                    Ok(r) => emit(json_out, &r, |v| {
                        format!(
                            "delivery {}: {}",
                            v["delivery_id"].as_str().unwrap_or("?"),
                            v["state"]
                        )
                    }),
                    Err(c) => c,
                }
            }
            DeliveryCmd::Complete {
                delivery_id,
                result_ref,
                result_digest,
                actor,
            } => {
                let mut params = serde_json::Map::new();
                params.insert("delivery_id".into(), json!(delivery_id));
                if let Some(r) = result_ref {
                    params.insert("result_ref".into(), json!(r));
                }
                if let Some(d) = result_digest {
                    params.insert("result_digest".into(), json!(d));
                }
                if let Some(a) = actor {
                    params.insert("actor".into(), json!(a));
                }
                match rpc(
                    &ep,
                    methods::method::DELIVERY_COMPLETE,
                    Value::Object(params),
                ) {
                    Ok(r) => emit(json_out, &r, |v| {
                        format!(
                            "delivery {}: {}",
                            v["delivery_id"].as_str().unwrap_or("?"),
                            v["state"]
                        )
                    }),
                    Err(c) => c,
                }
            }
        },
        Command::Events { cmd } => match cmd {
            EventsCmd::Read {
                stream_id,
                after,
                limit,
            } => match rpc(
                &ep,
                methods::method::EVENTS_READ,
                json!({"stream_id": stream_id, "after_seq": after, "limit": limit}),
            ) {
                Ok(r) => emit(json_out, &r, |v| {
                    let n = v["events"].as_array().map(|a| a.len()).unwrap_or(0);
                    format!("{} event(s), contiguous_upto={}", n, v["contiguous_upto"])
                }),
                Err(c) => c,
            },
            EventsCmd::Ack {
                stream_id,
                last_contiguous_seq,
            } => match rpc(
                &ep,
                methods::method::EVENTS_ACK,
                json!({"stream_id": stream_id, "last_contiguous_seq": last_contiguous_seq}),
            ) {
                Ok(r) => emit(json_out, &r, |v| format!("acked seq {}", v["acked_seq"])),
                Err(c) => c,
            },
        },
        Command::Streams {
            cmd: StreamsCmd::List,
        } => match rpc(&ep, methods::method::STREAMS_LIST, json!({})) {
            Ok(r) => emit(json_out, &r, |v| {
                v["streams"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|s| {
                                format!(
                                    "{} ({}) latest={}",
                                    s["stream_id"].as_str().unwrap_or("?"),
                                    s["kind"].as_str().unwrap_or("?"),
                                    s["latest_seq"]
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default()
            }),
            Err(c) => c,
        },
        Command::Evidence {
            cmd: EvidenceCmd::Record { example, file },
        } => {
            if example {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "evidence_id": "00000000-0000-4000-8000-000000000001",
                        "marker_id": "00000000-0000-4000-8000-000000000000",
                        "objective_revision": "1",
                        "acceptance_ref": "file:<path> exists",
                        "artifact_ref": "file:<path>",
                        "commit_oid": "<commit-sha>",
                        "verification_run_id": "<unique-run-id>",
                        "verifier_id": "<verifier-id>",
                        "outcome": "pass",
                        "summary_ref": "file:<path>",
                        "verified_at": "2026-01-01T00:00:00Z"
                    }))
                    .unwrap()
                );
                return ExitCode::SUCCESS;
            }
            let Some(file) = file else {
                eprintln!("error: evidence file required (or pass --example)");
                return ExitCode::from(2);
            };
            let v = match read_json_file(&file) {
                Ok(v) => v,
                Err(c) => return c,
            };
            match rpc(
                &ep,
                methods::method::EVIDENCE_RECORD,
                json!({"evidence": v}),
            ) {
                Ok(r) => emit(json_out, &r, |v| {
                    format!(
                        "evidence {}{}",
                        v["evidence_id"],
                        if v["replayed"].as_bool() == Some(true) {
                            " (replayed)"
                        } else {
                            ""
                        }
                    )
                }),
                Err(c) => c,
            }
        }
        Command::Execution { cmd } => match cmd {
            ExecutionCmd::Inspect { execution_id } => {
                let id: ExecutionId = match execution_id.parse() {
                    Ok(id) => id,
                    Err(e) => {
                        eprintln!("error: invalid execution UUID: {e}");
                        return ExitCode::from(2);
                    }
                };
                match rpc(
                    &ep,
                    methods::method::EXECUTION_INSPECT,
                    json!({"execution_id": id}),
                ) {
                    Ok(r) => emit(json_out, &r, |v| {
                        format!(
                            "execution {} state={} connectivity={}",
                            v["execution_id"], v["state"], v["connectivity"]
                        )
                    }),
                    Err(c) => c,
                }
            }
        },
        Command::Session { cmd } => match cmd {
            SessionCmd::Bind {
                namespace,
                session_ref,
                execution,
                participant,
            } => {
                let execution_id: ExecutionId = match execution.parse() {
                    Ok(id) => id,
                    Err(e) => {
                        eprintln!("error: invalid --execution UUID: {e}");
                        return ExitCode::from(2);
                    }
                };
                let participant_id = match participant {
                    Some(p) => match p.parse::<mace_core::ids::ParticipantId>() {
                        Ok(id) => Some(id),
                        Err(e) => {
                            eprintln!("error: invalid --participant: {e}");
                            return ExitCode::from(2);
                        }
                    },
                    None => None,
                };
                match rpc(
                    &ep,
                    methods::method::ADMIN_SESSION_BIND,
                    json!({
                        "session_namespace": namespace,
                        "session_ref": session_ref,
                        "execution_id": execution_id,
                        "participant_id": participant_id,
                    }),
                ) {
                    Ok(r) => emit(json_out, &r, |v| {
                        format!(
                            "session binding {}",
                            v["binding_id"].as_str().unwrap_or("?")
                        )
                    }),
                    Err(c) => c,
                }
            }
            SessionCmd::Get { execution } => {
                let execution_id: ExecutionId = match execution.parse() {
                    Ok(id) => id,
                    Err(e) => {
                        eprintln!("error: invalid --execution UUID: {e}");
                        return ExitCode::from(2);
                    }
                };
                match rpc(
                    &ep,
                    methods::method::ADMIN_SESSION_GET,
                    json!({"execution_id": execution_id}),
                ) {
                    Ok(r) => emit(json_out, &r, |v| {
                        match v["binding"]["session_ref"].as_str() {
                            Some(sref) => format!(
                                "{} / {} -> {}",
                                v["binding"]["session_namespace"].as_str().unwrap_or("?"),
                                sref,
                                v["binding"]["binding_id"].as_str().unwrap_or("?")
                            ),
                            None => "no active session binding".to_string(),
                        }
                    }),
                    Err(c) => c,
                }
            }
            SessionCmd::Find { participant } => match rpc(
                &ep,
                methods::method::ADMIN_SESSION_FIND,
                json!({"participant_id": participant}),
            ) {
                Ok(r) => emit(json_out, &r, |v| {
                    let n = v["bindings"].as_array().map_or(0, |a| a.len());
                    format!("{n} active session binding(s) for {participant}")
                }),
                Err(c) => c,
            },
            SessionCmd::Touch => session_touch(&ep, json_out),
        },
        Command::Doctor => doctor(&ep, json_out),
        Command::Hook { cmd } => {
            match cmd {
                HookCmd::SessionStart { namespace } => hook::session_start(namespace.as_deref()),
                HookCmd::PromptSubmit { namespace } => hook::prompt_submit(namespace.as_deref()),
                HookCmd::Stop { namespace } => hook::stop(namespace.as_deref()),
            }
            ExitCode::SUCCESS
        }
        Command::Goal { cmd } => goal_cmd(&ep, json_out, cmd),
        Command::Launch {
            participant,
            command,
            prompt,
            prompt_file,
            marker,
            cwd,
            label,
            operation_id,
            requester_execution,
        } => {
            let prompt_text = match (prompt, prompt_file) {
                (Some(p), None) => Some(p),
                (None, Some(f)) => match std::fs::read_to_string(&f) {
                    Ok(t) => Some(t),
                    Err(e) => {
                        eprintln!("error: cannot read --prompt-file {}: {e}", f.display());
                        return ExitCode::FAILURE;
                    }
                },
                (Some(_), Some(_)) => {
                    eprintln!("error: --prompt and --prompt-file are mutually exclusive");
                    return ExitCode::from(2);
                }
                (None, None) => None,
            };
            launch::run(
                &ep,
                json_out,
                launch::LaunchSpec {
                    participant_id: participant,
                    marker_id: marker,
                    command,
                    prompt: prompt_text,
                    cwd: cwd.unwrap_or_else(|| PathBuf::from(".")),
                    label,
                    operation_id,
                    requester_execution_id: requester_execution,
                },
            )
        }
        Command::Transfer { cmd } => match cmd {
            TransferCmd::Run {
                marker,
                to_execution,
                to_participant,
                transfer,
                reason,
                activate_timeout_secs,
                no_activate,
            } => transfer::run(
                &ep,
                json_out,
                transfer::RunSpec {
                    marker_id: marker,
                    to_execution,
                    to_participant,
                    transfer_id: transfer,
                    reason,
                    activate_timeout_secs,
                    no_activate,
                },
            ),
        },
        Command::Govern { cmd } => match cmd {
            GovernCmd::Tick {
                marker,
                launch_command,
                launch_prompt,
                activate_timeout_secs,
                bind_timeout_secs,
                dry_run,
                interval_secs,
                bearer_stale_secs,
                detach,
            } => {
                if detach {
                    return govern::detach(&ep, json_out);
                }
                govern::tick(
                    &ep,
                    json_out,
                    govern::TickSpec {
                        marker,
                        launch_command,
                        launch_prompt,
                        activate_timeout_secs,
                        bind_timeout_secs,
                        dry_run,
                        interval_secs,
                        bearer_stale_secs: (bearer_stale_secs > 0).then_some(bearer_stale_secs),
                    },
                )
            }
        },
        Command::Plugin { cmd } => plugin::run(cmd, json_out),
        Command::Mcp => mcp::serve(),
        Command::Watch {
            binds,
            auto_binds,
            wake_command,
            await_timeout_ms,
            once,
            detach,
        } => {
            if detach {
                return watch::detach(&ep, json_out);
            }
            if binds.is_empty() && auto_binds.is_empty() {
                eprintln!("error: at least one of --bind or --auto-bind is required");
                return ExitCode::from(2);
            }
            let mut parsed = Vec::new();
            for spec in &binds {
                match watch::parse_binding(spec) {
                    Ok(b) => parsed.push(b),
                    Err(e) => {
                        eprintln!("error: {e}");
                        return ExitCode::from(2);
                    }
                }
            }
            for pid in &auto_binds {
                match rpc(
                    &ep,
                    methods::method::ADMIN_SESSION_FIND,
                    json!({"participant_id": pid}),
                ) {
                    Ok(r) => {
                        let found = r["bindings"].as_array().cloned().unwrap_or_default();
                        if found.is_empty() {
                            eprintln!("warning: no active session binding for {pid}");
                        }
                        for b in found {
                            parsed.push(watch::WatchBinding {
                                participant_id: pid.clone(),
                                session_namespace: b["session_namespace"]
                                    .as_str()
                                    .unwrap_or("")
                                    .to_string(),
                                session_ref: b["session_ref"].as_str().unwrap_or("").to_string(),
                            });
                        }
                    }
                    Err(c) => return c,
                }
            }
            if parsed.is_empty() {
                eprintln!("error: no watch bindings resolved");
                return ExitCode::from(2);
            }
            let timeout = await_timeout_ms.clamp(1, 300_000);
            watch::run(&ep, parsed, &wake_command, timeout, once)
        }
    }
}

fn authority_cmd(ep: &Path, json_out: bool, cmd: AuthorityCmd) -> ExitCode {
    match cmd {
        AuthorityCmd::Serve {
            db,
            endpoint,
            port,
            advisory_runner,
            advisory_program,
            advisory_args,
            advisory_cwd,
        } => {
            let db_path = if db.is_absolute() {
                db.clone()
            } else {
                std::env::current_dir().unwrap_or_default().join(db)
            };
            if let Some(parent) = db_path.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    eprintln!("error: cannot create db dir: {e}");
                    return ExitCode::FAILURE;
                }
            }
            let advisory_runner = match advisory_runner.as_deref() {
                None => None,
                Some("claude-code") => {
                    let mut config = mace_bindings::claude_code::ClaudeCodeConfig::new(
                        advisory_program,
                        advisory_cwd.unwrap_or_else(|| std::env::current_dir().unwrap_or_default()),
                    );
                    config.args = advisory_args;
                    Some(
                        Arc::new(mace_bindings::claude_code::ClaudeCodeAdvisoryRunner::new(
                            config,
                        ))
                            as Arc<dyn mace_runtime::advisory::AdvisoryRunner>,
                    )
                }
                Some("opencode") => {
                    let mut config = mace_bindings::OpenCodeAdvisoryConfig::new(
                        advisory_program,
                        advisory_cwd.unwrap_or_else(|| std::env::current_dir().unwrap_or_default()),
                    );
                    config.args = advisory_args;
                    Some(Arc::new(mace_bindings::OpenCodeAdvisoryRunner::new(config))
                        as Arc<dyn mace_runtime::advisory::AdvisoryRunner>)
                }
                Some(other) => {
                    eprintln!(
                        "error: unsupported --advisory-runner '{other}' (claude-code or opencode)"
                    );
                    return ExitCode::FAILURE;
                }
            };
            let host = match mace_runtime::host::Host::open_with_runner(&db_path, advisory_runner) {
                Ok(h) => Arc::new(h),
                Err(e) => {
                    eprintln!(
                        "error: cannot open authority store {}: {e}",
                        db_path.display()
                    );
                    return ExitCode::FAILURE;
                }
            };
            let ep_path = endpoint.unwrap_or_else(|| ep.to_path_buf());
            // Single-instance guard: an OS service unit and an on-demand
            // spawn can both try to serve the same endpoint. The second
            // one must exit cleanly instead of overwriting the endpoint
            // file and orphaning the first authority.
            if let Ok(info) = daemon::probe(&ep_path) {
                eprintln!(
                    "authority already running on {} (pid {}, port {}) — exiting",
                    ep_path.display(),
                    info.pid,
                    info.port
                );
                return ExitCode::SUCCESS;
            }
            eprintln!(
                "mace authority serving on {} (db: {})",
                ep_path.display(),
                db_path.display()
            );
            match net::serve(host, &ep_path, Some(&db_path), port) {
                Ok(_) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("error: serve failed: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        AuthorityCmd::Status => {
            let mut v = match daemon::probe(ep) {
                Ok(info) => json!({
                    "running": true,
                    "endpoint": ep.to_string_lossy(),
                    "pid": info.pid,
                    "port": info.port,
                    "host_version": info.host_version,
                    "db_path": info.db_path,
                }),
                Err(reason) => json!({
                    "running": false,
                    "endpoint": ep.to_string_lossy(),
                    "reason": reason,
                }),
            };
            if let (Some(obj), svc) = (v.as_object_mut(), service::service_status(ep)) {
                obj.insert("service".into(), svc["service"].clone());
            }
            emit(json_out, &v, |v| {
                if v["running"].as_bool() == Some(true) {
                    format!(
                        "authority running: pid={} port={} version={} endpoint={}",
                        v["pid"], v["port"], v["host_version"], v["endpoint"]
                    )
                } else {
                    format!(
                        "authority not running: {} ({})",
                        v["reason"].as_str().unwrap_or("?"),
                        v["endpoint"].as_str().unwrap_or("?")
                    )
                }
            })
        }
        AuthorityCmd::Ensure => {
            let v = daemon::ensure(ep, daemon::READY_TIMEOUT);
            let ok = v["running"].as_bool() == Some(true);
            if json_out {
                println!("{}", serde_json::to_string_pretty(&v).unwrap());
            } else if ok {
                println!(
                    "authority {}: pid={} port={}{}",
                    if v["spawned"].as_bool() == Some(true) {
                        "started"
                    } else {
                        "already running"
                    },
                    v["pid"],
                    v["port"],
                    v["db_path"]
                        .as_str()
                        .map(|d| format!(" db={d}"))
                        .unwrap_or_default()
                );
            } else {
                eprintln!(
                    "error: authority not running: {}",
                    v["error"].as_str().unwrap_or("unknown")
                );
            }
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        AuthorityCmd::Install { dry_run } => {
            let v = service::install(ep, dry_run);
            let ok = v["installed"].as_bool() == Some(true) || v["dry_run"].as_bool() == Some(true);
            if json_out {
                println!("{}", serde_json::to_string_pretty(&v).unwrap());
            } else if ok {
                println!(
                    "authority autostart {}: kind={} definition={}",
                    if v["dry_run"].as_bool() == Some(true) {
                        "definition (dry-run)"
                    } else {
                        "installed"
                    },
                    v["kind"].as_str().unwrap_or("?"),
                    v["definition"].as_str().unwrap_or("?")
                );
            } else {
                eprintln!(
                    "error: authority install failed: {}",
                    v["error"].as_str().unwrap_or("unknown")
                );
            }
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        AuthorityCmd::Uninstall { dry_run } => {
            let v = service::uninstall(ep, dry_run);
            let ok =
                v["uninstalled"].as_bool() == Some(true) || v["dry_run"].as_bool() == Some(true);
            if json_out {
                println!("{}", serde_json::to_string_pretty(&v).unwrap());
            } else if ok {
                println!(
                    "authority autostart {}: kind={}",
                    if v["dry_run"].as_bool() == Some(true) {
                        "removal preview (dry-run)"
                    } else {
                        "uninstalled"
                    },
                    v["kind"].as_str().unwrap_or("?")
                );
            } else {
                eprintln!(
                    "error: authority uninstall failed: {}",
                    v["error"].as_str().unwrap_or("unknown")
                );
            }
            if ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
    }
}

fn marker_cmd(ep: &Path, json_out: bool, cmd: MarkerCmd) -> ExitCode {
    match cmd {
        MarkerCmd::Create {
            policy,
            anchor,
            verification_policy,
        } => {
            let anchor_json = match anchor {
                Some(a) => match serde_json::from_str(&a) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("error: invalid --anchor JSON: {e}");
                        return ExitCode::FAILURE;
                    }
                },
                None => {
                    json!({"source_kind": "unspecified", "source_ref": "", "revision": "0", "content_digest": format!("sha256:{}", "0".repeat(64)), "acceptance_refs": []})
                }
            };
            let vp_json = match verification_policy {
                Some(vp) => match serde_json::from_str(&vp) {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!("error: invalid --verification-policy JSON: {e}");
                        return ExitCode::FAILURE;
                    }
                },
                None => Value::Null,
            };
            match rpc(
                ep,
                methods::method::ADMIN_MARKER_CREATE,
                json!({"marker": {"objective_anchor": anchor_json, "policy_ref": policy, "budget": null, "verification_policy": vp_json}}),
            ) {
                Ok(r) => emit(json_out, &r, |v| {
                    format!(
                        "marker {} created (generation={}, revision={})",
                        v["marker_id"], v["generation"], v["revision"]
                    )
                }),
                Err(c) => c,
            }
        }
        MarkerCmd::Inspect { marker_id } => {
            match rpc(
                ep,
                methods::method::ADMIN_MARKER_GET,
                json!({"marker_id": marker_id}),
            ) {
                Ok(r) => emit(json_out, &r, |v| {
                    let m = &v["marker"];
                    format!(
                        "marker {}: status={} generation={} revision={}",
                        m["marker_id"].as_str().unwrap_or("?"),
                        m["status"].as_str().unwrap_or("?"),
                        m["current_generation"],
                        m["revision"]
                    )
                }),
                Err(c) => c,
            }
        }
        MarkerCmd::List { status } => {
            let params = match status {
                Some(s) => json!({"status": s}),
                None => json!({}),
            };
            match rpc(ep, methods::method::ADMIN_MARKER_LIST, params) {
                Ok(r) => emit(json_out, &r, |v| {
                    v["markers"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .unwrap_or_default()
                }),
                Err(c) => c,
            }
        }
        MarkerCmd::Stop { marker_id, reason } => {
            match rpc(
                ep,
                methods::method::ADMIN_MARKER_STOP,
                json!({"marker_id": marker_id, "reason": reason}),
            ) {
                Ok(r) => emit(json_out, &r, |v| {
                    format!(
                        "marker {}: {}",
                        v["marker_id"].as_str().unwrap_or("?"),
                        v["status"].as_str().unwrap_or("?")
                    )
                }),
                Err(c) => c,
            }
        }
        MarkerCmd::Event { marker_id, event } => {
            let event_v: Value = match serde_json::from_str(&event) {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: invalid --event JSON: {e}");
                    return ExitCode::from(2);
                }
            };
            match rpc(
                ep,
                methods::method::ADMIN_MARKER_EVENT,
                json!({"marker_id": marker_id, "event": event_v}),
            ) {
                Ok(r) => emit(json_out, &r, |v| {
                    format!(
                        "marker {}: {}",
                        v["marker_id"].as_str().unwrap_or("?"),
                        v["status"].as_str().unwrap_or("?")
                    )
                }),
                Err(c) => c,
            }
        }
        MarkerCmd::Commit {
            marker_id,
            transfer,
            bearer,
        } => {
            let transfer_id: TransferId = match transfer.parse() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("error: invalid --transfer UUID: {e}");
                    return ExitCode::from(2);
                }
            };
            let bearer_id: ExecutionId = match bearer.parse() {
                Ok(id) => id,
                Err(e) => {
                    eprintln!("error: invalid --bearer UUID: {e}");
                    return ExitCode::from(2);
                }
            };
            match rpc(
                ep,
                methods::method::ADMIN_MARKER_COMMIT,
                json!({
                    "marker_id": marker_id,
                    "transfer_id": transfer_id,
                    "new_bearer": bearer_id,
                }),
            ) {
                Ok(r) => emit(json_out, &r, |v| {
                    format!(
                        "marker {}: {} (generation {})",
                        v["marker_id"].as_str().unwrap_or("?"),
                        v["status"].as_str().unwrap_or("?"),
                        v["generation"].as_u64().unwrap_or(0)
                    )
                }),
                Err(c) => c,
            }
        }
        MarkerCmd::Evaluate { marker_id, forced } => {
            match rpc(
                ep,
                methods::method::ADMIN_MARKER_EVALUATE,
                json!({"marker_id": marker_id, "forced_reevaluation": forced}),
            ) {
                Ok(r) => emit(json_out, &r, |v| {
                    format!(
                        "marker {}: {} — {}",
                        v["marker_id"].as_str().unwrap_or("?"),
                        v["decision"].as_str().unwrap_or("?"),
                        v["reason"].as_str().unwrap_or("")
                    )
                }),
                Err(c) => c,
            }
        }
        MarkerCmd::Advise {
            marker_id,
            trigger,
            apply,
        } => {
            let trigger_v: mace_core::advisory::AdvisoryTrigger = match serde_json::from_value(
                json!(trigger),
            ) {
                Ok(t) => t,
                Err(_) => {
                    eprintln!(
                        "error: invalid --trigger (expected consecutive_term_cap|consecutive_verification_failures|trusted_notification|finish_request|undecidable)"
                    );
                    return ExitCode::from(2);
                }
            };
            match rpc(
                ep,
                methods::method::ADMIN_MARKER_ADVISE,
                json!({
                    "marker_id": marker_id,
                    "trigger": trigger_v,
                    "apply": apply,
                }),
            ) {
                Ok(r) => emit(json_out, &r, |v| {
                    format!(
                        "marker {}: {} {} — {}{}",
                        v["marker_id"].as_str().unwrap_or("?"),
                        v["outcome"].as_str().unwrap_or("?"),
                        v["decision"].as_str().unwrap_or("?"),
                        v["reason"].as_str().unwrap_or(""),
                        if v["applied"].as_bool().unwrap_or(false) {
                            " [applied]"
                        } else {
                            ""
                        }
                    )
                }),
                Err(c) => c,
            }
        }
    }
}

struct GoalStartArgs {
    goal: String,
    policy: String,
    participant: Option<String>,
    acceptances: Vec<String>,
    anchor: Option<String>,
    verification_policy: Option<String>,
    no_brief: bool,
}

fn goal_cmd(ep: &Path, json_out: bool, cmd: GoalCmd) -> ExitCode {
    match cmd {
        GoalCmd::Start {
            goal,
            policy,
            participant,
            acceptances,
            anchor,
            verification_policy,
            no_brief,
        } => goal_start(
            ep,
            json_out,
            GoalStartArgs {
                goal,
                policy,
                participant,
                acceptances,
                anchor,
                verification_policy,
                no_brief,
            },
        ),
        GoalCmd::Finish { marker } => goal_finish(ep, json_out, marker),
    }
}

/// `mace goal start` (#375): the normal-session entry point. Creates the
/// Marker with a derived ObjectiveAnchor, acquires ownership for the
/// caller's bound session as bearer, and delivers the goal brief so the
/// bearer picks it up through the ordinary delivery path.
fn goal_start(ep: &Path, json_out: bool, args: GoalStartArgs) -> ExitCode {
    let GoalStartArgs {
        goal,
        policy,
        participant,
        acceptances,
        anchor,
        verification_policy,
        no_brief,
    } = args;
    if goal.trim().is_empty() {
        eprintln!("error: --goal must be non-empty");
        return ExitCode::from(2);
    }
    // Bearer identity: explicit --participant / MACE_PARTICIPANT_ID first;
    // otherwise resolve the caller's hook-written session pointer so a
    // normal goal entry needs no manual identity step (#346 audit). A
    // bound session reuses its participant; an unbound session auto-binds
    // a fresh participant id. The pointer coordinates also disambiguate
    // which of the participant's bindings is this session.
    let (pid, caller_coords) = match participant
        .or_else(|| std::env::var("MACE_PARTICIPANT_ID").ok())
        .filter(|s| !s.trim().is_empty())
    {
        Some(s) => match s.parse() {
            Ok(p) => (p, None),
            Err(_) => {
                eprintln!("error: invalid bearer participant UUID: {s}");
                return ExitCode::from(2);
            }
        },
        None => match bearer_from_session_pointer(ep) {
            Ok(r) => r,
            Err(c) => return c,
        },
    };
    // Resolve the caller's active native session binding to an execution;
    // the bearer must be a real bound session, not a bare participant id.
    let found = match rpc(
        ep,
        methods::method::ADMIN_SESSION_FIND,
        json!({"participant_id": pid}),
    ) {
        Ok(r) => r,
        Err(c) => return c,
    };
    let bindings = found["bindings"].as_array().cloned().unwrap_or_default();
    let chosen = caller_coords.as_ref().and_then(|(ns, sr)| {
        bindings.iter().find(|b| {
            b["session_namespace"].as_str() == Some(ns.as_str())
                && b["session_ref"].as_str() == Some(sr.as_str())
        })
    });
    let execution_id: ExecutionId = match chosen
        .or_else(|| bindings.first())
        .and_then(|b| b["execution_id"].as_str())
        .and_then(|s| s.parse().ok())
    {
        Some(id) => id,
        None => {
            eprintln!(
                "error: participant {pid} has no active session binding; run inside a bound harness session (plugin hooks auto-bind)"
            );
            return ExitCode::FAILURE;
        }
    };
    // Native session coordinates for harness goal arming (#468): the same
    // binding selection that picked the bearer execution.
    let native_session = chosen.or_else(|| bindings.first()).and_then(|b| {
        let ns = b["session_namespace"].as_str()?;
        let sr = b["session_ref"].as_str()?;
        Some((ns.to_string(), sr.to_string()))
    });

    // The caller's own session-start hook stamps last_seen_at moments
    // before this command runs, so a binding whose liveness is old (or
    // unknown) belongs to a different, likely dead session — the typical
    // mis-selection when a harness strips MACE_PARTICIPANT_ID and the
    // operator guesses a participant id (#399). Warn loudly; the marker
    // would otherwise be born with a stale bearer.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let seen = chosen
        .or_else(|| bindings.first())
        .and_then(|b| b["last_seen_at"].as_i64());
    match seen {
        Some(t) if now.saturating_sub(t) > 300 => eprintln!(
            "warning: participant {pid} binding last seen {}s ago — this may be a dead session, not yours. If you are inside a live harness session, pass its own participant id instead",
            now.saturating_sub(t)
        ),
        None => eprintln!(
            "warning: participant {pid} binding has no liveness timestamp — cannot confirm it is your live session"
        ),
        _ => {}
    }

    // The bearer must be a registered participant for delivery
    // attribution; register it idempotently when absent.
    let existing = rpc(
        ep,
        methods::method::ADMIN_PARTICIPANT_GET,
        json!({"participant_id": pid}),
    );
    let registered = existing
        .as_ref()
        .ok()
        .and_then(|r| r["participant"].as_object().cloned());
    if registered.is_none() {
        let binding_kinds: Vec<String> = bindings
            .iter()
            .filter_map(|b| b["session_namespace"].as_str().map(str::to_string))
            .collect();
        if let Err(c) = rpc(
            ep,
            methods::method::ADMIN_PARTICIPANT_REGISTER,
            json!({"participant": {
                "participant_id": pid,
                "binding_kinds": binding_kinds,
                "wait_refs": [],
                "capability_profile_ref": "default",
                "status": "registered",
            }}),
        ) {
            return c;
        }
    }

    let goal_hex = {
        let h = Sha256::digest(goal.as_bytes());
        h.iter().map(|b| format!("{b:02x}")).collect::<String>()
    };
    let anchor_json: Value = match anchor {
        Some(a) => match serde_json::from_str(&a) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("error: invalid --anchor JSON: {e}");
                return ExitCode::FAILURE;
            }
        },
        None => json!({
            "source_kind": "goal",
            "source_ref": format!("goal:{}", &goal_hex[..16]),
            "revision": "1",
            "content_digest": format!("sha256:{goal_hex}"),
            "acceptance_refs": acceptances.clone(),
        }),
    };
    // Idempotent goal entry (#375): repeating `goal start` for the same
    // goal text derives the same anchor source_ref, so hand back the
    // existing non-terminal marker instead of forking a duplicate goal.
    if let Some(src) = anchor_json["source_ref"].as_str() {
        if let Ok(listed) = rpc(
            ep,
            methods::method::ADMIN_MARKER_LIST,
            json!({"anchor_source_ref": src}),
        ) {
            for id in listed["markers"].as_array().into_iter().flatten() {
                let mid = id.as_str().unwrap_or_default().to_string();
                if mid.is_empty() {
                    continue;
                }
                let got = rpc(
                    ep,
                    methods::method::ADMIN_MARKER_GET,
                    json!({"marker_id": mid}),
                );
                let Ok(got) = got else { continue };
                let status = got["marker"]["status"].as_str().unwrap_or_default();
                // Same goal text with different acceptance refs is a
                // different goal — do not dedupe across them.
                let refs_match = got["marker"]["objective_anchor"]["acceptance_refs"]
                    == anchor_json["acceptance_refs"];
                if status != "closed" && refs_match {
                    let mut result = json!({
                        "marker_id": mid,
                        "bearer_participant_id": pid,
                        "bearer_execution_id": execution_id,
                        "policy_ref": policy,
                        "status": status,
                        "deduplicated": true,
                    });
                    if let Some((ns, sr)) = &native_session {
                        result["native_goal"] = json!(arm_native_goal(ns, sr, &goal));
                    }
                    return emit(json_out, &result, |v| {
                        format!(
                            "goal already active: marker {} (status {})",
                            v["marker_id"].as_str().unwrap_or("?"),
                            v["status"].as_str().unwrap_or("?")
                        )
                    });
                }
            }
        }
    }

    let vp_json = match verification_policy {
        Some(vp) => match serde_json::from_str(&vp) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("error: invalid --verification-policy JSON: {e}");
                return ExitCode::FAILURE;
            }
        },
        None => Value::Null,
    };
    let created = match rpc(
        ep,
        methods::method::ADMIN_MARKER_CREATE,
        json!({"marker": {"objective_anchor": anchor_json, "policy_ref": policy, "budget": null, "verification_policy": vp_json}}),
    ) {
        Ok(r) => r,
        Err(c) => return c,
    };
    let marker_id = created["marker_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    if marker_id.is_empty() {
        eprintln!("error: marker create returned no marker_id");
        return ExitCode::FAILURE;
    }
    // Acquire ownership for the bound session: Unowned -> Active.
    if let Err(c) = rpc(
        ep,
        methods::method::ADMIN_MARKER_EVENT,
        json!({
            "marker_id": marker_id,
            "event": {"event": "ownership_acquired", "bearer_execution_id": execution_id},
        }),
    ) {
        return c;
    }

    let mut result = json!({
        "marker_id": marker_id,
        "bearer_participant_id": pid,
        "bearer_execution_id": execution_id,
        "policy_ref": policy,
    });

    if !no_brief {
        // Persist the goal brief next to the authority state and deliver it
        // to the bearer participant through the ordinary delivery path.
        let dir = ep
            .parent()
            .map(Path::to_path_buf)
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| PathBuf::from("."));
        let brief_path = dir.join(format!("goal-{marker_id}.md"));
        let brief = format!(
            "# Mace Goal {marker_id}\n\n\
             - marker_id: {marker_id}\n\
             - objective: {goal}\n\
             - policy_ref: {policy}\n\
             - acceptance_refs: {}\n\
             - bearer_execution_id: {execution_id}\n\n\
             You are the bearer of this marker. Coordinate the goal through \
             Mace deliveries: decompose work with `mace delivery send --marker \
             {marker_id} --participant <uuid> --payload-ref <ref>`, collect \
             results with `mace delivery await` / `mace delivery list`, record \
             verification with `mace evidence record --file <json>`, and treat \
             `mace marker inspect {marker_id}` as the coordination state. When \
             every acceptance ref has passing evidence, close the goal with \
             `mace goal finish {marker_id}` (never `marker stop` for a \
             verified finish).\n\n\
             Autonomous coordination loop (run these yourself via the mace \
             CLI — no external scripts):\n\
             1. Launch workers with `mace launch --participant <uuid> --marker \
             {marker_id} --command '<agent-cli invocation whose prompt tells \
             the worker to self-serve deliveries via `mace delivery await` \
             and complete them with `mace delivery complete`>'`. The launch \
             command must be self-contained: the worker prompt carries the \
             task-discovery procedure, not an external harness script.\n\
             2. Start the governance driver once: `mace govern tick --detach \
             --interval-secs 30 --bearer-stale-secs 900 --marker {marker_id}`. \
             It drives term reevaluation, bearer-stall detection, candidate \
             selection, and TD §15 transfer without further input from you. \
             Set --bearer-stale-secs well above your longest single work \
             stretch: agent turns (generation, verification, evidence \
             recording) can run 5–15 minutes without any coordination RPC, \
             and a too-small threshold causes false-stale transfers.\n\
             3. Keep your liveness fresh during long work: between major \
             steps run `mace delivery await --participant <your participant \
             id> --marker {marker_id} --timeout-ms 1000` — the await itself \
             is the heartbeat and also surfaces any inbound deliveries.\n\
             4. If governance transfers bearership to you (activation \
             delivery/brief), continue the same loop: inspect the marker, \
             collect worker results, record evidence, and finish the goal. \
             The previous bearer may be gone; the marker and deliveries are \
             the durable state.\n",
            acceptances
                .iter()
                .map(|a| format!("`{a}`"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        if let Err(e) = std::fs::write(&brief_path, &brief) {
            eprintln!(
                "error: cannot write goal brief {}: {e}",
                brief_path.display()
            );
            return ExitCode::FAILURE;
        }
        let generation = match rpc(
            ep,
            methods::method::ADMIN_MARKER_GET,
            json!({"marker_id": marker_id}),
        ) {
            Ok(r) => r["marker"]["current_generation"].as_u64().unwrap_or(0),
            Err(c) => return c,
        };
        let digest = {
            let h = Sha256::digest(brief.as_bytes());
            format!(
                "sha256:{}",
                h.iter().map(|b| format!("{b:02x}")).collect::<String>()
            )
        };
        match rpc(
            ep,
            methods::method::DELIVERY_SUBMIT,
            json!({"delivery": {
                "delivery_id": DeliveryId::new(),
                "marker_id": marker_id,
                "execution_id": execution_id,
                "expected_generation": generation,
                "address": {"kind": "participant", "participant_id": pid},
                "mode": "normal",
                "payload_ref": format!("file:{}", brief_path.display()),
                "payload_digest": digest,
                "originator": pid,
            }}),
        ) {
            Ok(r) => {
                result["brief_path"] = json!(brief_path.display().to_string());
                result["delivery_id"] = r["delivery_id"].clone();
                result["delivery_state"] = r["state"].clone();
            }
            Err(c) => return c,
        }
    }

    // Arm the harness-native goal only after the Marker, brief file, and
    // bearer delivery exist (#468): the native kickoff injects a prompt
    // immediately, and the bearer must be able to read its brief when the
    // first continuation turn starts.
    if let Some((ns, sr)) = &native_session {
        result["native_goal"] = json!(arm_native_goal(ns, sr, &goal));
    }
    emit(json_out, &result, |v| {
        format!(
            "goal started: marker {} (bearer {}, brief {}, native_goal {})",
            v["marker_id"].as_str().unwrap_or("?"),
            v["bearer_participant_id"].as_str().unwrap_or("?"),
            v["brief_path"].as_str().unwrap_or("none"),
            v["native_goal"].as_str().unwrap_or("n/a")
        )
    })
}

/// Run OpenCode's built-in `goal` command on a session through the formal
/// command API (`POST /api/session/{id}/command`, same entry as the TUI
/// slash; verified against opencode 2.5.1, docs/harness-goal-surfaces.md).
/// Returns the combined CLI output; transport-level spawn failure is Err.
fn opencode_goal_command(session_ref: &str, text: &str) -> Result<String, String> {
    let body = json!({"name": "goal", "text": text}).to_string();
    let out = std::process::Command::new("opencode")
        .args([
            "api",
            "POST",
            &format!("/api/session/{session_ref}/command"),
            "--data",
            &body,
        ])
        .output()
        .map_err(|e| e.to_string())?;
    Ok(format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string())
}

fn clip(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

/// Arm the harness-native goal continuation loop for the caller's session
/// when the harness exposes a formal programmatic set path (#468). Returns a
/// status string recorded in the `native_goal` result field; namespaces
/// without a known path report `unsupported` rather than silently skipping.
///
/// OpenCode contract: dispatch success alone is not proof — the native goal
/// state must be re-observed and match this session's objective. A different
/// existing goal is an explicit conflict and is never overwritten.
fn arm_native_goal(namespace: &str, session_ref: &str, goal: &str) -> String {
    match namespace {
        "opencode" => arm_opencode_goal(session_ref, goal),
        other => format!("unsupported: {other}"),
    }
}

/// Extract the human-readable `message` from an `opencode api` JSON error
/// envelope; the goal status text lives there JSON-escaped, so objective
/// matching must run on the decoded string, not the raw payload.
fn opencode_goal_message(text: &str) -> String {
    let start = text.find('{').unwrap_or(0);
    serde_json::from_str::<Value>(&text[start..])
        .ok()
        .and_then(|v| v["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| text.to_string())
}

fn arm_opencode_goal(session_ref: &str, goal: &str) -> String {
    // Probe first: the status command reports `Goal <status>: <objective>`
    // for a set goal and the usage text when none exists.
    let probe_raw = match opencode_goal_command(session_ref, "") {
        Ok(t) => t,
        Err(e) => return format!("unavailable: {e}"),
    };
    let probe = opencode_goal_message(&probe_raw);
    if probe.contains("Goal active:")
        || probe.contains("Goal paused:")
        || probe.contains("Goal achieved")
    {
        if probe.contains(goal) {
            return "already set (verified)".to_string();
        }
        return format!(
            "conflict: session already has a different native goal ({}); not overwritten",
            clip(&probe, 200)
        );
    }
    // No goal reported: dispatch the set, then re-observe to verify the
    // stored objective actually matches — a dispatch ACK is not proof.
    match opencode_goal_command(session_ref, goal) {
        Ok(t) if !t.contains("\"_tag\"") => {}
        Ok(t) => return format!("failed: {}", clip(&opencode_goal_message(&t), 300)),
        Err(e) => return format!("unavailable: {e}"),
    }
    match opencode_goal_command(session_ref, "") {
        Ok(verify_raw) => {
            let verify = opencode_goal_message(&verify_raw);
            if verify.contains(goal) {
                "armed (verified)".to_string()
            } else {
                format!(
                    "unverified: post-set status did not match ({})",
                    clip(&verify, 200)
                )
            }
        }
        Err(e) => format!("armed unverified: status probe failed ({e})"),
    }
}

/// `mace goal finish` (#386): the verified-finish entry point the domain
/// table requires — `finish_verified` is only legal from Evaluating, so
/// this drives Active/Awaiting → Evaluating first, then closes the marker
/// when every mandatory acceptance ref has current passing evidence, or
/// parks it in Awaiting (`wait_accepted`) while evidence is missing.
fn goal_finish(ep: &Path, json_out: bool, marker_id: String) -> ExitCode {
    let mut got = match rpc(
        ep,
        methods::method::ADMIN_MARKER_GET,
        json!({"marker_id": marker_id}),
    ) {
        Ok(r) => r,
        Err(c) => return c,
    };
    // A finish racing an in-flight transfer used to fail instantly
    // (#399). Transfers settle quickly once activation completes, so wait
    // bounded — up to the TD activation budget — and re-read the marker.
    let settle_deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while got["marker"]["status"].as_str() == Some("transferring") {
        if std::time::Instant::now() >= settle_deadline {
            eprintln!("error: marker {marker_id} is mid-transfer; retry after activation settles");
            return ExitCode::FAILURE;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
        match rpc(
            ep,
            methods::method::ADMIN_MARKER_GET,
            json!({"marker_id": marker_id}),
        ) {
            Ok(r) => got = r,
            Err(c) => return c,
        }
    }
    let marker = &got["marker"];
    let status = marker["status"].as_str().unwrap_or("").to_string();
    match status.as_str() {
        "closed" => {
            return emit(
                json_out,
                &json!({"marker_id": marker_id, "status": "closed", "action": "already_closed"}),
                |_| "goal already closed".to_string(),
            );
        }
        "blocked" | "unowned" => {
            eprintln!("error: marker {marker_id} is {status}; reconcile before finishing");
            return ExitCode::FAILURE;
        }
        _ => {}
    }
    if status != "evaluating" {
        // Active and Awaiting both accept reevaluation_required (TD 8.2).
        if let Err(c) = rpc(
            ep,
            methods::method::ADMIN_MARKER_EVENT,
            json!({
                "marker_id": marker_id,
                "event": {"event": "reevaluation_required"},
            }),
        ) {
            return c;
        }
    }

    let anchor = &marker["objective_anchor"];
    let revision = anchor["revision"].as_str().unwrap_or("").to_string();
    let refs: Vec<String> = anchor["acceptance_refs"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|r| r.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let listed = match rpc(
        ep,
        methods::method::ADMIN_EVIDENCE_LIST,
        json!({"marker_id": marker_id}),
    ) {
        Ok(r) => r,
        Err(c) => return c,
    };
    let evidence = listed["evidence"].as_array().cloned().unwrap_or_default();
    let satisfied = |r: &str| {
        evidence.iter().any(|e| {
            e["acceptance_ref"].as_str() == Some(r)
                && e["outcome"].as_str() == Some("pass")
                && e["objective_revision"].as_str() == Some(revision.as_str())
        })
    };
    let missing: Vec<String> = refs.iter().filter(|r| !satisfied(r)).cloned().collect();

    let event = if missing.is_empty() {
        "finish_verified"
    } else {
        "wait_accepted"
    };
    if let Err(c) = rpc(
        ep,
        methods::method::ADMIN_MARKER_EVENT,
        json!({
            "marker_id": marker_id,
            "event": {"event": event},
        }),
    ) {
        return c;
    }
    emit(
        json_out,
        &json!({
            "marker_id": marker_id,
            "action": if missing.is_empty() { "closed" } else { "awaiting_evidence" },
            "acceptance_refs": refs,
            "missing_refs": missing,
        }),
        |v| {
            if v["action"].as_str() == Some("closed") {
                format!(
                    "goal {} closed: all acceptance refs verified",
                    v["marker_id"].as_str().unwrap_or("?")
                )
            } else {
                format!(
                    "goal {} awaiting evidence: missing {}",
                    v["marker_id"].as_str().unwrap_or("?"),
                    v["missing_refs"].as_array().map(|a| a.len()).unwrap_or(0)
                )
            }
        },
    )
}

struct Check {
    name: &'static str,
    ok: bool,
    detail: String,
    critical: bool,
}

fn doctor(ep: &Path, json_out: bool) -> ExitCode {
    let mut checks: Vec<Check> = Vec::new();

    // 1. Endpoint file
    let ep_exists = ep.exists();
    checks.push(Check {
        name: "endpoint_file",
        ok: ep_exists,
        detail: ep.display().to_string(),
        critical: true,
    });

    // 2. Authority reachable + protocol version
    if ep_exists {
        match net::rpc(
            ep,
            &JsonRpcRequest::new(methods::method::HOST_STATUS, Value::Null),
        ) {
            Ok(v) => checks.push(Check {
                name: "authority",
                ok: true,
                detail: format!(
                    "host_instance={} protocol={}",
                    v["host_instance_id"],
                    env!("CARGO_PKG_VERSION")
                ),
                critical: true,
            }),
            Err(e) => checks.push(Check {
                name: "authority",
                ok: false,
                detail: e.to_string(),
                critical: true,
            }),
        }
    } else {
        checks.push(Check {
            name: "authority",
            ok: false,
            detail: "not checked (no endpoint)".into(),
            critical: true,
        });
    }

    // 3. Database integrity: open the store read path (applies pragmas;
    // migrations are idempotent). Path comes from endpoint file if present.
    if ep_exists {
        if let Ok(text) = std::fs::read_to_string(ep) {
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                if let Some(db) = v["db_path"].as_str() {
                    let db_path = PathBuf::from(db);
                    if db_path.exists() {
                        match mace_runtime::store::SqliteStore::open(&db_path) {
                            Ok(_) => checks.push(Check {
                                name: "sqlite",
                                ok: true,
                                detail: format!("{} readable", db_path.display()),
                                critical: true,
                            }),
                            Err(e) => checks.push(Check {
                                name: "sqlite",
                                ok: false,
                                detail: format!("{}: {e}", db_path.display()),
                                critical: true,
                            }),
                        }
                    } else {
                        checks.push(Check {
                            name: "sqlite",
                            ok: false,
                            detail: format!("db file missing: {}", db_path.display()),
                            critical: true,
                        });
                    }
                }
            }
        }
    }

    // 4. Binding detection: known ACP-capable agent binaries on PATH.
    for (name, probe) in [
        ("claude-agent-acp", "claude-agent-acp"),
        ("claude", "claude"),
        ("opencode", "opencode"),
        ("codex", "codex"),
    ] {
        let found = find_on_path(probe);
        let detail = match &found {
            Some(p) => format!("{name}: {p}"),
            None => format!("{name}: not found"),
        };
        checks.push(Check {
            name: "binding",
            ok: found.is_some(),
            detail,
            critical: false,
        });
    }

    // 5. Version / protocol
    checks.push(Check {
        name: "version",
        ok: true,
        detail: format!(
            "mace-cli {} protocol v{}",
            env!("CARGO_PKG_VERSION"),
            mace_protocol::types::PROTOCOL_VERSION
        ),
        critical: false,
    });

    let all_ok = checks.iter().all(|c| c.ok || !c.critical);
    if json_out {
        let v = json!({
            "ok": all_ok,
            "checks": checks.iter().map(|c| json!({
                "name": c.name, "ok": c.ok, "critical": c.critical, "detail": c.detail,
            })).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else {
        for c in &checks {
            println!(
                "{} {} {} — {}",
                if c.ok { "ok  " } else { "FAIL" },
                c.name,
                if c.critical { "(critical)" } else { "" },
                c.detail
            );
        }
        println!("doctor: {}", if all_ok { "healthy" } else { "degraded" });
    }
    if all_ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn find_on_path(name: &str) -> Option<String> {
    let path_var = std::env::var_os("PATH")?;
    let exts: Vec<String> = if cfg!(windows) {
        vec![".exe".into(), ".cmd".into(), ".bat".into(), String::new()]
    } else {
        vec![String::new()]
    };
    for dir in std::env::split_paths(&path_var) {
        for ext in &exts {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate.display().to_string());
            }
        }
    }
    None
}
