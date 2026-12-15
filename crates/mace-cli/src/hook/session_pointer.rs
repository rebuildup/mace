//! Session pointer files: let a CLI process inside a harness session
//! discover its `(session_namespace, session_ref)` coordinates (#399).
//!
//! Harness hooks know the native session id but agent-spawned shells do
//! not, and env sanitization can hide `MACE_PARTICIPANT_ID`. Each hook
//! event therefore drops a small JSON pointer next to the authority
//! endpoint (`<endpoint dir>/session-<ns>-<ref>.json`). `mace participant
//! current` scans these pointers and resolves the bound participant via
//! `admin.session.resolve`, or bootstraps the binding with
//! `admin.session.auto_bind` when the launch prompt supplied the UUID.

use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// One observed native session, as recorded by a harness hook.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionPointer {
    pub session_namespace: String,
    pub session_ref: String,
    /// Participant declared via `MACE_PARTICIPANT_ID` at hook time, when
    /// visible. Advisory only — the authority binding is authoritative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub participant_id: Option<String>,
    /// Ancestor pids of the hook process, nearest first. Diagnostic
    /// only — identity proofs use `session_pid`/`session_started`
    /// (#432). Kept so older tooling can still inspect hook placement.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ancestor_pids: Vec<u32>,
    /// The harness process hosting this session: the hook's nearest
    /// ancestor whose command line matches the namespace. Every agent
    /// shell the harness spawns descends from it, while ancestors above
    /// it (servers, launchd) are shared infrastructure that must never
    /// serve as identity (#432 reopen: shared server+root pids
    /// false-positived when the caller's own pointer was missing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_pid: Option<u32>,
    /// Start timestamp of `session_pid` as reported by the platform
    /// (opaque string; equality is the only operation needed). A pid
    /// recycled after the session host died yields a different value,
    /// so stale pointers cannot match a caller (#432 PID reuse).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_started: Option<String>,
    pub updated_at: u64,
}

/// How a caller's recorded session pointers resolve to its own session.
#[derive(Debug, PartialEq)]
pub enum CallerMatch {
    /// No pointer recorded a session host that proves the caller.
    NoMatch,
    /// Exactly one pointer's session host is a verified ancestor of the
    /// caller.
    Unique(usize),
    /// Several pointers claim the same session host — e.g. concurrent
    /// sessions behind one harness server process. Refusing is the only
    /// safe answer; picking any of them would mis-attribute the caller.
    Ambiguous(Vec<usize>),
}

/// One process-table row, reduced to what session identity proofs need.
#[derive(Debug, Clone)]
pub struct ProcInfo {
    pub pid: u32,
    pub ppid: u32,
    /// Full command line; used only to recognize the harness process.
    pub command: String,
    /// Process start timestamp as an opaque platform string. Equality
    /// comparison only — PID reuse produces a different value.
    pub started: String,
}

/// Snapshot of the process table: pid -> row. Empty where the platform
/// cannot provide one; such callers can never prove a session.
#[cfg(unix)]
fn process_snapshot() -> std::collections::HashMap<u32, ProcInfo> {
    let mut map = std::collections::HashMap::new();
    let Ok(out) = std::process::Command::new("ps")
        .args(["-eo", "pid=,ppid=,lstart=,command="])
        .output()
    else {
        return map;
    };
    if !out.status.success() {
        return map;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(p), Some(pp)) = (it.next(), it.next()) else {
            continue;
        };
        let (Ok(pid), Ok(ppid)) = (p.parse::<u32>(), pp.parse::<u32>()) else {
            continue;
        };
        // lstart is five fields: weekday month day hh:mm:ss year.
        let started: Vec<&str> = it.by_ref().take(5).collect();
        if started.len() != 5 {
            continue;
        }
        let command = it.collect::<Vec<_>>().join(" ");
        map.insert(
            pid,
            ProcInfo {
                pid,
                ppid,
                command,
                started: started.join(" "),
            },
        );
    }
    map
}

