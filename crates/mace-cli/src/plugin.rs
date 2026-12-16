//! `mace plugin` — harness-native plugin packaging and lifecycle (ADR-0008).
//!
//! `pack` materializes the embedded plugin bundles; `install`/`remove` drive
//! each harness's own plugin commands where available and fall back to
//! managed-directory copies. Only mace-managed files are ever removed.

use clap::Subcommand;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::Duration;

#[derive(Subcommand)]
pub enum PluginCmd {
    /// Generate plugin bundles for one or all harnesses.
    Pack {
        /// Harness: claude-code, codex, opencode, devin, or all.
        #[arg(long, default_value = "all")]
        harness: String,
        /// Output directory.
        #[arg(long)]
        out: PathBuf,
    },
    /// Install the plugin into a harness via its native mechanism.
    Install {
        /// Harness: claude-code, codex, opencode, or devin.
        #[arg(long)]
        harness: String,
        /// Bundle source dir (default: packed to the mace plugin cache).
        #[arg(long)]
        source: Option<PathBuf>,
    },
    /// List installed mace plugins per harness.
    List {
        /// Harness filter (default: all).
        #[arg(long)]
        harness: Option<String>,
    },
    /// Remove the mace plugin from a harness.
    Remove {
        /// Harness: claude-code, codex, opencode, or devin.
        #[arg(long)]
        harness: String,
    },
    /// Verify plugin installation state per harness.
    Doctor {
        /// Harness filter (default: all).
        #[arg(long)]
        harness: Option<String>,
    },
}

const BUNDLE: &[(&str, &str)] = &[
    (
        ".claude-plugin/marketplace.json",
        include_str!("../assets/bundle/marketplace.json"),
    ),
    (
        "mace-claude/.claude-plugin/plugin.json",
        include_str!("../assets/bundle/claude/plugin.json"),
    ),
    (
        "mace-claude/hooks/hooks.json",
        include_str!("../assets/bundle/claude/hooks.json"),
    ),
    (
        "mace-claude/commands/goal.md",
        include_str!("../assets/bundle/claude/goal-command.md"),
    ),
    (
        "mace-claude/skills/mace-goal/SKILL.md",
        include_str!("../assets/bundle/mace-goal-skill.md"),
    ),
    (
        "mace-claude/.mcp.json",
        include_str!("../assets/bundle/claude/.mcp.json"),
    ),
    (
        "mace-codex/.codex-plugin/plugin.json",
        include_str!("../assets/bundle/codex/plugin.json"),
    ),
    (
        "mace-codex/hooks/hooks.json",
        include_str!("../assets/bundle/codex/hooks.json"),
    ),
    (
        "mace-codex/skills/mace-goal/SKILL.md",
        include_str!("../assets/bundle/mace-goal-skill.md"),
    ),
];

const OPENCODE_PLUGIN: &str = include_str!("../assets/opencode.ts");
const OPENCODE_GOAL_COMMAND: &str = include_str!("../assets/bundle/opencode-goal-command.md");

/// Devin plugin bundle: the packed directory IS the plugin root
/// (`.devin-plugin/plugin.json` + `hooks.json` + `skills/`).
const DEVIN_BUNDLE: &[(&str, &str)] = &[
    (
        ".devin-plugin/plugin.json",
        include_str!("../assets/bundle/devin/plugin.json"),
    ),
    (
        "hooks.json",
        include_str!("../assets/bundle/devin/hooks.json"),
    ),
    (
        "skills/mace-goal/SKILL.md",
        include_str!("../assets/bundle/mace-goal-skill.md"),
    ),
];
const OPENCODE_BIN_LINE: &str = "const MACE_BIN_DEFAULT = \"\" // MACE_BIN_DEFAULT";

