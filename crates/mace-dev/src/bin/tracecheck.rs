//! tracecheck — machine validation for docs/delivery/traceability.yaml.
//!
//! The traceability file is JSON-compatible YAML 1.2 (see docs/delivery/README.md).
//! Two modes implement the contract in its `validation` section:
//!
//! - `planning`: structural integrity only. NOT RUN is explicit and allowed;
//!   baseless PASS is rejected in every mode.
//! - `qualification`: RC contract. Every coverage entry must be PASS with
//!   structured evidence bound to `--candidate-sha`; NOT RUN / FAIL / BLOCKED
//!   and stale-SHA or incomplete evidence are rejected.
//!
//! Usage:
//!   tracecheck --mode planning [--github-repo owner/repo] <traceability-file>
//!   tracecheck --mode qualification --candidate-sha <sha> <traceability-file>

use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::env;
use std::fs;
use std::process::{Command, ExitCode};

const VALID_STATUSES: &[&str] = &["NOT RUN", "PASS", "FAIL", "BLOCKED"];

const EVIDENCE_FIELDS: &[&str] = &[
    "ref",
    "sha",
    "environment",
    "procedure",
    "expected",
    "actual",
    "artifacts",
];

const EVIDENCE_OPTIONAL_FIELDS: &[&str] = &["unknowns"];

fn expected_id_universe() -> BTreeSet<String> {
    // Canonical ID sets from TECHNICAL-DESIGN-v1.0 Final:
    // FR/NFR §1+§20, INV §8.6, F §23, AC §25, A §6, EG §27.
    let mut ids = BTreeSet::new();
    let mut add = |prefix: &str, lo: u32, hi: u32| {
        for n in lo..=hi {
            ids.insert(format!("{prefix}-{n:02}"));
        }
    };
    add("FR", 1, 15);
    add("NFR", 1, 8);
    add("INV", 1, 15);
    add("F", 1, 27);
    add("AC", 1, 15);
    add("A", 1, 14);
    add("EG", 1, 9);
    ids
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Planning,
    Qualification,
}

struct Options {
    mode: Mode,
    candidate_sha: Option<String>,
    github_repo: Option<String>,
    file: String,
}

fn parse_args() -> Result<Options, String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut mode = Mode::Planning;
    let mut candidate_sha = None;
    let mut github_repo = None;
    let mut file = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--mode" => {
                i += 1;
                mode = match args.get(i).map(String::as_str) {
                    Some("planning") => Mode::Planning,
                    Some("qualification") => Mode::Qualification,
                    other => return Err(format!("invalid --mode: {other:?}")),
                };
            }
            "--candidate-sha" => {
                i += 1;
                candidate_sha = args.get(i).cloned();
                if candidate_sha.is_none() {
                    return Err("--candidate-sha requires a value".to_string());
                }
            }
            "--github-repo" => {
                i += 1;
                github_repo = args.get(i).cloned();
                if github_repo.is_none() {
                    return Err("--github-repo requires owner/repo".to_string());
                }
            }
            "--help" | "-h" => {
                println!(
                    "usage: tracecheck --mode planning|qualification [--candidate-sha SHA] [--github-repo owner/repo] <traceability-file>"
                );
                std::process::exit(0);
            }
            other if other.starts_with("--") => return Err(format!("unknown flag: {other}")),
            other => {
                if file.is_some() {
                    return Err(format!("multiple input files: {other}"));
                }
                file = Some(other.to_string());
            }
        }
        i += 1;
    }
    let file = file.ok_or("missing traceability file argument")?;
    if mode == Mode::Qualification && candidate_sha.is_none() {
        return Err("qualification mode requires --candidate-sha".to_string());
    }
    Ok(Options {
        mode,
        candidate_sha,
        github_repo,
        file,
    })
}

fn err(errs: &mut Vec<String>, ctx: &str, msg: impl Into<String>) {
    errs.push(format!("{ctx}: {}", msg.into()));
}

fn as_str<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

fn as_u64(v: Option<&Value>) -> Option<u64> {
    v.and_then(Value::as_u64)
}