/// Windows has no `ps`; one CIM query returns the same fields. JSON
/// output keeps CommandLine (which may contain tabs/newlines) intact.
#[cfg(windows)]
fn process_snapshot() -> std::collections::HashMap<u32, ProcInfo> {
    let mut map = std::collections::HashMap::new();
    let script = "Get-CimInstance Win32_Process | ForEach-Object { [pscustomobject]@{ pid=[uint32]$_.ProcessId; ppid=[uint32]$_.ParentProcessId; started=$_.CreationDate.ToString('o'); command=($_.CommandLine ?? $_.Name ?? '') } } | ConvertTo-Json -Compress";
    for shell in ["powershell", "pwsh"] {
        let Ok(out) = std::process::Command::new(shell)
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .output()
        else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let Ok(rows) = serde_json::from_str::<Vec<serde_json::Value>>(&text) else {
            continue;
        };
        for row in rows {
            let pid = row["pid"].as_u64().unwrap_or(0) as u32;
            if pid == 0 {
                continue;
            }
            map.insert(
                pid,
                ProcInfo {
                    pid,
                    ppid: row["ppid"].as_u64().unwrap_or(0) as u32,
                    command: row["command"].as_str().unwrap_or("").to_string(),
                    started: row["started"].as_str().unwrap_or("").to_string(),
                },
            );
        }
        if !map.is_empty() {
            return map;
        }
    }
    map
}

#[cfg(not(any(unix, windows)))]
fn process_snapshot() -> std::collections::HashMap<u32, ProcInfo> {
    std::collections::HashMap::new()
}

/// Ancestor chain of `pid` as process rows, nearest first (parent,
/// grandparent, ...). Walks one process-table snapshot; returns empty
/// where the platform cannot provide one.
fn ancestor_procs_of(pid: u32) -> Vec<ProcInfo> {
    let snap = process_snapshot();
    let mut chain = Vec::new();
    let mut cur = snap.get(&pid).map(|p| p.ppid);
    let mut guard = 0;
    while let Some(p) = cur {
        if p == 0 || p == pid || chain.iter().any(|a: &ProcInfo| a.pid == p) || guard >= 32 {
            break;
        }
        let Some(info) = snap.get(&p) else { break };
        cur = Some(info.ppid);
        chain.push(info.clone());
        guard += 1;
    }
    chain
}

/// Ancestor rows of the current process, nearest first.
pub fn ancestor_procs() -> Vec<ProcInfo> {
    ancestor_procs_of(std::process::id())
}

/// Pid-only view of [`ancestor_procs`], kept for pointer diagnostics.
#[cfg(test)]
fn ancestor_pids_of(pid: u32) -> Vec<u32> {
    ancestor_procs_of(pid).iter().map(|p| p.pid).collect()
}

/// Substrings identifying the harness process that hosts a session, per
/// namespace. The hook's nearest ancestor whose command line contains
/// one of these is the session host: agent shells the harness spawns
/// descend from it, while anything above it is shared infrastructure.
fn host_patterns(namespace: &str) -> Vec<String> {
    let ns = namespace.to_lowercase();
    let first = ns
        .split(['-', '_', ' '])
        .next()
        .unwrap_or(ns.as_str())
        .to_string();
    let mut pats = vec![ns.clone()];
    if first != ns {
        pats.push(first);
    }
    pats
}

/// The session host among the hook's ancestors: nearest-first first
/// command-line match for the namespace. `claude-code` hooks live under
/// a `claude` binary, so the first token covers compound namespaces.
fn session_host(ancestors: &[ProcInfo], namespace: &str) -> Option<ProcInfo> {
    let pats = host_patterns(namespace);
    ancestors
        .iter()
        .find(|a| {
            let cmd = a.command.to_lowercase();
            pats.iter().any(|p| cmd.contains(p.as_str()))
        })
        .cloned()
}

/// Whether a live process command line still looks like the harness
/// that owns `namespace`. Re-checked at resolve time so a pointer
/// keyed on shared infrastructure (or a recycled pid now running
/// something else) cannot pass as a session host.
fn command_matches_namespace(command: &str, namespace: &str) -> bool {
    let cmd = command.to_lowercase();
    host_patterns(namespace)
        .iter()
        .any(|p| cmd.contains(p.as_str()))
}

/// Pick the pointer whose recorded session host is a verified ancestor
/// of the caller. Proof is descent from the exact harness process —
/// pid AND start timestamp must both match a live ancestor of the
/// caller, and that ancestor's command line must still match the
/// namespace — never ancestor counting: shared server/root pids are
/// infrastructure and cannot identify a session (#432). Pointers
/// without `session_pid` (pre-upgrade hooks, platforms without a
/// process table, harnesses whose host process is unrecognizable)
/// never match — they cannot prove anything about the caller.
pub fn resolve_caller(pointers: &[SessionPointer], caller: &[ProcInfo]) -> CallerMatch {
    let mut winners: Vec<usize> = Vec::new();
    for (i, pointer) in pointers.iter().enumerate() {
        let (Some(sp), Some(ss)) = (pointer.session_pid, pointer.session_started.as_deref()) else {
            continue;
        };
        if caller.iter().any(|a| {
            a.pid == sp
                && a.started == ss
                && command_matches_namespace(&a.command, &pointer.session_namespace)
        }) {
            winners.push(i);
        }
    }
    match winners.len() {
        0 => CallerMatch::NoMatch,
        1 => CallerMatch::Unique(winners[0]),
        _ => CallerMatch::Ambiguous(winners),
    }
}

