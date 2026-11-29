//! opencodeprobe — minimal OpenCode v2 `run --format json` probe client (M0-08 / #59).
//!
//! Drives `opencode run` through the dotfiles agent router
//! (`bun ~/.dotfiles/script/agent.ts opencode <route> -- run ...`) which
//! injects provider credentials process-scoped from Infisical. Records the
//! JSON event stream as primary probe evidence. Experiment tooling, not
//! product code.
//!
//! Usage:
//!   cargo run --example opencodeprobe -- --log <transcript.jsonl> run \
//!       --cwd <dir> --prompt <text> [--route openrouter-free] \
//!       [--session <id>] [--fork] [--auto] [--timeout-ms N]

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Oc {
    #[allow(dead_code)]
    child: Child,
    rx: Receiver<Option<Value>>,
}

fn oc_cmd() -> Command {
    // bun + agent.ts so stdio pipes are inherited cleanly (agent.cmd is a
    // cmd.exe wrapper, same reasoning as claudeprobe).
    let mut c = Command::new("bun");
    c.arg(r"C:\Users\rebui\.dotfiles\script\agent.ts");
    c
}

impl Oc {
    fn spawn(
        log_path: &PathBuf,
        cwd: &PathBuf,
        route: &str,
        pre_args: &[String],
        oc_args: &[String],
    ) -> std::io::Result<Self> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)?;
        let transcript = Arc::new(Mutex::new(file));
        let mut cmd = oc_cmd();
        cmd.args(["opencode", route, "--"])
            .args(pre_args)
            .args(["run", "--format", "json"])
            .args(oc_args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn()?;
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
                    // opencode may emit non-JSON banner lines; record raw
                    // line already done above, skip parse.
                    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
                        if tx.send(Some(v)).is_err() {
                            return;
                        }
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

        Ok(Self { child, rx })
    }

    fn recv(&self, timeout: Duration) -> Result<Option<Value>, String> {
        match self.rx.recv_timeout(timeout) {
            Ok(v) => Ok(v),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err("read-timeout".to_string()),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    let mut log = PathBuf::from("opencodeprobe-transcript.jsonl");
    let mut cwd = PathBuf::from(".");
    let mut prompt = String::new();
    let mut route = "openrouter-free".to_string();
    let mut timeout_ms: u64 = 300_000;
    let mut oc_args: Vec<String> = Vec::new();
    let mut pre_args: Vec<String> = Vec::new();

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
            "--timeout-ms" => {
                i += 1;
                timeout_ms = args[i].parse().unwrap();
            }
            "--session" => {
                i += 1;
                oc_args.push("--session".to_string());
                oc_args.push(args[i].clone());
            }
            "--fork" | "--auto" | "--continue" | "--archived" => {
                oc_args.push(args[i].clone());
            }
            "--title" => {
                i += 1;
                oc_args.push("--title".to_string());
                oc_args.push(args[i].clone());
            }
            "--server" => {
                // opencode global flag: must precede the `run` subcommand.
                i += 1;
                pre_args.push("--server".to_string());
                pre_args.push(args[i].clone());
            }
            "run" => {}
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
        i += 1;
    }

    if prompt.is_empty() {
        eprintln!("--prompt is required");
        std::process::exit(2);
    }
    oc_args.push(prompt);

    let mut oc = match Oc::spawn(&log, &cwd, &route, &pre_args, &oc_args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("failed to spawn opencode via agent router: {e}");
            std::process::exit(1);
        }
    };
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);

    let mut session_id = String::new();
    let mut saw_step_finish = false;
    let mut saw_error = false;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            eprintln!("timeout waiting for completion");
            break;
        }
        let msg = match oc.recv(remaining.min(Duration::from_secs(5))) {
            Ok(Some(v)) => v,
            Ok(None) => {
                eprintln!("opencode closed stdout");
                break;
            }
            Err(_) => continue,
        };
        if session_id.is_empty() {
            session_id = msg
                .get("sessionID")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
        }
        match msg.get("type").and_then(Value::as_str) {
            Some("step_finish") => saw_step_finish = true,
            Some("error") => {
                saw_error = true;
                eprintln!(
                    "error event: {}",
                    serde_json::to_string(&msg).unwrap_or_default()
                );
            }
            _ => {}
        }
    }

    let status = oc.child.wait().ok();
    eprintln!(
        "done (step_finish={saw_step_finish} error={saw_error} session={session_id} exit={:?}). transcript: {}",
        status.map(|s| s.code()),
        log.display()
    );
}
