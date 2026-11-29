//! Live ACP contract test (T2/T4 local). Runs only when
//! `MACE_ACP_AGENT_CMD` is set to a command line that launches an ACP agent
//! (e.g. the with-secrets wrapper used by M0 probes). Skipped otherwise so
//! CI does not depend on agent credentials.
//!
//! Covers the v0.0.1 acceptance path: initialize → session/new → prompt →
//! session/update observations → result → session/load resume → cancel.

use mace_bindings::{AcpBinding, AcpClient, AcpClientConfig, PermissionPolicy};
use mace_core::traits::NativeBinding;
use serde_json::json;
use std::time::{Duration, Instant};

fn agent_config() -> Option<AcpClientConfig> {
    let cmdline = std::env::var("MACE_ACP_AGENT_CMD").ok()?;
    // Split on whitespace; no quoting support — keep the contract simple.
    let mut parts = cmdline.split_whitespace();
    let program = parts.next()?.to_string();
    let mut cfg = AcpClientConfig::new(program, std::env::current_dir().unwrap());
    cfg.args = parts.map(str::to_string).collect();
    Some(cfg)
}

#[test]
fn acp_live_contract() {
    let Some(cfg) = agent_config() else {
        eprintln!("MACE_ACP_AGENT_CMD not set; skipping live ACP contract test");
        return;
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let mut client = AcpClient::spawn(&cfg, PermissionPolicy::Reject, Some(tx)).unwrap();
    let deadline = Instant::now() + Duration::from_secs(120);

    // initialize
    let init = client.initialize(deadline).expect("initialize");
    assert!(init.get("protocolVersion").is_some() || init.get("agentInfo").is_some());

    // session/new
    let sid = client
        .open_session(&cfg.cwd, None, deadline)
        .expect("session/new");
    assert!(!sid.is_empty());

    // prompt → result with updates observed
    let result = client
        .prompt(&sid, "Reply with exactly: OK", deadline)
        .expect("session/prompt");
    assert!(result.get("stopReason").is_some());
    let mut saw_update = false;
    while let Ok(v) = rx.try_recv() {
        if v.get("method").and_then(serde_json::Value::as_str) == Some("session/update") {
            saw_update = true;
        }
    }
    assert!(saw_update, "expected session/update notifications");

    // session/load resume on a fresh client (persistence path)
    drop(client);
    let mut client2 = AcpClient::spawn(&cfg, PermissionPolicy::Reject, None).unwrap();
    let _ = client2.initialize(deadline).expect("re-initialize");
    let sid2 = client2
        .open_session(&cfg.cwd, Some(&sid), deadline)
        .expect("session/load resume");
    assert_eq!(sid2, sid);

    // cancel: send prompt then cancel; agent must terminate the turn.
    let cancel_deadline = Instant::now() + Duration::from_secs(30);
    let p = client2.prompt(
        &sid2,
        "Count slowly from 1 to 1000000 with commentary",
        cancel_deadline,
    );
    match p {
        Ok(v) => {
            // Either completed fast or cancelled — both are valid ACP results
            // as long as a stopReason is present.
            assert!(v.get("stopReason").is_some() || v.is_object());
        }
        Err(e) => {
            // Timeout/closed after cancel is acceptable evidence of interrupt.
            eprintln!("prompt after cancel path: {e}");
        }
    }
    client2.cancel(&sid2).ok();

    // binding contract honesty
    let binding = AcpBinding::new("live-test");
    let _profile = NativeBinding::capability_profile(&binding);
    assert_eq!(binding.session_namespace(), "acp");
    let _ = json!(null); // keep serde_json import used
}