fn check_evidence_item(item: &Value, ctx: &str, errs: &mut Vec<String>) {
    let Some(obj) = item.as_object() else {
        err(errs, ctx, "evidence item is not an object");
        return;
    };
    for key in obj.keys() {
        if !EVIDENCE_FIELDS.contains(&key.as_str())
            && !EVIDENCE_OPTIONAL_FIELDS.contains(&key.as_str())
        {
            err(
                errs,
                ctx,
                format!("evidence item has unexpected field: {key}"),
            );
        }
    }
    for key in EVIDENCE_FIELDS {
        match obj.get(*key) {
            None => err(errs, ctx, format!("evidence item missing field: {key}")),
            Some(Value::String(s)) if s.trim().is_empty() => {
                err(errs, ctx, format!("evidence item field {key} is empty"));
            }
            Some(Value::Array(a)) if key == &"artifacts" => {
                if a.is_empty() {
                    err(errs, ctx, "evidence item artifacts is empty");
                }
                for (i, art) in a.iter().enumerate() {
                    if !art.as_str().is_some_and(|s| !s.trim().is_empty()) {
                        err(
                            errs,
                            ctx,
                            format!("artifacts[{i}] is not a non-empty string"),
                        );
                    }
                }
            }
            Some(Value::Array(_)) => err(
                errs,
                ctx,
                format!("evidence item field {key} must be a string"),
            ),
            Some(_) => {}
        }
    }
}

