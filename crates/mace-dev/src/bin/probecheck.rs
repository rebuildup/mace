//! probecheck — validate Mace native-binding evidence files.
//!
//! Checks ProbeResult and Environment Record JSON files against the contract
//! documented in experiments/native-binding/schema/. The JSON Schema files are
//! the human-readable contract; this binary is the executable check used by
//! `cargo test` fixtures and by operators before committing evidence.
//!
//! Usage: probecheck <file-or-dir>...

use serde_json::Value;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const PROBE_RESULTS: &[&str] = &[
    "probe_id",
    "harness",
    "harness_version",
    "environment_ref",
    "capability",
    "result",
    "observations",
    "evidence_refs",
    "reproduction",
    "limitations",
];

const ENVIRONMENT_RECORDS: &[&str] = &[
    "environment_id",
    "recorded_at",
    "os",
    "os_version",
    "arch",
    "harness",
    "harness_version",
    "model",
    "permission_mode",
    "feature_flags",
    "auth_method",
];

const RESULTS: &[&str] = &[
    "verified",
    "conditional",
    "unsupported",
    "unverified",
    "failed",
];

fn valid_probe_id(s: &str) -> bool {
    // A-01..A-09 or A-10..A-14
    let Some(rest) = s.strip_prefix("A-") else {
        return false;
    };
    let Ok(n) = rest.parse::<u32>() else {
        return false;
    };
    (1..=14).contains(&n) && rest.len() == 2 && rest.chars().all(|c| c.is_ascii_digit())
}

fn non_empty_str(v: &Option<&Value>) -> bool {
    matches!(v, Some(Value::String(s)) if !s.trim().is_empty())
}

fn str_array(v: Option<&Value>, min: usize) -> Result<(), String> {
    match v {
        Some(Value::Array(items)) if items.len() >= min => {
            for (i, item) in items.iter().enumerate() {
                if !matches!(item, Value::String(s) if !s.trim().is_empty()) {
                    return Err(format!("item {i} is not a non-empty string"));
                }
            }
            Ok(())
        }
        Some(Value::Array(_)) => Err(format!("array has fewer than {min} items")),
        _ => Err("missing or not an array".to_string()),
    }
}

fn check_keys(
    obj: &serde_json::Map<String, Value>,
    required: &[&str],
    optional: &[&str],
) -> Vec<String> {
    let mut errs = Vec::new();
    for key in obj.keys() {
        if !required.contains(&key.as_str()) && !optional.contains(&key.as_str()) {
            errs.push(format!("unexpected field: {key}"));
        }
    }
    for key in required {
        if !obj.contains_key(*key) {
            errs.push(format!("missing field: {key}"));
        }
    }
    errs
}

fn validate_probe_result(v: &Value) -> Vec<String> {
    let mut errs = Vec::new();
    let Some(obj) = v.as_object() else {
        return vec!["top level is not an object".to_string()];
    };
    errs.extend(check_keys(obj, PROBE_RESULTS, &[]));

    if let Some(Value::String(id)) = obj.get("probe_id") {
        if !valid_probe_id(id) {
            errs.push(format!("probe_id {id:?} is not A-01..A-14"));
        }
    }
    for key in [
        "harness",
        "harness_version",
        "environment_ref",
        "capability",
    ] {
        if obj.contains_key(key) && !non_empty_str(&obj.get(key)) {
            errs.push(format!("{key} must be a non-empty string"));
        }
    }
    match obj.get("result") {
        Some(Value::String(r)) if RESULTS.contains(&r.as_str()) => {}
        Some(_) => errs.push(
            "result must be one of verified/conditional/unsupported/unverified/failed".to_string(),
        ),
        None => {}
    }
    for (key, min) in [
        ("observations", 1usize),
        ("evidence_refs", 1usize),
        ("reproduction", 1usize),
        ("limitations", 0usize),
    ] {
        if let Some(val) = obj.get(key) {
            if let Err(e) = str_array(Some(val), min) {
                errs.push(format!("{key}: {e}"));
            }
        }
    }
    errs
}

fn validate_environment_record(v: &Value) -> Vec<String> {
    let mut errs = Vec::new();
    let Some(obj) = v.as_object() else {
        return vec!["top level is not an object".to_string()];
    };
    errs.extend(check_keys(obj, ENVIRONMENT_RECORDS, &["notes"]));
    for key in [
        "environment_id",
        "recorded_at",
        "os",
        "os_version",
        "arch",
        "harness",
        "harness_version",
        "model",
        "permission_mode",
        "auth_method",
    ] {
        if obj.contains_key(key) && !non_empty_str(&obj.get(key)) {
            errs.push(format!("{key} must be a non-empty string"));
        }
    }
    match obj.get("feature_flags") {
        Some(Value::Object(_)) => {}
        Some(_) => errs.push("feature_flags must be an object".to_string()),
        None => {}
    }
    if let Some(Value::String(auth)) = obj.get("auth_method") {
        let lowered = auth.to_lowercase();
        for marker in [
            "ghp_",
            "gho_",
            "github_pat_",
            "sk-",
            "akia",
            "bearer ",
            "password",
            "secret",
        ] {
            if lowered.contains(marker) {
                errs.push(format!(
                    "auth_method appears to contain a secret-like value ({marker})"
                ));
            }
        }
    }
    errs
}

