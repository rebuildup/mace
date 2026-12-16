//! OpenCode binding — candidate Native Binding B (M1-09 / #17, ADR-0011).
//!
//! Drives the harness's own `opencode serve` v2 HTTP API (basic auth with
//! the per-process server password printed at startup): session create →
//! `session/{id}/prompt` → poll `session/{id}/message` for the `idle`
//! outcome message → `session/{id}/interrupt` for quiescence. Session
//! resume is the same `ses_*` id on the same server store (A-06/A-12).
//! An existing server can also be attached via `server_url`+`password`.
//!
//! Capability claims follow the M0 Supported Harness Manifest for
//! opencode 2.4.x: `verified` only where probes produced primary evidence.
//! A-10 permission restriction is `conditional` — it requires an isolated
//! opencode config (no global `allow *`); the binding never claims it
//! implicitly. Candidate binding: not certified until #8 sign-off.

use mace_core::advisory::{AdvisoryAttempt, AdvisoryIsolation, AdvisoryRunner};
use mace_core::traits::{CapabilityProfile, CapabilityStatus, NativeBinding};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

/// Spawn/attach configuration for the OpenCode serve API.
#[derive(Debug, Clone)]
pub struct OpenCodeConfig {
    /// Program to execute for `opencode serve` (default `opencode`).
    pub program: String,
    /// Extra args placed before `serve` (e.g. wrapper launchers).
    pub args: Vec<String>,
    /// Working directory the server treats as project root.
    pub cwd: PathBuf,
    /// Extra environment variables.
    pub env: Vec<(String, String)>,
    /// Attach to an already-running server instead of spawning one.
    /// `server_url` like `http://127.0.0.1:4096` plus its basic-auth
    /// password (printed by `opencode serve` at startup).
    pub attach: Option<ServerAttach>,
    /// Port for a spawned server; `None` picks a free localhost port.
    pub port: Option<u16>,
    /// Optional model pin for created sessions: `(providerID, modelID)`.
    /// `None` lets the server choose its configured default.
    pub model: Option<(String, String)>,
}

/// Credentials for an already-running `opencode serve` instance.
#[derive(Debug, Clone)]
pub struct ServerAttach {
    pub server_url: String,
    pub password: String,
}

impl OpenCodeConfig {
    pub fn new(cwd: PathBuf) -> Self {
        Self {
            program: "opencode".into(),
            args: vec![],
            cwd,
            env: vec![],
            attach: None,
            port: None,
            model: None,
        }
    }
}

/// Errors surfaced by the OpenCode client.
#[derive(Debug)]
pub enum OpenCodeError {
    Io(std::io::Error),
    /// HTTP status outside 2xx, with the response body excerpt.
    Http {
        status: u16,
        body: String,
    },
    /// Transport-level failure (connect/read/write).
    Transport(String),
    /// The spawned server did not report a password in time.
    ServerStartTimeout,
    /// API response did not contain the expected field.
    Malformed(String),
    Timeout(String),
}

impl std::fmt::Display for OpenCodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenCodeError::Io(e) => write!(f, "io: {e}"),
            OpenCodeError::Http { status, body } => write!(f, "http {status}: {body}"),
            OpenCodeError::Transport(m) => write!(f, "transport: {m}"),
            OpenCodeError::ServerStartTimeout => write!(f, "server start timeout"),
            OpenCodeError::Malformed(m) => write!(f, "malformed response: {m}"),
            OpenCodeError::Timeout(m) => write!(f, "timeout: {m}"),
        }
    }
}

impl std::error::Error for OpenCodeError {}

impl From<std::io::Error> for OpenCodeError {
    fn from(e: std::io::Error) -> Self {
        OpenCodeError::Io(e)
    }
}

/// Outcome of one completed turn, mirrored from the `idle` message.
#[derive(Debug, Clone)]
pub struct TurnOutcome {
    pub session_id: String,
    /// `succeeded` / `failed` / `interrupted`.
    pub outcome: String,
    /// The idle message id, when present.
    pub idle_message_id: Option<String>,
}

