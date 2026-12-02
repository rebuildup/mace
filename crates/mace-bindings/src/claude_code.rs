//! Claude Code binding — candidate Native Binding A (M1-08 / #16, ADR-0011).
//!
//! Drives `claude -p --input-format stream-json --output-format stream-json`
//! over stdio: user turns are injected as stream-json `user` messages,
//! `system/init` yields the native session id, `result` terminates a turn,
//! and agent→client `control_request`s (`can_use_tool`, `interrupt`) are
//! answered per an explicit [`PermissionPolicy`]. Resume uses the harness's
//! own `--resume <session_id>` persistence (A-06/A-12 verified in M0).
//!
//! Capability claims follow the M0 Supported Harness Manifest
//! (`experiments/native-binding/gate/`): only contract faces with primary
//! evidence are `verified`; conditional faces name their machine-checkable
//! precondition. This is a candidate binding — it is not a certified
//! supported harness until the #8 Evidence Gate sign-off.

use crate::acp::PermissionPolicy;
use mace_core::advisory::AdvisoryAttempt;
use mace_core::traits::{CapabilityProfile, CapabilityStatus, NativeBinding};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Spawn configuration for the Claude Code stream-json subprocess.
#[derive(Debug, Clone)]
pub struct ClaudeCodeConfig {
    /// Program to execute (e.g. `claude`, or a credential-injecting wrapper).
    pub program: String,
    /// Arguments placed before the fixed stream-json flags. Use this for
    /// wrapper launchers (e.g. `agent.ts claude <route> --`) or extra claude
    /// flags; the binding-owned flags always come last so they cannot be
    /// shadowed.
    pub args: Vec<String>,
    /// Working directory anchor for the session.
    pub cwd: PathBuf,
    /// Extra environment variables.
    pub env: Vec<(String, String)>,
    /// Native session to resume (`--resume <id>`); `None` starts a new one.
    pub resume_session: Option<String>,
    /// Pass `--dangerously-skip-permissions`. Only admissible for grants
    /// that carry no permission restrictions; the binding never sets this
    /// implicitly.
    pub bypass_permissions: bool,
}

impl ClaudeCodeConfig {
    pub fn new(program: impl Into<String>, cwd: PathBuf) -> Self {
        Self {
            program: program.into(),
            args: vec![],
            cwd,
            env: vec![],
            resume_session: None,
            bypass_permissions: false,
        }
    }
}

/// Errors surfaced by the Claude Code client.
#[derive(Debug)]
pub enum ClaudeCodeError {
    Io(std::io::Error),
    /// The process closed stdout or exited before the expected message.
    Closed,
    Timeout(String),
    /// The stream-json message could not be interpreted.
    Malformed(String),
}

impl std::fmt::Display for ClaudeCodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClaudeCodeError::Io(e) => write!(f, "io: {e}"),
            ClaudeCodeError::Closed => write!(f, "claude closed connection"),
            ClaudeCodeError::Timeout(m) => write!(f, "timeout: {m}"),
            ClaudeCodeError::Malformed(m) => write!(f, "malformed stream-json: {m}"),
        }
    }
}

impl std::error::Error for ClaudeCodeError {}

impl From<std::io::Error> for ClaudeCodeError {
    fn from(e: std::io::Error) -> Self {
        ClaudeCodeError::Io(e)
    }
}

/// Outcome of one completed turn (`result` message received).
#[derive(Debug, Clone)]
pub struct TurnOutcome {
    /// `session_id` seen on `system/init` or the `result` message.
    pub session_id: Option<String>,
    /// The terminal `result` message payload.
    pub result: Value,
    /// `is_error` flag from the `result` message, when present.
    pub is_error: bool,
}

enum Inbound {
    Message(Value),
    Eof,
}

/// A live Claude Code stream-json subprocess. One client owns one process;
/// a new turn is a new `user` message on the same stdin stream.
pub struct ClaudeCodeClient {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    rx: Receiver<Inbound>,
    permission: PermissionPolicy,
    session_id: Option<String>,
}

