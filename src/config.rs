//! Runtime configuration, read from environment variables.

use std::{collections::BTreeMap, net::SocketAddr, path::PathBuf, time::Duration};

use anyhow::{Context, Result, bail};

#[derive(Debug, Clone)]
pub struct Config {
    pub data_dir: PathBuf,
    pub listen: SocketAddr,
    pub game_port_min: u16,
    pub game_port_max: u16,
    pub rcon_port_base: u16,
    /// false = plain HTTP (ABMPT_TLS=off): tokens and file contents travel unencrypted.
    pub tls_enabled: bool,
    /// Certificate names when TLS is on; in both modes also the accepted Host header values.
    pub tls_sans: Vec<String>,
    /// Java version label -> path of the `java` executable.
    pub javas: BTreeMap<String, PathBuf>,
    pub default_java: String,
    pub boot_timeout: Duration,
    pub stop_timeout: Duration,
    pub autostart_delay: Duration,
    pub max_upload_bytes: u64,
    /// The operator agreed to the Minecraft EULA during setup (setup.sh); instances
    /// are then created with `eula=true` automatically.
    pub eula_accepted: bool,
    pub eula_accepted_at: String,
    /// SSH entry for the GUI (ABMPT_SSH=on); stays closed without admin keys.
    pub ssh_enabled: bool,
    pub ssh_listen: SocketAddr,
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

fn env_secs(key: &str, default: u64) -> Result<Duration> {
    let v = env_or(key, &default.to_string());
    Ok(Duration::from_secs(
        v.parse().with_context(|| format!("{key} must be a number of seconds"))?,
    ))
}

impl Config {
    pub fn from_env() -> Result<Self> {
        let data_dir = PathBuf::from(env_or("ABMPT_DATA_DIR", "/data"));
        let listen: SocketAddr = env_or("ABMPT_LISTEN", "0.0.0.0:3301")
            .parse()
            .context("ABMPT_LISTEN must be host:port")?;

        let ports = env_or("ABMPT_GAME_PORTS", "65000-65100");
        let (lo, hi) = ports
            .split_once('-')
            .context("ABMPT_GAME_PORTS must look like 65000-65100")?;
        let game_port_min: u16 = lo.trim().parse().context("invalid ABMPT_GAME_PORTS")?;
        let game_port_max: u16 = hi.trim().parse().context("invalid ABMPT_GAME_PORTS")?;
        if game_port_min > game_port_max {
            bail!("ABMPT_GAME_PORTS range is empty");
        }
        let rcon_port_base: u16 = env_or("ABMPT_RCON_PORT_BASE", "35000")
            .parse()
            .context("invalid ABMPT_RCON_PORT_BASE")?;
        let span = u32::from(game_port_max - game_port_min);
        if u32::from(rcon_port_base) + span > u32::from(u16::MAX) {
            bail!("ABMPT_RCON_PORT_BASE too high for the game port range");
        }
        let rcon_hi = rcon_port_base as u32 + span;
        if (rcon_port_base as u32) <= game_port_max as u32 && rcon_hi >= game_port_min as u32 {
            bail!("RCON port range overlaps the game port range");
        }

        let tls_enabled = match env_or("ABMPT_TLS", "on").trim().to_ascii_lowercase().as_str() {
            "on" | "true" | "1" | "yes" => true,
            "off" | "false" | "0" | "no" => false,
            other => bail!("ABMPT_TLS must be on or off, got '{other}'"),
        };

        let tls_sans: Vec<String> = env_or("ABMPT_TLS_SANS", "localhost,127.0.0.1")
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        // Java runtimes: ABMPT_JAVA_<label>=/path/to/java. Keeps room for more versions later.
        let mut javas = BTreeMap::new();
        for (k, v) in std::env::vars() {
            if let Some(label) = k.strip_prefix("ABMPT_JAVA_")
                && !label.is_empty()
                && label != "DEFAULT"
            {
                javas.insert(label.to_string(), PathBuf::from(v));
            }
        }
        if javas.is_empty() {
            javas.insert("25".to_string(), PathBuf::from("java"));
        }
        let default_java = env_or("ABMPT_JAVA_DEFAULT", "25");
        if !javas.contains_key(&default_java) {
            bail!("ABMPT_JAVA_DEFAULT={default_java} has no matching ABMPT_JAVA_{default_java}");
        }

        let max_upload_mb: u64 = env_or("ABMPT_MAX_UPLOAD_MB", "512")
            .parse()
            .context("invalid ABMPT_MAX_UPLOAD_MB")?;

        Ok(Self {
            data_dir,
            listen,
            game_port_min,
            game_port_max,
            rcon_port_base,
            tls_enabled,
            tls_sans,
            javas,
            default_java,
            boot_timeout: env_secs("ABMPT_BOOT_TIMEOUT_SECS", 600)?,
            stop_timeout: env_secs("ABMPT_STOP_TIMEOUT_SECS", 90)?,
            autostart_delay: env_secs("ABMPT_AUTOSTART_DELAY_SECS", 5)?,
            max_upload_bytes: max_upload_mb * 1024 * 1024,
            eula_accepted: env_or("ABMPT_EULA_ACCEPTED", "false").eq_ignore_ascii_case("true"),
            eula_accepted_at: env_or("ABMPT_EULA_ACCEPTED_AT", "unknown time"),
            ssh_enabled: match env_or("ABMPT_SSH", "off").trim().to_ascii_lowercase().as_str() {
                "on" | "true" | "1" | "yes" => true,
                "off" | "false" | "0" | "no" | "" => false,
                other => bail!("ABMPT_SSH must be on or off, got '{other}'"),
            },
            ssh_listen: env_or("ABMPT_SSH_LISTEN", "0.0.0.0:3302")
                .parse()
                .context("ABMPT_SSH_LISTEN must be host:port")?,
        })
    }