/// Minimal HTTP/1.1 client for the localhost serve API. One request per
/// connection (`Connection: close`); no keep-alive state to manage.
struct Api {
    host: String,
    port: u16,
    auth: String,
}

fn base64_encode(input: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.as_bytes().chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

impl Api {
    fn parse_server_url(url: &str) -> Result<(String, u16), OpenCodeError> {
        let rest = url
            .strip_prefix("http://")
            .or_else(|| url.strip_prefix("https://"))
            .ok_or_else(|| OpenCodeError::Malformed(format!("unsupported server url: {url}")))?;
        let (host, port) = rest
            .split_once(':')
            .ok_or_else(|| OpenCodeError::Malformed(format!("server url lacks port: {url}")))?;
        let port: u16 = port
            .split('/')
            .next()
            .unwrap_or("")
            .parse()
            .map_err(|_| OpenCodeError::Malformed(format!("bad server port: {url}")))?;
        Ok((host.to_string(), port))
    }

    fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, OpenCodeError> {
        let payload = body
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| OpenCodeError::Malformed(format!("request serialize: {e}")))?;
        let mut stream = TcpStream::connect((self.host.as_str(), self.port)).map_err(|e| {
            OpenCodeError::Transport(format!("connect {}:{}: {e}", self.host, self.port))
        })?;
        stream.set_read_timeout(Some(Duration::from_secs(30))).ok();
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}:{}\r\nAuthorization: Basic {}\r\nAccept: application/json\r\nConnection: close\r\n",
            self.host, self.port, self.auth
        );
        if let Some(b) = &payload {
            req.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{b}",
                b.len()
            ));
        } else {
            req.push_str("\r\n");
        }
        stream.write_all(req.as_bytes())?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw)?;
        let text = String::from_utf8_lossy(&raw);
        let (head, body_text) = text
            .split_once("\r\n\r\n")
            .ok_or_else(|| OpenCodeError::Malformed("response missing header boundary".into()))?;
        let status: u16 = head
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| OpenCodeError::Malformed(format!("bad status line: {head}")))?;
        // Strip chunked transfer encoding if present (serve may chunk).
        let body_text = if head
            .to_ascii_lowercase()
            .contains("transfer-encoding: chunked")
        {
            dechunk(body_text.as_bytes())
        } else {
            body_text.as_bytes().to_vec()
        };
        let body_text = String::from_utf8_lossy(&body_text).to_string();
        if !(200..300).contains(&status) {
            return Err(OpenCodeError::Http {
                status,
                body: body_text.chars().take(400).collect(),
            });
        }
        serde_json::from_str(&body_text)
            .map_err(|e| OpenCodeError::Malformed(format!("json: {e} body={body_text}")))
    }
}

/// Decodes a chunked transfer body (sizes are hex lines).
fn dechunk(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(i) = data[pos..].iter().position(|&b| b == b'\n') {
        let line_end = pos + i;
        let size_str = String::from_utf8_lossy(&data[pos..line_end])
            .trim()
            .trim_end_matches('\r')
            .to_string();
        let size =
            usize::from_str_radix(size_str.split(';').next().unwrap_or("0"), 16).unwrap_or(0);
        pos = line_end + 1;
        if size == 0 {
            break;
        }
        let end = (pos + size).min(data.len());
        out.extend_from_slice(&data[pos..end]);
        pos = end + 2; // skip CRLF after chunk
    }
    out
}

/// A live connection to an `opencode serve` instance.
pub struct OpenCodeClient {
    api: Api,
    model: Option<(String, String)>,
    child: Option<Child>,
}

impl OpenCodeClient {
    /// Spawns `opencode serve` (unless `config.attach` is set) and returns
    /// an authenticated API client. The server password is read from the
    /// child's stdout banner.
    pub fn connect(config: &OpenCodeConfig) -> Result<Self, OpenCodeError> {
        let model = config.model.clone();
        let (api, child) = match &config.attach {
            Some(a) => {
                let (host, port) = Api::parse_server_url(&a.server_url)?;
                (
                    Api {
                        host,
                        port,
                        auth: base64_encode(&format!("opencode:{}", a.password)),
                    },
                    None,
                )
            }
            None => Self::spawn_server(config)?,
        };
        Ok(Self { api, model, child })
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map(|a| a.port())
            .unwrap_or(4096)
    }