fn validate_structure(doc: &Value) -> Vec<String> {
    let mut errs = Vec::new();
    let root = match doc.as_object() {
        Some(o) => o,
        None => return vec!["top level is not an object".to_string()],
    };
    for key in [
        "schema_version",
        "format",
        "canonical_design",
        "release",
        "work_units",
        "coverage",
        "validation",
    ] {
        if !root.contains_key(key) {
            err(
                &mut errs,
                "traceability",
                format!("missing top-level field: {key}"),
            );
        }
    }
    if as_u64(root.get("schema_version")) != Some(1) {
        err(&mut errs, "traceability", "schema_version must be 1");
    }

    let Some(work_units) = root.get("work_units").and_then(Value::as_object) else {
        err(&mut errs, "traceability", "work_units is not an object");
        return errs;
    };
    let Some(coverage) = root.get("coverage").and_then(Value::as_object) else {
        err(&mut errs, "traceability", "coverage is not an object");
        return errs;
    };

    // --- coverage key universe ---
    let universe = expected_id_universe();
    let coverage_keys: BTreeSet<String> = coverage.keys().cloned().collect();
    for id in universe.difference(&coverage_keys) {
        err(&mut errs, "coverage", format!("missing design ID: {id}"));
    }
    for id in coverage_keys.difference(&universe) {
        err(&mut errs, "coverage", format!("unknown design ID: {id}"));
    }

    // --- work unit structural checks ---
    let mut issue_owner: HashMap<u64, String> = HashMap::new();
    let mut unit_names = BTreeSet::new();
    for (name, unit) in work_units {
        let ctx = format!("work_units.{name}");
        unit_names.insert(name.clone());
        if unit.get("title").and_then(Value::as_str).is_none() {
            err(&mut errs, &ctx, "missing title");
        }
        if unit
            .get("implementation_status")
            .and_then(Value::as_str)
            .is_none()
        {
            err(&mut errs, &ctx, "missing implementation_status");
        }
        match unit.get("issue") {
            Some(Value::Null) | None => {}
            Some(v) => match as_u64(Some(v)) {
                Some(n) if n > 0 => {
                    if let Some(prev) = issue_owner.insert(n, name.clone()) {
                        err(
                            &mut errs,
                            &ctx,
                            format!("issue {n} already owned by work unit {prev}"),
                        );
                    }
                }
                _ => err(
                    &mut errs,
                    &ctx,
                    format!("issue must be a positive integer or null: {v}"),
                ),
            },
        }
        match unit.get("depends_on") {
            Some(Value::Array(items)) => {
                for (i, d) in items.iter().enumerate() {
                    match as_u64(Some(d)) {
                        Some(n) if n > 0 => {}
                        _ => err(
                            &mut errs,
                            &ctx,
                            format!("depends_on[{i}] must be a positive issue number"),
                        ),
                    }
                }
            }
            _ => err(
                &mut errs,
                &ctx,
                "depends_on must be an array of issue numbers",
            ),
        }
        if let Some(v) = unit.get("acceptance_depends_on") {
            match v {
                Value::Array(items) => {
                    for (i, d) in items.iter().enumerate() {
                        match as_u64(Some(d)) {
                            Some(n) if n > 0 => {}
                            _ => err(
                                &mut errs,
                                &ctx,
                                format!(
                                    "acceptance_depends_on[{i}] must be a positive issue number"
                                ),
                            ),
                        }
                    }
                }
                _ => err(
                    &mut errs,
                    &ctx,
                    "acceptance_depends_on must be an array of issue numbers",
                ),
            }
        }
        if let Some(Value::Array(items)) = unit.get("depends_on_work_units") {
            for (i, d) in items.iter().enumerate() {
                match d.as_str() {
                    Some(s) if unit_names.contains(s) || work_units.contains_key(s) => {}
                    _ => err(
                        &mut errs,
                        &ctx,
                        format!("depends_on_work_units[{i}] is not a known work unit"),
                    ),
                }
            }
        }
        if let Some(Value::Array(items)) = unit.get("design_ids") {
            for (i, d) in items.iter().enumerate() {
                match d.as_str() {
                    Some(s) if universe.contains(s) => {}
                    _ => err(
                        &mut errs,
                        &ctx,
                        format!("design_ids[{i}] is not a known design ID: {d}"),
                    ),
                }
            }
        }
    }

    // depends_on / acceptance_depends_on issue numbers must resolve to a work unit issue.
    for (name, unit) in work_units {
        let ctx = format!("work_units.{name}");
        for field in ["depends_on", "acceptance_depends_on"] {
            if let Some(Value::Array(items)) = unit.get(field) {
                for d in items {
                    if let Some(n) = as_u64(Some(d)) {
                        if !issue_owner.contains_key(&n) {
                            err(
                                &mut errs,
                                &ctx,
                                format!("{field} issue {n} has no owning work unit"),
                            );
                        }
                    }
                }
            }
        }
    }

    // --- dependency DAG (issue deps resolved to owner units + named deps) ---
    let mut graph: HashMap<String, Vec<String>> = HashMap::new();
    for (name, unit) in work_units {
        let mut deps = Vec::new();
        for field in ["depends_on", "acceptance_depends_on"] {
            if let Some(Value::Array(items)) = unit.get(field) {
                for d in items {
                    if let Some(n) = as_u64(Some(d)) {
                        if let Some(owner) = issue_owner.get(&n) {
                            if owner != name {
                                deps.push(owner.clone());
                            }
                        }
                    }
                }
            }
        }
        if let Some(Value::Array(items)) = unit.get("depends_on_work_units") {
            for d in items {
                if let Some(s) = d.as_str() {
                    if s != name {
                        deps.push(s.to_string());
                    }
                }
            }
        }
        graph.insert(name.clone(), deps);
    }
    // iterative DFS cycle detection
    #[derive(PartialEq)]
    enum Mark {
        Temp,
        Done,
    }
    let mut marks: HashMap<String, Mark> = HashMap::new();
    fn visit(
        node: &str,
        graph: &HashMap<String, Vec<String>>,
        marks: &mut HashMap<String, Mark>,
        errs: &mut Vec<String>,
    ) {
        match marks.get(node) {
            Some(Mark::Done) => return,
            Some(Mark::Temp) => {
                err(
                    errs,
                    "dependency graph",
                    format!("cycle detected at work unit {node}"),
                );
                return;
            }
            None => {}
        }
        marks.insert(node.to_string(), Mark::Temp);
        if let Some(deps) = graph.get(node) {
            for dep in deps {
                visit(dep, graph, marks, errs);
            }
        }
        marks.insert(node.to_string(), Mark::Done);
    }
    let nodes: Vec<String> = graph.keys().cloned().collect();
    for n in nodes {
        visit(&n, &graph, &mut marks, &mut errs);
    }

    // --- coverage entries ---
    for (id, entry) in coverage {
        let ctx = format!("coverage.{id}");
        let Some(eobj) = entry.as_object() else {
            err(&mut errs, &ctx, "entry is not an object");
            continue;
        };
        for key in [
            "work_units",
            "issues",
            "test_ids",
            "status",
            "evidence_refs",
        ] {
            if !eobj.contains_key(key) {
                err(&mut errs, &ctx, format!("missing field: {key}"));
            }
        }
        let status = as_str(entry, "status").unwrap_or("");
        if !VALID_STATUSES.contains(&status) {
            err(&mut errs, &ctx, format!("invalid status: {status:?}"));
        }
        // work_units must exist and cover this design id both ways
        let mut entry_issues = BTreeSet::new();
        match entry.get("work_units") {
            Some(Value::Array(items)) => {
                if items.is_empty() {
                    err(&mut errs, &ctx, "work_units is empty (unassigned)");
                }
                for item in items {
                    match item.as_str() {
                        Some(w) if work_units.contains_key(w) => {
                            let owns = work_units[w]
                                .get("design_ids")
                                .and_then(Value::as_array)
                                .is_some_and(|ids| {
                                    ids.iter().any(|d| d.as_str() == Some(id.as_str()))
                                });
                            if !owns {
                                err(
                                    &mut errs,
                                    &ctx,
                                    format!("work unit {w} does not list {id} in design_ids"),
                                );
                            }
                            if let Some(issue) = as_u64(work_units[w].get("issue")) {
                                entry_issues.insert(issue);
                            }
                        }
                        _ => err(&mut errs, &ctx, format!("unknown work unit: {item}")),
                    }
                }
            }
            _ => err(&mut errs, &ctx, "work_units must be an array"),
        }
        // issues consistency: declared issues == issues of listed work units
        match entry.get("issues") {
            Some(Value::Array(items)) => {
                let declared: BTreeSet<u64> =
                    items.iter().filter_map(|i| as_u64(Some(i))).collect();
                if declared != entry_issues {
                    err(
                        &mut errs,
                        &ctx,
                        format!(
                            "issues {declared:?} do not match work unit issues {entry_issues:?}"
                        ),
                    );
                }
                for i in items {
                    if as_u64(Some(i)).is_none() {
                        err(
                            &mut errs,
                            &ctx,
                            format!("issue must be a positive integer: {i}"),
                        );
                    }
                }
            }
            _ => err(&mut errs, &ctx, "issues must be an array"),
        }
        // test_ids must reference existing coverage keys
        if let Some(Value::Array(items)) = entry.get("test_ids") {
            for t in items {
                match t.as_str() {
                    Some(s) if coverage.contains_key(s) => {}
                    _ => err(&mut errs, &ctx, format!("test_id reference missing: {t}")),
                }
            }
        }
        // evidence_refs: array of non-empty strings
        match entry.get("evidence_refs") {
            Some(Value::Array(items)) => {
                for (i, r) in items.iter().enumerate() {
                    if !r.as_str().is_some_and(|s| !s.trim().is_empty()) {
                        err(
                            &mut errs,
                            &ctx,
                            format!("evidence_refs[{i}] is not a non-empty string"),
                        );
                    }
                }
            }
            _ => err(&mut errs, &ctx, "evidence_refs must be an array"),
        }
        // optional structured evidence
        if let Some(ev) = entry.get("evidence") {
            match ev.as_array() {
                Some(items) => {
                    for (i, item) in items.iter().enumerate() {
                        check_evidence_item(item, &format!("{ctx}.evidence[{i}]"), &mut errs);
                    }
                }
                None => err(&mut errs, &ctx, "evidence must be an array"),
            }
        }
    }
    errs
}

