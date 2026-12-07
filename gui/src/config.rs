//! Connection settings, saved as JSON in the user's config directory
//! (Windows: %APPDATA%\abmpt-gui\config.json).

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// e.g. https://192.168.1.10:3307/mcp
    pub url: String,
    /// Token from `abmpt token create`. Saved only when `remember_token` is set.
    pub token: String,
    pub remember_token: bool,
    /// ca.crt from the service's deploy/ directory (empty: use the system trust store).
    pub ca_path: String,
}

fn dir() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("abmpt-gui"))
}

pub fn path() -> Option<PathBuf> {
    dir().map(|d| d.join("config.json"))
}

pub fn load() -> Settings {
    let mut s: Settings = path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    // ABMPT_TOKEN overrides a saved token and is never written to the file.
    if let Ok(t) = std::env::var("ABMPT_TOKEN") {
        s.token = t;
    }
    s
}

pub fn save(s: &Settings) -> Result<()> {
    let p = path().context("no user config directory")?;
    std::fs::create_dir_all(p.parent().unwrap())?;
    let mut out = s.clone();
    if !out.remember_token {
        out.token.clear();
    }
    let text = serde_json::to_string_pretty(&out)?;
    #[cfg(unix)]
    {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&p)?;
        f.write_all(text.as_bytes())?;
    }
    #[cfg(not(unix))]
    std::fs::write(&p, text)?;
    Ok(())
}
