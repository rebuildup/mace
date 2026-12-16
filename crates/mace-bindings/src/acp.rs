//! ACP (Agent Client Protocol) local binding — provisional v0.0.1.
//!
//! Implements the TD §5 binding contract over stdio newline-delimited
//! JSON-RPC: spawn → initialize → session/new|load → session/prompt →
//! session/cancel → session/load resume. Capability claims follow the M0
//! evidence (ADR-0006): only machine-verified ACP facts are marked
//! `verified`; everything else stays `conditional`/`unsupported`/
//! `unverified`.
//!
//! Permission handling is fail-closed: agent→client `session/request_permission`
//! is answered by an explicit [`PermissionPolicy`]; unknown agent requests are
//! declined with JSON-RPC error (never silently allowed).

use mace_core::traits::{CapabilityProfile, CapabilityStatus, NativeBinding};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How the binding answers `session/request_permission`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionPolicy {
    /// Always select `allow-once` when offered.
    AllowOnce,
    /// Always reject.
    Reject,
    /// Decline every permission request (equivalent to Reject for ACP
    /// agents that treat rejection as denial).
    DenyAll,
}

impl PermissionPolicy {
    fn outcome(self) -> Value {
        match self {
            PermissionPolicy::AllowOnce => {
                json!({"outcome": {"outcome": "selected", "optionId": "allow-once"}})
            }
            PermissionPolicy::Reject | PermissionPolicy::DenyAll => {
                json!({"outcome": {"outcome": "selected", "optionId": "reject"}})
            }
        }
    }
}

/// Spawn configuration for the ACP agent subprocess.
#[derive(Debug, Clone)]
pub struct AcpClientConfig {
    /// Program to execute (e.g. `claude-agent-acp` or a wrapper script).
    pub program: String,
    pub args: Vec<String>,
    /// Working directory for the agent process (session cwd anchor).
    pub cwd: PathBuf,
    /// Extra environment variables.
    pub env: Vec<(String, String)>,
    /// When set, stderr lines are forwarded here (diagnostics).
    pub stderr_log: Option<PathBuf>,
}

impl AcpClientConfig {
    pub fn new(program: impl Into<String>, cwd: PathBuf) -> Self {
        Self {
            program: program.into(),
            args: vec![],
            cwd,
            env: vec![],
            stderr_log: None,
        }
    }
}

/// Errors surfaced by the ACP client.
#[derive(Debug)]
pub enum AcpError {
    Io(std::io::Error),
    /// JSON-RPC error response from the agent.
    Rpc {
        code: i64,
        message: String,
    },
    /// Agent closed stdout / process exited.
    Closed,
    Timeout(String),
    /// Agent sent a request the binding does not implement.
    UnsupportedAgentRequest(String),
}

impl std::fmt::Display for AcpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AcpError::Io(e) => write!(f, "io: {e}"),
            AcpError::Rpc { code, message } => write!(f, "rpc {code}: {message}"),
            AcpError::Closed => write!(f, "agent closed connection"),
            AcpError::Timeout(m) => write!(f, "timeout: {m}"),
            AcpError::UnsupportedAgentRequest(m) => {
                write!(f, "unsupported agent request: {m}")
            }
        }
    }
}

impl std::error::Error for AcpError {}

impl From<std::io::Error> for AcpError {
    fn from(e: std::io::Error) -> Self {
        AcpError::Io(e)
    }
}

/// A live ACP agent subprocess speaking newline-delimited JSON-RPC on
/// stdio. Not `Send`-safe to share; one client owns one agent process.
pub struct AcpClient {
    child: Child,
    stdin: Arc<Mutex<std::process::ChildStdin>>,
    rx: Receiver<Inbound>,
    next_id: u64,
    permission: PermissionPolicy,
}

enum Inbound {
    Message(Value),
    Eof,
}