    fn spawn_server(config: &OpenCodeConfig) -> Result<(Api, Option<Child>), OpenCodeError> {
        let port = config.port.unwrap_or_else(Self::free_port);
        let mut cmd = Command::new(&config.program);
        cmd.args(config.args.iter())
            .args([
                "serve",
                "--hostname",
                "127.0.0.1",
                "--port",
                &port.to_string(),
            ])
            .current_dir(&config.cwd)
            .envs(config.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd.spawn()?;
        let stdout = child.stdout.take().expect("stdout");
        // The "server password <token>" banner is printed on stdout. A
        // reader thread forwards lines so startup can enforce a deadline;
        // after the password is found the same thread keeps draining.
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                let _ = tx.send(line.trim().to_string());
                line.clear();
            }
        });
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut password: Option<String> = None;
        while Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(line) => {
                    if let Some(rest) = line.strip_prefix("server password ") {
                        password = Some(rest.trim().to_string());
                        break;
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if child.try_wait().ok().flatten().is_some() {
                        return Err(OpenCodeError::Malformed(
                            "opencode serve exited during startup".into(),
                        ));
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let password = password.ok_or(OpenCodeError::ServerStartTimeout)?;
        Ok((
            Api {
                host: "127.0.0.1".into(),
                port,
                auth: base64_encode(&format!("opencode:{password}")),
            },
            Some(child),
        ))
    }

    fn get(&self, path: &str) -> Result<Value, OpenCodeError> {
        self.api.request("GET", path, None)
    }

    fn post(&self, path: &str, body: &Value) -> Result<Value, OpenCodeError> {
        self.api.request("POST", path, Some(body))
    }

    /// Creates a session (idempotent when `id` is supplied — server returns
    /// the existing session unchanged).
    pub fn create_session(&self) -> Result<String, OpenCodeError> {
        let mut body = json!({});
        if let Some((provider, id)) = &self.model {
            body["model"] = json!({"providerID": provider, "id": id});
        }
        let v = self.post("/api/session", &body)?;
        v.pointer("/data/id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| OpenCodeError::Malformed("session.create missing data.id".into()))
    }

    /// Enqueues a user prompt; returns the inbox item id.
    pub fn prompt(&self, session_id: &str, text: &str) -> Result<String, OpenCodeError> {
        let v = self.post(
            &format!("/api/session/{session_id}/prompt"),
            &json!({"text": text}),
        )?;
        v.pointer("/data/id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| OpenCodeError::Malformed("prompt missing data.id".into()))
    }

    /// Requests interruption of the active turn (A-08/A-09).
    pub fn interrupt(&self, session_id: &str) -> Result<bool, OpenCodeError> {
        let v = self.post(&format!("/api/session/{session_id}/interrupt"), &json!({}))?;
        Ok(v.pointer("/interrupted")
            .and_then(Value::as_bool)
            .unwrap_or(false))
    }

    /// Polls the message list until an `idle` outcome newer than
    /// `since_ms` (epoch millis) appears, or the deadline expires.
    pub fn wait_turn(
        &self,
        session_id: &str,
        since_ms: u64,
        deadline: Instant,
    ) -> Result<TurnOutcome, OpenCodeError> {
        loop {
            if Instant::now() >= deadline {
                return Err(OpenCodeError::Timeout(format!(
                    "turn idle for session {session_id}"
                )));
            }
            let v = self.get(&format!("/api/session/{session_id}/message"))?;
            if let Some(items) = v.pointer("/data").and_then(Value::as_array) {
                for m in items.iter().rev() {
                    if m.get("type").and_then(Value::as_str) != Some("idle") {
                        continue;
                    }
                    let created = m
                        .pointer("/time/created")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    if created <= since_ms {
                        continue;
                    }
                    let outcome = m
                        .get("outcome")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown")
                        .to_string();
                    return Ok(TurnOutcome {
                        session_id: session_id.to_string(),
                        outcome,
                        idle_message_id: m.get("id").and_then(Value::as_str).map(str::to_string),
                    });
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// Convenience: prompt and wait for the turn's idle outcome.
    pub fn run_turn(
        &self,
        session_id: &str,
        text: &str,
        deadline: Instant,
    ) -> Result<TurnOutcome, OpenCodeError> {
        let since = now_ms();
        self.prompt(session_id, text)?;
        self.wait_turn(session_id, since, deadline)
    }

    /// Session info (`time.busy/idle`, `outcome`) for liveness checks.
    pub fn session_info(&self, session_id: &str) -> Result<Value, OpenCodeError> {
        self.get(&format!("/api/session/{session_id}"))
    }
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl Drop for OpenCodeClient {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The OpenCode binding: capability profile + `NativeBinding` contract.
pub struct OpenCodeBinding {
    harness_version: String,
    /// Whether the deployment enforces permission restrictions through an
    /// isolated opencode config (toolset exclusion / permission rules
    /// without a global `allow *`). Opt-in only; default fail-closed.
    permission_enforceable: bool,
}

impl OpenCodeBinding {
    pub fn new(harness_version: impl Into<String>) -> Self {
        Self {
            harness_version: harness_version.into(),
            permission_enforceable: false,
        }
    }

    /// Marks the binding as running under an isolated permission
    /// configuration (M0 A-10 precondition for opencode).
    pub fn with_permission_enforcement(mut self) -> Self {
        self.permission_enforceable = true;
        self
    }
}

impl NativeBinding for OpenCodeBinding {
    fn capability_profile(&self) -> CapabilityProfile {
        // Statuses reflect the M0-07 Supported Harness Manifest for
        // opencode 2.4.x. Permission enforcement stays conditional: it is
        // only admissible under an isolated config without global allow.
        let mut capabilities = BTreeMap::new();
        for (k, v) in [
            // Invocation: serve API session/prompt (verified A-01/A-03).
            ("invocation", CapabilityStatus::Verified),
            // Identity: ses_/msg_/prt_ structured ids (verified A-01).
            ("identity", CapabilityStatus::Verified),
            // Observation: message list + event stream + session state
            // (verified A-05/A-07).
            ("observation", CapabilityStatus::Verified),
            // Delivery: subagent background-result sessionID correlation
            // (verified A-03).
            ("delivery", CapabilityStatus::Verified),
            // Wake/resume: --session / same ses_* id on the server store
            // (verified A-06).
            ("resume", CapabilityStatus::Verified),
            // Quiescence: session/{id}/interrupt API (verified A-08/A-09).
            ("interrupt", CapabilityStatus::Verified),
            // Authority: toolset exclusion/permission rules — conditional
            // on isolated profile (A-10 conditional in manifest).
            ("permissions", CapabilityStatus::Conditional),
            // Structured advisory output: client-side validation (A-11
            // schema enforcement absent).
            ("structured_output", CapabilityStatus::Conditional),
            // Remote transport: serve API is a documented remote boundary;
            // A-02 verified via Tailscale host in M0.
            ("remote_transport", CapabilityStatus::Verified),
            // Wake/notification: completion observed via polling/SSE;
            // background-job completion-notification hang observed once
            // (A-04 conditional — foreground turn + polling is the
            // supported path).
            ("wake", CapabilityStatus::Conditional),
            // Input exclusivity: server serializes session input; verified
            // for the session scope in M0.
            ("input_exclusivity", CapabilityStatus::Verified),
            // Recovery: server-side outcome reconciliation after disconnect
            // (verified A-12).
            ("recovery", CapabilityStatus::Verified),
            // Multi-session: sessions are first-class server objects.
            ("multi_session", CapabilityStatus::Verified),
        ] {
            capabilities.insert(k.to_string(), v);
        }
        CapabilityProfile {
            binding_kind: "opencode".into(),
            harness: "opencode".into(),
            harness_version: self.harness_version.clone(),
            capabilities,
        }
    }

    /// Fail-closed unless the binding was explicitly constructed with
    /// permission enforcement under an isolated opencode config (M0 A-10
    /// precondition).
    fn can_enforce_permissions(&self, _profile_ref: &str) -> bool {
        self.permission_enforceable
    }

    fn session_namespace(&self) -> &str {
        "opencode"
    }
}

// ---------- advisory runner (M1-10 / #18, TD 10.9) ----------

/// Configuration for one-shot `opencode run` advisory sessions.
///
/// `args` are placed before the binding-owned `run --format json`
/// arguments so wrapper launchers (e.g. a credential router) keep working.
#[derive(Debug, Clone)]
pub struct OpenCodeAdvisoryConfig {
    /// Program to execute (e.g. `opencode`, or a credential-injecting wrapper).
    pub program: String,
    /// Extra args placed before `run` (wrapper launchers / global flags).
    pub args: Vec<String>,
    /// Working directory the run treats as project root.
    pub cwd: PathBuf,
    /// Extra environment variables. `OPENCODE_CONFIG_CONTENT` is always
    /// overridden with the deny-all advisory profile after these are applied.
    pub env: Vec<(String, String)>,
}

impl OpenCodeAdvisoryConfig {
    pub fn new(program: impl Into<String>, cwd: PathBuf) -> Self {
        Self {
            program: program.into(),
            args: vec![],
            cwd,
            env: vec![],
        }
    }
}

/// Comprehensive deny profile injected for every advisory run (M0 A-10:
/// partial denies are bypassable through the shell tool, so the profile
/// must deny every action/resource).
const ADVISORY_DENY_CONFIG: &str =
    r#"{"permissions":[{"action":"*","resource":"*","effect":"deny"}]}"#;

/// Advisory runner backed by a fresh `opencode run --format json` process
/// per attempt (TD 10.9 independent judgement session). The deny-all
/// `OPENCODE_CONFIG_CONTENT` profile is enforced by the harness, not by
/// prompt text, so writes/delegation/permission changes are refused.
/// Authority-side `validate_advisory` remains the only response gate.
pub struct OpenCodeAdvisoryRunner {
    config: OpenCodeAdvisoryConfig,
}

impl OpenCodeAdvisoryRunner {
    pub fn new(config: OpenCodeAdvisoryConfig) -> Self {
        Self { config }
    }

    /// Builds the argv tail after the configured wrapper args. Kept pure
    /// for tests: `run --format json <prompt>` with the prompt as one arg.
    fn run_args(args: &[String], prompt: &str) -> Vec<String> {
        let mut v = args.to_vec();
        v.extend([
            "run".to_string(),
            "--format".to_string(),
            "json".to_string(),
            prompt.to_string(),
        ]);
        v
    }
}

impl AdvisoryRunner for OpenCodeAdvisoryRunner {
    fn isolation(&self) -> AdvisoryIsolation {
        AdvisoryIsolation::EnforcedReadOnly
    }

    fn advise(&self, payload: &Value, deadline: Duration) -> AdvisoryAttempt {
        let prompt = crate::advisory::prompt(payload);
        let mut cmd = Command::new(&self.config.program);
        cmd.args(Self::run_args(&self.config.args, &prompt))
            .current_dir(&self.config.cwd)
            .envs(
                self.config
                    .env
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str())),
            )
            // Applied last so a caller-supplied config cannot widen the
            // advisory session beyond judgement-only.
            .env("OPENCODE_CONFIG_CONTENT", ADVISORY_DENY_CONFIG)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(_) => return AdvisoryAttempt::Unavailable,
        };
        let stdout = child.stdout.take().expect("stdout");
        let (tx, rx) = channel::<Option<Value>>();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => {
                        let _ = tx.send(None);
                        return;
                    }
                    Ok(_) => {}
                }
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                // opencode may emit non-JSON banner lines; only parsed
                // events feed the response extractor.
                if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                    if tx.send(Some(v)).is_err() {
                        return;
                    }
                }
            }
        });

        let until = Instant::now() + deadline;
        let mut text = String::new();
        let mut saw_error = false;
        let mut stdout_eof = false;
        while !stdout_eof {
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                let _ = child.kill();
                let _ = child.wait();
                return AdvisoryAttempt::Timeout;
            }
            match rx.recv_timeout(remaining.min(Duration::from_secs(5))) {
                Ok(Some(v)) => match v.get("type").and_then(Value::as_str) {
                    Some("text") => {
                        if let Some(t) = v.pointer("/part/text").and_then(Value::as_str) {
                            text.push_str(t);
                            text.push('\n');
                        }
                    }
                    Some("error") => saw_error = true,
                    _ => {}
                },
                Ok(None) => stdout_eof = true,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        if !stdout_eof {
            let _ = child.kill();
        }
        let _ = child.wait();

        let trimmed = text.trim();
        if saw_error || trimmed.is_empty() {
            return AdvisoryAttempt::Unavailable;
        }
        // Strict parse: free text or fenced JSON is returned as a string so
        // authority validation rejects it as malformed — no partial
        // extraction (TD 10).
        match serde_json::from_str::<Value>(trimmed) {
            Ok(v) if v.is_object() => AdvisoryAttempt::Responded(v),
            _ => AdvisoryAttempt::Responded(Value::String(trimmed.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(base64_encode("opencode:secret"), "b3BlbmNvZGU6c2VjcmV0");
        assert_eq!(base64_encode(""), "");
        assert_eq!(base64_encode("f"), "Zg==");
        assert_eq!(base64_encode("fo"), "Zm8=");
        assert_eq!(base64_encode("foo"), "Zm9v");
    }

    #[test]
    fn server_url_parsing() {
        assert_eq!(
            Api::parse_server_url("http://127.0.0.1:4096").unwrap(),
            ("127.0.0.1".to_string(), 4096)
        );
        assert!(Api::parse_server_url("ftp://x:1").is_err());
        assert!(Api::parse_server_url("http://noport").is_err());
    }

    #[test]
    fn dechunk_decodes_simple_body() {
        let body = b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        assert_eq!(dechunk(body), b"hello world");
    }

    #[test]
    fn profile_is_honest_for_candidate_binding() {
        let b = OpenCodeBinding::new("2.4.3");
        let p = b.capability_profile();
        assert_eq!(p.binding_kind, "opencode");
        assert_eq!(p.harness, "opencode");
        for k in [
            "invocation",
            "identity",
            "observation",
            "delivery",
            "resume",
            "interrupt",
            "remote_transport",
            "input_exclusivity",
            "recovery",
            "multi_session",
        ] {
            assert_eq!(
                p.capabilities.get(k),
                Some(&CapabilityStatus::Verified),
                "{k} should be verified"
            );
        }
        assert_eq!(
            p.capabilities.get("permissions"),
            Some(&CapabilityStatus::Conditional)
        );
        assert_eq!(
            p.capabilities.get("wake"),
            Some(&CapabilityStatus::Conditional)
        );
        assert_eq!(
            p.capabilities.get("structured_output"),
            Some(&CapabilityStatus::Conditional)
        );
        assert!(!b.can_enforce_permissions("any"));
        assert!(
            OpenCodeBinding::new("2.4.3")
                .with_permission_enforcement()
                .can_enforce_permissions("any")
        );
        assert_eq!(b.session_namespace(), "opencode");
    }

    #[test]
    fn advisory_run_args_keep_prompt_as_single_arg() {
        let args = vec!["bun".to_string(), "agent.ts".to_string()];
        let v = OpenCodeAdvisoryRunner::run_args(&args, "say \"hi\"\nnow");
        assert_eq!(
            v,
            vec![
                "bun".to_string(),
                "agent.ts".to_string(),
                "run".to_string(),
                "--format".to_string(),
                "json".to_string(),
                "say \"hi\"\nnow".to_string(),
            ]
        );
    }

    #[test]
    fn advisory_runner_reports_enforced_read_only() {
        let runner = OpenCodeAdvisoryRunner::new(OpenCodeAdvisoryConfig::new(
            "opencode",
            PathBuf::from("."),
        ));
        assert_eq!(runner.isolation(), AdvisoryIsolation::EnforcedReadOnly);
        assert!(runner.isolation().usable());
        assert!(ADVISORY_DENY_CONFIG.contains("\"effect\":\"deny\""));
    }
}