/// Render the opencode plugin with the installing binary pinned as its default
/// Mace path. Only the first occurrence (the real declaration) is replaced;
/// the template also references the identifier elsewhere.
fn render_opencode_plugin(exe: &str) -> String {
    if exe.is_empty() {
        return OPENCODE_PLUGIN.to_string();
    }
    let pinned = format!(
        "const MACE_BIN_DEFAULT = {} // MACE_BIN_DEFAULT",
        serde_json::to_string(exe).expect("path is valid UTF-8")
    );
    OPENCODE_PLUGIN.replacen(OPENCODE_BIN_LINE, &pinned, 1)
}

/// Reduce an installed plugin to the template form so `doctor` can tell a
/// stale plugin from one that differs only by the pinned binary path.
fn normalize_opencode_plugin(contents: &str) -> String {
    contents
        .lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("const MACE_BIN_DEFAULT =")
                && line.contains("// MACE_BIN_DEFAULT")
            {
                OPENCODE_BIN_LINE
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn cli_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn bundle_file(rel: &str) -> Option<&'static str> {
    BUNDLE
        .iter()
        .chain(DEVIN_BUNDLE.iter())
        .find(|(path, _)| *path == rel)
        .map(|(_, content)| *content)
}

fn bundle_version(rel: &str) -> Option<String> {
    let json: Value = serde_json::from_str(bundle_file(rel)?).ok()?;
    json.get("version")?.as_str().map(str::to_string)
}

fn skew_note(plugin_version: Option<&str>) -> String {
    match plugin_version {
        Some(v) if v != cli_version() => {
            format!(
                " (version skew: plugin bundle v{v} vs CLI v{})",
                cli_version()
            )
        }
        _ => String::new(),
    }
}

fn harnesses(filter: Option<&str>) -> Vec<&'static str> {
    match filter {
        Some("claude-code") => vec!["claude-code"],
        Some("codex") => vec!["codex"],
        Some("opencode") => vec!["opencode"],
        Some("devin") => vec!["devin"],
        Some("all") | None => vec!["claude-code", "codex", "opencode", "devin"],
        Some(other) => {
            eprintln!("error: unknown harness '{other}' (claude-code|codex|opencode|devin|all)");
            std::process::exit(2);
        }
    }
}

fn write_bundle(out: &Path) -> std::io::Result<()> {
    for (rel, content) in BUNDLE {
        let path = out.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, content)?;
    }
    Ok(())
}

fn write_devin_bundle(out: &Path) -> std::io::Result<()> {
    for (rel, content) in DEVIN_BUNDLE {
        let path = out.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, content)?;
    }
    Ok(())
}

fn dirs_home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn plugin_cache_dir() -> PathBuf {
    plugin_cache_dir_for(&dirs_home())
}

fn plugin_cache_dir_for(home: &Path) -> PathBuf {
    home.join(".local")
        .join("share")
        .join("mace")
        .join("plugin-bundle")
}

fn opencode_plugin_path() -> PathBuf {
    dirs_home()
        .join(".config")
        .join("opencode")
        .join("plugins")
        .join("mace.ts")
}

fn opencode_goal_command_path() -> PathBuf {
    dirs_home()
        .join(".config")
        .join("opencode")
        .join("commands")
        .join("mace-goal.md")
}

const RUN_TOOL_TIMEOUT: Duration = Duration::from_secs(10);