impl AcpClient {
    /// Spawns the configured agent and starts reader threads.
    /// `update_sink` receives every `session/update` notification payload.
    pub fn spawn(
        config: &AcpClientConfig,
        permission: PermissionPolicy,
        update_sink: Option<std::sync::mpsc::Sender<Value>>,
    ) -> Result<Self, AcpError> {
        let mut cmd = Command::new(&config.program);
        cmd.args(&config.args)
            .current_dir(&config.cwd)
            .envs(config.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().expect("stdin")));
        let stdout = child.stdout.take().expect("stdout");
        let stderr = child.stderr.take().expect("stderr");

        let (tx, rx) = channel::<Inbound>();
        {
            let update_tx = update_sink.clone();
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
                            // Fan out session/update notifications.
                            if v.get("method").and_then(Value::as_str) == Some("session/update") {
                                if let Some(sink) = &update_tx {
                                    let _ = sink.send(v.clone());
                                }
                            }
                            if tx.send(Inbound::Message(v)).is_err() {
                                return;
                            }
                        }
                        Err(_) => continue, // non-JSON noise on stdout is ignored
                    }
                }
            });
        }
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                line.clear();
            }
        });

        Ok(Self {
            child,
            stdin,
            rx,
            next_id: 1,
            permission,
        })
    }

    fn send(&self, msg: &Value) -> Result<(), AcpError> {
        let mut line = serde_json::to_string(msg).expect("serialize json");
        line.push('\n');
        let mut w = self.stdin.lock().unwrap();
        w.write_all(line.as_bytes())?;
        w.flush()?;
        Ok(())
    }

    /// Sends a request and returns its id; response is awaited via
    /// [`wait_response`](Self::wait_response).
    pub fn request(&mut self, method: &str, params: Value) -> Result<u64, AcpError> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": params
        }))?;
        Ok(id)
    }

    fn respond(&self, id: &Value, result: Value) -> Result<(), AcpError> {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    fn recv(&self, timeout: Duration) -> Result<Option<Value>, AcpError> {
        match self.rx.recv_timeout(timeout) {
            Ok(Inbound::Message(v)) => Ok(Some(v)),
            Ok(Inbound::Eof) => Ok(None),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                Err(AcpError::Timeout("read".into()))
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        }
    }

    /// Waits for the response to `want_id`, answering agent→client requests
    /// per the configured permission policy and declining unknown requests.
    pub fn wait_response(&mut self, want_id: u64, deadline: Instant) -> Result<Value, AcpError> {
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(AcpError::Timeout(format!("response id={want_id}")));
            }
            // Wait for the full remaining turn budget: a fixed per-message gap
            // falsely fails turns when a live harness is silent during slow
            // cold starts or long inference (#311). The loop-top deadline check
            // still produces the timeout error.
            let msg = match self.recv(remaining) {
                Ok(Some(v)) => v,
                Ok(None) => return Err(AcpError::Closed),
                Err(AcpError::Timeout(_)) => continue,
                Err(e) => return Err(e),
            };
            if msg.get("id").and_then(Value::as_u64) == Some(want_id) {
                if let Some(err) = msg.get("error") {
                    return Err(AcpError::Rpc {
                        code: err.get("code").and_then(Value::as_i64).unwrap_or(-1),
                        message: err
                            .get("message")
                            .and_then(Value::as_str)
                            .unwrap_or("unknown")
                            .to_string(),
                    });
                }
                return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
            }
            self.handle_agent_message(&msg)?;
        }
    }

    /// Handles one inbound agent→client message (request or notification).
    /// Returns `Ok(())` after answering requests; notifications are ignored
    /// here (session/update already fanned out to the sink).
    pub fn handle_agent_message(&self, msg: &Value) -> Result<(), AcpError> {
        let Some(method) = msg.get("method").and_then(Value::as_str) else {
            return Ok(());
        };
        let Some(id) = msg.get("id") else {
            return Ok(()); // notification
        };
        match method {
            "session/request_permission" => {
                self.respond(id, self.permission.outcome())?;
                Ok(())
            }
            // fs/terminal capabilities: v0.0.1 binding does not implement
            // client-side file or terminal services; decline explicitly.
            _ => {
                self.send(&json!({
                    "jsonrpc": "2.0", "id": id,
                    "error": {"code": -32601, "message": "capability not provided by mace binding"}
                }))?;
                Err(AcpError::UnsupportedAgentRequest(method.to_string()))
            }
        }
    }

    /// `initialize` handshake; returns agentInfo.
    pub fn initialize(&mut self, deadline: Instant) -> Result<Value, AcpError> {
        let id = self.request(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {},
                "clientInfo": {"name": "mace", "version": env!("CARGO_PKG_VERSION")}
            }),
        )?;
        self.wait_response(id, deadline)
    }

    /// Opens a session: `session/load` when `resume_id` is given, else
    /// `session/new`. Returns the native session id.
    pub fn open_session(
        &mut self,
        cwd: &std::path::Path,
        resume_id: Option<&str>,
        deadline: Instant,
    ) -> Result<String, AcpError> {
        let (method, params) = match resume_id {
            Some(sid) => (
                "session/load",
                json!({"sessionId": sid, "cwd": cwd.to_string_lossy(), "mcpServers": []}),
            ),
            None => (
                "session/new",
                json!({"cwd": cwd.to_string_lossy(), "mcpServers": []}),
            ),
        };
        let id = self.request(method, params)?;
        let result = self.wait_response(id, deadline)?;
        result
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| AcpError::Rpc {
                code: -1,
                message: format!("{method} response missing sessionId"),
            })
    }

    /// Sends `session/prompt` and waits for its result (stopReason etc.).
    /// `session/update` notifications are delivered to the sink; agent→client
    /// requests are answered inline while waiting.
    pub fn prompt(
        &mut self,
        session_id: &str,
        text: &str,
        deadline: Instant,
    ) -> Result<Value, AcpError> {
        let id = self.request(
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{"type": "text", "text": text}]
            }),
        )?;
        self.wait_response(id, deadline)
    }

    /// Sends `session/cancel` notification for the session.
    pub fn cancel(&mut self, session_id: &str) -> Result<(), AcpError> {
        self.send(&json!({
            "jsonrpc": "2.0", "method": "session/cancel",
            "params": {"sessionId": session_id}
        }))
    }

    /// Requests a session mode change (e.g. bypassPermissions); the agent
    /// may reject modes it does not advertise.
    pub fn set_mode(
        &mut self,
        session_id: &str,
        mode: &str,
        deadline: Instant,
    ) -> Result<(), AcpError> {
        let id = self.request(
            "session/set_mode",
            json!({"sessionId": session_id, "modeId": mode}),
        )?;
        self.wait_response(id, deadline).map(|_| ())
    }
}

