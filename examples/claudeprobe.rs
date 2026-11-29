//! claudeprobe — minimal Claude Code stream-json probe client (M0-03 / #4).
//!
//! Drives `claude -p --input-format stream-json --output-format stream-json`
//! through the dotfiles agent router (`agent claude <route>`), which injects
//! provider credentials process-scoped from Infisical. Records the full
//! transcript as primary probe evidence. Experiment tooling, not product code.
//!
//! Usage:
//!   cargo run --example claudeprobe -- --log <transcript.jsonl> run \
//!       --cwd <dir> --prompt <text> [--route openrouter-free] \
//!       [--resume <session-id>] [--permission allow|deny|bypass] \
//!       [--timeout-ms N] [--interrupt-after-ms N]

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Claude {
    #[allow(dead_code)]
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    transcript: Arc<Mutex<std::fs::File>>,
    rx: Receiver<Option<Value>>,
}

fn agent_cmd() -> Command {
    // Invoke the dotfiles launcher through bun directly so stdio pipes are
    // inherited cleanly (agent.cmd is a cmd.exe wrapper).
    let mut c = Command::new("bun");
    c.arg(r"C:\Users\rebui\.dotfiles\script\agent.ts");
    c
}

impl Claude {
    fn spawn(
        log_path: &PathBuf,
        cwd: &PathBuf,
        route: &str,
        extra: &[String],
    ) -> std::io::Result<Self> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)?;
        let transcript = Arc::new(Mutex::new(file));
        let mut cmd = agent_cmd();
        cmd.args(["claude", route, "--"])
            .args([
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--replay-user-messages",
            ])
            .args(extra)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().expect("stdin")));
        let stdout = child.stdout.take().expect("stdout");
        let stderr = child.stderr.take().expect("stderr");

        // stdout reader thread: parse JSONL, record raw lines, forward values.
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
                        Err(e) => eprintln!("non-JSON line from claude: {trimmed} ({e})"),
                    }
                }
            });
        }
        // stderr mirror thread (diagnostics only, not transcript evidence).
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

    fn send_user(&self, text: &str) -> std::io::Result<()> {
        self.record_outgoing(&json!({
            "type": "user",
            "message": {"role": "user", "content": [{"type": "text", "text": text}]}
        }))
    }

    /// Next message or None on stdout EOF. Caller enforces deadlines via
    /// recv_timeout on the underlying channel is not exposed; use try_recv
    /// pattern in the event loop instead.
    fn recv(&self, timeout: Duration) -> Result<Option<Value>, String> {
        match self.rx.recv_timeout(timeout) {
            Ok(v) => Ok(v),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err("read-timeout".to_string()),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        }
    }
}

