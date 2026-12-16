//! codexprobe — minimal Codex app-server JSON-RPC probe client (M0-04 / #5).
//!
//! Drives `codex app-server` over stdio (newline-delimited JSON-RPC) and records
//! the full transcript. This is experiment tooling, not product code.
//!
//! Usage:
//!   cargo run --example codexprobe -- --log <transcript.jsonl> run \
//!       --cwd <dir> --prompt <text> [--approval never|on-request] \
//!       [--thread-id <id>] [--timeout-ms N] [--interrupt-after-ms N]
//!
//! The transcript contains every raw message in both directions, which is the
//! primary evidence for ProbeResult records.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// Messages read from app-server stdout by a dedicated thread so the main
/// loop can enforce deadlines independently of inbound traffic.
enum Inbound {
    Msg(Value),
    Eof,
    ReadError(String),
}

struct AppServer {
    #[allow(dead_code)]
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    transcript: Arc<Mutex<std::fs::File>>,
    rx: Mutex<Receiver<Inbound>>,
}

impl AppServer {
    fn spawn(
        log_path: &PathBuf,
        ssh_host: &Option<String>,
        ssh_bin: &str,
        remote_codex_home: &Option<String>,
        remote_prefix: &str,
        remote_raw: &Option<String>,
    ) -> std::io::Result<Self> {
        let mut command = if let Some(host) = ssh_host {
            // Remote app-server over SSH stdio: the JSON-RPC protocol is
            // identical; only the transport host differs.
            let mut c = Command::new(ssh_bin);
            c.args(["-T", host.as_str()]);
            let remote_cmd = match remote_raw {
                Some(raw) => raw.clone(),
                None => match remote_codex_home {
                    Some(home) => format!("{remote_prefix}env CODEX_HOME={home} codex app-server"),
                    None => format!("{remote_prefix}codex app-server"),
                },
            };
            c.arg(remote_cmd);
            c
        } else {
            let mut c = Command::new("codex");
            c.args(["app-server"]);
            c
        };
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let stdin = child.stdin.take().expect("stdin");
        let stdout = child.stdout.take().expect("stdout");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)?;
        let transcript = Arc::new(Mutex::new(file));
        let (tx, rx) = mpsc::channel::<Inbound>();
        {
            let transcript = Arc::clone(&transcript);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) => {
                            let _ = tx.send(Inbound::Eof);
                            return;
                        }
                        Ok(_) => {}
                        Err(e) => {
                            let _ = tx.send(Inbound::ReadError(format!("read error: {e}")));
                            return;
                        }
                    }
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    {
                        let mut t = transcript.lock().unwrap();
                        let _ = t.write_all(line.as_bytes());
                        let _ = t.flush();
                    }
                    match serde_json::from_str(trimmed) {
                        Ok(v) => {
                            if tx.send(Inbound::Msg(v)).is_err() {
                                return;
                            }
                        }
                        Err(e) => {
                            eprintln!("non-JSON line from app-server: {trimmed} ({e})");
                        }
                    }
                }
            });
        }
        Ok(Self {
            child,
            stdin: Arc::new(Mutex::new(stdin)),
            transcript,
            rx: Mutex::new(rx),
        })
    }

    /// Wait up to `timeout` for the next inbound message. Deadlines are
    /// enforced here regardless of whether the server is sending traffic.
    fn recv(&self, timeout: Duration) -> Result<Option<Value>, String> {
        let rx = self.rx.lock().unwrap();
        match rx.recv_timeout(timeout) {
            Ok(Inbound::Msg(v)) => Ok(Some(v)),
            Ok(Inbound::Eof) => Ok(None),
            Ok(Inbound::ReadError(e)) => Err(e),
            Err(mpsc::RecvTimeoutError::Timeout) => Ok(Some(Value::Null)),
            Err(mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        }
    }

    fn record_outgoing(&self, msg: &Value) -> std::io::Result<()> {
        let mut line = serde_json::to_string(msg).expect("serialize");
        line.push('\n');
        {
            let mut t = self.transcript.lock().unwrap();
            t.write_all(line.as_bytes())?;
            t.flush()?;
        }
        let mut w = self.stdin.lock().unwrap();
        w.write_all(line.as_bytes())?;
        w.flush()
    }

    fn request(&self, method: &str, params: Value) -> std::io::Result<u64> {
        let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
        self.record_outgoing(&json!({"id": id, "method": method, "params": params}))?;
        Ok(id)
    }

    fn respond_error(&self, id: &Value, code: i64, message: &str) -> std::io::Result<()> {
        self.record_outgoing(&json!({"id": id, "error": {"code": code, "message": message}}))
    }
}