/// Builds the fixed stream-json argument vector (kept pure for tests).
fn stream_json_args(config: &ClaudeCodeConfig) -> Vec<String> {
    let mut args = config.args.clone();
    args.extend([
        "-p".to_string(),
        "--input-format".to_string(),
        "stream-json".to_string(),
        "--output-format".to_string(),
        "stream-json".to_string(),
        "--verbose".to_string(),
        "--replay-user-messages".to_string(),
    ]);
    if let Some(sid) = &config.resume_session {
        args.push("--resume".to_string());
        args.push(sid.clone());
    }
    if config.bypass_permissions {
        args.push("--dangerously-skip-permissions".to_string());
    }
    args
}

/// Shapes the `control_response` answering one agent `control_request`.
/// Unknown subtypes get an explicit error response — never a silent allow.
fn control_response(request_id: &Value, subtype: &str, permission: PermissionPolicy) -> Value {
    let base = |inner: Value| {
        json!({
            "type": "control_response",
            "response": {"subtype": "success", "request_id": request_id, "response": inner}
        })
    };
    match subtype {
        "can_use_tool" => base(json!({
            "behavior": match permission {
                PermissionPolicy::AllowOnce => "allow",
                _ => "deny",
            },
            "message": "answered by mace claude-code binding"
        })),
        "interrupt" => base(Value::Null),
        other => json!({
            "type": "control_response",
            "response": {
                "subtype": "error",
                "request_id": request_id,
                "error": format!("unsupported control_request subtype: {other}")
            }
        }),
    }
}

impl ClaudeCodeClient {
    /// Spawns the configured claude process. `event_sink` receives every
    /// parsed inbound message (the Observation contract surface).
    pub fn spawn(
        config: &ClaudeCodeConfig,
        permission: PermissionPolicy,
        event_sink: Option<std::sync::mpsc::Sender<Value>>,
    ) -> Result<Self, ClaudeCodeError> {
        let mut cmd = Command::new(&config.program);
        cmd.args(stream_json_args(config))
            .current_dir(&config.cwd)
            .envs(config.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd.spawn()?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().expect("stdin")));
        let stdout = child.stdout.take().expect("stdout");

        let (tx, rx) = channel::<Inbound>();
        {
            let sink = event_sink.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => {
                            let _ = tx.send(Inbound::Eof);
                            return;
                        }
                        Ok(_) => {}
                    }
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<Value>(trimmed) {
                        Ok(v) => {
                            if let Some(s) = &sink {
                                let _ = s.send(v.clone());
                            }
                            if tx.send(Inbound::Message(v)).is_err() {
                                return;
                            }
                        }
                        // stream-json mode emits only JSON; noise is dropped.
                        Err(_) => continue,
                    }
                }
            });
        }

        Ok(Self {
            child,
            stdin,
            rx,
            permission,
            session_id: config.resume_session.clone(),
        })
    }

    fn send(&self, msg: &Value) -> Result<(), ClaudeCodeError> {
        let mut line = serde_json::to_string(msg).expect("serialize json");
        line.push('\n');
        let mut w = self.stdin.lock().unwrap();
        w.write_all(line.as_bytes())?;
        w.flush()?;
        Ok(())
    }

    /// Injects one user turn (stream-json `user` message).
    pub fn send_user(&self, text: &str) -> Result<(), ClaudeCodeError> {
        self.send(&json!({
            "type": "user",
            "message": {"role": "user", "content": [{"type": "text", "text": text}]}
        }))
    }

    /// Sends the `interrupt` control_request (A-08/A-09 quiescence).
    pub fn interrupt(&self) -> Result<(), ClaudeCodeError> {
        self.send(&json!({
            "type": "control_request",
            "request_id": format!("mace-interrupt-{}", uuidish()),
            "request": {"subtype": "interrupt"}
        }))
    }

    fn recv(&self, timeout: Duration) -> Result<Option<Value>, ClaudeCodeError> {
        match self.rx.recv_timeout(timeout) {
            Ok(Inbound::Message(v)) => Ok(Some(v)),
            Ok(Inbound::Eof) => Ok(None),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                Err(ClaudeCodeError::Timeout("read".into()))
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        }
    }

    /// Runs one turn to its `result` message, answering `control_request`s
    /// inline. Captures `session_id` from `system/init` and the result.
    pub fn wait_turn(&mut self, deadline: Instant) -> Result<TurnOutcome, ClaudeCodeError> {
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(ClaudeCodeError::Timeout("turn result".into()));
            }
            let msg = match self.recv(remaining.min(Duration::from_secs(5)))? {
                Some(v) => v,
                None => return Err(ClaudeCodeError::Closed),
            };
            match msg.get("type").and_then(Value::as_str) {
                Some("system") if msg.get("subtype").and_then(Value::as_str) == Some("init") => {
                    if let Some(sid) = msg.get("session_id").and_then(Value::as_str) {
                        self.session_id = Some(sid.to_string());
                    }
                }
                Some("control_request") => {
                    let request_id = msg
                        .pointer("/request_id")
                        .or_else(|| msg.pointer("/requestId"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    let subtype = msg
                        .pointer("/request/subtype")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    self.send(&control_response(&request_id, &subtype, self.permission))?;
                }
                Some("result") => {
                    let session = msg
                        .get("session_id")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .or_else(|| self.session_id.clone());
                    return Ok(TurnOutcome {
                        session_id: session,
                        is_error: msg
                            .get("is_error")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        result: msg,
                    });
                }
                _ => {}
            }
        }
    }

    /// Convenience: send a prompt and wait for the turn result.
    pub fn prompt(
        &mut self,
        text: &str,
        deadline: Instant,
    ) -> Result<TurnOutcome, ClaudeCodeError> {
        self.send_user(text)?;
        self.wait_turn(deadline)
    }

    /// Native session id once `system/init` has been observed.
    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }
}

