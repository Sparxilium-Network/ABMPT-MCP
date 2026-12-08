//! Settings, saved as JSON in `~/.config/abmpt-gui/config.json`
//! (Windows: `%USERPROFILE%\.config\abmpt-gui\config.json`). `ABMPT_GUI_CONFIG` names
//! another file. Versions before this layout used `%APPDATA%\abmpt-gui\config.json`;
//! that file is moved over on first start.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Service host name or IP address.
    pub host: String,
    /// SSH port of the service (`ABMPT_SSH_PORT`).
    pub port: u16,
    /// OpenSSH private key file. Its passphrase is never saved.
    pub key_path: String,
    /// Trusted host key fingerprints, keyed by `host:port` (trust on first use).
    pub known_hosts: BTreeMap<String, String>,
    /// "system", "light" or "dark".
    pub appearance: String,
    /// "noto", "noto-bold" or "system".
    pub font: String,
    /// "system", "zh-TW" or "en".
    pub language: String,
    /// Main window as last closed, in logical pixels.
    pub window: Option<WindowSize>,
    /// Settings window as last closed.
    pub settings_window: Option<WindowSize>,
    pub follow_log: bool,
    pub hide_rcon: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: DEFAULT_PORT,
            key_path: String::new(),
            known_hosts: BTreeMap::new(),
            appearance: "system".into(),
            font: "noto".into(),
            language: "system".into(),
            window: None,
            settings_window: None,
            follow_log: true,
            hide_rcon: true,
        }
    }
}

pub const DEFAULT_PORT: u16 = 3302;

impl Settings {
    pub fn host_id(&self) -> String {
        host_id(&self.host, self.port)
    }

    pub fn known_fingerprint(&self) -> Option<&str> {
        self.known_hosts.get(&self.host_id()).map(String::as_str).filter(|f| !f.is_empty())
    }
}