fn sanitize(component: &str) -> String {
    component
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect()
}

fn pointer_name(namespace: &str, session_ref: &str) -> String {
    let mut h = DefaultHasher::new();
    namespace.hash(&mut h);
    session_ref.hash(&mut h);
    format!(
        "session-{}-{}-{:08x}.json",
        sanitize(namespace),
        sanitize(session_ref),
        h.finish() as u32
    )
}

fn state_dir(endpoint: &Path) -> PathBuf {
    endpoint
        .parent()
        .map(Path::to_path_buf)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Record the calling session's coordinates. Best-effort: pointer files
/// are a discovery aid, never a reason to fail a hook.
pub fn write(endpoint: &Path, namespace: &str, session_ref: &str, participant: Option<&str>) {
    if namespace.trim().is_empty() || session_ref.trim().is_empty() {
        return;
    }
    let dir = state_dir(endpoint);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let ancestors = ancestor_procs();
    let host = session_host(&ancestors, namespace);
    let pointer = SessionPointer {
        session_namespace: namespace.to_string(),
        session_ref: session_ref.to_string(),
        participant_id: participant.map(str::to_string),
        ancestor_pids: ancestors.iter().map(|a| a.pid).collect(),
        session_pid: host.as_ref().map(|h| h.pid),
        session_started: host.map(|h| h.started),
        updated_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
    };
    let path = dir.join(pointer_name(namespace, session_ref));
    if let Ok(body) = serde_json::to_vec(&pointer) {
        let _ = std::fs::write(path, body);
    }
}

/// Scan the endpoint directory for session pointers written by hooks.
/// Returns distinct (namespace, session_ref) coordinates, newest first.
pub fn scan(endpoint: &Path) -> Vec<SessionPointer> {
    let dir = state_dir(endpoint);
    let mut found: Vec<SessionPointer> = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_pointer = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("session-") && n.ends_with(".json"));
        if !is_pointer {
            continue;
        }
        let Ok(body) = std::fs::read(&path) else {
            continue;
        };
        let Ok(pointer) = serde_json::from_slice::<SessionPointer>(&body) else {
            continue;
        };
        if pointer.session_namespace.trim().is_empty() || pointer.session_ref.trim().is_empty() {
            continue;
        }
        found.push(pointer);
    }
    found.sort_by_key(|p| std::cmp::Reverse(p.updated_at));
    found.dedup_by(|a, b| {
        a.session_namespace == b.session_namespace && a.session_ref == b.session_ref
    });
    found
}

/// Serialize coordinates for `--session <namespace>:<session_ref>`.
pub fn format_coords(namespace: &str, session_ref: &str) -> String {
    format!("{namespace}:{session_ref}")
}

