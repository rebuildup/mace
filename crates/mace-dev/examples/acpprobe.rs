//! acpprobe — minimal ACP (Agent Client Protocol) probe client (M0-05 / #6).
//!
//! Drives an ACP server over stdio newline-delimited JSON-RPC. Default target
//! is `claude-agent-acp` launched through the dotfiles with-secrets wrapper
//! with the claude.openrouter-free route's ANTHROPIC_* env mapping applied
//! manually (the agent router's claude harness is fixed to `claude`).
//! Records the full transcript as primary probe evidence.
//!
//! Usage:
//!   cargo run --example acpprobe -- --log <transcript.jsonl> run \
//!       --cwd <dir> --prompt <text> [--session-id <id>] \
//!       [--permission allow|deny] [--timeout-ms N] [--cancel-after-ms N]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Acp {
    #[allow(dead_code)]
    child: Child,
    stdin: Arc<Mutex<std::process::ChildStdin>>,
    transcript: Arc<Mutex<std::fs::File>>,
    rx: Receiver<Option<Value>>,
    next_id: u64,
}

const MODEL: &str = "nvidia/nemotron-3-ultra-550b-a55b:free";

fn acp_cmd(cwd: &PathBuf) -> Command {
    // with-secrets injects Infisical dev secrets; we then map the
    // openrouter-free route's credential to the ANTHROPIC_* names the
    // claude adapter uses (mirrors dotfiles planAnthropic).
    // NOTE: must be Git Bash explicitly — System32\bash.exe is WSL and cannot
    // see C:/ paths or the CRLF with-secrets script.
    let mut c = Command::new(r"C:\Program Files\Git\bin\bash.exe");
    c.arg("C:/Users/rebui/.dotfiles/script/with-secrets")
        .arg("sh")
        .arg("-c")
        .arg(format!(
            "export ANTHROPIC_BASE_URL={MODEL_BASE} ANTHROPIC_AUTH_TOKEN=\"$OPENROUTER_API_KEY\" \
             ANTHROPIC_MODEL={MODEL} ANTHROPIC_SMALL_FAST_MODEL={MODEL} \
             ANTHROPIC_DEFAULT_OPUS_MODEL={MODEL} ANTHROPIC_DEFAULT_SONNET_MODEL={MODEL} \
             ANTHROPIC_DEFAULT_HAIKU_MODEL={MODEL}; exec claude-agent-acp"
        ))
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    c
}

const MODEL_BASE: &str = "https://openrouter.ai/api";