fn validate_value(v: &Value) -> (String, Vec<String>) {
    let obj = v.as_object();
    if obj.is_some_and(|o| o.contains_key("probe_id")) {
        ("probe-result".to_string(), validate_probe_result(v))
    } else if obj.is_some_and(|o| o.contains_key("environment_id")) {
        (
            "environment-record".to_string(),
            validate_environment_record(v),
        )
    } else {
        (
            "unknown".to_string(),
            vec!["cannot determine record kind".to_string()],
        )
    }
}

fn validate_file(path: &Path) -> Vec<String> {
    let mut errs = Vec::new();
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => return vec![format!("cannot read: {e}")],
    };
    let value: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => return vec![format!("invalid JSON: {e}")],
    };
    let (kind, problems) = validate_value(&value);
    if problems.is_empty() {
        errs.push(format!("{}: {} ok", path.display(), kind));
    } else {
        for p in problems {
            errs.push(format!("{}: {}: {p}", path.display(), kind));
        }
    }
    errs
}

fn collect_json(path: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if path.is_dir() {
        for entry in fs::read_dir(path)? {
            let p = entry?.path();
            if p.is_dir() {
                collect_json(&p, out)?;
            } else if p.extension().is_some_and(|e| e == "json") {
                out.push(p);
            }
        }
    } else {
        out.push(path.to_path_buf());
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: probecheck <file-or-dir>...");
        return ExitCode::from(2);
    }
    let mut files = Vec::new();
    for arg in &args {
        if let Err(e) = collect_json(Path::new(arg), &mut files) {
            eprintln!("probecheck: {arg}: {e}");
            return ExitCode::from(2);
        }
    }
    files.sort();
    if files.is_empty() {
        eprintln!("probecheck: no JSON files found");
        return ExitCode::from(2);
    }
    let mut failed = false;
    for f in &files {
        let lines = validate_file(f);
        let is_error = lines
            .iter()
            .any(|l| l.contains(": ") && !l.ends_with(" ok"));
        for line in lines {
            if is_error {
                eprintln!("FAIL {line}");
            } else {
                println!("OK   {line}");
            }
        }
        if is_error {
            failed = true;
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest_path(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("experiments/native-binding")
            .join(rel)
    }

    #[test]
    fn valid_probe_result_passes() {
        let text = fs::read_to_string(manifest_path("examples/probe-result.valid.json")).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let (_, errs) = validate_value(&v);
        assert!(errs.is_empty(), "unexpected errors: {errs:?}");
    }

    #[test]
    fn invalid_probe_result_fails() {
        let text = fs::read_to_string(manifest_path("examples/probe-result.invalid.json")).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let (_, errs) = validate_value(&v);
        assert!(!errs.is_empty());
        assert!(errs.iter().any(|e| e.contains("probe_id")));
        assert!(errs.iter().any(|e| e.contains("unexpected field")));
    }

    #[test]
    fn valid_environment_record_passes() {
        let text = fs::read_to_string(manifest_path("examples/environment.example.json")).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let (_, errs) = validate_value(&v);
        assert!(errs.is_empty(), "unexpected errors: {errs:?}");
    }

    #[test]
    fn probe_result_requires_evidence() {
        let mut v = json!({
            "probe_id": "A-02",
            "harness": "h",
            "harness_version": "1",
            "environment_ref": "env",
            "capability": "c",
            "result": "verified",
            "observations": ["o"],
            "evidence_refs": [],
            "reproduction": ["r"],
            "limitations": []
        });
        let (_, errs) = validate_value(&v);
        assert!(errs.iter().any(|e| e.contains("evidence_refs")));
        v["evidence_refs"] = json!(["log.txt"]);
        let (_, errs) = validate_value(&v);
        assert!(errs.is_empty(), "unexpected errors: {errs:?}");
    }

    #[test]
    fn probe_id_bounds() {
        assert!(valid_probe_id("A-01"));
        assert!(valid_probe_id("A-14"));
        assert!(!valid_probe_id("A-00"));
        assert!(!valid_probe_id("A-15"));
        assert!(!valid_probe_id("A-1"));
        assert!(!valid_probe_id("B-01"));
    }

    #[test]
    fn auth_method_rejects_secret_like_values() {
        let mut v = json!({
            "environment_id": "e",
            "recorded_at": "t",
            "os": "linux",
            "os_version": "1",
            "arch": "x86_64",
            "harness": "h",
            "harness_version": "1",
            "model": "m",
            "permission_mode": "p",
            "feature_flags": {},
            "auth_method": "token ghp_abcdefghijklmnopqrstuvwxyz"
        });
        let (_, errs) = validate_value(&v);
        assert!(errs.iter().any(|e| e.contains("secret-like")));
        v["auth_method"] = json!("oauth-device-flow");
        let (_, errs) = validate_value(&v);
        assert!(errs.is_empty(), "unexpected errors: {errs:?}");
    }
}