/// Handle returned by [`AcpClient::spawn`]; kept for API clarity.
pub type AcpHandle = AcpClient;

/// A session bound to an execution: native session id + client.
pub struct AcpSession {
    pub client: AcpClient,
    /// Native session reference (`sessionId`); persisted by the host as the
    /// session binding for this execution.
    pub session_id: String,
}

/// The ACP binding: capability profile + `NativeBinding` contract impl.
pub struct AcpBinding {
    harness_version: String,
}

impl AcpBinding {
    pub fn new(harness_version: impl Into<String>) -> Self {
        Self {
            harness_version: harness_version.into(),
        }
    }
}

impl NativeBinding for AcpBinding {
    fn capability_profile(&self) -> CapabilityProfile {
        // Statuses reflect M0-05 evidence (ADR-0006). `verified` only where
        // probes produced primary evidence; `conditional` where the binding
        // can enforce the condition mechanically; `unsupported`/`unverified`
        // otherwise.
        let mut capabilities = BTreeMap::new();
        for (k, v) in [
            // A-01 identity/lifecycle
            ("invocation", CapabilityStatus::Verified),
            // A-03 native delegation observed via Task/TaskOutput
            ("delegation", CapabilityStatus::Verified),
            // A-05 structured observation via session/update stream
            ("observation", CapabilityStatus::Verified),
            // A-06 session resume via session/load
            ("resume", CapabilityStatus::Verified),
            // A-08/A-09 cancel -> stopReason cancelled
            ("interrupt", CapabilityStatus::Verified),
            // A-10 permission mode: session modes exist but effective
            // restriction depends on agent honoring modes; bypassPermissions
            // inheritance observed -> conditional on explicit mode set.
            ("permissions", CapabilityStatus::Conditional),
            // A-11 structured advisory output: ACP has no schema-enforced
            // result channel; prompt+client-side validation only.
            ("structured_output", CapabilityStatus::Conditional),
            // A-02 remote execution: ACP itself is stdio-local; remote
            // requires transport the binding does not provide in v0.0.1.
            ("remote_transport", CapabilityStatus::Unsupported),
            // A-04 wake/notification: prompt response + updates observed;
            // unsolicited wake delivery not part of ACP.
            ("wake", CapabilityStatus::Conditional),
            // A-13 input exclusivity: prompt queueing observed (verified
            // for ordering); session-control exclusivity is binding-managed.
            ("input_exclusivity", CapabilityStatus::Verified),
            // A-12 disconnect tolerance: agent is a child process; host
            // crash loses the session unless session/load resume works —
            // resume verified, so recovery is conditional on agent support.
            ("recovery", CapabilityStatus::Conditional),
            // A-14 multi-session: session/new per cwd; parallel sessions
            // supported by agent (promptQueueing advertised).
            ("multi_session", CapabilityStatus::Verified),
        ] {
            capabilities.insert(k.to_string(), v);
        }
        CapabilityProfile {
            binding_kind: "acp".into(),
            harness: "claude-agent-acp".into(),
            harness_version: self.harness_version.clone(),
            capabilities,
        }
    }