/// Read until the JSON-RPC response for `want_id` arrives.
/// Server->client requests are declined conservatively and recorded.
fn wait_response(server: &AppServer, want_id: u64, deadline: Instant) -> Result<Value, String> {
    loop {
        let now = Instant::now();
        if now > deadline {
            return Err(format!("timeout waiting for response id={want_id}"));
        }
        let wait = deadline - now;
        let msg = match server.recv(wait)? {
            Some(v) if !v.is_null() => v,
            Some(_) => continue,
            None => return Err("app-server closed stdout".to_string()),
        };
        if msg.get("id").and_then(Value::as_u64) == Some(want_id) {
            if let Some(err) = msg.get("error") {
                return Err(format!("JSON-RPC error for id={want_id}: {err}"));
            }
            return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
        }
        // Server->client request: decline.
        if msg.get("method").is_some() && msg.get("id").is_some() {
            let id = msg["id"].clone();
            let method = msg["method"].as_str().unwrap_or("?").to_string();
            eprintln!("server request: {method} — declining");
            let _ = server.respond_error(&id, -32601, "declined by mace-m0-probe");
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut log = PathBuf::from("probe-transcript.jsonl");
    let mut cwd = std::env::current_dir().unwrap();
    let mut prompt = String::new();
    let mut approval = "never".to_string();
    let mut thread_id: Option<String> = None;
    let mut timeout_ms: u64 = 300_000;
    let mut interrupt_after_ms: Option<u64> = None;
    let mut ssh_host: Option<String> = None;
    let mut ssh_bin = "ssh".to_string();
    let mut remote_codex_home: Option<String> = None;
    let mut remote_prefix = String::new();
    let mut remote_raw: Option<String> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--log" => {
                i += 1;
                log = PathBuf::from(&args[i]);
            }
            "--cwd" => {
                i += 1;
                cwd = PathBuf::from(&args[i]);
            }
            "--prompt" => {
                i += 1;
                prompt = args[i].clone();
            }
            "--approval" => {
                i += 1;
                approval = args[i].clone();
            }
            "--thread-id" => {
                i += 1;
                thread_id = Some(args[i].clone());
            }
            "--timeout-ms" => {
                i += 1;
                timeout_ms = args[i].parse().unwrap();
            }
            "--interrupt-after-ms" => {
                i += 1;
                interrupt_after_ms = Some(args[i].parse().unwrap());
            }
            "--ssh-host" => {
                i += 1;
                ssh_host = Some(args[i].clone());
            }
            "--ssh-bin" => {
                i += 1;
                ssh_bin = args[i].clone();
            }
            "--remote-codex-home" => {
                i += 1;
                remote_codex_home = Some(args[i].clone());
            }
            "--remote-prefix" => {
                i += 1;
                remote_prefix = format!("{} ", args[i].clone());
            }
            "--remote-raw" => {
                i += 1;
                remote_raw = Some(args[i].clone());
            }
            "run" => {}
            other => {
                eprintln!("unknown arg: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    if prompt.is_empty() {
        eprintln!("--prompt is required");
        std::process::exit(2);
    }

    let mut server = match AppServer::spawn(
        &log,
        &ssh_host,
        &ssh_bin,
        &remote_codex_home,
        &remote_prefix,
        &remote_raw,
    ) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("failed to spawn codex app-server: {e}");
            std::process::exit(1);
        }
    };
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);

    // initialize
    let init_id = server
        .request(
            "initialize",
            json!({"clientInfo": {"name": "mace-m0-probe", "version": "0.0.0"}}),
        )
        .expect("send initialize");
    match wait_response(&server, init_id, deadline) {
        Ok(v) => eprintln!(
            "initialize -> {}",
            serde_json::to_string(&v).unwrap_or_default()
        ),
        Err(e) => {
            eprintln!("initialize failed: {e}");
            std::process::exit(1);
        }
    }

    // thread start or resume
    let approval_json = match approval.as_str() {
        "never" => json!("never"),
        "on-request" => json!("on-request"),
        "untrusted" => json!("untrusted"),
        other => {
            eprintln!("invalid --approval: {other}");
            std::process::exit(2);
        }
    };
    let (method, params) = match &thread_id {
        Some(tid) => (
            "thread/resume",
            json!({"threadId": tid, "cwd": cwd.to_string_lossy(), "approvalPolicy": approval_json}),
        ),
        None => (
            "thread/start",
            json!({
                "cwd": cwd.to_string_lossy(),
                "approvalPolicy": approval_json,
                "sandbox": "workspace-write",
            }),
        ),
    };
    let th_id = server.request(method, params).expect("send thread request");
    let thread_resp = match wait_response(&server, th_id, deadline) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{method} failed: {e}");
            std::process::exit(1);
        }
    };
    let tid = thread_resp
        .pointer("/thread/id")
        .or_else(|| thread_resp.get("threadId"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_default();
    eprintln!("thread id: {tid}");

    // turn start
    let turn_params = json!({
        "threadId": tid,
        "input": [{"type": "text", "text": prompt}],
        "cwd": cwd.to_string_lossy(),
    });
    let turn_req = server
        .request("turn/start", turn_params)
        .expect("send turn/start");
    let turn_resp = match wait_response(&server, turn_req, deadline) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("turn/start failed: {e}");
            std::process::exit(1);
        }
    };
    let turn_id = turn_resp
        .pointer("/turn/id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    eprintln!("turn id: {turn_id}");

    // wait for turn/completed notification (or interrupt). recv is bounded by
    // the nearest deadline so timeouts fire even when the server is silent.
    let interrupt_deadline =
        interrupt_after_ms.map(|ms| Instant::now() + Duration::from_millis(ms));
    let mut interrupted = false;
    loop {
        let now = Instant::now();
        if now > deadline {
            eprintln!("timeout waiting for turn/completed");
            break;
        }
        if let Some(d) = interrupt_deadline {
            if !interrupted && now > d {
                eprintln!("sending turn/interrupt for {turn_id}");
                let _ = server.request(
                    "turn/interrupt",
                    json!({"threadId": tid, "turnId": turn_id}),
                );
                interrupted = true;
            }
        }
        let next_deadline = match interrupt_deadline {
            Some(d) if !interrupted => d.min(deadline),
            _ => deadline,
        };
        let wait = next_deadline.saturating_duration_since(now);
        let msg = match server.recv(wait) {
            Ok(Some(v)) if !v.is_null() => v,
            Ok(Some(_)) => continue,
            Ok(None) => {
                eprintln!("app-server closed stdout");
                break;
            }
            Err(e) => {
                eprintln!("read error: {e}");
                break;
            }
        };
        if msg.get("method").is_some() && msg.get("id").is_some() {
            let id = msg["id"].clone();
            let method = msg["method"].as_str().unwrap_or("?").to_string();
            eprintln!("server request: {method} — declining");
            let _ = server.respond_error(&id, -32601, "declined by mace-m0-probe");
            continue;
        }
        if msg.get("method").and_then(Value::as_str) == Some("turn/completed") {
            // multi_agent_v2 emits turn/completed for sub-agent threads too;
            // only the root thread's completion ends this probe.
            let completed_thread = msg
                .pointer("/params/threadId")
                .and_then(Value::as_str)
                .unwrap_or("");
            if completed_thread == tid {
                eprintln!("turn/completed received for root thread {tid}");
                break;
            }
            eprintln!("turn/completed for sub-thread {completed_thread} (ignored)");
            continue;
        }
    }

    // best-effort cleanup: kill child
    let _ = server.child.kill();
    eprintln!("done. transcript: {}", log.display());
}
