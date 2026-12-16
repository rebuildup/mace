//! End-to-end contract test for `mace watch` (#216): a binding-side
//! watcher must dispatch the configured wake command when an external
//! event (a submitted delivery) arrives — without any model-initiated
//! tool call or operator resume.
//!
//! Also covers the fault-injection-lite acceptance criterion: with no
//! reachable authority the watcher handles the failure and exits cleanly
//! in `--once` mode instead of panicking.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const MACE: &str = env!("CARGO_BIN_EXE_mace");
const PARTICIPANT_ID: &str = "33333333-3333-4333-8333-333333333333";

struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("mace-watch-e2e-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Point every spawned process at per-test HOME and cwd so the
    /// endpoint failover candidates (`cwd/.mace/authority.json`,
    /// `shared_endpoint_path()`) cannot cross-connect parallel tests to
    /// each other's authority (#237).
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

fn mace(s: &Scratch, args: &[&str]) -> std::process::Output {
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
    cmd.args(args).stdout(Stdio::null()).stderr(Stdio::null());
    s.isolate(&mut cmd);
    cmd.spawn().expect("failed to spawn mace")
}

fn spawn_with_open_stdin(s: &Scratch, args: &[&str]) -> Child {
    let mut cmd = Command::new(MACE);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    s.isolate(&mut cmd);
    cmd.spawn().expect("failed to spawn mace")
}

/// The endpoint file is written before the listener accepts connections;
/// poll a cheap RPC until the authority actually answers.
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

fn wait_for_content(path: &Path, needle: &str, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(s) = std::fs::read_to_string(path) {
            if s.contains(needle) {
                return true;
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

fn delivery_state(s: &Scratch, ep_arg: &str, delivery_id: &str) -> String {
    mace_json(s, &[ep_arg, "delivery", "get", delivery_id, "--json"])["delivery"]["state"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

fn wait_for_delivery_state(
    s: &Scratch,
    ep_arg: &str,
    delivery_id: &str,
    want: &str,
    timeout: Duration,
) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if delivery_state(s, ep_arg, delivery_id) == want {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

/// A wake command that records the delivery, then blocks until the test
/// releases it. Used to prove `native_accepted` is reported once the wake
/// command is accepted, not after it exits.
fn blocking_wake(s: &Scratch) -> (String, PathBuf, PathBuf, PathBuf) {
    let wake_file = s.path("wake-blocking.txt");
    let release_file = s.path("wake-release");
    let end_file = s.path("wake-end.txt");
    if cfg!(windows) {
        let script = s.path("wake-blocking.cmd");
        std::fs::write(
            &script,
            format!(
                "@echo off\r\necho WAKE %~1>> \"{}\"\r\npowershell -NoProfile -Command \"for ($i=0; $i -lt 300 -and -not (Test-Path -LiteralPath '{}'); $i++) {{ Start-Sleep -Milliseconds 100 }}\"\r\necho END>> \"{}\"\r\n",
                wake_file.display(),
                release_file.display(),
                end_file.display()
            ),
        )
        .unwrap();
        (
            format!("{} {{delivery_id}}", script.display()),
            wake_file,
            release_file,
            end_file,
        )
    } else {
        let script = s.path("wake-blocking.sh");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\necho \"WAKE $1\" >> \"{}\"\ni=0\nwhile [ ! -f \"{}\" ] && [ $i -lt 300 ]; do sleep 0.1; i=$((i+1)); done\necho END >> \"{}\"\n",
                wake_file.display(),
                release_file.display(),
                end_file.display()
            ),
        )
        .unwrap();
        (
            format!("sh {} {{delivery_id}}", script.display()),
            wake_file,
            release_file,
            end_file,
        )
    }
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

#[test]
fn watch_dispatches_wake_on_delivery_arrival() {
    let s = Scratch::new("wake");
    let db = s.path("authority.db");
    let ep = s.path("authority.json");
    let ep_arg = format!("--endpoint={}", ep.display());

    // 1. Authority up.
    let authority = Guard::spawn(spawn(
        &s,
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
    wait_for_authority(&s, &ep_arg, Duration::from_secs(15));

    // 2. Participant + marker.
    let participant_file = s.path("participant.json");
    std::fs::write(
        &participant_file,
        format!(
            r#"{{"participant_id":"{PARTICIPANT_ID}","binding_kinds":["test"],"wait_refs":[],"capability_profile_ref":"test","status":"registered"}}"#
        ),
    )
    .unwrap();
    mace_json(
        &s,
        &[
            &ep_arg,
            "participant",
            "register",
            participant_file.to_str().unwrap(),
            "--json",
        ],
    );
    let marker = mace_json(
        &s,
        &[&ep_arg, "marker", "create", "--policy", "smoke", "--json"],
    );
    let marker_id = marker["marker_id"].as_str().unwrap().to_string();

    // 3. Watcher: binding declares participant→session; wake command
    //    records the delivery id. Forward slashes keep the path valid
    //    inside `cmd /C` on Windows.
    let wake_file = s.path("wake.txt");
    let wake_path = wake_file.to_string_lossy().replace('\\', "/");
    let watch = Guard::spawn(spawn(
        &s,
        &[
            &ep_arg,
            "watch",
            "--bind",
            &format!("{PARTICIPANT_ID}:smoke:ses_e2e"),
            "--wake-command",
            &format!("echo WAKE {{delivery_id}} >> {wake_path}"),
            "--await-timeout-ms",
            "2000",
        ],
    ));
    // Give the watcher time to enter its first await.
    std::thread::sleep(Duration::from_millis(700));

    // 4. External event: submit a delivery addressed to the participant.
    let delivery = mace_json(
        &s,
        &[
            &ep_arg,
            "delivery",
            "send",
            "--marker",
            &marker_id,
            "--participant",
            PARTICIPANT_ID,
            "--payload-ref",
            "e2e/task",
            "--json",
        ],
    );
    let delivery_id = delivery["delivery_id"].as_str().unwrap().to_string();

    // 5. The watcher must wake without any further interaction, and the
    //    successful spawn must report native_accepted itself (#251).
    // 5. The watcher must wake without any further interaction.
    assert!(
        wait_for_content(&wake_file, &delivery_id, Duration::from_secs(20)),
        "wake command never recorded delivery {delivery_id}; wake file: {:?}",
        std::fs::read_to_string(&wake_file)
    );
    assert!(
        wait_for_delivery_state(
            &s,
            &ep_arg,
            &delivery_id,
            "delivered",
            Duration::from_secs(10)
        ),
        "delivery {delivery_id} did not reach delivered via watcher report"
    );

    drop(watch);
    drop(authority);
}

/// `native_accepted` must be reported when the wake command is spawned, not
/// after it exits: a resumed session has to be able to complete the delivery
/// while the wake process is still running (#251).
#[test]
fn watch_reports_native_accepted_while_wake_command_runs() {
    let s = Scratch::new("wake-ack-running");
    let db = s.path("authority.db");
    let ep = s.path("authority.json");
    let ep_arg = format!("--endpoint={}", ep.display());

    let authority = Guard::spawn(spawn(
        &s,
        &[
            "authority",
            "serve",
            "--db",
            db.to_str().unwrap(),
            "--endpoint",
            ep.to_str().unwrap(),
        ],
    ));
    assert!(wait_for(&ep, Duration::from_secs(15)));
    wait_for_authority(&s, &ep_arg, Duration::from_secs(15));

    let participant_file = s.path("participant.json");
    std::fs::write(
        &participant_file,
        format!(
            r#"{{"participant_id":"{PARTICIPANT_ID}","binding_kinds":["test"],"wait_refs":[],"capability_profile_ref":"test","status":"registered"}}"#
        ),
    )
    .unwrap();
    mace_json(
        &s,
        &[
            &ep_arg,
            "participant",
            "register",
            participant_file.to_str().unwrap(),
            "--json",
        ],
    );
    let marker = mace_json(
        &s,
        &[&ep_arg, "marker", "create", "--policy", "smoke", "--json"],
    );
    let marker_id = marker["marker_id"].as_str().unwrap().to_string();

    let (wake_cmd, wake_file, release_file, end_file) = blocking_wake(&s);
    let watch = Guard::spawn(spawn(
        &s,
        &[
            &ep_arg,
            "watch",
            "--bind",
            &format!("{PARTICIPANT_ID}:smoke:ses_blocking"),
            "--wake-command",
            &wake_cmd,
            "--await-timeout-ms",
            "2000",
        ],
    ));
    std::thread::sleep(Duration::from_millis(700));

    let delivery = mace_json(
        &s,
        &[
            &ep_arg,
            "delivery",
            "send",
            "--marker",
            &marker_id,
            "--participant",
            PARTICIPANT_ID,
            "--payload-ref",
            "blocking/task",
            "--json",
        ],
    );
    let delivery_id = delivery["delivery_id"].as_str().unwrap().to_string();

    assert!(
        wait_for_content(&wake_file, &delivery_id, Duration::from_secs(20)),
        "blocking wake command never started; wake file: {:?}",
        std::fs::read_to_string(&wake_file)
    );
    assert!(
        wait_for_delivery_state(
            &s,
            &ep_arg,
            &delivery_id,
            "delivered",
            Duration::from_secs(10)
        ),
        "delivery {delivery_id} was not delivered while wake command was still running"
    );
    assert!(
        !end_file.exists(),
        "wake command finished before the test released it"
    );

    std::fs::write(&release_file, "go").unwrap();
    assert!(
        wait_for(&end_file, Duration::from_secs(10)),
        "released wake command never finished"
    );

    drop(watch);
    drop(authority);
}

/// Waker failure must not kill the watcher: a wake command exiting
/// non-zero is logged and the loop continues, and the failed delivery
/// is still deduplicated (no repeat wake on later awaits).
#[test]
fn watch_continues_after_wake_command_failure() {
    let s = Scratch::new("waker-fail");
    let db = s.path("authority.db");
    let ep = s.path("authority.json");
    let ep_arg = format!("--endpoint={}", ep.display());

    let authority = Guard::spawn(spawn(
        &s,
        &[
            "authority",
            "serve",
            "--db",
            db.to_str().unwrap(),
            "--endpoint",
            ep.to_str().unwrap(),
        ],
    ));
    assert!(wait_for(&ep, Duration::from_secs(15)));
    wait_for_authority(&s, &ep_arg, Duration::from_secs(15));

    let participant_file = s.path("participant.json");
    std::fs::write(
        &participant_file,
        format!(
            r#"{{"participant_id":"{PARTICIPANT_ID}","binding_kinds":["test"],"wait_refs":[],"capability_profile_ref":"test","status":"registered"}}"#
        ),
    )
    .unwrap();
    mace_json(
        &s,
        &[
            &ep_arg,
            "participant",
            "register",
            participant_file.to_str().unwrap(),
            "--json",
        ],
    );
    let marker = mace_json(
        &s,
        &[&ep_arg, "marker", "create", "--policy", "smoke", "--json"],
    );
    let marker_id = marker["marker_id"].as_str().unwrap().to_string();

    // Wake command records the attempt then exits non-zero. `&&` works
    // in both `cmd /C` (Windows) and `sh -c` (POSIX).
    let wake_file = s.path("wake.txt");
    let wake_path = wake_file.to_string_lossy().replace('\\', "/");
    let watch = Guard::spawn(spawn(
        &s,
        &[
            &ep_arg,
            "watch",
            "--bind",
            &format!("{PARTICIPANT_ID}:smoke:ses_fail"),
            "--wake-command",
            &format!("echo TRY {{delivery_id}} >> {wake_path} && exit 1"),
            "--await-timeout-ms",
            "2000",
        ],
    ));
    std::thread::sleep(Duration::from_millis(700));

    let send = |payload: &str| {
        mace_json(
            &s,
            &[
                &ep_arg,
                "delivery",
                "send",
                "--marker",
                &marker_id,
                "--participant",
                PARTICIPANT_ID,
                "--payload-ref",
                payload,
                "--json",
            ],
        )["delivery_id"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let d1 = send("fail/task-1");
    assert!(wait_for_content(&wake_file, &d1, Duration::from_secs(20)));

    // The watcher must still be alive: a second delivery wakes again.
    let d2 = send("fail/task-2");
    assert!(wait_for_content(&wake_file, &d2, Duration::from_secs(20)));

    // Let a few await cycles elapse, then verify each delivery was
    // dispatched exactly once despite the failures.
    std::thread::sleep(Duration::from_secs(5));
    let log = std::fs::read_to_string(&wake_file).unwrap_or_default();
    for d in [&d1, &d2] {
        assert_eq!(
            log.matches(d.as_str()).count(),
            1,
            "delivery {d} must wake exactly once; log: {log}"
        );
        assert_eq!(
            delivery_state(&s, &ep_arg, d),
            "host_accepted",
            "quick non-zero wake exit must not report native_accepted"
        );
    }

    drop(watch);
    drop(authority);
}

#[test]
fn watch_once_handles_missing_authority() {
    let s = Scratch::new("no-authority");
    let ep = s.path("missing.json");
    let ep_arg = format!("--endpoint={}", ep.display());

    // No authority is running and the endpoint file does not exist.
    // `--once` must surface the failure and exit cleanly (code 0), not
    // panic or hang.
    let out = mace(
        &s,
        &[
            &ep_arg,
            "watch",
            "--bind",
            &format!("{PARTICIPANT_ID}:smoke:ses_x"),
            "--wake-command",
            "echo never",
            "--once",
        ],
    );
    assert!(
        out.status.success(),
        "watch --once against missing authority failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// `mace watch --auto-bind` must resolve the participant's session
/// binding via `admin.session.find` at startup and dispatch the wake
/// command on delivery arrival — no explicit `--bind` declaration and
/// no executions row required (#234/#240).
#[test]
fn watch_auto_bind_resolves_session_and_dispatches() {
    let s = Scratch::new("auto-bind");
    let db = s.path("authority.db");
    let ep = s.path("authority.json");
    let ep_arg = format!("--endpoint={}", ep.display());

    let authority = Guard::spawn(spawn(
        &s,
        &[
            "authority",
            "serve",
            "--db",
            db.to_str().unwrap(),
            "--endpoint",
            ep.to_str().unwrap(),
        ],
    ));
    assert!(wait_for(&ep, Duration::from_secs(15)));
    wait_for_authority(&s, &ep_arg, Duration::from_secs(15));

    let participant_file = s.path("participant.json");
    std::fs::write(
        &participant_file,
        format!(
            r#"{{"participant_id":"{PARTICIPANT_ID}","binding_kinds":["test"],"wait_refs":[],"capability_profile_ref":"test","status":"registered"}}"#
        ),
    )
    .unwrap();
    mace_json(
        &s,
        &[
            &ep_arg,
            "participant",
            "register",
            participant_file.to_str().unwrap(),
            "--json",
        ],
    );
    let marker = mace_json(
        &s,
        &[&ep_arg, "marker", "create", "--policy", "smoke", "--json"],
    );
    let marker_id = marker["marker_id"].as_str().unwrap().to_string();

    // Session binding recorded with the denormalized participant; the
    // execution UUID has no executions row (#240 path).
    mace_json(
        &s,
        &[
            &ep_arg,
            "session",
            "bind",
            "--namespace",
            "smoke",
            "--session-ref",
            "ses_auto_e2e",
            "--execution",
            "55555555-5555-4555-8555-555555555555",
            "--participant",
            PARTICIPANT_ID,
            "--json",
        ],
    );

    // session find resolves it before any executions row exists.
    let found = mace_json(
        &s,
        &[
            &ep_arg,
            "session",
            "find",
            "--participant",
            PARTICIPANT_ID,
            "--json",
        ],
    );
    let bindings = found["bindings"].as_array().unwrap();
    assert_eq!(bindings.len(), 1);
    assert_eq!(bindings[0]["session_ref"], "ses_auto_e2e");

    let wake_file = s.path("wake.txt");
    let wake_path = wake_file.to_string_lossy().replace('\\', "/");
    let wake_command = if cfg!(windows) {
        format!("more > NUL && echo AUTO {{session_ref}} {{delivery_id}} >> {wake_path}")
    } else {
        format!("cat > /dev/null && echo AUTO {{session_ref}} {{delivery_id}} >> {wake_path}")
    };
    let mut watch = Guard::spawn(spawn_with_open_stdin(
        &s,
        &[
            &ep_arg,
            "watch",
            "--auto-bind",
            PARTICIPANT_ID,
            "--wake-command",
            &wake_command,
            "--await-timeout-ms",
            "2000",
            "--once",
        ],
    ));
    let open_stdin = watch
        .0
        .as_mut()
        .unwrap()
        .stdin
        .take()
        .expect("watcher stdin pipe was not created");
    std::thread::sleep(Duration::from_millis(700));

    let delivery = mace_json(
        &s,
        &[
            &ep_arg,
            "delivery",
            "send",
            "--marker",
            &marker_id,
            "--participant",
            PARTICIPANT_ID,
            "--payload-ref",
            "auto/task",
            "--json",
        ],
    );
    let delivery_id = delivery["delivery_id"].as_str().unwrap().to_string();

    let woke_before_stdin_eof = wait_for_content(&wake_file, &delivery_id, Duration::from_secs(5));
    if !woke_before_stdin_eof {
        drop(open_stdin);
        assert!(
            wait_for_content(&wake_file, &delivery_id, Duration::from_secs(10)),
            "auto-bind wake did not finish after the test closed watcher stdin; wake file: {:?}",
            std::fs::read_to_string(&wake_file)
        );
        let status = watch.0.as_mut().unwrap().wait().unwrap();
        assert!(status.success(), "watch failed after stdin was closed");
        panic!("auto-bind wake inherited an open non-TTY stdin instead of receiving EOF");
    }
    drop(open_stdin);
    let status = watch.0.as_mut().unwrap().wait().unwrap();
    assert!(
        status.success(),
        "watch did not exit after the one-shot wake"
    );
    let log = std::fs::read_to_string(&wake_file).unwrap();
    assert!(
        log.contains("ses_auto_e2e"),
        "wake command must carry the resolved session_ref; log: {log}"
    );

    drop(watch);
    drop(authority);
}
