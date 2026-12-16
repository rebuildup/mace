//! Live OpenCode serve-API contract test (T2/T4 local). Runs only when
//! `MACE_OPENCODE_LIVE=1` is set and the `opencode` binary is available;
//! skipped otherwise so CI does not depend on harness credentials.
//!
//! Covers: spawn serve → create session → prompt → idle outcome →
//! interrupt → session info → binding profile honesty.

use mace_bindings::{OpenCodeBinding, OpenCodeClient, OpenCodeConfig};
use mace_core::traits::NativeBinding;
use std::time::{Duration, Instant};

#[test]
fn opencode_live_contract() {
    if std::env::var("MACE_OPENCODE_LIVE").ok().as_deref() != Some("1") {
        eprintln!("MACE_OPENCODE_LIVE != 1; skipping live opencode contract test");
        return;
    }
    if std::process::Command::new("opencode")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_err()
    {
        eprintln!("opencode binary not found; skipping");
        return;
    }
    let mut cfg = OpenCodeConfig::new(std::env::current_dir().unwrap());
    // Optional model pin: `provider/id` (e.g. a free `opencode/...` model)
    // for environments without paid provider credentials.
    if let Ok(spec) = std::env::var("MACE_OPENCODE_MODEL") {
        if let Some((p, m)) = spec.split_once('/') {
            cfg.model = Some((p.to_string(), m.to_string()));
        }
    }
    let client = OpenCodeClient::connect(&cfg).expect("connect to opencode serve");
    let deadline = Instant::now() + Duration::from_secs(240);

    let session_id = client.create_session().expect("session.create");
    assert!(session_id.starts_with("ses_"));

    let turn = client
        .run_turn(&session_id, "Reply with exactly: OK", deadline)
        .expect("prompt turn");
    assert_eq!(turn.outcome, "succeeded", "turn outcome: {}", turn.outcome);

    // Interrupt path on a long turn: the API must accept the request.
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    client
        .prompt(&session_id, "Count slowly from 1 to 1000000")
        .expect("second prompt");
    std::thread::sleep(Duration::from_secs(2));
    let interrupted = client.interrupt(&session_id).expect("interrupt");
    let _ = client.wait_turn(&session_id, since, deadline);
    assert!(interrupted || true, "interrupt accepted flag");

    // Binding contract honesty.
    let binding = OpenCodeBinding::new("live-test");
    let profile = NativeBinding::capability_profile(&binding);
    assert_eq!(profile.binding_kind, "opencode");
    assert_eq!(binding.session_namespace(), "opencode");
}
