//! Default plugins installed from Modrinth when an instance is created.
//!
//! The version matching the core jar's Minecraft version and platform (Paper/Folia)
//! is resolved through the Modrinth API, downloaded once, verified against the
//! sha512 Modrinth publishes, and cached under `data/cache/modrinth/`.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};

use crate::jarinfo::ServerJar;

const API: &str = "https://api.modrinth.com/v2";
const MAX_JAR: u64 = 64 * 1024 * 1024;

/// Plugins installed by default on Paper/Folia: (key used by instance_create, Modrinth slug).
pub const DEFAULT_PLUGINS: &[(&str, &str)] = &[("freedomchat", "freedomchat"), ("luckperms", "luckperms")];

/// Plugins installed by default on a Velocity proxy. Velocircon gives the proxy an RCON
/// console (Velocity has none); without it console_command is unavailable on the proxy.
/// ViaVersion/ViaBackwards let clients of other Minecraft versions join through the proxy.
pub const VELOCITY_DEFAULT_PLUGINS: &[(&str, &str)] = &[
    ("velocircon", "velocircon"),
    ("viaversion", "viaversion"),
    ("viabackwards", "viabackwards"),
    ("luckperms", "luckperms"),
];

pub fn default_plugins_for(server: Option<&ServerJar>) -> &'static [(&'static str, &'static str)] {
    if server.is_some_and(ServerJar::is_velocity) {
        VELOCITY_DEFAULT_PLUGINS
    } else {
        DEFAULT_PLUGINS
    }
}

#[derive(Debug, Deserialize)]
struct Version {
    version_number: String,
    version_type: String,
    files: Vec<VFile>,
}

#[derive(Debug, Deserialize)]
struct VFile {
    url: String,
    filename: String,
    primary: bool,
    size: u64,
    hashes: Hashes,
}

#[derive(Debug, Deserialize)]
struct Hashes {
    sha512: String,
}

/// A downloaded, verified jar ready to copy into an instance.
#[derive(Debug, Clone)]
pub struct Fetched {
    pub key: String,
    pub version: String,
    pub filename: String,
    pub path: PathBuf,
}

/// Result line for one default plugin, reported by instance_create.
#[derive(Debug, Clone, Serialize)]
pub struct DefaultPluginResult {
    pub plugin: String,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub struct Modrinth {
    http: reqwest::Client,
    cache: PathBuf,
}

/// Prefer release, then beta, then alpha; Modrinth already sorts newest first.
fn pick(mut vs: Vec<Version>) -> Option<(Version, VFile)> {
    for ty in ["release", "beta", "alpha"] {
        if let Some(i) = vs.iter().position(|v| v.version_type == ty) {
            let mut v = vs.swap_remove(i);
            let idx = v.files.iter().position(|f| f.primary).unwrap_or(0);
            if idx < v.files.len() {
                let f = v.files.swap_remove(idx);
                return Some((v, f));
            }
        }
    }
    None
}

fn safe_filename(name: &str) -> Result<String> {
    if name.is_empty()
        || !name.to_ascii_lowercase().ends_with(".jar")
        || !name.chars().all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c))
        || name.starts_with('.')
    {
        bail!("unexpected file name from Modrinth: '{name}'");
    }
    Ok(name.to_string())
}

impl Modrinth {
    pub fn new(cache: PathBuf) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("ABMPT-MCP/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .https_only(true)
            .build()?;
        Ok(Self { http, cache })
    }

    async fn resolve(&self, slug: &str, server: &ServerJar) -> Result<(Version, VFile)> {
        let loaders = format!("[\"{}\"]", server.loader);
        let games = format!("[\"{}\"]", server.game_version);
        let mut query = vec![("loaders", loaders.as_str())];
        // Velocity plugins are not tied to a Minecraft version; the proxy version is no filter.
        if !server.is_velocity() {
            query.push(("game_versions", games.as_str()));
        }
        let vs: Vec<Version> = self
            .http
            .get(format!("{API}/project/{slug}/version"))
            .query(&query)
            .send()
            .await
            .context("cannot reach Modrinth")?
            .error_for_status()?
            .json()
            .await?;
        pick(vs).with_context(|| {
            format!(
                "Modrinth has no {slug} build for {} {}",
                server.loader, server.game_version
            )
        })
    }

    async fn download(&self, f: &VFile, dest: &Path) -> Result<()> {
        if f.size > MAX_JAR {
            bail!("{} is {} bytes, over the {MAX_JAR} byte limit", f.filename, f.size);
        }
        if !f.url.starts_with("https://cdn.modrinth.com/") {
            bail!("unexpected download host: {}", f.url);
        }
        let bytes = self
            .http
            .get(&f.url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        let got = hex::encode(Sha512::digest(&bytes));
        if !got.eq_ignore_ascii_case(&f.hashes.sha512) {
            bail!("sha512 mismatch for {}", f.filename);
        }
        let tmp = dest.with_extension(format!("{}.part", uuid::Uuid::new_v4().simple()));
        std::fs::write(&tmp, &bytes)?;
        std::fs::rename(&tmp, dest)?;
        Ok(())
    }

    /// Resolve and download one plugin (or reuse the cached copy).
    pub async fn fetch(&self, key: &str, slug: &str, server: &ServerJar) -> Result<Fetched> {
        let (v, f) = self.resolve(slug, server).await?;
        let filename = safe_filename(&f.filename)?;
        let sha = f.hashes.sha512.to_ascii_lowercase();
        if sha.len() != 128 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
            bail!("Modrinth returned an invalid sha512 for {filename}");
        }
        let dir = self.cache.join(&sha);
        let path = dir.join(&filename);
        if !path.is_file() {
            std::fs::create_dir_all(&dir)?;
            self.download(&f, &path).await?;
        }
        let info = crate::jarinfo::plugin_info_for(&path, server.is_velocity())
            .with_context(|| format!("{filename} from Modrinth is not a Paper or Velocity plugin"))?;
        if info.is_velocity() != server.is_velocity() {
            bail!("{filename} from Modrinth is not a {} plugin", server.loader);
        }
        Ok(Fetched { key: key.into(), version: v.version_number, filename, path })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(n: &str, ty: &str) -> Version {
        Version {
            version_number: n.into(),
            version_type: ty.into(),
            files: vec![VFile {
                url: "https://cdn.modrinth.com/x.jar".into(),
                filename: format!("{n}.jar"),
                primary: true,
                size: 1,
                hashes: Hashes { sha512: "00".into() },
            }],
        }
    }

    #[test]
    fn picks_newest_release_first() {
        let (p, f) = pick(vec![v("3b", "beta"), v("2", "release"), v("1", "release")]).unwrap();
        assert_eq!(p.version_number, "2");
        assert_eq!(f.filename, "2.jar");
        let (p, _) = pick(vec![v("3a", "alpha"), v("2b", "beta")]).unwrap();
        assert_eq!(p.version_number, "2b");
        assert!(pick(vec![]).is_none());
    }

    #[test]
    fn filename_check() {
        assert!(safe_filename("LuckPerms-Bukkit-5.5.71.jar").is_ok());
        assert!(safe_filename("../x.jar").is_err());
        assert!(safe_filename("a b.jar").is_err());
        assert!(safe_filename("x.zip").is_err());
        assert!(safe_filename(".x.jar").is_err());
    }
}