    pub fn rcon_port_for(&self, game_port: u16) -> u16 {
        self.rcon_port_base + (game_port - self.game_port_min)
    }

    pub fn paths(&self) -> DataPaths {
        DataPaths {
            root: self.data_dir.clone(),
        }
    }
}

/// Layout of the persistent data directory (the Docker volume).
#[derive(Debug, Clone)]
pub struct DataPaths {
    pub root: PathBuf,
}

impl DataPaths {
    pub fn tokens_file(&self) -> PathBuf {
        self.root.join("tokens.json")
    }
    pub fn tls_dir(&self) -> PathBuf {
        self.root.join("tls")
    }
    pub fn jars_dir(&self) -> PathBuf {
        self.root.join("jars")
    }
    pub fn uploads_dir(&self) -> PathBuf {
        self.root.join("uploads")
    }
    /// Staged downloads requested through file_download (kept 24h).
    pub fn downloads_dir(&self) -> PathBuf {
        self.root.join("downloads")
    }
    pub fn meta_dir(&self) -> PathBuf {
        self.root.join("meta")
    }
    pub fn instances_dir(&self) -> PathBuf {
        self.root.join("instances")
    }
    pub fn instance_dir(&self, name: &str) -> PathBuf {
        self.instances_dir().join(name)
    }
    pub fn backups_dir(&self, name: &str) -> PathBuf {
        self.root.join("backups").join(name)
    }
    /// SSH host key and admin keys (written by setup.sh).
    pub fn ssh_dir(&self) -> PathBuf {
        self.root.join("ssh")
    }
    pub fn audit_file(&self) -> PathBuf {
        self.root.join("audit").join("audit.jsonl")
    }
    /// Java runtimes downloaded on demand from Adoptium: `java/<feature>/bin/java`.
    pub fn java_dir(&self) -> PathBuf {
        self.root.join("java")
    }
    /// Cache of jars downloaded from Modrinth (default plugins), keyed by sha512.
    pub fn modrinth_cache_dir(&self) -> PathBuf {
        self.root.join("cache").join("modrinth")
    }

    /// Directories host users may be granted access to by setup.sh (POSIX ACLs). The data
    /// root then gets traverse permission for those users, so every other entry in it must
    /// stay closed on its own: see [`Self::ensure`].
    pub fn shared_dirs(&self) -> [PathBuf; 3] {
        [self.instances_dir(), self.jars_dir(), self.root.join("backups")]
    }

    fn private_dirs(&self) -> [PathBuf; 8] {
        [
            self.tls_dir(),
            self.ssh_dir(),
            self.uploads_dir(),
            self.downloads_dir(),
            self.meta_dir(),
            self.root.join("audit"),
            self.root.join("cache"),
            self.java_dir(),
        ]
    }

    pub fn ensure(&self) -> Result<()> {
        for d in self.shared_dirs() {
            std::fs::create_dir_all(&d).with_context(|| format!("create {}", d.display()))?;
        }
        for d in self.private_dirs() {
            std::fs::create_dir_all(&d).with_context(|| format!("create {}", d.display()))?;
            // Owner only, re-applied at every start: host users granted access by setup.sh
            // can traverse the data root, and must not reach tokens, keys or metadata.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700))
                    .with_context(|| format!("chmod {}", d.display()))?;
            }
        }
        std::fs::create_dir_all(self.modrinth_cache_dir())?;
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn private_dirs_closed_shared_dirs_untouched() {
        let d = tempfile::tempdir().unwrap();
        let p = DataPaths { root: d.path().to_path_buf() };
        std::fs::create_dir_all(p.meta_dir()).unwrap();
        std::fs::set_permissions(p.meta_dir(), std::fs::Permissions::from_mode(0o755)).unwrap();
        p.ensure().unwrap();
        let mode = |x: PathBuf| std::fs::metadata(x).unwrap().permissions().mode() & 0o777;
        for x in p.private_dirs() {
            assert_eq!(mode(x.clone()), 0o700, "{}", x.display());
        }
        assert!(p.modrinth_cache_dir().is_dir());
        for x in p.shared_dirs() {
            assert!(x.is_dir());
        }
    }
}
