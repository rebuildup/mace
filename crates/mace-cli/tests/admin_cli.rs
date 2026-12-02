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

/// Boots an isolated authority and returns (scratch guard inputs).
fn boot(s: &Scratch) -> (PathBuf, String) {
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
    // Leak the guard into a forgotten box: the test process exits anyway,
    // and Scratch::drop removes files. Keeping the child alive for the
    // test body is what matters.
    std::mem::forget(authority);
    assert!(
        wait_for(&ep, Duration::from_secs(15)),
        "authority endpoint file never appeared"
    );
    let ep_arg = format!("--endpoint={}", ep.display());
    wait_for_authority(s, &ep_arg, Duration::from_secs(15));
    (ep, ep_arg)
}

#[test]
fn admin_cli_schema_exit_codes_and_scoped_stop() {
    let s = Scratch::new("admin");
    let (_ep, ep_arg) = boot(&s);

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
    let out = mace(&s, &[&dead_arg, "marker", "list", "--json"]);
    assert_eq!(out.status.code(), Some(3));
}