fn uuidish() -> u128 {
    // Request ids only need uniqueness within the process; a timestamp+pid
    // mix is sufficient and keeps mace-core ids out of the wire shim.
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
        ^ ((std::process::id() as u128) << 64)
}

impl Drop for ClaudeCodeClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The Claude Code binding: capability profile + `NativeBinding` contract.
pub struct ClaudeCodeBinding {
    harness_version: String,
    /// Whether the deployment enforces permission restrictions through the
    /// stream-json control channel (non-bypass permission mode + explicit
    /// deny policy). Set at construction; the binding never upgrades it.
    permission_enforceable: bool,
}

impl ClaudeCodeBinding {
    pub fn new(harness_version: impl Into<String>) -> Self {
        Self {
            harness_version: harness_version.into(),
            permission_enforceable: false,
        }
    }

    /// Marks the binding as running under an enforceable permission
    /// configuration (restricted tool/permission mode with deny-by-default
    /// control responses, per M0 A-10 evidence).
    pub fn with_permission_enforcement(mut self) -> Self {
        self.permission_enforceable = true;
        self
    }
}

impl NativeBinding for ClaudeCodeBinding {
    fn capability_profile(&self) -> CapabilityProfile {
        // Statuses reflect the M0-07 Supported Harness Manifest for
        // claude-code 2.1.332. `verified` only where probes produced primary
        // evidence; `conditional` where the binding can check the condition
        // mechanically at session setup.
        let mut capabilities = BTreeMap::new();
        for (k, v) in [
            // Invocation: stream-json input + Agent tool/SendMessage (A-03).
            ("invocation", CapabilityStatus::Verified),
            // Identity: session_id/uuid/msg_id structured fields (A-01).
            ("identity", CapabilityStatus::Verified),
            // Observation: full stream-json event surface (A-05).
            ("observation", CapabilityStatus::Verified),
            // Delivery: SendMessage/Agent tool result correlation (A-03).
            ("delivery", CapabilityStatus::Verified),
            // Wake/resume: --resume <session_id> (A-06).
            ("resume", CapabilityStatus::Verified),
            // Quiescence: interrupt control_request (A-08/A-09).
            ("interrupt", CapabilityStatus::Verified),
            // Authority: --permission-mode/--tools/--restricted +
            // can_use_tool control responses (A-10 verified under a
            // restricted profile; bypass mode is never claimed).
            ("permissions", CapabilityStatus::Verified),
            // Structured advisory output: no schema-enforced channel;
            // client-side validation only (A-11 equivalent).
            ("structured_output", CapabilityStatus::Conditional),
            // Remote transport: claude-code itself is local; remote
            // execution went through SSH-over-ACP in M0, not this binding.
            ("remote_transport", CapabilityStatus::Unsupported),
            // Wake/notification: A-04 verified only as polling observation;
            // there is no push notification channel.
            ("wake", CapabilityStatus::Conditional),
            // Input exclusivity: stream-json serializes turns; control
            // channel ordering is protocol-defined (A-13 conditional in
            // manifest for cross-process input).
            ("input_exclusivity", CapabilityStatus::Conditional),
            // Recovery: session persistence + --resume reconciliation
            // (A-12 verified).
            ("recovery", CapabilityStatus::Verified),
            // Multi-session: one process per session; parallel sessions
            // are independent processes.
            ("multi_session", CapabilityStatus::Verified),
        ] {
            capabilities.insert(k.to_string(), v);
        }
        CapabilityProfile {
            binding_kind: "claude-code".into(),
            harness: "claude-code".into(),
            harness_version: self.harness_version.clone(),
            capabilities,
        }
    }

