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
    /// Ancestor pids of the hook process, nearest first. The hook and the
    /// agent's `mace` invocations share the harness process as a common
    /// ancestor, which is what lets a CLI call prove which recorded
    /// session it belongs to (#432). Empty when the platform cannot walk
    /// the process tree — such pointers never match.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ancestor_pids: Vec<u32>,
    pub updated_at: u64,
}

/// How a caller's recorded session pointers resolve to its own session.
#[derive(Debug, PartialEq)]
pub enum CallerMatch {
    /// No pointer recorded an ancestry that proves the caller's session.
    NoMatch,
    /// Exactly one pointer shares the caller's harness ancestry.
    Unique(usize),
    /// Several pointers match equally — e.g. concurrent sessions behind
    /// one harness server process. Refusing is the only safe answer;
    /// picking any of them would mis-attribute the caller.
    Ambiguous(Vec<usize>),
}

/// Ancestor pids of the current process, nearest first (parent, then
/// grandparent, ...). Walks one process-table snapshot; returns empty
/// where the platform cannot provide one.
pub fn ancestor_pids() -> Vec<u32> {
    ancestor_pids_of(std::process::id())
}

#[cfg(unix)]
fn ancestor_pids_of(pid: u32) -> Vec<u32> {
    // One snapshot of pid->ppid, then walk in memory.
    let Ok(out) = std::process::Command::new("ps")
        .args(["-eo", "pid=,ppid="])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut ppid_of: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(p), Some(pp)) = (it.next(), it.next()) else {
            continue;
        };
        if let (Ok(p), Ok(pp)) = (p.parse::<u32>(), pp.parse::<u32>()) {
            ppid_of.insert(p, pp);
        }
    }
    let mut chain = Vec::new();
    let mut cur = ppid_of.get(&pid).copied();
    let mut guard = 0;
    while let Some(p) = cur {
        if p == 0 || p == pid || chain.contains(&p) || guard >= 32 {
            break;
        }
        chain.push(p);
        cur = ppid_of.get(&p).copied();
        guard += 1;
    }
    chain
}