fn run_tool(cmd: &str, args: &[&str]) -> Result<String, String> {
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{cmd}: {e}"))?;
    let deadline = std::time::Instant::now() + RUN_TOOL_TIMEOUT;
    let out = loop {
        match child.try_wait() {
            Ok(Some(_)) => break child.wait_with_output(),
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{cmd} {}: timed out after {}s",
                    args.join(" "),
                    RUN_TOOL_TIMEOUT.as_secs()
                ));
            }
            Err(e) => return Err(format!("{cmd}: {e}")),
        }
    }
    .map_err(|e| format!("{cmd}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        Err(format!(
            "{cmd} {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

fn which(name: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    let names: Vec<String> = if cfg!(windows) {
        vec![
            name.to_string(),
            format!("{name}.cmd"),
            format!("{name}.exe"),
        ]
    } else {
        vec![name.to_string()]
    };
    std::env::split_paths(&path_var).any(|dir| names.iter().any(|n| dir.join(n).is_file()))
}

/// Codex plugin hook trust binds approvals to a fingerprint of the whole
/// plugin bundle (#434): any content change invalidates `trusted_content_hash`
/// and hooks fail in non-interactive `codex exec`. This mirrors codex's
/// `plugin_content_hash` (codex-rs/hooks/src/engine/plugin_fingerprint.rs)
/// so `doctor` can detect the drift. Returns `sha256:<hex>`.
fn codex_plugin_content_hash(root: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;

    fn excluded(path: &Path) -> bool {
        path.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            matches!(n, "__pycache__" | ".venv") || n.ends_with(".pyc") || n.ends_with(".egg-info")
        })
    }

    let mut hash = Sha256::new();
    hash.update(b"codex-plugin-bundle-v1");
    let mut pending = vec![root.to_path_buf()];
    while let Some(path) = pending.pop() {
        let rel = path.strip_prefix(root).ok()?;
        if excluded(rel) {
            continue;
        }
        let name = rel.as_os_str().as_encoded_bytes();
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name);
        let meta = std::fs::symlink_metadata(&path).ok()?;
        let ft = meta.file_type();
        if ft.is_dir() {
            hash.update(b"directory");
            let mut entries: Vec<PathBuf> = std::fs::read_dir(&path)
                .ok()?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .collect();
            entries.sort();
            pending.extend(entries.into_iter().rev());
        } else if ft.is_file() {
            hash.update(b"file");
            let len = meta.len();
            hash.update(len.to_le_bytes());
            let mut file = std::fs::File::open(&path).ok()?;
            let mut buf = Vec::new();
            file.by_ref().take(len + 1).read_to_end(&mut buf).ok()?;
            if buf.len() as u64 != len {
                return None;
            }
            hash.update(&buf);
        } else {
            return None;
        }
    }
    Some(format!("sha256:{:x}", hash.finalize()))
}

/// `trusted_content_hash` values recorded in `~/.codex/config.toml` for
/// `mace-codex@mace` plugin hooks (#434).
fn codex_trusted_content_hashes(cfg: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(cfg) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut in_mace_section = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_mace_section = t.contains("mace-codex@mace");
            continue;
        }
        if in_mace_section && t.starts_with("trusted_content_hash") {
            if let Some(v) = t.split('"').nth(1) {
                out.push(v.to_string());
            }
        }
    }
    out
}

/// Whether any installed `mace-codex` plugin version still matches a
/// recorded hook-trust content hash. `None` when there is nothing to
/// compare (no cache dir or no trust entries yet).
fn codex_hook_trust_stale(cache_root: &Path, cfg: &Path) -> Option<bool> {
    let trusted = codex_trusted_content_hashes(cfg);
    if trusted.is_empty() {
        return None;
    }
    let mut installed = Vec::new();
    if let Ok(rd) = std::fs::read_dir(cache_root) {
        for e in rd.flatten() {
            if let Some(h) = codex_plugin_content_hash(&e.path()) {
                installed.push(h);
            }
        }
    }
    if installed.is_empty() {
        return None;
    }
    Some(!installed.iter().any(|h| trusted.contains(h)))
}

fn pack_one(h: &str, out: &Path) -> Result<(), String> {
    match h {
        // One marketplace bundle serves claude-code and codex (codex reads
        // the .claude-plugin/marketplace.json compatibility path).
        "claude-code" | "codex" => write_bundle(out).map_err(|e| e.to_string()),
        "opencode" => {
            let dir = out.join("mace");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            std::fs::write(dir.join("mace.ts"), OPENCODE_PLUGIN).map_err(|e| e.to_string())
        }
        // The output dir itself is the Devin plugin root.
        "devin" => write_devin_bundle(out).map_err(|e| e.to_string()),
        _ => Err(format!("unsupported harness '{h}'")),
    }
}