    /// Fail-closed unless the binding was explicitly constructed with
    /// permission enforcement (`with_permission_enforcement`) — i.e. the
    /// deployment runs a restricted permission mode and deny-by-default
    /// control responses (M0 A-10 precondition).
    fn can_enforce_permissions(&self, _profile_ref: &str) -> bool {
        self.permission_enforceable
    }

    fn session_namespace(&self) -> &str {
        "claude-code"
    }
}

// ---------- advisory runner (M1-10 / #18, TD 10.9) ----------

/// Prompt preamble for advisory sessions. The model is told the exact
/// response contract; authority-side `validate_advisory` remains the only
/// enforcement — the prompt is untrusted guidance, not a control.
const ADVISORY_INSTRUCTIONS: &str = "You are a governance advisory for the Mace ownership protocol. \
You are in a judgement-only session: do not use tools, do not write files, do not delegate. \
Respond with ONLY a single JSON object — no prose, no markdown fences — matching this schema: \
{\"request_id\": <echo>, \"marker_id\": <echo>, \"generation\": <echo>, \"term_id\": <echo>, \
\"decision\": \"renew\"|\"transfer\"|\"await\"|\"finish\"|\"blocked\", \
\"candidate\": <execution_id, only for transfer, must be one of eligible_candidates>, \
\"wait_ref\": <string, only for await, must be one of registered_wait_refs>, \
\"reason\": <non-empty string>, \"handoff\": <optional string>, \
\"evidence_refs\": <optional array of citable refs>}. \
Echo the correlation fields exactly. Never invent candidate or wait IDs.";

/// Advisory runner backed by a fresh Claude Code stream-json session per
/// attempt (TD 10.9 isolated judgement session). Every tool use is denied
/// through [`PermissionPolicy::DenyAll`], so the session cannot write,
/// delegate, or change permissions — isolation is enforced, not prompted.
/// The binding reports [`AdvisoryIsolation::EnforcedReadOnly`].
pub struct ClaudeCodeAdvisoryRunner {
    config: ClaudeCodeConfig,
}

impl ClaudeCodeAdvisoryRunner {
    pub fn new(config: ClaudeCodeConfig) -> Self {
        Self { config }
    }
}

impl mace_core::advisory::AdvisoryRunner for ClaudeCodeAdvisoryRunner {
    fn isolation(&self) -> mace_core::advisory::AdvisoryIsolation {
        mace_core::advisory::AdvisoryIsolation::EnforcedReadOnly
    }

