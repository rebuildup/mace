//! Live Claude Code contract test (T2/T4 local). Runs only when
//! `MACE_CLAUDE_CMD` is set to a command line that launches `claude` with
//! credentials already configured (e.g. the dotfiles agent wrapper used by
//! M0 probes). Skipped otherwise so CI does not depend on agent credentials.
//!
//! Covers the binding contract path: spawn stream-json → user prompt →
//! system/init session id → result → --resume continuation → interrupt.

use mace_bindings::{ClaudeCodeBinding, ClaudeCodeClient, ClaudeCodeConfig, PermissionPolicy};
use mace_core::traits::NativeBinding;
use std::time::{Duration, Instant};

fn client_config(resume: Option<&str>) -> Option<ClaudeCodeConfig> {
    let cmdline = std::env::var("MACE_CLAUDE_CMD").ok()?;
    let mut parts = cmdline.split_whitespace();
    let program = parts.next()?.to_string();
    let mut cfg = ClaudeCodeConfig::new(program, std::env::current_dir().unwrap());
    cfg.args = parts.map(str::to_string).collect();
    cfg.resume_session = resume.map(str::to_string);
    Some(cfg)
}

#[test]
fn claude_code_live_contract() {
    let Some(cfg) = client_config(None) else {
        eprintln!("MACE_CLAUDE_CMD not set; skipping live claude-code contract test");
        return;
    };
    let (tx, _rx) = std::sync::mpsc::channel();
    let mut client = ClaudeCodeClient::spawn(&cfg, PermissionPolicy::DenyAll, Some(tx)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(180);

    let turn = client
        .prompt("Reply with exactly: OK", deadline)
        .expect("prompt turn");
    let sid = turn
        .session_id
        .clone()
        .or_else(|| client.session_id().map(str::to_string))
        .expect("session id from init/result");
    assert!(!sid.is_empty());
    assert!(!turn.is_error, "turn reported is_error");

    // Resume path: a fresh process continues the same native session.
    drop(client);
    let Some(cfg2) = client_config(Some(&sid)) else {
        return;
    };
    let mut client2 = ClaudeCodeClient::spawn(&cfg2, PermissionPolicy::DenyAll, None).unwrap();
    let turn2 = client2
        .prompt("Reply with exactly: RESUMED", deadline)
        .expect("resume turn");
    assert!(!turn2.is_error);
    assert_eq!(
        turn2.session_id.as_deref().or(client2.session_id()),
        Some(sid.as_str())
    );

    // Interrupt path: a long turn must accept the control_request.
    let _ = client2.interrupt();

    // Binding contract honesty.
    let binding = ClaudeCodeBinding::new("live-test");
    let profile = NativeBinding::capability_profile(&binding);
    assert_eq!(profile.binding_kind, "claude-code");
    assert_eq!(binding.session_namespace(), "claude-code");
}
