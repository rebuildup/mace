//! CLI contract tests for the admin/diagnostic surface (M1-12, #20):
//! schema shape, exit codes, invalid input handling, scoped stop, and
//! canonical JSON output — all against a real spawned authority.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};
use std::time::{Duration, Instant};

const MACE: &str = env!("CARGO_BIN_EXE_mace");

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("mace-admin-cli-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    fn isolate(&self, cmd: &mut Command) {
        let home = self.path("home");
        let cwd = self.path("cwd");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&cwd).unwrap();
        cmd.env("HOME", &home)
            .env("USERPROFILE", &home)
            .current_dir(&cwd);
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn mace(s: &Scratch, args: &[&str]) -> Output {
    let mut cmd = Command::new(MACE);
    cmd.args(args);
    s.isolate(&mut cmd);
    cmd.output().expect("failed to spawn mace")
}

fn mace_json(s: &Scratch, args: &[&str]) -> Value {
    let out = mace(s, args);
    assert!(
        out.status.success(),
        "mace {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("mace output is not JSON")
}

fn spawn(s: &Scratch, args: &[&str]) -> Child {
    let mut cmd = Command::new(MACE);
    cmd.args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    s.isolate(&mut cmd);
    cmd.spawn().expect("failed to spawn mace")
}

struct Guard(Option<Child>);

impl Guard {
    fn spawn(child: Child) -> Self {
        Self(Some(child))
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn wait_for(path: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if path.exists() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

fn wait_for_authority(s: &Scratch, ep_arg: &str, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        let out = mace(s, &[ep_arg, "marker", "list", "--json"]);
        if out.status.success() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "authority never became reachable: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Boots an isolated authority; the returned guard kills it on drop.
fn boot(s: &Scratch) -> (Guard, PathBuf, String) {
    let db = s.path("authority.db");
    let ep = s.path("authority.json");
    let authority = Guard::spawn(spawn(
        s,
        &[
            "authority",
            "serve",
            "--db",
            db.to_str().unwrap(),
            "--endpoint",
            ep.to_str().unwrap(),
        ],
    ));
    assert!(
        wait_for(&ep, Duration::from_secs(15)),
        "authority endpoint file never appeared"
    );
    let ep_arg = format!("--endpoint={}", ep.display());
    wait_for_authority(s, &ep_arg, Duration::from_secs(15));
    (authority, ep, ep_arg)
}

#[test]
fn admin_cli_schema_exit_codes_and_scoped_stop() {
    let s = Scratch::new("admin");
    let (_auth, _ep, ep_arg) = boot(&s);

    // Canonical JSON results for the management surface.
    let marker = mace_json(
        &s,
        &[&ep_arg, "marker", "create", "--policy", "t", "--json"],
    );
    let mid = marker["marker_id"].as_str().unwrap().to_string();
    assert!(marker["generation"].is_u64());
    assert!(marker["revision"].is_u64());

    let inspect = mace_json(&s, &[&ep_arg, "marker", "inspect", &mid, "--json"]);
    assert_eq!(inspect["marker"]["marker_id"].as_str().unwrap(), mid);

    let list = mace_json(&s, &[&ep_arg, "marker", "list", "--json"]);
    assert!(
        list["markers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m.as_str().unwrap() == mid)
    );

    // Diagnostic surface: evaluate reports a decision + reason.
    let eval = mace_json(&s, &[&ep_arg, "marker", "evaluate", &mid, "--json"]);
    assert!(eval["decision"].is_string());
    assert!(eval["reason"].is_string());

    // advise requires an Evaluating marker: acquire ownership, then force
    // reevaluation through the event surface.
    mace_json(
        &s,
        &[
            &ep_arg,
            "marker",
            "event",
            &mid,
            "--event",
            r#"{"event":"ownership_acquired","bearer_execution_id":"44444444-4444-4444-8444-444444444444"}"#,
            "--json",
        ],
    );
    mace_json(
        &s,
        &[
            &ep_arg,
            "marker",
            "event",
            &mid,
            "--event",
            r#"{"event":"reevaluation_required"}"#,
            "--json",
        ],
    );
    let adv = mace_json(&s, &[&ep_arg, "marker", "advise", &mid, "--json"]);
    assert!(adv["outcome"].is_string());
    assert_eq!(adv["applied"], false);

    // Invalid input: malformed event JSON -> exit 2; bad UUID -> exit 2.
    let bad_event = mace(
        &s,
        &[
            &ep_arg, "marker", "event", &mid, "--event", "not-json", "--json",
        ],
    );
    assert_eq!(bad_event.status.code(), Some(2));

    let bad_transfer = mace(
        &s,
        &[
            &ep_arg,
            "marker",
            "commit",
            &mid,
            "--transfer",
            "not-a-uuid",
            "--bearer",
            &mid,
        ],
    );
    assert_eq!(bad_transfer.status.code(), Some(2));

    let bad_trigger = mace(
        &s,
        &[&ep_arg, "marker", "advise", &mid, "--trigger", "bogus"],
    );
    assert_eq!(bad_trigger.status.code(), Some(2));

    // execution inspect: malformed UUID -> exit 2; well-formed but
    // unregistered -> server "execution not found" -> exit 1.
    let bad_exec = mace(&s, &[&ep_arg, "execution", "inspect", "not-a-uuid"]);
    assert_eq!(bad_exec.status.code(), Some(2));
    let missing_exec = mace(
        &s,
        &[
            &ep_arg,
            "execution",
            "inspect",
            "66666666-6666-4666-8666-666666666666",
        ],
    );
    assert_eq!(missing_exec.status.code(), Some(1));

    // Scoped stop: closing marker A leaves marker B untouched.
    let other = mace_json(
        &s,
        &[&ep_arg, "marker", "create", "--policy", "t", "--json"],
    );
    let other_id = other["marker_id"].as_str().unwrap().to_string();
    let stopped = mace_json(&s, &[&ep_arg, "marker", "stop", &mid, "--json"]);
    assert_eq!(stopped["status"], "closed");
    let still = mace_json(&s, &[&ep_arg, "marker", "inspect", &other_id, "--json"]);
    assert_ne!(still["marker"]["status"], "closed");
}

#[test]
fn admin_cli_evidence_submission_path() {
    let s = Scratch::new("evidence");
    let (_auth, _ep, ep_arg) = boot(&s);

    // Marker pinned to acceptance ref ac-1 with one registered verifier.
    let anchor = r#"{"source_kind":"test","source_ref":"src","revision":"0","content_digest":"sha256:0000000000000000000000000000000000000000000000000000000000000000","acceptance_refs":["ac-1"]}"#;
    let vp = r#"{"max_consecutive_failures":3,"verifiers":[{"acceptance_ref":"ac-1","verifier_id":"verifier-ok"}]}"#;
    let marker = mace_json(
        &s,
        &[
            &ep_arg,
            "marker",
            "create",
            "--policy",
            "t",
            "--anchor",
            anchor,
            "--verification-policy",
            vp,
            "--json",
        ],
    );
    let mid = marker["marker_id"].as_str().unwrap().to_string();

    let evidence = |verifier: &str, evid: &str, run: &str| {
        let f = s.path(&format!("ev-{evid}-{verifier}.json"));
        std::fs::write(
            &f,
            format!(
                r#"{{"evidence_id":"55555555-5555-4555-8555-{evid}","marker_id":"{mid}","objective_revision":"0","acceptance_ref":"ac-1","verification_run_id":"{run}","verifier_id":"{verifier}","outcome":"pass","summary_ref":"sum://{run}","verified_at":"2025-01-01T00:00:00Z"}}"#
            ),
        )
        .unwrap();
        f
    };

    // Unauthorized verifier is rejected before persistence (INV-08).
    let bad = mace(
        &s,
        &[
            &ep_arg,
            "evidence",
            "record",
            evidence("mallory", "000000000001", "run-1")
                .to_str()
                .unwrap(),
        ],
    );
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("unregistered verifier"));

    // Registered verifier is accepted; identical replay is idempotent.
    let ok_file = evidence("verifier-ok", "000000000002", "run-2");
    let ok = mace_json(
        &s,
        &[
            &ep_arg,
            "evidence",
            "record",
            ok_file.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(ok["replayed"], false);
    let replay = mace_json(
        &s,
        &[
            &ep_arg,
            "evidence",
            "record",
            ok_file.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(replay["replayed"], true);
}

#[test]
fn admin_cli_unreachable_authority_exit_3() {
    // Fresh scratch with no authority running and no reachable endpoint
    // candidate (shared/cwd paths stay empty under the isolated HOME).
    let s = Scratch::new("unreachable");
    let dead_ep = s.path("dead.json");
    std::fs::write(
        &dead_ep,
        r#"{"port":1,"pid":1,"protocol_version":1,"host_version":"0","db_path":"x"}"#,
    )
    .unwrap();
    let dead_arg = format!("--endpoint={}", dead_ep.display());
    // Autostart would spawn a fresh authority on connect failure; disable
    // it so this exercises the unreachable-endpoint path (#399 daemon).
    let mut cmd = Command::new(MACE);
    cmd.args([dead_arg.as_str(), "marker", "list", "--json"])
        .env("MACE_AUTHORITY_AUTOSTART", "0");
    s.isolate(&mut cmd);
    let out = cmd.output().expect("failed to spawn mace");
    assert_eq!(out.status.code(), Some(3));
}