/// Windows has no `ps`; ask PowerShell for the Win32_Process parent
/// chain in one CIM snapshot. PID reuse makes ppid chains approximate,
/// but the shared-ancestor threshold still filters coincidental overlap.
#[cfg(windows)]
fn ancestor_pids_of(pid: u32) -> Vec<u32> {
    let script = format!(
        "$map=@{{}}; Get-CimInstance Win32_Process | ForEach-Object {{ $map[[uint32]$_.ProcessId]=[uint32]$_.ParentProcessId }}; $cur=[uint32]{pid}; $out=New-Object System.Collections.Generic.List[uint32]; $seen=@{{}}; while($cur -gt 0 -and -not $seen.ContainsKey($cur)){{ $seen[$cur]=$true; if(-not $map.ContainsKey($cur)){{break}}; $pp=$map[$cur]; if($pp -gt 0 -and $pp -ne $cur){{$out.Add($pp)}}; $cur=$pp }}; ($out -join ',')"
    );
    for shell in ["powershell", "pwsh"] {
        let Ok(out) = std::process::Command::new(shell)
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
        else {
            continue;
        };
        if !out.status.success() {
            continue;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let chain: Vec<u32> = text
            .trim()
            .split(',')
            .filter_map(|s| s.trim().parse::<u32>().ok())
            .take(32)
            .collect();
        if !chain.is_empty() {
            return chain;
        }
    }
    Vec::new()
}

#[cfg(not(any(unix, windows)))]
fn ancestor_pids_of(_pid: u32) -> Vec<u32> {
    Vec::new()
}

/// Minimum shared ancestors required to prove a session. A hooked
/// session and the caller's `mace` process both descend from the same
/// harness process, so they share at least the harness pid and the root
/// ancestor (launchd / init). A caller outside every recorded session
/// shares at most the root alone — one pid is never proof (#432).
const MIN_SHARED_ANCESTORS: usize = 2;

/// Pick the pointer whose hook ancestry overlaps the caller's process
/// ancestry most strongly. The hook subprocess and the agent's `mace`
/// invocations both descend from the harness process hosting the
/// session, so the correct pointer shares a long suffix of ancestors
/// (harness → … → root) while unrelated or dead sessions share at most
/// distant infrastructure pids. `caller_chain` is nearest-first, as
/// returned by [`ancestor_pids`]. Pointers without recorded ancestry
/// never match — they cannot prove anything about the caller.
pub fn resolve_caller(pointers: &[SessionPointer], caller_chain: &[u32]) -> CallerMatch {
    let caller_set: std::collections::HashSet<u32> = caller_chain.iter().copied().collect();
    let mut best: Option<(usize, usize)> = None; // (shared count, pointer index)
    let mut winners: Vec<usize> = Vec::new();
    for (i, pointer) in pointers.iter().enumerate() {
        if pointer.ancestor_pids.is_empty() {
            continue;
        }
        let shared = pointer
            .ancestor_pids
            .iter()
            .filter(|p| caller_set.contains(p))
            .count();
        if shared < MIN_SHARED_ANCESTORS {
            continue;
        }
        match best {
            Some((count, _)) if shared < count => {}
            Some((count, _)) if shared == count => winners.push(i),
            _ => {
                best = Some((shared, i));
                winners.clear();
                winners.push(i);
            }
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
    let pointer = SessionPointer {
        session_namespace: namespace.to_string(),
        session_ref: session_ref.to_string(),
        participant_id: participant.map(str::to_string),
        ancestor_pids: ancestor_pids(),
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

    fn pointer(ns: &str, r#ref: &str, ancestors: &[u32]) -> SessionPointer {
        SessionPointer {
            session_namespace: ns.into(),
            session_ref: r#ref.into(),
            participant_id: None,
            ancestor_pids: ancestors.to_vec(),
            updated_at: 0,
        }
    }

    // Caller chain: [parent, harness-A, server, launchd]. Session A's hook
    // ran under harness-A; session B's hook ran under harness-B (a sibling
    // harness process sharing only the distant server/launchd ancestors).
    fn caller_a() -> Vec<u32> {
        vec![100, 200, 300, 1]
    }

    #[test]
    fn resolve_picks_pointer_sharing_nearest_ancestor() {
        // A's hook chain: [wrapper, harness-A(200), server(300), launchd].
        // B's hook chain: [wrapper, harness-B(201), server(300), launchd].
        let pointers = vec![
            pointer("ns", "sess-b", &[150, 201, 300, 1]),
            pointer("ns", "sess-a", &[140, 200, 300, 1]),
        ];
        // Order reversal must not matter: caller under harness-A resolves A.
        assert_eq!(
            resolve_caller(&pointers, &caller_a()),
            CallerMatch::Unique(1)
        );
        let reversed = vec![pointers[1].clone(), pointers[0].clone()];
        assert_eq!(
            resolve_caller(&reversed, &caller_a()),
            CallerMatch::Unique(0)
        );
    }

    #[test]
    fn resolve_ambiguous_when_sessions_share_harness_process() {
        // Two concurrent sessions behind one harness server (pid 300):
        // caller and both hooks descend from 300, so both pointers share
        // {300, 1} equally -> refuse rather than mis-attribute.
        let caller = vec![100, 300, 1];
        let pointers = vec![
            pointer("ns", "sess-a", &[140, 300, 1]),
            pointer("ns", "sess-b", &[141, 300, 1]),
        ];
        assert_eq!(
            resolve_caller(&pointers, &caller),
            CallerMatch::Ambiguous(vec![0, 1])
        );
    }

    #[test]
    fn resolve_ignores_stale_and_chainless_pointers() {
        // Stale pointer from a dead session and a pre-upgrade pointer
        // without ancestry must not win or block the live match.
        let pointers = vec![
            pointer("ns", "stale", &[999, 998, 1]),
            pointer("ns", "old", &[]),
            pointer("ns", "live", &[140, 200, 300, 1]),
        ];
        assert_eq!(
            resolve_caller(&pointers, &caller_a()),
            CallerMatch::Unique(2)
        );
    }

    #[test]
    fn resolve_no_match_when_caller_shares_nothing() {
        // Caller outside any recorded harness (plain user shell): every
        // pointer only shares the distant root ancestor at best — but a
        // chain that shares NOTHING must not resolve.
        let pointers = vec![pointer("ns", "sess-a", &[140, 200, 300, 1])];
        assert_eq!(
            resolve_caller(&pointers, &[500, 501, 502]),
            CallerMatch::NoMatch
        );
        // Chainless-only pointers can never prove a caller.
        let old = vec![pointer("ns", "old", &[])];
        assert_eq!(resolve_caller(&old, &caller_a()), CallerMatch::NoMatch);
    }

    #[test]
    fn resolve_rejects_root_only_overlap() {
        // A caller outside every recorded session (plain user shell)
        // shares at most the root ancestor with any pointer — one shared
        // pid is infrastructure, not proof of session identity.
        let pointers = vec![pointer("ns", "sess-a", &[140, 200, 300, 1])];
        assert_eq!(
            resolve_caller(&pointers, &[500, 501, 1]),
            CallerMatch::NoMatch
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