fn has_pass_evidence(entry: &Value) -> bool {
    let refs_ok = entry
        .get("evidence_refs")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    let ev_ok = entry
        .get("evidence")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());
    refs_ok || ev_ok
}

fn validate_mode(doc: &Value, opts: &Options) -> Vec<String> {
    let mut errs = Vec::new();
    let Some(coverage) = doc.get("coverage").and_then(Value::as_object) else {
        return vec!["coverage missing; mode checks cannot run".to_string()];
    };
    match opts.mode {
        Mode::Planning => {
            // NOT RUN / FAIL / BLOCKED are explicit states; only baseless PASS is rejected.
            for (id, entry) in coverage {
                if as_str(entry, "status") == Some("PASS") && !has_pass_evidence(entry) {
                    err(
                        &mut errs,
                        &format!("coverage.{id}"),
                        "PASS without evidence_refs/evidence",
                    );
                }
            }
        }
        Mode::Qualification => {
            let sha = opts.candidate_sha.as_deref().unwrap_or("");
            for (id, entry) in coverage {
                let ctx = format!("coverage.{id}");
                match as_str(entry, "status") {
                    Some("PASS") => {}
                    Some(other) => err(&mut errs, &ctx, format!("status {other} is not PASS")),
                    None => err(&mut errs, &ctx, "missing status"),
                }
                let evidence = entry.get("evidence").and_then(Value::as_array);
                match evidence {
                    Some(items) if !items.is_empty() => {
                        for (i, item) in items.iter().enumerate() {
                            let ictx = format!("{ctx}.evidence[{i}]");
                            let item_sha = item.get("sha").and_then(Value::as_str).unwrap_or("");
                            if item_sha != sha {
                                err(
                                    &mut errs,
                                    &ictx,
                                    format!(
                                        "evidence sha {item_sha:?} does not match candidate {sha:?}"
                                    ),
                                );
                            }
                        }
                    }
                    _ => err(
                        &mut errs,
                        &ctx,
                        "PASS requires non-empty structured evidence",
                    ),
                }
            }
        }
    }
    errs
}