/// Respond to a control_request (e.g. can_use_tool permission prompt).
fn answer_control(claude: &Claude, msg: &Value, permission: &str) {
    let request_id = msg
        .pointer("/request_id")
        .or_else(|| msg.get("requestId"))
        .cloned()
        .unwrap_or(Value::Null);
    let subtype = msg
        .pointer("/request/subtype")
        .and_then(Value::as_str)
        .unwrap_or("?")
        .to_string();
    eprintln!("control_request: {subtype} — {permission}");
    let response = match (subtype.as_str(), permission) {
        ("can_use_tool", "allow") => json!({
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": request_id,
                "response": {"behavior": "allow"}
            }
        }),
        ("can_use_tool", "deny") => json!({
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": request_id,
                "response": {"behavior": "deny", "message": "denied by mace-m0-probe"}
            }
        }),
        ("interrupt", _) => json!({
            "type": "control_response",
            "response": {"subtype": "success", "request_id": request_id}
        }),
        _ => {
            eprintln!("unhandled control_request subtype={subtype}; erroring");
            json!({
                "type": "control_response",
                "response": {
                    "subtype": "error",
                    "request_id": request_id,
                    "error": "unsupported by mace-m0-probe"
                }
            })
        }
    };
    let _ = claude.record_outgoing(&response);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut log = PathBuf::from("claude-transcript.jsonl");
    let mut cwd = std::env::current_dir().unwrap();
    let mut prompt = String::new();
    let mut route = "openrouter-free".to_string();
    let mut resume: Option<String> = None;
    let mut permission = "deny".to_string();
    let mut timeout_ms: u64 = 300_000;
    let mut interrupt_after_ms: Option<u64> = None;
    let mut kill_after_ms: Option<u64> = None;
    let mut claude_extra: Vec<String> = Vec::new();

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
            "--route" => {
                i += 1;
                route = args[i].clone();
            }
            "--resume" => {
                i += 1;
                resume = Some(args[i].clone());
            }
            "--permission" => {
                i += 1;
                permission = args[i].clone();
            }
            "--timeout-ms" => {
                i += 1;
                timeout_ms = args[i].parse().unwrap();
            }
            "--interrupt-after-ms" => {
                i += 1;
                interrupt_after_ms = Some(args[i].parse().unwrap());
            }
            "--kill-after-ms" => {
                i += 1;
                kill_after_ms = Some(args[i].parse().unwrap());
            }
            "--claude-arg" => {
                i += 1;
                claude_extra.push(args[i].clone());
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
    match permission.as_str() {
        "allow" | "deny" => {}
        "bypass" => claude_extra.push("--dangerously-skip-permissions".to_string()),
        other => {
            eprintln!("invalid --permission: {other}");
            std::process::exit(2);
        }
    }
    if let Some(sid) = &resume {
        claude_extra.push("--resume".to_string());
        claude_extra.push(sid.clone());
    }

    let mut claude = match Claude::spawn(&log, &cwd, &route, &claude_extra) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("failed to spawn claude via agent router: {e}");
            std::process::exit(1);
        }
    };
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);

    // Send the user message immediately: in stream-json input mode the
    // system/init notification may only be emitted once a turn starts.
    if let Err(e) = claude.send_user(&prompt) {
        eprintln!("failed to send user message: {e}");
        std::process::exit(1);
    }

    let interrupt_deadline =
        interrupt_after_ms.map(|ms| Instant::now() + Duration::from_millis(ms));
    let kill_deadline = kill_after_ms.map(|ms| Instant::now() + Duration::from_millis(ms));
    let mut interrupted = false;
    let mut killed = false;
    let mut session_id = String::new();
    let mut saw_result = false;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            eprintln!("timeout waiting for result");
            break;
        }
        if let Some(d) = kill_deadline {
            if !killed && Instant::now() > d {
                eprintln!("killing claude process (simulated disconnect)");
                let _ = claude.child.kill();
                killed = true;
                break;
            }
        }
        if let Some(d) = interrupt_deadline {
            if !interrupted && Instant::now() > d {
                eprintln!("sending interrupt control_request");
                let _ = claude.record_outgoing(&json!({
                    "type": "control_request",
                    "request_id": "mace-m0-probe-interrupt",
                    "request": {"subtype": "interrupt"}
                }));
                interrupted = true;
            }
        }
        let msg = match claude.recv(remaining.min(Duration::from_secs(5))) {
            Ok(Some(v)) => v,
            Ok(None) => {
                eprintln!("claude closed stdout");
                break;
            }
            Err(_) => continue, // recv timeout slice; re-check deadlines
        };
        match msg.get("type").and_then(Value::as_str) {
            Some("system") if msg.get("subtype").and_then(Value::as_str) == Some("init") => {
                session_id = msg
                    .get("session_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                eprintln!(
                    "init: session={session_id} model={}",
                    msg.get("model").map(|m| m.to_string()).unwrap_or_default()
                );
            }
            Some("control_request") => answer_control(&claude, &msg, &permission),
            Some("control_response") => eprintln!("control_response: {}", msg),
            Some("result") => {
                eprintln!(
                    "result: subtype={} is_error={} session={}",
                    msg.get("subtype").and_then(Value::as_str).unwrap_or("?"),
                    msg.get("is_error")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    msg.get("session_id").and_then(Value::as_str).unwrap_or("?")
                );
                saw_result = true;
                break;
            }
            _ => {}
        }
    }

    let _ = claude.child.kill();
    eprintln!(
        "done (result={saw_result} session={session_id}). transcript: {}",
        log.display()
    );
}