    fn advise(
        &self,
        payload: &Value,
        deadline: Duration,
    ) -> mace_core::advisory::AdvisoryAttempt {
        let mut client = match ClaudeCodeClient::spawn(
            &self.config,
            PermissionPolicy::DenyAll,
            None,
        ) {
            Ok(c) => c,
            Err(_) => return AdvisoryAttempt::Unavailable,
        };
        let text = format!("{ADVISORY_INSTRUCTIONS}\n\nRequest payload:\n{payload}");
        let until = Instant::now() + deadline;
        match client.prompt(&text, until) {
            Ok(outcome) => {
                if outcome.is_error {
                    return AdvisoryAttempt::Unavailable;
                }
                let text = outcome
                    .result
                    .get("result")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                // Strict parse: free text or fenced JSON is returned as a
                // string so authority validation rejects it as malformed —
                // no partial extraction (TD 10).
                match serde_json::from_str::<Value>(&text) {
                    Ok(v) if v.is_object() => AdvisoryAttempt::Responded(v),
                    _ => AdvisoryAttempt::Responded(Value::String(text)),
                }
            }
            Err(ClaudeCodeError::Timeout(_)) => AdvisoryAttempt::Timeout,
            Err(_) => AdvisoryAttempt::Unavailable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_json_args_include_resume_and_permission_flags() {
        let mut cfg = ClaudeCodeConfig::new("claude", PathBuf::from("."));
        cfg.resume_session = Some("sess-1".into());
        cfg.bypass_permissions = true;
        cfg.args = vec!["--model".into(), "sonnet".into()];
        let args = stream_json_args(&cfg);
        let joined = args.join(" ");
        assert!(joined.contains("--input-format stream-json"));
        assert!(joined.contains("--output-format stream-json"));
        assert!(joined.contains("--resume sess-1"));
        assert!(joined.contains("--dangerously-skip-permissions"));
        assert!(joined.contains("--model sonnet"));
    }

    #[test]
    fn control_response_never_silently_allows_unknown_subtype() {
        let id = json!("req-1");
        let allow = control_response(&id, "can_use_tool", PermissionPolicy::AllowOnce);
        assert_eq!(
            allow
                .pointer("/response/response/behavior")
                .and_then(Value::as_str),
            Some("allow")
        );
        let deny = control_response(&id, "can_use_tool", PermissionPolicy::DenyAll);
        assert_eq!(
            deny.pointer("/response/response/behavior")
                .and_then(Value::as_str),
            Some("deny")
        );
        let unknown = control_response(&id, "fs/read_text_file", PermissionPolicy::AllowOnce);
        assert_eq!(
            unknown.pointer("/response/subtype").and_then(Value::as_str),
            Some("error")
        );
        let interrupt = control_response(&id, "interrupt", PermissionPolicy::Reject);
        assert_eq!(
            interrupt
                .pointer("/response/subtype")
                .and_then(Value::as_str),
            Some("success")
        );
    }

    #[test]
    fn profile_is_honest_for_candidate_binding() {
        let b = ClaudeCodeBinding::new("2.1.332");
        let p = b.capability_profile();
        assert_eq!(p.binding_kind, "claude-code");
        assert_eq!(p.harness, "claude-code");
        // Verified only where M0 produced primary evidence.
        for k in [
            "invocation",
            "identity",
            "observation",
            "delivery",
            "resume",
            "interrupt",
            "recovery",
        ] {
            assert_eq!(
                p.capabilities.get(k),
                Some(&CapabilityStatus::Verified),
                "{k} should be verified"
            );
        }
        // Conditional/unsupported faces must not be claimed verified.
        assert_eq!(
            p.capabilities.get("remote_transport"),
            Some(&CapabilityStatus::Unsupported)
        );
        assert_eq!(
            p.capabilities.get("wake"),
            Some(&CapabilityStatus::Conditional)
        );
        assert_eq!(
            p.capabilities.get("structured_output"),
            Some(&CapabilityStatus::Conditional)
        );
        // Permission enforcement is opt-in and fail-closed by default.
        assert!(!b.can_enforce_permissions("any"));
        assert!(
            ClaudeCodeBinding::new("2.1.332")
                .with_permission_enforcement()
                .can_enforce_permissions("any")
        );
        assert_eq!(b.session_namespace(), "claude-code");
    }
}