impl Acp {
    fn spawn(log_path: &PathBuf, cwd: &PathBuf) -> std::io::Result<Self> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)?;
        let transcript = Arc::new(Mutex::new(file));
        let mut child = acp_cmd(cwd).spawn()?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().expect("stdin")));
        let stdout = child.stdout.take().expect("stdout");
        let stderr = child.stderr.take().expect("stderr");

        let (tx, rx) = channel::<Option<Value>>();
        {
            let transcript = Arc::clone(&transcript);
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
                    {
                        let mut t = transcript.lock().unwrap();
                        let _ = t.write_all(line.as_bytes());
                        let _ = t.flush();
                    }
                    match serde_json::from_str(trimmed) {
                        Ok(v) => {
                            if tx.send(Some(v)).is_err() {
                                return;
                            }
                        }
                        Err(e) => eprintln!("non-JSON line from acp: {trimmed} ({e})"),
                    }
                }
            });
        }
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stderr);
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap_or(0) > 0 {
                eprint!("[stderr] {line}");
                line.clear();
            }
        });

        Ok(Self {
            child,
            stdin,
            transcript,
            rx,
            next_id: 1,
        })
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

    fn request(&mut self, method: &str, params: Value) -> std::io::Result<u64> {
        let id = self.next_id;
        self.next_id += 1;
        self.record_outgoing(
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}),
        )?;
        Ok(id)
    }

    fn respond(&self, id: &Value, result: Value) -> std::io::Result<()> {
        self.record_outgoing(&json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    fn recv(&self, timeout: Duration) -> Result<Option<Value>, String> {
        match self.rx.recv_timeout(timeout) {
            Ok(v) => Ok(v),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err("read-timeout".to_string()),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        }
    }
}

/// Wait for the response to `want_id`, answering agent->client requests.
fn wait_response(
    acp: &mut Acp,
    want_id: u64,
    deadline: Instant,
    permission: &str,
) -> Result<Value, String> {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(format!("timeout waiting for response id={want_id}"));
        }
        let msg = match acp.recv(remaining) {
            Ok(Some(v)) => v,
            Ok(None) => return Err("acp closed stdout".to_string()),
            Err(_) => continue, // recv timeout slice; re-check deadlines
        };
        if msg.get("id").and_then(Value::as_u64) == Some(want_id) {
            if let Some(err) = msg.get("error") {
                return Err(format!("JSON-RPC error for id={want_id}: {err}"));
            }
            return Ok(msg.get("result").cloned().unwrap_or(Value::Null));
        }
        // agent->client request
        if msg.get("method").is_some() && msg.get("id").is_some() {
            let id = msg["id"].clone();
            let method = msg["method"].as_str().unwrap_or("?").to_string();
            eprintln!("agent request: {method}");
            match method.as_str() {
                "session/request_permission" => {
                    let outcome = if permission == "allow" {
                        json!({"outcome": {"outcome": "selected", "optionId": "allow-once"}})
                    } else {
                        json!({"outcome": {"outcome": "selected", "optionId": "reject"}})
                    };
                    let _ = acp.respond(&id, outcome);
                }
                _ => {
                    let _ = acp.record_outgoing(&json!({
                        "jsonrpc": "2.0", "id": id,
                        "error": {"code": -32601, "message": "declined by mace-m0-probe"}
                    }));
                }
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut log = PathBuf::from("acp-transcript.jsonl");
    let mut cwd = std::env::current_dir().unwrap();
    let mut prompt = String::new();
    let mut session_id: Option<String> = None;
    let mut permission = "deny".to_string();
    let mut mode: Option<String> = None;
    let mut timeout_ms: u64 = 300_000;
    let mut cancel_after_ms: Option<u64> = None;
    let mut prompt2 = String::new();
    let mut prompt2_after_ms: u64 = 0;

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
            "--session-id" => {
                i += 1;
                session_id = Some(args[i].clone());
            }
            "--permission" => {
                i += 1;
                permission = args[i].clone();
            }
            "--mode" => {
                i += 1;
                mode = Some(args[i].clone());
            }
            "--timeout-ms" => {
                i += 1;
                timeout_ms = args[i].parse().unwrap();
            }
            "--cancel-after-ms" => {
                i += 1;
                cancel_after_ms = Some(args[i].parse().unwrap());
            }
            "--prompt2" => {
                i += 1;
                prompt2 = args[i].clone();
            }
            "--prompt2-after-ms" => {
                i += 1;
                prompt2_after_ms = args[i].parse().unwrap();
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

    let mut acp = match Acp::spawn(&log, &cwd) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("failed to spawn claude-agent-acp: {e}");
            std::process::exit(1);
        }
    };
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);

    // initialize
    let init_id = acp
        .request("initialize", json!({
            "protocolVersion": 1,
            "clientCapabilities": {"fs": {"readTextFile": true, "writeTextFile": true}, "terminal": true},
            "clientInfo": {"name": "mace-m0-probe", "version": "0.0.0"}
        }))
        .expect("send initialize");
    match wait_response(&mut acp, init_id, deadline, &permission) {
        Ok(v) => eprintln!(
            "initialize ok: agent={}",
            v.pointer("/agentInfo/name")
                .and_then(Value::as_str)
                .unwrap_or("?")
        ),
        Err(e) => {
            eprintln!("initialize failed: {e}");
            std::process::exit(1);
        }
    }

    // session/new or session/load
    let (method, params) = match &session_id {
        Some(sid) => (
            "session/load",
            json!({"sessionId": sid, "cwd": cwd.to_string_lossy(), "mcpServers": []}),
        ),
        None => (
            "session/new",
            json!({"cwd": cwd.to_string_lossy(), "mcpServers": []}),
        ),
    };
    let s_id = acp.request(method, params).expect("send session request");
    let s_resp = match wait_response(&mut acp, s_id, deadline, &permission) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{method} failed: {e}");
            std::process::exit(1);
        }
    };
    let sid = s_resp
        .get("sessionId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    eprintln!("session id: {sid}");
    if let Some(m) = &mode {
        let m_id = acp
            .request("session/set_mode", json!({"sessionId": sid, "modeId": m}))
            .expect("send session/set_mode");
        match wait_response(&mut acp, m_id, deadline, &permission) {
            Ok(v) => eprintln!("set_mode {m} -> {}", v),
            Err(e) => eprintln!("set_mode failed: {e}"),
        }
    }

    // session/prompt
    let p_id = acp
        .request(
            "session/prompt",
            json!({
                "sessionId": sid,
                "prompt": [{"type": "text", "text": prompt}]
            }),
        )
        .expect("send session/prompt");

    // Optional second in-flight prompt on the same session (A-13 queueing probe).
    let mut p2_id: Option<u64> = None;
    if !prompt2.is_empty() {
        if prompt2_after_ms > 0 {
            std::thread::sleep(Duration::from_millis(prompt2_after_ms));
        }
        p2_id = Some(
            acp.request(
                "session/prompt",
                json!({
                    "sessionId": sid,
                    "prompt": [{"type": "text", "text": prompt2}]
                }),
            )
            .expect("send session/prompt #2"),
        );
        eprintln!("second prompt sent id={:?} while first in-flight", p2_id);
    }

    let cancel_deadline = cancel_after_ms.map(|ms| Instant::now() + Duration::from_millis(ms));
    let mut cancelled = false;
    let mut updates = 0u64;
    let mut results: std::collections::HashMap<u64, Value> = std::collections::HashMap::new();
    let want: std::collections::HashSet<u64> = std::iter::once(p_id).chain(p2_id).collect();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            eprintln!("timeout waiting for prompt result");
            break;
        }
        if let Some(d) = cancel_deadline {
            if !cancelled && Instant::now() > d {
                eprintln!("sending session/cancel");
                let _ = acp.record_outgoing(&json!({
                    "jsonrpc": "2.0", "method": "session/cancel",
                    "params": {"sessionId": sid}
                }));
                cancelled = true;
            }
        }
        // drain until response id == p_id, handling agent requests inline
        let msg = match acp.recv(remaining.min(Duration::from_secs(5))) {
            Ok(Some(v)) => v,
            Ok(None) => {
                eprintln!("acp closed stdout");
                break;
            }
            Err(_) => continue,
        };
        if msg.get("method").is_some() {
            if msg.get("id").is_some() {
                let id = msg["id"].clone();
                let method = msg["method"].as_str().unwrap_or("?").to_string();
                eprintln!("agent request: {method}");
                if method == "session/request_permission" {
                    let outcome = if permission == "allow" {
                        json!({"outcome": {"outcome": "selected", "optionId": "allow-once"}})
                    } else {
                        json!({"outcome": {"outcome": "selected", "optionId": "reject"}})
                    };
                    let _ = acp.respond(&id, outcome);
                } else {
                    let _ = acp.record_outgoing(&json!({
                        "jsonrpc": "2.0", "id": id,
                        "error": {"code": -32601, "message": "declined by mace-m0-probe"}
                    }));
                }
            } else if msg.get("method").and_then(Value::as_str) == Some("session/update") {
                updates += 1;
            }
            continue;
        }
        if let Some(rid) = msg.get("id").and_then(Value::as_u64) {
            if want.contains(&rid) {
                if let Some(err) = msg.get("error") {
                    eprintln!("session/prompt error id={rid}: {err}");
                    results.insert(rid, json!({"error": err}));
                } else {
                    results.insert(rid, msg.get("result").cloned().unwrap_or(Value::Null));
                    eprintln!(
                        "prompt result id={rid}: {}",
                        msg.get("result").map(|r| r.to_string()).unwrap_or_default()
                    );
                }
                if results.len() == want.len() {
                    break;
                }
            }
        }
    }

    let _ = acp.child.kill();
    eprintln!(
        "done. session={sid} updates={updates} resolved={}/{}",
        results.len(),
        want.len()
    );
    let _ = session_id;
}