fn check_github_issues(doc: &Value, repo: &str) -> Vec<String> {
    let mut errs = Vec::new();
    let Some(work_units) = doc.get("work_units").and_then(Value::as_object) else {
        return vec!["work_units missing".to_string()];
    };
    for (name, unit) in work_units {
        let Some(n) = as_u64(unit.get("issue")) else {
            continue;
        };
        let out = Command::new("gh")
            .args([
                "api",
                &format!("repos/{repo}/issues/{n}"),
                "--jq",
                ".number",
            ])
            .output();
        match out {
            Ok(o) if o.status.success() => {}
            Ok(o) => err(
                &mut errs,
                &format!("work_units.{name}"),
                format!(
                    "issue {n} not readable on {repo}: {}",
                    String::from_utf8_lossy(&o.stderr).trim()
                ),
            ),
            Err(e) => err(
                &mut errs,
                &format!("work_units.{name}"),
                format!("gh api failed: {e}"),
            ),
        }
    }
    errs
}

fn main() -> ExitCode {
    let opts = match parse_args() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("tracecheck: {e}");
            return ExitCode::from(2);
        }
    };
    let text = match fs::read_to_string(&opts.file) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("tracecheck: cannot read {}: {e}", opts.file);
            return ExitCode::from(2);
        }
    };
    let doc: Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("tracecheck: {} is not valid JSON: {e}", opts.file);
            return ExitCode::from(2);
        }
    };

    let mut errs = validate_structure(&doc);
    errs.extend(validate_mode(&doc, &opts));
    if let Some(repo) = &opts.github_repo {
        errs.extend(check_github_issues(&doc, repo));
    }

    if errs.is_empty() {
        let mode = match opts.mode {
            Mode::Planning => "planning",
            Mode::Qualification => "qualification",
        };
        println!("tracecheck: {mode} OK — {}", opts.file);
        ExitCode::SUCCESS
    } else {
        for e in &errs {
            eprintln!("FAIL {e}");
        }
        eprintln!("tracecheck: {} error(s)", errs.len());
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn real_doc() -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("docs/delivery/traceability.yaml");
        let text = fs::read_to_string(path).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    fn planning_opts() -> Options {
        Options {
            mode: Mode::Planning,
            candidate_sha: None,
            github_repo: None,
            file: String::new(),
        }
    }

    #[test]
    fn real_traceability_passes_planning() {
        let doc = real_doc();
        let errs = validate_structure(&doc);
        assert!(errs.is_empty(), "structure errors: {errs:?}");
        let errs = validate_mode(&doc, &planning_opts());
        assert!(errs.is_empty(), "planning errors: {errs:?}");
    }

    #[test]
    fn missing_coverage_id_fails() {
        let mut doc = real_doc();
        doc["coverage"].as_object_mut().unwrap().remove("FR-01");
        let errs = validate_structure(&doc);
        assert!(errs.iter().any(|e| e.contains("missing design ID: FR-01")));
    }

    #[test]
    fn unknown_coverage_id_fails() {
        let mut doc = real_doc();
        doc["coverage"]["XX-99"] = serde_json::json!({
            "work_units": ["M0-01"], "issues": [], "test_ids": [],
            "status": "NOT RUN", "evidence_refs": []
        });
        let errs = validate_structure(&doc);
        assert!(errs.iter().any(|e| e.contains("unknown design ID: XX-99")));
    }

    #[test]
    fn dependency_cycle_fails() {
        let mut doc = real_doc();
        let wu = doc["work_units"].as_object_mut().unwrap();
        wu["M0-02a"]["depends_on_work_units"] = serde_json::json!(["M0-02b"]);
        wu["M0-02b"]["depends_on_work_units"] = serde_json::json!(["M0-02a"]);
        let errs = validate_structure(&doc);
        assert!(errs.iter().any(|e| e.contains("cycle")), "errs: {errs:?}");
    }

    #[test]
    fn baseless_pass_fails_in_planning() {
        let mut doc = real_doc();
        doc["coverage"]["FR-01"]["status"] = serde_json::json!("PASS");
        let errs = validate_mode(&doc, &planning_opts());
        assert!(errs.iter().any(|e| e.contains("PASS without evidence")));
    }

    #[test]
    fn qualification_rejects_not_run() {
        let doc = real_doc();
        let opts = Options {
            mode: Mode::Qualification,
            candidate_sha: Some("deadbeef".to_string()),
            github_repo: None,
            file: String::new(),
        };
        let errs = validate_mode(&doc, &opts);
        assert!(!errs.is_empty());
        assert!(errs.iter().any(|e| e.contains("is not PASS")));
    }

    #[test]
    fn qualification_rejects_stale_sha() {
        let mut doc = real_doc();
        for entry in doc["coverage"].as_object_mut().unwrap().values_mut() {
            entry["status"] = serde_json::json!("PASS");
            entry["evidence"] = serde_json::json!([{
                "ref": "log",
                "sha": "oldsha",
                "environment": "env",
                "procedure": "proc",
                "expected": "exp",
                "actual": "act",
                "artifacts": ["a.log"]
            }]);
        }
        let opts = Options {
            mode: Mode::Qualification,
            candidate_sha: Some("candidatesha".to_string()),
            github_repo: None,
            file: String::new(),
        };
        let errs = validate_mode(&doc, &opts);
        assert!(
            errs.iter().any(|e| e.contains("does not match candidate")),
            "errs: {:?}",
            &errs[..3]
        );
    }

    #[test]
    fn duplicate_issue_fails() {
        let mut doc = real_doc();
        let wu = doc["work_units"].as_object_mut().unwrap();
        wu["M0-02b"]["issue"] = serde_json::json!(3);
        let errs = validate_structure(&doc);
        assert!(
            errs.iter().any(|e| e.contains("already owned")),
            "errs: {errs:?}"
        );
    }

    #[test]
    fn work_unit_missing_design_id_fails() {
        let mut doc = real_doc();
        let wu = doc["work_units"].as_object_mut().unwrap();
        wu["M0-02a"]["design_ids"] = serde_json::json!(["FR-99"]);
        let errs = validate_structure(&doc);
        assert!(
            errs.iter()
                .any(|e| e.contains("design_ids[0] is not a known design ID"))
        );
    }
}
