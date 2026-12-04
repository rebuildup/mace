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

mod hook;
mod mcp;
mod plugin;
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
    },
}

#[derive(Subcommand)]
enum HookCmd {
    /// SessionStart hook.
    SessionStart,
    /// UserPromptSubmit hook.
    PromptSubmit,
    /// Stop hook.
    Stop,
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
    Record { file: PathBuf },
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
}

fn endpoint(cli: &Cli) -> PathBuf {
    cli.endpoint
        .clone()
        .unwrap_or_else(net::default_endpoint_path)
}

fn emit(json_out: bool, value: &Value, human: impl FnOnce(&Value) -> String) -> ExitCode {
    if json_out {
        println!("{}", serde_json::to_string_pretty(value).unwrap());
    } else {
        println!("{}", human(value));
    }
    ExitCode::SUCCESS
}

fn rpc(ep: &Path, method: &str, params: Value) -> Result<Value, ExitCode> {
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
    net::rpc_failover(ep, &req, read_timeout).map_err(|e| {
        eprintln!("error: {e}");
        match e {
            net::RpcError::Connect(_) => ExitCode::from(3),
            _ => ExitCode::FAILURE,
        }
    })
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
        Command::Authority {
            cmd:
                AuthorityCmd::Serve {
                    db,
                    endpoint: srv_ep,
                    port,
                    advisory_runner,
                    advisory_program,
                    advisory_args,
                    advisory_cwd,
                },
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
            let ep_path = srv_ep.unwrap_or_else(|| ep.clone());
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
                // identity injected by `mace hook` (MACE_PARTICIPANT_ID).
                let from = from.or_else(|| std::env::var("MACE_PARTICIPANT_ID").ok());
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
            cmd: EvidenceCmd::Record { file },
        } => {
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
        },
        Command::Doctor => doctor(&ep, json_out),
        Command::Hook { cmd } => {
            match cmd {
                HookCmd::SessionStart => hook::session_start(),
                HookCmd::PromptSubmit => hook::prompt_submit(),
                HookCmd::Stop => hook::stop(),
            }
            ExitCode::SUCCESS
        }
        Command::Plugin { cmd } => plugin::run(cmd, json_out),
        Command::Mcp => mcp::serve(),
        Command::Watch {
            binds,
            auto_binds,
            wake_command,
            await_timeout_ms,
            once,
        } => {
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