/// Key of `known_hosts`; IPv6 addresses get brackets.
pub fn host_id(host: &str, port: u16) -> String {
    let host = host.trim();
    if host.contains(':') && !host.starts_with('[') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowSize {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl WindowSize {
    pub const MAIN_MIN: [f32; 2] = [900.0, 560.0];
    pub const SETTINGS_MIN: [f32; 2] = [640.0, 460.0];
    /// Larger than any real display; rejects corrupt values.
    const MAX: f32 = 16384.0;

    /// The size to open with, at least `min`, or `None` when the saved one is unusable.
    pub fn usable(self, min: [f32; 2]) -> Option<Self> {
        let ok = |v: f32| v.is_finite() && v <= Self::MAX;
        (ok(self.width) && ok(self.height)).then(|| Self {
            width: self.width.max(min[0]),
            height: self.height.max(min[1]),
            maximized: self.maximized,
        })
    }
}

pub const APPEARANCES: [&str; 3] = ["system", "light", "dark"];
pub const FONTS: [&str; 3] = ["noto", "noto-bold", "system"];
pub const LANGUAGES: [&str; 3] = ["system", "zh-TW", "en"];

/// Position of `code` in a choice list (0 when unknown).
pub fn index_of(list: &[&str], code: &str) -> i32 {
    list.iter().position(|a| *a == code).unwrap_or(0) as i32
}

/// Code at `index` in a choice list (the first one when out of range).
pub fn code_at(list: &[&'static str], index: i32) -> &'static str {
    list.get(index.max(0) as usize).copied().unwrap_or(list[0])
}

/// `~/.ssh`, where the key list is read from.
pub fn ssh_dir() -> Option<PathBuf> {
    Some(home()?.join(".ssh"))
}

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("ABMPT_GUI_CONFIG").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    Some(home()?.join(".config").join("abmpt-gui").join("config.json"))
}

/// Where versions before 2026-12-08 saved the file on Windows.
fn legacy_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("abmpt-gui").join("config.json"))
}

/// Read the settings. `notice` describes anything the user should know (moved or broken file).
pub fn load() -> (Settings, Option<String>) {
    let Some(p) = path() else {
        return (Settings::default(), Some("No user directory; settings are not saved.".into()));
    };
    let mut notice = None;
    if !p.exists()
        && std::env::var_os("ABMPT_GUI_CONFIG").is_none()
        && let Some(old) = legacy_path().filter(|o| o.is_file())
    {
        notice = Some(match migrate(&old, &p) {
            Ok(()) => format!("Settings moved from {} to {}.", old.display(), p.display()),
            Err(e) => format!("Could not move settings from {}: {e:#}", old.display()),
        });
    }
    let (s, n) = load_from(&p);
    (s, n.or(notice))
}

/// Copy the old file to the new place, then delete the old one. Fields of the earlier
/// HTTPS design (url, token) are dropped when it is read.
fn migrate(old: &Path, new: &Path) -> Result<()> {
    let text = std::fs::read_to_string(old)?;
    write_atomic(new, &text)?;
    std::fs::remove_file(old)?;
    if let Some(dir) = old.parent() {
        let _ = std::fs::remove_dir(dir); // only when empty
    }
    Ok(())
}

/// Missing file: defaults. Broken file: renamed to `config.json.corrupt`, defaults.
fn load_from(p: &Path) -> (Settings, Option<String>) {
    let Ok(text) = std::fs::read_to_string(p) else {
        return (Settings::default(), None);
    };
    match serde_json::from_str(&text) {
        Ok(s) => (s, None),
        Err(e) => {
            let bad = p.with_extension("json.corrupt");
            let _ = std::fs::rename(p, &bad);
            (Settings::default(), Some(format!("Settings file was unreadable ({e}); kept as {}.", bad.display())))
        }
    }
}

pub fn save(s: &Settings) -> Result<()> {
    let p = path().context("no user directory")?;
    save_to(&p, s)
}

fn save_to(p: &Path, s: &Settings) -> Result<()> {
    write_atomic(p, &serde_json::to_string_pretty(s)?)
}

/// Write a temporary file next to `p`, then rename it over `p`: a crash never leaves half a file.
fn write_atomic(p: &Path, text: &str) -> Result<()> {
    let dir = p.parent().context("settings path has no directory")?;
    std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    let tmp = p.with_extension("json.tmp");
    {
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        use std::io::Write;
        let mut f = o.open(&tmp).with_context(|| format!("write {}", tmp.display()))?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, p).with_context(|| format!("replace {}", p.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("abmpt-gui-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn round_trip() {
        let d = tmpdir("rt");
        let p = d.join("sub").join("config.json");
        let mut s = Settings {
            host: "192.168.1.10".into(),
            key_path: "C:/Users/me/.ssh/id_ed25519".into(),
            appearance: "dark".into(),
            language: "en".into(),
            window: Some(WindowSize { width: 1000.0, height: 700.0, maximized: true }),
            ..Default::default()
        };
        s.known_hosts.insert(s.host_id(), "SHA256:abc".into());
        save_to(&p, &s).unwrap();
        let (back, n) = load_from(&p);
        assert!(n.is_none());
        assert_eq!(back, s);
        assert_eq!(back.known_fingerprint(), Some("SHA256:abc"));
        assert!(!p.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn host_ids() {
        assert_eq!(host_id(" h ", 3308), "h:3308");
        assert_eq!(host_id("fe80::1", 22), "[fe80::1]:22");
    }

    #[test]
    fn corrupt_file_is_kept_aside() {
        let d = tmpdir("bad");
        let p = d.join("config.json");
        std::fs::write(&p, "{broken").unwrap();
        let (s, n) = load_from(&p);
        assert_eq!(s, Settings::default());
        assert!(n.unwrap().contains("unreadable"));
        assert!(d.join("config.json.corrupt").exists() && !p.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn files_of_the_https_design_load_with_defaults() {
        let s: Settings =
            serde_json::from_str(r#"{"url":"u","token":"","token_protected":"00","save_token":true,"ca_path":"","appearance":"dark"}"#)
                .unwrap();
        assert_eq!(s.appearance, "dark");
        assert_eq!((s.port, s.font.as_str(), s.language.as_str()), (3302, "noto", "system"));
        assert!(s.follow_log && s.hide_rcon && s.window.is_none() && s.host.is_empty());
    }

    #[test]
    fn migrate_moves_the_file() {
        let d = tmpdir("mig");
        let old = d.join("appdata").join("abmpt-gui").join("config.json");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, r#"{"host":"u"}"#).unwrap();
        let new = d.join(".config").join("abmpt-gui").join("config.json");
        migrate(&old, &new).unwrap();
        assert_eq!(load_from(&new).0.host, "u");
        assert!(!old.exists() && !old.parent().unwrap().exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn window_size_limits() {
        let w = WindowSize { width: 100.0, height: 9000.0, maximized: false }.usable(WindowSize::MAIN_MIN).unwrap();
        assert_eq!([w.width, w.height], [900.0, 9000.0]);
        assert!(WindowSize { width: f32::NAN, height: 1.0, maximized: false }.usable(WindowSize::SETTINGS_MIN).is_none());
        assert_eq!(code_at(&APPEARANCES, index_of(&APPEARANCES, "dark")), "dark");
        assert_eq!(index_of(&LANGUAGES, "weird"), 0);
        assert_eq!(code_at(&FONTS, 9), "noto");
    }
}
