//! `mace authority install|uninstall` — OS autostart registration (#314).
//!
//! Registers the per-project authority (`authority serve` with resolved
//! absolute db/endpoint paths) to start at user login:
//!
//! - Linux (incl. WSL with a systemd user session): systemd user unit
//! - macOS: launchd LaunchAgent
//! - Windows: Startup-folder launcher (hidden wscript wrapper)
//!
//! Each project gets a distinct unit/task name derived from the db path so
//! multiple projects do not collide. `--dry-run` prints the definition
//! without applying it.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::process::Command;

use crate::daemon;

/// Short stable suffix identifying one project's authority unit.
fn unit_suffix(db_path: &Path) -> String {
    let digest = Sha256::digest(db_path.to_string_lossy().as_bytes());
    digest[..4]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

fn current_exe() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("cannot resolve current exe: {e}"))
}

/// Absolute serve arguments shared by every OS definition.
fn serve_args(db: &Path, endpoint: &Path) -> Vec<String> {
    vec![
        "authority".to_string(),
        "serve".to_string(),
        "--db".to_string(),
        db.to_string_lossy().to_string(),
        "--endpoint".to_string(),
        endpoint.to_string_lossy().to_string(),
    ]
}

#[cfg(target_os = "linux")]
fn shell_quote(s: &str) -> String {
    if s.contains(' ') || s.contains('"') || s.contains('\'') {
        format!("\"{}\"", s.replace('"', "\\\""))
    } else {
        s.to_string()
    }
}

// ---------------------------------------------------------------------------
// Linux: systemd user unit
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
mod imp {
    use super::*;