/// Parse `--session <namespace>:<session_ref>`.
pub fn parse_coords(spec: &str) -> Option<(String, String)> {
    let (ns, reference) = spec.split_once(':')?;
    if ns.trim().is_empty() || reference.trim().is_empty() {
        return None;
    }
    Some((ns.to_string(), reference.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_then_scan_roundtrips_coords() {
        let dir = std::env::temp_dir().join(format!("mace-sp-{}", std::process::id()));
        let endpoint = dir.join("authority.json");
        write(&endpoint, "codex", "sess/1", Some("pid-1"));
        let found = scan(&endpoint);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].session_namespace, "codex");
        assert_eq!(found[0].session_ref, "sess/1");
        assert_eq!(found[0].participant_id.as_deref(), Some("pid-1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn distinct_sessions_get_distinct_files() {
        let dir = std::env::temp_dir().join(format!("mace-sp2-{}", std::process::id()));
        let endpoint = dir.join("authority.json");
        write(&endpoint, "codex", "a", None);
        write(&endpoint, "claude-code", "a", None);
        write(&endpoint, "codex", "b", None);
        let found = scan(&endpoint);
        assert_eq!(found.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn proc(pid: u32, ppid: u32, command: &str, started: &str) -> ProcInfo {
        ProcInfo {
            pid,
            ppid,
            command: command.to_string(),
            started: started.to_string(),
        }
    }

    fn pointer(ns: &str, r#ref: &str, host: Option<(u32, &str)>) -> SessionPointer {
        SessionPointer {
            session_namespace: ns.into(),
            session_ref: r#ref.into(),
            participant_id: None,
            ancestor_pids: Vec::new(),
            session_pid: host.map(|h| h.0),
            session_started: host.map(|h| h.1.to_string()),
            updated_at: 0,
        }
    }

    // Session hosts: codex exec pid 200 (session A), codex exec pid 201
    // (session B); 300 is a shared server, 1 is launchd.
    const START_A: &str = "Mon Dec 15 10:00:00 2025";
    const START_B: &str = "Mon Dec 15 10:05:00 2025";
    const START_300: &str = "Mon Dec 14 20:12:00 2025";

    fn caller_a() -> Vec<ProcInfo> {
        vec![
            proc(
                100,
                200,
                "mace participant current",
                "Mon Dec 15 11:00:00 2025",
            ),
            proc(200, 300, "codex exec task-a", START_A),
            proc(300, 1, "codex-server --serve", START_300),
            proc(1, 0, "/sbin/launchd", "Mon Dec 14 20:11:54 2025"),
        ]
    }

    #[test]
    fn resolve_picks_pointer_whose_host_is_caller_ancestor() {
        // Both sessions recorded; caller descends from host 200 → A.
        let pointers = vec![
            pointer("codex", "sess-b", Some((201, START_B))),
            pointer("codex", "sess-a", Some((200, START_A))),
        ];
        assert_eq!(
            resolve_caller(&pointers, &caller_a()),
            CallerMatch::Unique(1)
        );
        // Pointer order must not matter.
        let reversed = vec![pointers[1].clone(), pointers[0].clone()];
        assert_eq!(
            resolve_caller(&reversed, &caller_a()),
            CallerMatch::Unique(0)
        );
    }

    #[test]
    fn resolve_rejects_infra_only_overlap_when_own_pointer_missing() {
        // #432 reopen counterexample: caller A's own pointer is absent
        // (hook failure / first launch / stale). Only session B's
        // pointer exists. A and B share server pid 300 and root 1 —
        // infrastructure, not session proof. B's host 201 is not an
        // ancestor of A → must refuse, not mis-attribute.
        let caller = vec![
            proc(100, 200, "bash", "Mon Dec 15 11:00:00 2025"),
            proc(200, 300, "codex exec task-a", START_A),
            proc(300, 1, "codex-server --serve", START_300),
            proc(1, 0, "/sbin/launchd", "Mon Dec 14 20:11:54 2025"),
        ];
        let pointers = vec![pointer("codex", "sess-b", Some((201, START_B)))];
        assert_eq!(resolve_caller(&pointers, &caller), CallerMatch::NoMatch);
    }

    #[test]
    fn resolve_rejects_pointer_keyed_on_infrastructure_pid() {
        // A pointer (corrupt or forged) claiming a shared ancestor —
        // here launchd pid 1 — as its session host must not match:
        // pid+start coincide with a caller ancestor, but the command
        // line is not the harness, so it proves nothing.
        let pointers = vec![pointer(
            "codex",
            "evil",
            Some((1, "Mon Dec 14 20:11:54 2025")),
        )];
        assert_eq!(resolve_caller(&pointers, &caller_a()), CallerMatch::NoMatch);
    }

    #[test]
    fn resolve_rejects_recycled_pid_with_wrong_start() {
        // Session host pid 201 died and was recycled by an unrelated
        // process that is now an ancestor of the caller. Same pid,
        // different start timestamp → not the recorded session.
        let caller = vec![
            proc(100, 201, "bash", "Mon Dec 15 11:00:00 2025"),
            proc(201, 300, "unrelated-daemon", "Mon Dec 15 12:00:00 2025"),
            proc(300, 1, "codex-server --serve", START_300),
            proc(1, 0, "/sbin/launchd", "Mon Dec 14 20:11:54 2025"),
        ];
        let pointers = vec![pointer("codex", "sess-b", Some((201, START_B)))];
        assert_eq!(resolve_caller(&pointers, &caller), CallerMatch::NoMatch);
    }

    #[test]
    fn resolve_ambiguous_when_sessions_share_host_process() {
        // Two session refs behind one harness server process (opencode
        // style): same session_pid+started → refuse rather than
        // mis-attribute.
        let caller = vec![
            proc(100, 300, "mace goal start", "Mon Dec 15 11:00:00 2025"),
            proc(300, 1, "opencode serve", START_300),
            proc(1, 0, "/sbin/launchd", "Mon Dec 14 20:11:54 2025"),
        ];
        let pointers = vec![
            pointer("opencode", "ses-a", Some((300, START_300))),
            pointer("opencode", "ses-b", Some((300, START_300))),
        ];
        assert_eq!(
            resolve_caller(&pointers, &caller),
            CallerMatch::Ambiguous(vec![0, 1])
        );
    }

    #[test]
    fn resolve_ignores_pointers_without_session_host() {
        // Pre-upgrade pointers (ancestor_pids only) and pointers whose
        // host process was unrecognizable can never prove a caller.
        let mut old = pointer("codex", "old", None);
        old.ancestor_pids = vec![140, 200, 300, 1];
        let pointers = vec![old, pointer("codex", "sess-a", Some((200, START_A)))];
        assert_eq!(
            resolve_caller(&pointers, &caller_a()),
            CallerMatch::Unique(1)
        );
        let only_old = vec![pointer("codex", "old", None)];
        assert_eq!(resolve_caller(&only_old, &caller_a()), CallerMatch::NoMatch);
    }

    #[test]
    fn resolve_no_match_when_caller_shares_nothing() {
        let pointers = vec![pointer("codex", "sess-a", Some((200, START_A)))];
        let stranger = vec![
            proc(500, 501, "zsh", "Mon Dec 15 09:00:00 2025"),
            proc(501, 1, "login", "Mon Dec 15 08:59:00 2025"),
            proc(1, 0, "/sbin/launchd", "Mon Dec 14 20:11:54 2025"),
        ];
        assert_eq!(resolve_caller(&pointers, &stranger), CallerMatch::NoMatch);
        // Chainless-only pointers can never prove a caller.
        assert_eq!(
            resolve_caller(&[pointer("codex", "old", None)], &caller_a()),
            CallerMatch::NoMatch
        );
    }

    #[test]
    fn session_host_picks_nearest_harness_ancestor() {
        // Hook wrappers (sh -c) sit between the hook and the harness;
        // the nearest command-line match for the namespace is the
        // session host, not the wrappers above or infra below.
        let ancestors = vec![
            proc(150, 200, "sh -c mace hook stop", "Mon Dec 15 10:59:00 2025"),
            proc(200, 300, "codex exec task", START_A),
            proc(300, 1, "codex-server --serve", START_300),
            proc(1, 0, "/sbin/launchd", "Mon Dec 14 20:11:54 2025"),
        ];
        let host = session_host(&ancestors, "codex").unwrap();
        assert_eq!(host.pid, 200);
        assert_eq!(host.started, START_A);
        // devin's CLI runs under node but its command line carries
        // "devin"; claude-code's binary is "claude".
        let devin_ancestors = vec![
            proc(150, 98938, "sh -c mace hook stop", "x"),
            proc(98938, 98928, "mace hook stop", "y"),
            proc(98928, 1, "node /x/devin.js -p task", "z"),
            proc(1, 0, "launchd", "w"),
        ];
        assert_eq!(session_host(&devin_ancestors, "devin").unwrap().pid, 98928);
        let claude_ancestors = vec![
            proc(150, 700, "mace hook", "x"),
            proc(700, 1, "claude --dangerously", "y"),
        ];
        assert_eq!(
            session_host(&claude_ancestors, "claude-code").unwrap().pid,
            700
        );
        // No harness ancestor → no host → pointer cannot prove identity.
        assert!(session_host(&[proc(1, 0, "launchd", "w")], "codex").is_none());
    }

    #[test]
    fn live_snapshot_produces_parseable_procs() {
        // Smoke: the real process table must yield rows with all fields.
        let me = std::process::id();
        let ancestors = ancestor_procs_of(me);
        assert!(!ancestors.is_empty());
        assert!(ancestors.iter().all(|a| !a.started.is_empty()));
        assert_eq!(
            ancestor_pids_of(me),
            ancestors.iter().map(|a| a.pid).collect::<Vec<_>>()
        );
    }

    #[test]
    fn coords_parse_requires_both_sides() {
        assert_eq!(
            parse_coords("codex:sess-1"),
            Some(("codex".into(), "sess-1".into()))
        );
        assert_eq!(parse_coords("codex"), None);
        assert_eq!(parse_coords(":sess"), None);
        assert_eq!(parse_coords("codex:"), None);
    }
}
