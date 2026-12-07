//! Settings, saved as JSON in `~/.config/abmpt-gui/config.json`
//! (Windows: `%USERPROFILE%\.config\abmpt-gui\config.json`). `ABMPT_GUI_CONFIG` names
//! another file. Versions before this layout used `%APPDATA%\abmpt-gui\config.json`;
//! that file is moved over on first start.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// e.g. https://192.168.1.10:3307/mcp
    pub url: String,
    /// Token from `abmpt token create`. Saved only when `save_token` is set; on Windows it is
    /// written as `token_protected` (DPAPI) and this field stays empty in the file.
    pub token: String,
    /// Hex of the DPAPI-encrypted token (Windows).
    pub token_protected: String,
    /// Replaces `remember_token` (default off) of earlier versions; now on by default.
    pub save_token: bool,
    /// ca.crt from the service's deploy/ directory (empty: use the system trust store).
    pub ca_path: String,
    /// "system", "light" or "dark".
    pub appearance: String,
    /// Main window as last closed, in logical pixels.
    pub window: Option<WindowSize>,
    pub follow_log: bool,
    pub hide_rcon: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            url: String::new(),
            token: String::new(),
            token_protected: String::new(),
            save_token: true,
            ca_path: String::new(),
            appearance: "system".into(),
            window: None,
            follow_log: true,
            hide_rcon: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowSize {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

impl WindowSize {
    pub const MIN: [f32; 2] = [900.0, 560.0];
    /// Larger than any real display; rejects corrupt values.
    const MAX: f32 = 16384.0;

    /// The size to open with, or `None` when the saved one is unusable.
    pub fn usable(self) -> Option<Self> {
        let ok = |v: f32| v.is_finite() && v <= Self::MAX;
        (ok(self.width) && ok(self.height)).then(|| Self {
            width: self.width.max(Self::MIN[0]),
            height: self.height.max(Self::MIN[1]),
            maximized: self.maximized,
        })
    }
}

pub const APPEARANCES: [&str; 3] = ["system", "light", "dark"];

pub fn appearance_index(code: &str) -> i32 {
    APPEARANCES.iter().position(|a| *a == code).unwrap_or(0) as i32
}

pub fn appearance_code(index: i32) -> &'static str {
    APPEARANCES.get(index.max(0) as usize).copied().unwrap_or("system")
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
        return (with_env_token(Settings::default()), Some("No user directory; settings are not saved.".into()));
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
    let (mut s, n) = load_from(&p);
    let mut notice = n.or(notice);
    if !s.token_protected.is_empty() {
        match secret::unprotect(&s.token_protected) {
            Ok(t) => s.token = t,
            Err(e) => notice = Some(format!("Saved token could not be decrypted ({e:#}); enter it again.")),
        }
        s.token_protected.clear();
    }
    (with_env_token(s), notice)
}

fn with_env_token(mut s: Settings) -> Settings {
    // ABMPT_TOKEN overrides a saved token and is never written to the file.
    if let Ok(t) = std::env::var("ABMPT_TOKEN") {
        s.token = t;
    }
    s
}

/// Copy the old file to the new place, then delete the old one (it may hold the token).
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
    let mut out = s.clone();
    out.token_protected.clear();
    // A token from ABMPT_TOKEN stays in the environment only.
    let from_env = std::env::var("ABMPT_TOKEN").is_ok_and(|t| t == out.token);
    if !out.save_token || from_env {
        out.token.clear();
    } else if secret::AVAILABLE && !out.token.is_empty() {
        out.token_protected = secret::protect(&out.token)?;
        out.token.clear();
    }
    write_atomic(p, &serde_json::to_string_pretty(&out)?)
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

/// The saved token: DPAPI on Windows (only the same Windows user can decrypt it);
/// elsewhere the file itself is the protection (mode 0600).
mod secret {
    use anyhow::{Result, bail};

    pub const AVAILABLE: bool = cfg!(windows);

    #[cfg(windows)]
    fn crypt(data: &[u8], encrypt: bool) -> Result<Vec<u8>> {
        use windows_sys::Win32::{
            Foundation::LocalFree,
            Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
        };
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        // SAFETY: input points at `data` for the call; out is filled by the API and freed below.
        let ok = unsafe {
            if encrypt {
                CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            } else {
                CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut out)
            }
        };
        if ok == 0 {
            bail!("DPAPI failed: {}", std::io::Error::last_os_error());
        }
        // SAFETY: on success out.pbData holds out.cbData bytes allocated with LocalAlloc.
        let v = unsafe { std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec() };
        unsafe { LocalFree(out.pbData as _) };
        Ok(v)
    }

    #[cfg(not(windows))]
    fn crypt(_: &[u8], _: bool) -> Result<Vec<u8>> {
        bail!("encrypted tokens are only supported on Windows")
    }

    pub fn protect(token: &str) -> Result<String> {
        Ok(crypt(token.as_bytes(), true)?.iter().map(|b| format!("{b:02x}")).collect())
    }

    pub fn unprotect(hex: &str) -> Result<String> {
        if !hex.len().is_multiple_of(2) {
            bail!("bad length");
        }
        let bytes = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
            .collect::<Result<Vec<u8>, _>>()?;
        Ok(String::from_utf8(crypt(&bytes, false)?)?)
    }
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
    fn round_trip_drops_unremembered_token() {
        let d = tmpdir("rt");
        let p = d.join("sub").join("config.json");
        let s = Settings {
            url: "https://h:3307/mcp".into(),
            token: "secret".into(),
            appearance: "dark".into(),
            window: Some(WindowSize { width: 1000.0, height: 700.0, maximized: true }),
            ..Default::default()
        };
        save_to(&p, &s).unwrap();
        let (back, n) = load_from(&p);
        assert!(n.is_none());
        let raw = std::fs::read_to_string(&p).unwrap();
        assert!(!raw.contains("secret"), "token must not be in the file as plain text on Windows");
        let back = Settings { token: secret::unprotect(&back.token_protected).unwrap(), token_protected: String::new(), ..back };
        assert_eq!(back, s);
        save_to(&p, &Settings { save_token: false, ..s.clone() }).unwrap();
        let back = load_from(&p).0;
        assert!(back.token.is_empty() && back.token_protected.is_empty());
        assert!(!p.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(&d);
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
    fn old_files_without_new_keys_get_defaults() {
        let s: Settings = serde_json::from_str(r#"{"url":"u","token":"","remember_token":false,"ca_path":""}"#).unwrap();
        assert_eq!(s.appearance, "system");
        assert!(s.save_token);
        assert!(s.follow_log && s.hide_rcon && s.window.is_none());
    }

    #[test]
    fn migrate_moves_the_file() {
        let d = tmpdir("mig");
        let old = d.join("appdata").join("abmpt-gui").join("config.json");
        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, r#"{"url":"u"}"#).unwrap();
        let new = d.join(".config").join("abmpt-gui").join("config.json");
        migrate(&old, &new).unwrap();
        assert_eq!(load_from(&new).0.url, "u");
        assert!(!old.exists() && !old.parent().unwrap().exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn window_size_limits() {
        let w = WindowSize { width: 100.0, height: 9000.0, maximized: false }.usable().unwrap();
        assert_eq!([w.width, w.height], [900.0, 9000.0]);
        assert!(WindowSize { width: f32::NAN, height: 1.0, maximized: false }.usable().is_none());
        assert_eq!(appearance_code(appearance_index("dark")), "dark");
        assert_eq!(appearance_index("weird"), 0);
    }
}