    pub fn kind() -> &'static str {
        "systemd-user"
    }

    fn unit_dir() -> Option<PathBuf> {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|d| d.join("systemd/user"))
    }

    pub fn unit_name(db: &Path) -> String {
        format!("mace-authority-{}.service", unit_suffix(db))
    }

    fn unit_path(db: &Path) -> Option<PathBuf> {
        unit_dir().map(|d| d.join(unit_name(db)))
    }

    fn unit_content(mace: &Path, db: &Path, endpoint: &Path) -> String {
        let args = serve_args(db, endpoint)
            .iter()
            .map(|a| shell_quote(a))
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "[Unit]\nDescription=Mace authority ({})\nAfter=default.target\n\n[Service]\nExecStart={} {}\nRestart=on-failure\nRestartSec=3\n\n[Install]\nWantedBy=default.target\n",
            db.display(),
            shell_quote(&mace.to_string_lossy()),
            args
        )
    }

    /// systemd --user must actually work (WSL without systemd, containers).
    pub fn available() -> Result<(), String> {
        let out = Command::new("systemctl")
            .args(["--user", "show-environment"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|e| format!("systemctl not found: {e}"))?;
        if out.success() {
            Ok(())
        } else {
            Err("systemctl --user unavailable (WSL without systemd? enable systemd or rely on on-demand autostart)".into())
        }
    }

    fn run(args: &[&str]) -> Result<(), String> {
        let out = Command::new("systemctl")
            .arg("--user")
            .args(args)
            .output()
            .map_err(|e| format!("systemctl failed: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "systemctl --user {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }

    /// Returns (definition path for reporting, file content).
    pub fn definition(
        mace: &Path,
        db: &Path,
        endpoint: &Path,
    ) -> Result<(PathBuf, String), String> {
        let p = unit_path(db).ok_or("cannot resolve systemd user unit dir")?;
        Ok((p, unit_content(mace, db, endpoint)))
    }

    pub fn apply_install(db: &Path, def: &(PathBuf, String)) -> Result<(), String> {
        let unit = &def.0;
        if let Some(parent) = unit.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(unit, &def.1).map_err(|e| e.to_string())?;
        let name = unit_name(db);
        run(&["daemon-reload"])?;
        run(&["enable", "--now", &name])
    }

    pub fn apply_uninstall(db: &Path) -> Result<(), String> {
        let name = unit_name(db);
        // disable --now tolerates an already-stopped/missing unit.
        let _ = run(&["disable", "--now", &name]);
        if let Some(p) = unit_path(db) {
            if p.exists() {
                std::fs::remove_file(&p).map_err(|e| e.to_string())?;
            }
        }
        run(&["daemon-reload"])
    }

    pub fn is_installed(db: &Path) -> bool {
        unit_path(db).map(|p| p.exists()).unwrap_or(false)
    }
}

// ---------------------------------------------------------------------------
// macOS: launchd LaunchAgent
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    pub fn kind() -> &'static str {
        "launchd"
    }

    pub fn available() -> Result<(), String> {
        Ok(())
    }

    fn agents_dir() -> Option<PathBuf> {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|h| h.join("Library/LaunchAgents"))
    }

    pub fn label(db: &Path) -> String {
        format!("dev.mace.authority-{}", unit_suffix(db))
    }

    fn plist_path(db: &Path) -> Option<PathBuf> {
        agents_dir().map(|d| d.join(format!("{}.plist", label(db))))
    }

    fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }

    fn plist_content(mace: &Path, db: &Path, endpoint: &Path) -> String {
        let args = serve_args(db, endpoint);
        let mut args_xml = String::new();
        for a in std::iter::once(mace.to_string_lossy().to_string()).chain(args) {
            args_xml.push_str(&format!("        <string>{}</string>\n", xml_escape(&a)));
        }
        let log = endpoint
            .parent()
            .map(|d| d.join("authority.log"))
            .unwrap_or_else(|| PathBuf::from("authority.log"));
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n    <key>Label</key>\n    <string>{}</string>\n    <key>ProgramArguments</key>\n    <array>\n{}    </array>\n    <key>RunAtLoad</key>\n    <true/>\n    <key>KeepAlive</key>\n    <true/>\n    <key>StandardErrorPath</key>\n    <string>{}</string>\n    <key>StandardOutPath</key>\n    <string>{}</string>\n</dict>\n</plist>\n",
            label(db),
            args_xml,
            xml_escape(&log.to_string_lossy()),
            xml_escape(&log.to_string_lossy()),
        )
    }

    fn uid() -> Result<String, String> {
        let out = Command::new("id")
            .arg("-u")
            .output()
            .map_err(|e| format!("id -u failed: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            Err("cannot determine uid".into())
        }
    }

    pub fn definition(
        mace: &Path,
        db: &Path,
        endpoint: &Path,
    ) -> Result<(PathBuf, String), String> {
        let p = plist_path(db).ok_or("cannot resolve LaunchAgents dir")?;
        Ok((p, plist_content(mace, db, endpoint)))
    }

    pub fn apply_install(_db: &Path, def: &(PathBuf, String)) -> Result<(), String> {
        let plist = &def.0;
        if let Some(parent) = plist.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(plist, &def.1).map_err(|e| e.to_string())?;
        let domain = format!("gui/{}", uid()?);
        // bootout first so re-install picks up changed arguments.
        let _ = Command::new("launchctl")
            .args(["bootout", &domain])
            .arg(plist)
            .status();
        let out = Command::new("launchctl")
            .args(["bootstrap", &domain])
            .arg(plist)
            .output()
            .map_err(|e| format!("launchctl bootstrap failed: {e}"))?;
        if out.status.success() {
            return Ok(());
        }
        // Fallback for older macOS without bootstrap.
        let out = Command::new("launchctl")
            .args(["load", "-w"])
            .arg(plist)
            .output()
            .map_err(|e| format!("launchctl load failed: {e}"))?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "launchctl bootstrap failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }

    pub fn apply_uninstall(db: &Path) -> Result<(), String> {
        let domain = format!("gui/{}", uid()?);
        let _ = Command::new("launchctl")
            .args(["bootout", &format!("{domain}/{}", label(db))])
            .status();
        if let Some(p) = plist_path(db) {
            let _ = Command::new("launchctl")
                .args(["unload", "-w"])
                .arg(&p)
                .status();
            if p.exists() {
                std::fs::remove_file(&p).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    pub fn is_installed(db: &Path) -> bool {
        plist_path(db).map(|p| p.exists()).unwrap_or(false)
    }
}

// ---------------------------------------------------------------------------
// Windows: Startup-folder launcher
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod imp {
    use super::*;

    pub fn kind() -> &'static str {
        "startup-folder"
    }

    fn startup_dir() -> Option<PathBuf> {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|a| a.join("Microsoft\\Windows\\Start Menu\\Programs\\Startup"))
    }

    pub fn launcher_name(db: &Path) -> String {
        format!("MaceAuthority-{}.vbs", unit_suffix(db))
    }

    fn launcher_path(db: &Path) -> Option<PathBuf> {
        startup_dir().map(|d| d.join(launcher_name(db)))
    }

    /// VBScript that runs `mace authority serve` hidden (window style 0) so
    /// logon does not leave a console window. Single quotes are doubled.
    fn vbs_content(mace: &Path, db: &Path, endpoint: &Path) -> String {
        let vbs_quote = |s: &str| format!("\"{}\"", s.replace('\'', "''"));
        let mut cmd = vbs_quote(&mace.to_string_lossy());
        for a in serve_args(db, endpoint) {
            cmd.push(' ');
            cmd.push_str(&vbs_quote(&a));
        }
        format!(
            "CreateObject(\"Wscript.Shell\").Run \"{}\", 0, False\n",
            cmd
        )
    }

    pub fn available() -> Result<(), String> {
        if startup_dir().is_some() {
            Ok(())
        } else {
            Err("cannot resolve %APPDATA% startup dir".into())
        }
    }

    /// Returns (launcher path for reporting, file content).
    pub fn definition(
        mace: &Path,
        db: &Path,
        endpoint: &Path,
    ) -> Result<(PathBuf, String), String> {
        let p = launcher_path(db).ok_or("cannot resolve Startup dir")?;
        Ok((p, vbs_content(mace, db, endpoint)))
    }

    pub fn apply_install(_db: &Path, def: &(PathBuf, String)) -> Result<(), String> {
        let path = &def.0;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(path, &def.1).map_err(|e| e.to_string())
    }

    pub fn apply_uninstall(db: &Path) -> Result<(), String> {
        if let Some(p) = launcher_path(db) {
            if p.exists() {
                std::fs::remove_file(&p).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    pub fn is_installed(db: &Path) -> bool {
        launcher_path(db).map(|p| p.exists()).unwrap_or(false)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod imp {
    use super::*;

    pub fn kind() -> &'static str {
        "unsupported"
    }
    pub fn available() -> Result<(), String> {
        Err("no supported service manager on this OS".into())
    }
    pub fn definition(
        _mace: &Path,
        _db: &Path,
        _endpoint: &Path,
    ) -> Result<(PathBuf, String), String> {
        Err("unsupported OS".into())
    }
    pub fn apply_install(_db: &Path, _def: &(PathBuf, String)) -> Result<(), String> {
        Err("unsupported OS".into())
    }
    pub fn apply_uninstall(_db: &Path) -> Result<(), String> {
        Err("unsupported OS".into())
    }
    pub fn is_installed(_db: &Path) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// Shared entry points
// ---------------------------------------------------------------------------

fn resolve_paths(endpoint_path: &Path) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let mace = current_exe()?;
    let db = daemon::resolve_db_path(endpoint_path);
    let endpoint = endpoint_path.to_path_buf();
    Ok((mace, db, endpoint))
}

/// `mace authority install [--dry-run]`
pub fn install(endpoint_path: &Path, dry_run: bool) -> Value {
    let (mace, db, endpoint) = match resolve_paths(endpoint_path) {
        Ok(v) => v,
        Err(e) => return json!({"installed": false, "error": e}),
    };
    if let Err(e) = imp::available() {
        return json!({"installed": false, "kind": imp::kind(), "error": e});
    }
    let def = match imp::definition(&mace, &db, &endpoint) {
        Ok(d) => d,
        Err(e) => return json!({"installed": false, "kind": imp::kind(), "error": e}),
    };
    if dry_run {
        return json!({
            "installed": false,
            "dry_run": true,
            "kind": imp::kind(),
            "definition": def.0.to_string_lossy(),
            "content": def.1,
            "db_path": db.to_string_lossy(),
            "endpoint": endpoint.to_string_lossy(),
        });
    }
    match imp::apply_install(&db, &def) {
        Ok(()) => json!({
            "installed": true,
            "kind": imp::kind(),
            "definition": def.0.to_string_lossy(),
            "db_path": db.to_string_lossy(),
            "endpoint": endpoint.to_string_lossy(),
        }),
        Err(e) => json!({"installed": false, "kind": imp::kind(), "error": e}),
    }
}

/// `mace authority uninstall [--dry-run]`
pub fn uninstall(endpoint_path: &Path, dry_run: bool) -> Value {
    let (_, db, _) = match resolve_paths(endpoint_path) {
        Ok(v) => v,
        Err(e) => return json!({"uninstalled": false, "error": e}),
    };
    if let Err(e) = imp::available() {
        return json!({"uninstalled": false, "kind": imp::kind(), "error": e});
    }
    if dry_run {
        return json!({
            "uninstalled": false,
            "dry_run": true,
            "kind": imp::kind(),
            "installed": imp::is_installed(&db),
        });
    }
    match imp::apply_uninstall(&db) {
        Ok(()) => json!({
            "uninstalled": true,
            "kind": imp::kind(),
        }),
        Err(e) => json!({"uninstalled": false, "kind": imp::kind(), "error": e}),
    }
}

/// Service registration state for `authority status`.
pub fn service_status(endpoint_path: &Path) -> Value {
    match resolve_paths(endpoint_path) {
        Ok((_, db, _)) => json!({
            "service": {"kind": imp::kind(), "installed": imp::is_installed(&db)}
        }),
        Err(e) => json!({
            "service": {"kind": imp::kind(), "installed": false, "error": e}
        }),
    }
}
