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
    pub updated_at: u64,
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