    /// Fail-closed: the binding can only claim permission enforcement when
    /// the caller selected an explicit policy AND the session is configured
    /// to a non-bypass mode. In v0.0.1 we cannot introspect the agent's
    /// advertised modes before session/new, so enforcement is only claimed
    /// for `DenyAll`/`Reject` policy combined with a successful `set_mode`
    /// call performed by the session opener. Conservative default: refuse.
    fn can_enforce_permissions(&self, _profile_ref: &str) -> bool {
        // The ACP binding answers request_permission deterministically, but
        // agents in bypassPermissions mode may not issue permission requests
        // at all — enforcement then depends on agent mode, which is a
        // session-level decision outside this check. Fail closed.
        false
    }

    fn session_namespace(&self) -> &str {
        "acp"
    }
}

impl Drop for AcpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_policy_outcomes() {
        assert!(
            PermissionPolicy::AllowOnce
                .outcome()
                .to_string()
                .contains("allow-once")
        );
        assert!(
            PermissionPolicy::Reject
                .outcome()
                .to_string()
                .contains("reject")
        );
    }

    #[test]
    fn profile_is_honest() {
        let b = AcpBinding::new("0.0.0-test");
        let p = b.capability_profile();
        assert_eq!(p.binding_kind, "acp");
        // remote_transport must never be claimed verified.
        assert_eq!(
            p.capabilities.get("remote_transport"),
            Some(&CapabilityStatus::Unsupported)
        );
        // permissions cannot be verified (conditional at best).
        assert_ne!(
            p.capabilities.get("permissions"),
            Some(&CapabilityStatus::Verified)
        );
        // fail-closed permission enforcement.
        assert!(!b.can_enforce_permissions("any"));
        assert_eq!(b.session_namespace(), "acp");
    }
}