pub fn run(cmd: PluginCmd, json_out: bool) -> ExitCode {
    match cmd {
        PluginCmd::Pack { harness, out } => {
            let hs = harnesses(Some(&harness));
            if let Err(e) = std::fs::create_dir_all(&out) {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
            for h in &hs {
                if let Err(e) = pack_one(h, &out.join(h)) {
                    eprintln!("error: pack {h}: {e}");
                    return ExitCode::FAILURE;
                }
            }
            let v = serde_json::json!({"packed": hs, "out": out});
            if json_out {
                println!("{}", serde_json::to_string_pretty(&v).unwrap());
            } else {
                println!("packed {} plugin(s) to {}", hs.len(), out.display());
            }
            ExitCode::SUCCESS
        }
        PluginCmd::Install { harness, source } => install(&harness, source, json_out),
        PluginCmd::List { harness } => list(harness.as_deref(), json_out),
        PluginCmd::Remove { harness } => remove(&harness),
        PluginCmd::Doctor { harness } => doctor(harness.as_deref(), json_out),
    }
}

fn ensure_bundle(source: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(s) = source {
        return Ok(s);
    }
    let cache = plugin_cache_dir();
    write_bundle(&cache).map_err(|e| e.to_string())?;
    Ok(cache)
}

fn devin_bundle_dir() -> PathBuf {
    plugin_cache_dir().join("devin")
}

fn ensure_devin_bundle(source: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(s) = source {
        return Ok(s);
    }
    let dir = devin_bundle_dir();
    write_devin_bundle(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn marketplace_add(dir: &str, tool: &str) {
    match run_tool(tool, &["plugin", "marketplace", "add", dir]) {
        Ok(o) => eprintln!("marketplace add: {}", o.trim()),
        Err(e) => {
            if !e.contains("already") && !e.contains("exists") {
                eprintln!("warn: marketplace add: {e}");
            }
        }
    }
}

fn install(harness: &str, source: Option<PathBuf>, json_out: bool) -> ExitCode {
    match harness {
        "claude-code" => {
            if !which("claude") {
                eprintln!("error: claude CLI not found on PATH");
                return ExitCode::FAILURE;
            }
            let bundle = match ensure_bundle(source) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let dir = bundle.to_string_lossy().to_string();
            marketplace_add(&dir, "claude");
            match run_tool("claude", &["plugin", "install", "mace@mace", "-y"]) {
                Ok(o) => {
                    if json_out {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(
                                &serde_json::json!({"installed": "claude-code/mace", "output": o})
                            )
                            .unwrap()
                        );
                    } else {
                        println!("installed mace@mace for claude-code");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: claude plugin install: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "codex" => {
            if !which("codex") {
                eprintln!("error: codex CLI not found on PATH");
                return ExitCode::FAILURE;
            }
            let bundle = match ensure_bundle(source) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let dir = bundle.to_string_lossy().to_string();
            marketplace_add(&dir, "codex");
            match run_tool("codex", &["plugin", "add", "mace-codex@mace", "--json"]) {
                Ok(o) => {
                    if json_out {
                        println!("{}", o.trim());
                    } else {
                        println!("installed mace-codex@mace for codex");
                        println!(
                            "note: codex hook trust binds to plugin contents — \
                             after future mace plugin updates, re-approve hooks \
                             in the codex TUI or they fail under `codex exec` (#434)"
                        );
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: codex plugin add: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        "opencode" => {
            let target = opencode_plugin_path();
            if let Some(parent) = target.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    eprintln!("error: cannot create {}: {e}", parent.display());
                    return ExitCode::FAILURE;
                }
            }
            // Pin the installing binary as the plugin's default Mace path.
            // The harness server may have a different PATH than the shell
            // that ran `plugin install`, and a stale path is still overridden
            // by MACE_BIN at runtime.
            let exe = std::env::current_exe()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let plugin = render_opencode_plugin(&exe);
            if let Err(e) = std::fs::write(&target, plugin) {
                eprintln!("error: write {}: {e}", target.display());
                return ExitCode::FAILURE;
            }
            // Slash-command entry (#412): opencode discovers user commands
            // from ~/.config/opencode/commands/*.md.
            let cmd_path = opencode_goal_command_path();
            if let Some(parent) = cmd_path.parent() {
                if let Err(e) = std::fs::create_dir_all(parent) {
                    eprintln!("error: cannot create {}: {e}", parent.display());
                    return ExitCode::FAILURE;
                }
            }
            if let Err(e) = std::fs::write(&cmd_path, OPENCODE_GOAL_COMMAND) {
                eprintln!("error: write {}: {e}", cmd_path.display());
                return ExitCode::FAILURE;
            }
            if json_out {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &serde_json::json!({"installed": "opencode/mace", "path": target, "command": cmd_path})
                    )
                    .unwrap()
                );
            } else {
                println!(
                    "installed opencode plugin at {} and /mace-goal command at {}",
                    target.display(),
                    cmd_path.display()
                );
            }
            ExitCode::SUCCESS
        }
        "devin" => {
            if !which("devin") {
                eprintln!("error: devin CLI not found on PATH");
                return ExitCode::FAILURE;
            }
            let dir = match ensure_devin_bundle(source) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            // --local keeps the install machine-scoped: the bundle is a local
            // path, so recording it in the personal (cloud-synced) manifest
            // would not be fetchable by cloud sessions anyway, and the mace
            // authority is local to this machine.
            match run_tool(
                "devin",
                &[
                    "plugins",
                    "install",
                    "--local",
                    &dir.to_string_lossy(),
                    "-y",
                ],
            ) {
                Ok(o) => {
                    if json_out {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(
                                &serde_json::json!({"installed": "devin/mace", "output": o})
                            )
                            .unwrap()
                        );
                    } else {
                        println!("installed mace plugin for devin (--local)");
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: devin plugins install: {e}");
                    ExitCode::FAILURE
                }
            }
        }
        other => {
            eprintln!(
                "error: unsupported harness '{other}' for install (claude-code|codex|opencode|devin)"
            );
            ExitCode::FAILURE
        }
    }
}

fn list(harness: Option<&str>, json_out: bool) -> ExitCode {
    let mut report = serde_json::Map::new();
    for h in harnesses(harness) {
        let entry = match h {
            "claude-code" => {
                if which("claude") {
                    run_tool("claude", &["plugin", "list"])
                        .map(|o| {
                            o.lines()
                                .filter(|l| l.contains("mace"))
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .unwrap_or_else(|e| format!("error: {e}"))
                } else {
                    "claude CLI not found".into()
                }
            }
            "codex" => {
                if which("codex") {
                    // Same rationale as doctor: `plugin list` is too slow;
                    // report the config/cache state instead.
                    let declared =
                        std::fs::read_to_string(dirs_home().join(".codex").join("config.toml"))
                            .map(|c| c.contains("mace-codex@mace"))
                            .unwrap_or(false);
                    let cached = dirs_home()
                        .join(".codex")
                        .join("plugins")
                        .join("cache")
                        .join("mace")
                        .join("mace-codex")
                        .is_dir();
                    match (declared, cached) {
                        (true, true) => "installed (mace-codex@mace)".into(),
                        (true, false) => "declared in config.toml, cache missing".into(),
                        (false, true) => "cache present, not declared in config.toml".into(),
                        (false, false) => "not installed".into(),
                    }
                } else {
                    "codex CLI not found".into()
                }
            }
            "opencode" => {
                let p = opencode_plugin_path();
                if p.exists() {
                    format!("installed: {}", p.display())
                } else {
                    "not installed".into()
                }
            }
            "devin" => {
                if which("devin") {
                    run_tool("devin", &["plugins", "list"])
                        .map(|o| {
                            o.lines()
                                .filter(|l| l.contains("mace"))
                                .collect::<Vec<_>>()
                                .join("\n")
                        })
                        .unwrap_or_else(|e| format!("error: {e}"))
                } else {
                    "devin CLI not found".into()
                }
            }
            _ => unreachable!(),
        };
        report.insert(h.to_string(), Value::String(entry));
    }
    let v = Value::Object(report);
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else {
        for (h, e) in v.as_object().unwrap() {
            println!("{h}: {e}");
        }
    }
    ExitCode::SUCCESS
}

fn remove(harness: &str) -> ExitCode {
    match harness {
        "claude-code" => {
            if !which("claude") {
                eprintln!("error: claude CLI not found");
                return ExitCode::FAILURE;
            }
            match run_tool("claude", &["plugin", "uninstall", "mace@mace", "-y"]) {
                Ok(_) => println!("uninstalled mace@mace (claude-code)"),
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        "codex" => {
            if !which("codex") {
                eprintln!("error: codex CLI not found");
                return ExitCode::FAILURE;
            }
            match run_tool("codex", &["plugin", "remove", "mace-codex@mace"]) {
                Ok(_) => println!("uninstalled mace-codex@mace (codex)"),
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        "opencode" => {
            let p = opencode_plugin_path();
            if p.exists() {
                if let Err(e) = std::fs::remove_file(&p) {
                    eprintln!("error: remove {}: {e}", p.display());
                    return ExitCode::FAILURE;
                }
                println!("removed {}", p.display());
            } else {
                println!("plugin not installed");
            }
            let cmd = opencode_goal_command_path();
            if cmd.exists() {
                if let Err(e) = std::fs::remove_file(&cmd) {
                    eprintln!("error: remove {}: {e}", cmd.display());
                    return ExitCode::FAILURE;
                }
                println!("removed {}", cmd.display());
            }
        }
        "devin" => {
            if !which("devin") {
                eprintln!("error: devin CLI not found");
                return ExitCode::FAILURE;
            }
            match run_tool("devin", &["plugins", "remove", "mace", "--local", "-y"]) {
                Ok(_) => println!("uninstalled mace plugin (devin, local)"),
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            }
        }
        other => {
            eprintln!("error: unsupported harness '{other}'");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

fn doctor(harness: Option<&str>, json_out: bool) -> ExitCode {
    let mut checks = Vec::new();
    let mut skewed = false;
    for h in harnesses(harness) {
        let plugin_version = match h {
            "claude-code" => bundle_version("mace-claude/.claude-plugin/plugin.json"),
            "codex" => bundle_version("mace-codex/.codex-plugin/plugin.json"),
            "devin" => bundle_version(".devin-plugin/plugin.json"),
            _ => None,
        };
        let note = skew_note(plugin_version.as_deref());
        skewed |= plugin_version
            .as_deref()
            .is_some_and(|v| v != cli_version());
        let (cli_present, detail) = match h {
            "claude-code" => {
                let cli = which("claude");
                let probe = run_tool("claude", &["plugin", "list"]);
                let installed = cli && probe.as_ref().map(|o| o.contains("mace")).unwrap_or(false);
                let state = match (cli, installed) {
                    (true, true) => "plugin installed".to_string(),
                    (true, false) => match &probe {
                        Err(e) => format!("cli present, plugin probe failed: {e}"),
                        _ => "cli present, plugin not detected".to_string(),
                    },
                    (false, _) => "cli not found".to_string(),
                };
                (cli, format!("{state}{note}"))
            }
            "codex" => {
                // `codex plugin list` takes minutes (remote catalog fetch),
                // far beyond the hook/tool budget. The installed state is
                // authoritative in ~/.codex/config.toml ([plugins."mace-codex@mace"])
                // and the plugin cache dir; probe those instead.
                let cli = which("codex");
                let cfg = dirs_home().join(".codex").join("config.toml");
                let declared = std::fs::read_to_string(&cfg)
                    .map(|c| c.contains("mace-codex@mace"))
                    .unwrap_or(false);
                let cache_root = dirs_home()
                    .join(".codex")
                    .join("plugins")
                    .join("cache")
                    .join("mace")
                    .join("mace-codex");
                let cached = cache_root.is_dir();
                let installed = cli && declared && cached;
                // Codex binds hook trust to plugin contents (#434): after a
                // bundle update the recorded trusted_content_hash no longer
                // matches and hooks fail in non-interactive `codex exec`.
                let trust_note = if installed
                    && codex_hook_trust_stale(&cache_root, &cfg) == Some(true)
                {
                    "; hook trust stale — re-approve in codex TUI or hooks fail under codex exec"
                } else {
                    ""
                };
                let state = match (cli, installed) {
                    (true, true) => format!("plugin installed{trust_note}"),
                    (true, false) if declared || cached => {
                        "cli present, plugin partially installed (config/cache mismatch)"
                            .to_string()
                    }
                    (true, false) => "cli present, plugin not detected".to_string(),
                    (false, _) => "cli not found".to_string(),
                };
                (cli, format!("{state}{note}"))
            }
            "opencode" => {
                let p = opencode_plugin_path();
                let (state, stale) = match std::fs::read_to_string(&p) {
                    Ok(installed)
                        if normalize_opencode_plugin(&installed)
                            == normalize_opencode_plugin(OPENCODE_PLUGIN) =>
                    {
                        (format!("installed: {}", p.display()), false)
                    }
                    Ok(_) => (
                        format!("installed: {} (stale — reinstall to update)", p.display()),
                        true,
                    ),
                    Err(_) => ("plugin file not found".to_string(), false),
                };
                let cmd = opencode_goal_command_path();
                let detail = if cmd.exists() {
                    format!("{state}; /mace-goal command: {}", cmd.display())
                } else {
                    format!("{state}; /mace-goal command: missing (reinstall)")
                };
                // The plugin uses the opencode v2 plugin API (`@opencode/plugin`
                // + `ctx.tool.transform`); on v1 the file installs but no tools
                // register, so surface the version here (#426).
                let detail = match run_tool("opencode", &["--version"]) {
                    Ok(v) => match v.split_whitespace().find_map(|t| {
                        t.trim_start_matches('v')
                            .split('.')
                            .next()?
                            .parse::<u32>()
                            .ok()
                    }) {
                        Some(maj) if maj < 2 => format!(
                            "{detail}; opencode v{maj} detected — plugin requires opencode v2 (run `opencode upgrade --major`)"
                        ),
                        _ => detail,
                    },
                    Err(_) => detail,
                };
                skewed |= stale;
                (which("opencode"), detail)
            }
            "devin" => {
                let cli = which("devin");
                let probe = run_tool("devin", &["plugins", "list"]);
                let installed = cli && probe.as_ref().map(|o| o.contains("mace")).unwrap_or(false);
                let state = match (cli, installed) {
                    (true, true) => "plugin installed".to_string(),
                    (true, false) => match &probe {
                        Err(e) => format!("cli present, plugin probe failed: {e}"),
                        _ => "cli present, plugin not detected".to_string(),
                    },
                    (false, _) => "cli not found".to_string(),
                };
                (cli, format!("{state}{note}"))
            }
            _ => unreachable!(),
        };
        let mut check = serde_json::json!({"harness": h, "cli": cli_present, "detail": detail});
        if let Some(v) = plugin_version {
            check["plugin_version"] = Value::String(v);
        }
        checks.push(check);
    }
    let v = serde_json::json!({
        "cli_version": cli_version(),
        "version_skew": skewed,
        "checks": checks,
    });
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v).unwrap());
    } else {
        for c in checks {
            println!(
                "{}: {} — {}",
                c["harness"].as_str().unwrap_or("?"),
                c["cli"].as_bool().unwrap_or(false),
                c["detail"].as_str().unwrap_or("?")
            );
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opencode_plugin_pins_only_the_default_line() {
        let rendered = render_opencode_plugin(r"C:\tools\mace.exe");
        assert!(
            rendered.contains(
                "const MACE_BIN_DEFAULT = \"C:\\\\tools\\\\mace.exe\" // MACE_BIN_DEFAULT"
            )
        );
        // The identifier is still referenced in the candidate list.
        assert!(rendered.contains("MACE_BIN_DEFAULT,"));
        assert!(!rendered.contains(OPENCODE_BIN_LINE));
    }

    #[test]
    fn opencode_plugin_without_exe_is_the_template() {
        assert_eq!(render_opencode_plugin(""), OPENCODE_PLUGIN);
    }

    #[test]
    fn normalize_ignores_the_pinned_path() {
        let rendered = render_opencode_plugin("/usr/local/bin/mace");
        assert_eq!(
            normalize_opencode_plugin(&rendered),
            normalize_opencode_plugin(OPENCODE_PLUGIN)
        );
    }

    #[test]
    fn normalize_detects_a_real_edit() {
        let mut edited = OPENCODE_PLUGIN.to_string();
        edited.push_str("\n// local edit\n");
        assert_ne!(
            normalize_opencode_plugin(&edited),
            normalize_opencode_plugin(OPENCODE_PLUGIN)
        );
    }

    #[test]
    fn plugin_bundle_uses_stable_home_cache_path() {
        assert_eq!(
            plugin_cache_dir_for(Path::new("/home/example")),
            Path::new("/home/example/.local/share/mace/plugin-bundle")
        );
    }

    #[cfg(unix)]
    #[test]
    fn codex_content_hash_matches_codex_fingerprint() {
        // Fixture hash computed with codex's plugin_content_hash algorithm
        // (verified against a real install: mace bundle reproduces the
        // trusted_content_hash recorded by codex).
        let dir = std::env::temp_dir().join(format!("mace-hash-test-{}", std::process::id()));
        let sub = dir.join("sub");
        let pyc = dir.join("__pycache__");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::create_dir_all(&pyc).unwrap();
        std::fs::write(dir.join("a.txt"), "hello").unwrap();
        std::fs::write(sub.join("b.txt"), "world").unwrap();
        std::fs::write(pyc.join("c.pyc"), "junk").unwrap();
        assert_eq!(
            codex_plugin_content_hash(&dir).as_deref(),
            Some("sha256:5460646744e2285f7b24804b7f27dfc450df9159ebeb157eeb067c9961389122")
        );
        // Excluded entries must not affect the fingerprint.
        std::fs::remove_dir_all(&pyc).unwrap();
        assert_eq!(
            codex_plugin_content_hash(&dir).as_deref(),
            Some("sha256:5460646744e2285f7b24804b7f27dfc450df9159ebeb157eeb067c9961389122")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn codex_trust_hashes_parse_and_stale_detects() {
        let dir = std::env::temp_dir().join(format!("mace-trust-test-{}", std::process::id()));
        let plugin = dir.join("plugins/cache/mace/mace-codex/0.0.3");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::write(plugin.join("hooks.json"), "{}").unwrap();
        let cfg = dir.join("config.toml");
        std::fs::write(
            &cfg,
            "[hooks.state.\"mace-codex@mace:hooks/hooks.json:session_start:0:0\"]\n\
             enabled = true\n\
             trusted_content_hash = \"sha256:deadbeef\"\n\
             [hooks.state.\"other@x:y\"]\n\
             trusted_content_hash = \"sha256:ignored\"\n",
        )
        .unwrap();
        assert_eq!(
            codex_trusted_content_hashes(&cfg),
            vec!["sha256:deadbeef".to_string()]
        );
        // Recorded hash cannot match real contents -> stale.
        assert_eq!(
            codex_hook_trust_stale(plugin.parent().unwrap(), &cfg),
            Some(true)
        );
        // No trust entries -> nothing to compare.
        std::fs::write(&cfg, "[plugins.\"mace-codex@mace\"]\nenabled = true\n").unwrap();
        assert_eq!(codex_hook_trust_stale(plugin.parent().unwrap(), &cfg), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
