//! MCP tool surface.

use std::sync::Arc;

use http::request::Parts;
use rmcp::{
    ServerHandler,
    handler::server::{router::tool::ToolRouter, tool::Extension, wrapper::Parameters},
    model::{ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    audit::Audit,
    auth::{Agent, TokenStore},
    instance::{Dimension, Instance, Manager},
    logs::Level,
};

#[derive(Clone)]
pub struct AbmptMcp {
    mgr: Arc<Manager>,
    audit: Arc<Audit>,
    /// Set only for the SSH (GUI) channel, together with the token_* tools.
    tokens: Option<Arc<TokenStore>>,
    tool_router: ToolRouter<Self>,
}

fn js<T: Serialize>(v: &T) -> anyhow::Result<String> {
    Ok(serde_json::to_string_pretty(v)?)
}

fn agent_of(parts: &Parts) -> String {
    parts
        .extensions
        .get::<Agent>()
        .map(|a| a.0.clone())
        .unwrap_or_else(|| "unknown".to_string())
}

// ------------------------------------------------------------------ parameter types

#[derive(Debug, Deserialize, JsonSchema)]
pub struct NameArg {
    /// Instance name.
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CoreJarImportArg {
    /// `upload_id` returned by `PUT /upload`.
    pub upload_id: String,
    /// Name to store the core jar under, e.g. `paper-1.21.10-120`. a-z, 0-9, '_' or '-'.
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CoreJarNameArg {
    /// Core jar name.
    pub name: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CreateArg {
    /// New instance name: 1-32 chars of a-z, 0-9, '_' or '-'.
    pub name: String,
    /// Name of a stored core jar (see core_jar_list).
    pub core_jar: String,
    /// Heap size, e.g. "2G" or "1536M" (min 512M).
    pub memory: String,
    /// Start this instance automatically when the MCP service starts. Default false.
    pub autostart: Option<bool>,
    /// Plugins to download from Modrinth (matching the core jar's Minecraft version and platform)
    /// into plugins/. Omit for all defaults: Paper/Folia ["freedomchat", "luckperms"], Velocity
    /// ["velocircon", "viaversion", "viabackwards", "luckperms"]; [] installs none (a proxy without
    /// velocircon has no console).
    pub default_plugins: Option<Vec<String>>,
    /// Create a backend server behind this Velocity proxy (an existing instance whose core jar
    /// is Velocity). The backend lives in the proxy's servers/ folder, listens on 127.0.0.1 only
    /// and uses modern forwarding. Omit for a standalone server or for the proxy itself.
    pub proxy: Option<String>,
    /// Java feature version: 8, 11, 17, 21 or 25 (see server_info). Omit or "auto" to pick the
    /// one the core's Minecraft version needs (1.12 and older 8, 1.13-1.16 11, 1.17-1.20.4 17,
    /// 1.20.5-1.21.x 21, 26.x 25). A missing runtime is downloaded from Adoptium first
    /// (Eclipse Temurin JRE, SHA-256 and GPG signature checked).
    pub java: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ProjectArg {
    /// "paper", "folia" or "velocity".
    pub project: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct CoreDownloadArg {
    /// "paper", "folia" or "velocity".
    pub project: String,
    /// Version id as listed by core_jar_versions, e.g. "1.16.5", "26.3". Omit for the newest
    /// version that has a STABLE build.
    pub version: Option<String>,
    /// Build number. Omit for the newest STABLE build of the version.
    pub build: Option<u32>,
    /// Also accept ALPHA/BETA builds. PaperMC strongly advises against unstable builds; only
    /// set this when the user asks for one. Default false.
    pub allow_unstable: Option<bool>,
    /// Core jar name to store it as. Default "<project>-<version>-<build>", e.g. "paper-1-16-5-794".
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct JavaArg {
    /// Java feature version: 8, 11, 17, 21 or 25.
    pub version: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UploadUrlArg {
    /// Name of the jar to upload, e.g. "LuckPerms-Bukkit-5.4.jar".
    pub filename: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FileDeleteArg {
    pub name: String,
    /// File or folder inside a plugin's data folder, e.g. "plugins/Matrix/motd/old".
    pub path: String,
    /// Must be true.
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DownloadArg {
    pub name: String,
    /// Files or folders relative to the instance folder, e.g. ["logs/latest.log"] or
    /// ["plugins/LuckPerms", "server.properties"]. More than one entry, or a folder, gives a zip.
    pub paths: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct UpdateArg {
    pub name: String,
    /// New heap size (instance must be stopped).
    pub memory: Option<String>,
    pub autostart: Option<bool>,
    /// New core jar name (instance must be stopped).
    pub core_jar: Option<String>,
    /// New Java feature version (8, 11, 17, 21, 25) or "auto" for the one the core jar needs;
    /// downloaded from Adoptium when missing (instance must be stopped).
    pub java: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeleteArg {
    pub name: String,
    /// Must be true. Deletion is permanent and cannot be undone.
    pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorldResetArg {
    pub name: String,
    /// Must be true. World data is deleted permanently, without backup.
    pub confirm: bool,
    /// Dimensions to reset: overworld, nether, end. Default: all three (a whole new world).
    pub dimensions: Option<Vec<Dimension>>,
    /// New level-seed for the new world (only with a full reset). Omit to keep the current
    /// server.properties value; an empty string means a random seed.
    pub seed: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PropertiesSetArg {
    pub name: String,
    /// Keys and new values, e.g. {"difficulty": "hard", "pvp": false, "view-distance": 12}.
    /// Only keys listed as settable by properties_get are accepted.
    pub values: serde_json::Map<String, Value>,
    /// Restart the instance if it is running so the changes apply now. Default false.
    pub restart: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ConsoleArg {
    pub name: String,
    /// Console command without leading slash, e.g. "list" or "lp user Steve info".
    pub command: String,
    /// "rcon" (default): run over RCON and return the output. "stdin": write the command to the
    /// server's console input and return at once; the output (including replies sent later, such
    /// as a LuckPerms editor link) only appears in the log, read it with logs_tail.
    pub via: Option<String>,
    /// Keep color codes (`§`) in the reply. Default false; for the desktop GUI.
    pub colors: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LevelArg {
    All,
    Info,
    Warn,
    Error,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct LogsArg {
    pub name: String,
    /// Number of log entries (default 100, max 1000). Stack traces count as one entry.
    pub lines: Option<usize>,
    /// Minimum level: all | info | warn | error. Default all.
    pub level: Option<LevelArg>,
    /// Only entries tagged with this plugin, e.g. "LuckPerms".
    pub plugin: Option<String>,
    /// Only entries containing this text (case-insensitive).
    pub contains: Option<String>,
    /// Keep colors: while the instance runs, read its live console output (ANSI colors, last 1000
    /// lines) instead of logs/latest.log. Default false; for the desktop GUI.
    pub colors: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DeployArg {
    pub name: String,
    /// `upload_id` returned by `PUT /upload`.
    pub upload_id: String,
    /// Restart the instance if it is running, then report whether the plugin loaded. Default false.
    pub restart: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct PluginArg {
    pub name: String,
    /// Plugin name as in plugin.yml (e.g. "LuckPerms"), not the file name.
    pub plugin: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RollbackArg {
    pub name: String,
    /// Plugin name as in plugin.yml.
    pub plugin: String,
    /// Restart the instance if running. Default false.
    pub restart: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FileListArg {
    pub name: String,
    /// Folder relative to the instance root. Default: root.
    pub path: Option<String>,
    /// How many folder levels to expand (1-5, default 2).
    pub depth: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FileArg {
    pub name: String,
    /// File path relative to the instance root, e.g. "plugins/LuckPerms/config.yml".
    pub path: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FileWriteArg {
    pub name: String,
    pub path: String,
    /// Full new file content. Lines still containing __ABMPT_REDACTED__ keep their stored value.
    pub content: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct FileEditArg {
    pub name: String,
    pub path: String,
    /// Exact text to replace, as shown by file_read. Must match exactly once.
    pub old_string: String,
    pub new_string: String,
}

// ------------------------------------------------------------------ helpers

/// Read-only tools the GUI calls periodically; not written to the audit log for it.
const POLL_UNAUDITED: &[&str] = &["instance_list", "instance_get", "logs_tail", "plugin_list", "instance_stats"];

/// The GUI, which reaches the service only over SSH (agent `ssh:...`). Token names cannot
/// contain ':', so no token holder matches.
fn is_polling_client(agent: &str) -> bool {
    agent.starts_with("ssh:")
}

impl AbmptMcp {
    /// The HTTPS endpoint (AI agents with tokens).
    pub fn new(mgr: Arc<Manager>, audit: Arc<Audit>) -> Self {
        Self {
            mgr,
            audit,
            tokens: None,
            tool_router: Self::tool_router(),
        }
    }

    /// The SSH channel (GUI with an admin key): every tool plus token management.
    pub fn new_admin(mgr: Arc<Manager>, audit: Arc<Audit>, tokens: Arc<TokenStore>) -> Self {
        Self {
            mgr,
            audit,
            tokens: Some(tokens),
            tool_router: Self::tool_router() + Self::admin_tool_router(),
        }
    }

    #[cfg(test)]
    pub fn tool_names(&self) -> Vec<String> {
        self.tool_router.list_all().into_iter().map(|t| t.name.to_string()).collect()
    }

    /// Config values that look secret are masked for AI agents, not for the GUI (admin key over
    /// SSH), whose users own those secrets. ABMPT's own secrets are redacted on both channels.
    fn mask_secrets(&self) -> bool {
        self.tokens.is_none()
    }

    fn token_store(&self) -> Result<&TokenStore, String> {
        self.tokens.as_deref().ok_or_else(|| "token management is only available to the GUI over SSH".to_string())
    }

    /// host:port the client reached the service at, when its Host header is one of the accepted
    /// names (ABMPT_TLS_SANS); otherwise the first non-local accepted name.
    fn public_host(&self, parts: &Parts) -> String {
        let c = &self.mgr.cfg;
        let port = c.listen.port();
        if let Some(h) = parts.headers.get(http::header::HOST).and_then(|v| v.to_str().ok()) {
            let name = h.rsplit_once(':').filter(|(_, p)| p.parse::<u16>().is_ok()).map_or(h, |(n, _)| n);
            let bare = name.trim_start_matches('[').trim_end_matches(']');
            if c.tls_sans.iter().any(|s| s.eq_ignore_ascii_case(bare)) {
                return format!("{name}:{port}");
            }
        }
        let host = c
            .tls_sans
            .iter()
            .find(|h| !matches!(h.as_str(), "localhost" | "127.0.0.1" | "::1"))
            .cloned()
            .unwrap_or_else(|| "localhost".into());
        let host = if host.contains(':') { format!("[{host}]") } else { host };
        format!("{host}:{port}")
    }

    /// MCP client entry for a new token, like the one setup.sh prints.
    fn mcp_entry(&self, token: &str) -> Value {
        let c = &self.mgr.cfg;
        let host = c
            .tls_sans
            .iter()
            .find(|h| !matches!(h.as_str(), "localhost" | "127.0.0.1" | "::1"))
            .cloned()
            .unwrap_or_else(|| "localhost".into());
        let scheme = if c.tls_enabled { "https" } else { "http" };
        let host = if host.contains(':') { format!("[{host}]") } else { host };
        json!({
            "abmpt": {
                "type": "http",
                "url": format!("{scheme}://{host}:{}/mcp", c.listen.port()),
                "headers": { "Authorization": format!("Bearer {token}") }
            }
        })
    }

    /// Run an operation: redact the output, record it in the audit log.
    async fn run(
        &self,
        parts: &Parts,
        action: &str,
        instance: Option<&str>,
        detail: Value,
        f: impl AsyncFnOnce(String) -> anyhow::Result<String>,
    ) -> Result<String, String> {
        let agent = agent_of(parts);
        let r = f(agent.clone())
            .await
            .map(|s| self.mgr.redactor.redact(&s))
            .map_err(|e| self.mgr.redactor.redact(&format!("{e:#}")));
        // The GUI polls these every few seconds; recording them would bury real operations.
        let poll = POLL_UNAUDITED.contains(&action) && is_polling_client(&agent);
        if !poll {
            self.audit.record(&agent, instance, action, detail, &r);
        }
        r
    }

    /// Like `run`, but holds the instance's exclusive lock for state-changing operations.
    async fn run_locked(
        &self,
        parts: &Parts,
        action: &str,
        name: &str,
        detail: Value,
        f: impl AsyncFnOnce(Arc<Instance>) -> anyhow::Result<String>,
    ) -> Result<String, String> {
        self.run(parts, action, Some(name), detail, async |agent| {
            let inst = self.mgr.get(name)?;
            let _guard = inst.acquire(&agent, action)?;
            f(inst).await
        })
        .await
    }
}

// ------------------------------------------------------------------ tools

#[tool_router]
impl AbmptMcp {
    #[tool(description = "Service overview: game port range, how to upload jars, available Java runtimes, limits. Call this first if unsure how to use the service.")]
    async fn server_info(&self, Extension(parts): Extension<Parts>) -> Result<String, String> {
        let c = &self.mgr.cfg;
        self.run(&parts, "server_info", None, json!({}), async |_| {
            js(&json!({
                "game_ports": format!("{}-{}", c.game_port_min, c.game_port_max),
                "java_runtimes": self.mgr.java.installed(),
                "java_downloadable": self.mgr.java.labels(),
                "default_java": c.default_java,
                "boot_timeout_secs": c.boot_timeout.as_secs(),
                "stop_timeout_secs": c.stop_timeout.as_secs(),
                "max_upload_mb": c.max_upload_bytes / 1024 / 1024,
                "upload": upload_help(c.tls_enabled, c.listen.port()),
                "workflow": WORKFLOW_HELP,
            }))
        })
        .await
    }

    #[tool(description = "List stored server core jars (Paper/Folia/Velocity) usable for instance_create.")]
    async fn core_jar_list(&self, Extension(parts): Extension<Parts>) -> Result<String, String> {
        self.run(&parts, "core_jar_list", None, json!({}), async |_| js(&self.mgr.jars.list()))
            .await
    }

    #[tool(description = "Store an uploaded Paper, Folia or Velocity jar as a named server core jar. Upload the file first with PUT /upload (see server_info).")]
    async fn core_jar_import(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<CoreJarImportArg>,
    ) -> Result<String, String> {
        self.run(
            &parts,
            "core_jar_import",
            None,
            json!({"upload_id": a.upload_id, "name": a.name}),
            async |agent| {
                let (up, path) = self.mgr.uploads.get(&a.upload_id)?;
                js(&self.mgr.jars.import(&a.name, &path, &up, &agent)?)
            },
        )
        .await
    }

    #[tool(description = "List the Paper, Folia or Velocity versions PaperMC offers for core_jar_download, newest first: support status, minimum Java, pre-release flag and number of builds.")]
    async fn core_jar_versions(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<ProjectArg>,
    ) -> Result<String, String> {
        self.run(&parts, "core_jar_versions", None, json!({"project": a.project}), async |_| {
            js(&self.mgr.fill.versions(a.project.trim()).await?)
        })
        .await
    }

    #[tool(description = "Download a Paper, Folia or Velocity jar from PaperMC (fill.papermc.io) and store it as a core jar, instead of uploading one. Takes the newest STABLE build unless a build is given; size and SHA-256 are checked. Returns the stored core jar and the Java version instance_create will pick for it.")]
    async fn core_jar_download(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<CoreDownloadArg>,
    ) -> Result<String, String> {
        self.run(
            &parts,
            "core_jar_download",
            None,
            json!({"project": a.project, "version": a.version, "build": a.build, "allow_unstable": a.allow_unstable, "name": a.name}),
            async |agent| {
                js(&self
                    .mgr
                    .download_core(
                        a.project.trim(),
                        a.version.as_deref().map(str::trim).filter(|v| !v.is_empty()),
                        a.build,
                        a.allow_unstable.unwrap_or(false),
                        a.name.as_deref(),
                        &agent,
                    )
                    .await?)
            },
        )
        .await
    }

    #[tool(description = "Delete a stored core jar that no instance uses.")]
    async fn core_jar_delete(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<CoreJarNameArg>,
    ) -> Result<String, String> {
        self.run(&parts, "core_jar_delete", None, json!({"name": a.name}), async |_| {
            let users: Vec<String> = self
                .mgr
                .all()
                .iter()
                .filter(|i| i.meta().core_jar == a.name)
                .map(|i| i.name.clone())
                .collect();
            if !users.is_empty() {
                anyhow::bail!("core jar '{}' is used by: {}", a.name, users.join(", "));
            }
            self.mgr.jars.delete(&a.name)?;
            Ok(format!("deleted core jar '{}'", a.name))
        })
        .await
    }

    #[tool(description = "List all instances with kind (server = Paper/Folia, velocity = proxy), proxy (for a backend server) or backends (for a proxy), status (created|stopped|initializing|starting|running|stopping), core jar, game port, memory, autostart, online players and installed plugins.")]
    async fn instance_list(&self, Extension(parts): Extension<Parts>) -> Result<String, String> {
        self.run(&parts, "instance_list", None, json!({}), async |_| js(&self.mgr.list().await))
            .await
    }

    #[tool(description = "Show one instance (same fields as instance_list).")]
    async fn instance_get(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<NameArg>,
    ) -> Result<String, String> {
        self.run(&parts, "instance_get", Some(&a.name), json!({}), async |_| {
            let i = self.mgr.get(&a.name)?;
            js(&self.mgr.summary(&i).await)
        })
        .await
    }

    #[tool(description = "Resource usage: host CPU count, load average and memory, and per instance the java process CPU (% of one core since the previous call), resident memory, threads, uptime and, for running servers, TPS: tps = Paper 1/5/15-minute averages, region_tps = Folia lowest/median/highest region.")]
    async fn instance_stats(&self, Extension(parts): Extension<Parts>) -> Result<String, String> {
        self.run(&parts, "instance_stats", None, json!({}), async |_| js(&self.mgr.stats().await))
            .await
    }

    #[tool(description = "Create a new instance. It is NOT started. A free game port is assigned automatically. The core jar decides the kind: Paper/Folia server or Velocity proxy. By default plugins are downloaded from Modrinth (version matching the core jar) into plugins/: FreedomChat + LuckPerms for Paper/Folia, Velocircon (RCON console) + ViaVersion + ViaBackwards + LuckPerms for Velocity; pass default_plugins=[] to skip them or a subset to pick. A plugin that cannot be downloaded is reported in default_plugins[].error and the instance is still created. Paper/Folia: server.properties is created with online-mode=false, enforce-secure-profile=false and difficulty=peaceful (properties_set before first boot). Velocity: velocity.toml is created with online-mode=false; bind, modern forwarding and [servers] are managed by the service. Velocity network: create the proxy first, then each backend with proxy=<proxy name> (Paper/Folia jar); backends listen on 127.0.0.1 only, players join through the proxy game port, and the proxy picks up new or deleted backends on its next start. Start and stop each instance on its own (backends before the proxy). The Minecraft EULA is accepted automatically because the operator agreed to it when installing the service.")]
    async fn instance_create(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<CreateArg>,
    ) -> Result<String, String> {
        self.run(
            &parts,
            "instance_create",
            Some(&a.name),
            json!({"core_jar": a.core_jar, "memory": a.memory, "autostart": a.autostart, "default_plugins": a.default_plugins, "proxy": a.proxy, "java": a.java}),
            async |agent| {
                let s = self
                    .mgr
                    .create(
                        &agent,
                        &a.name,
                        &a.core_jar,
                        &a.memory,
                        a.autostart.unwrap_or(false),
                        a.default_plugins.as_deref(),
                        a.proxy.as_deref(),
                        a.java.as_deref(),
                    )
                    .await?;
                js(&s)
            },
        )
        .await
    }

    #[tool(description = "Initialize an instance: boot it once (bound to 127.0.0.1 so no player can join) so the server and all plugins generate their config files, then shut it down cleanly. Reports generated files and boot errors. Can be repeated after deploying new plugins. Waits until done (first boot of a Paper jar can take minutes).")]
    async fn instance_initialize(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<NameArg>,
    ) -> Result<String, String> {
        self.run_locked(&parts, "instance_initialize", &a.name, json!({}), async |inst| {
            js(&self.mgr.initialize(&inst).await?)
        })
        .await
    }

    #[tool(description = "Change memory, autostart, core jar or Java version. Memory, core jar and Java require the instance to be stopped; changes apply on next start. A Java version not yet installed is downloaded from Adoptium first.")]
    async fn instance_update(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<UpdateArg>,
    ) -> Result<String, String> {
        self.run(
            &parts,
            "instance_update",
            Some(&a.name),
            json!({"memory": a.memory, "autostart": a.autostart, "core_jar": a.core_jar, "java": a.java}),
            async |agent| {
                let inst = self.mgr.get(&a.name)?;
                let _guard = inst.acquire(&agent, "instance_update")?;
                js(&self
                    .mgr
                    .update(&inst, a.memory.as_deref(), a.autostart, a.core_jar.as_deref(), a.java.as_deref(), &agent)
                    .await?)
            },
        )
        .await
    }

    #[tool(description = "Download a Java runtime (Eclipse Temurin JRE 8, 11, 17, 21 or 25) from Adoptium so instances can use it. Checks the size, SHA-256 and the GPG signature of Adoptium's signing key before unpacking. instance_create / instance_update do this on their own when needed; nothing happens if the version is already there.")]
    async fn java_install(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<JavaArg>,
    ) -> Result<String, String> {
        self.run(&parts, "java_install", None, json!({"version": a.version}), async |agent| {
            js(&self.mgr.java.ensure(a.version.trim(), &agent).await?)
        })
        .await
    }

    #[tool(description = "PERMANENTLY delete an instance and all its data (world, plugins, configs, logs, backups). A running instance is shut down first. A Velocity proxy can only be deleted after its backend servers. Cannot be undone. Requires confirm=true.")]
    async fn instance_delete(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<DeleteArg>,
    ) -> Result<String, String> {
        self.run_locked(&parts, "instance_delete", &a.name, json!({"confirm": a.confirm}), async |inst| {
            if !a.confirm {
                anyhow::bail!("deletion is permanent; call again with confirm=true if the user really wants this");
            }
            self.mgr.delete(&inst).await
        })
        .await
    }

    #[tool(description = "Paper/Folia only. PERMANENTLY delete the world of a STOPPED instance (no backup) so the next instance_start generates a new one. By default resets the whole world (all dimensions, level.dat, player data); or only some dimensions (overworld/nether/end), which regenerate with the same seed. Optionally set a new seed (full reset only). Plugins, plugin data and server configs are kept; a full reset also deletes the per-world paper-world.yml files (listed in the result) which come back with defaults on the next boot. Requires confirm=true.")]
    async fn world_reset(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<WorldResetArg>,
    ) -> Result<String, String> {
        self.run_locked(
            &parts,
            "world_reset",
            &a.name,
            json!({"confirm": a.confirm, "dimensions": a.dimensions, "seed": a.seed}),
            async |inst| {
                if !a.confirm {
                    anyhow::bail!(
                        "world deletion is permanent (no backup); call again with confirm=true if the user really wants this"
                    );
                }
                js(&self
                    .mgr
                    .world_reset(&inst, a.dimensions.as_deref(), a.seed.as_deref())
                    .await?)
            },
        )
        .await
    }

    #[tool(description = "Start an instance and wait until it has fully booted. Returns success/failure and errors seen during boot. Boots are queued: only one instance boots at a time.")]
    async fn instance_start(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<NameArg>,
    ) -> Result<String, String> {
        self.run_locked(&parts, "instance_start", &a.name, json!({}), async |inst| {
            js(&self.mgr.start(&inst).await?)
        })
        .await
    }

    #[tool(description = "Stop an instance gracefully (saves worlds). Force-kills only if it does not stop in time.")]
    async fn instance_stop(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<NameArg>,
    ) -> Result<String, String> {
        self.run_locked(&parts, "instance_stop", &a.name, json!({}), async |inst| {
            js(&self.mgr.stop(&inst).await)
        })
        .await
    }

    #[tool(description = "Restart an instance (graceful stop, then start) and wait until booted. Returns the boot result.")]
    async fn instance_restart(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<NameArg>,
    ) -> Result<String, String> {
        self.run_locked(&parts, "instance_restart", &a.name, json!({}), async |inst| {
            let (s, b) = self.mgr.restart(&inst).await?;
            js(&json!({"stop": s, "boot": b}))
        })
        .await
    }

    #[tool(description = "Run a server console command on a running instance and return its output (color codes removed). RCON credentials are handled internally. On a Velocity proxy RCON needs the velocircon plugin (installed by default). Commands that reply later (asynchronously) lose that reply over RCON; use via=\"stdin\" for them and read the output with logs_tail.")]
    async fn console_command(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<ConsoleArg>,
    ) -> Result<String, String> {
        self.run(
            &parts,
            "console_command",
            Some(&a.name),
            json!({"command": a.command, "via": a.via}),
            async |_| {
                let stdin = match a.via.as_deref().unwrap_or("rcon") {
                    "rcon" => false,
                    "stdin" => true,
                    v => anyhow::bail!("via must be \"rcon\" or \"stdin\", not \"{v}\""),
                };
                let inst = self.mgr.get(&a.name)?;
                self.mgr.console(&inst, &a.command, stdin, a.colors.unwrap_or(false)).await
            },
        )
        .await
    }

    #[tool(description = "Read the latest log entries of an instance (logs/latest.log). Filter by minimum level (e.g. error), by plugin tag, or by text. Output is size-limited.")]
    async fn logs_tail(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<LogsArg>,
    ) -> Result<String, String> {
        self.run(
            &parts,
            "logs_tail",
            Some(&a.name),
            json!({"lines": a.lines, "plugin": a.plugin, "contains": a.contains}),
            async |_| {
                let inst = self.mgr.get(&a.name)?;
                let level = match a.level {
                    None | Some(LevelArg::All) => Level::Debug,
                    Some(LevelArg::Info) => Level::Info,
                    Some(LevelArg::Warn) => Level::Warn,
                    Some(LevelArg::Error) => Level::Error,
                };
                self.mgr.logs_tail(
                    &inst,
                    a.lines.unwrap_or(100),
                    level,
                    a.plugin.as_deref(),
                    a.contains.as_deref(),
                    a.colors.unwrap_or(false),
                )
            },
        )
        .await
    }

    #[tool(description = "List installed plugins of an instance and the stored backups of previous versions.")]
    async fn plugin_list(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<NameArg>,
    ) -> Result<String, String> {
        self.run(&parts, "plugin_list", Some(&a.name), json!({}), async |_| {
            let inst = self.mgr.get(&a.name)?;
            let plugins = self.mgr.installed_plugins(&inst.name);
            let backups: Vec<Value> = plugins
                .iter()
                .map(|p| json!({"plugin": p.name, "backups": self.mgr.plugin_backups(&inst.name, &p.name)}))
                .collect();
            js(&json!({"installed": plugins, "backups": backups}))
        })
        .await
    }

    #[tool(description = "Deploy an uploaded plugin jar into plugins/, replacing any installed jar of the same plugin (by plugin.yml name, or velocity-plugin.json id on a Velocity proxy). Paper plugins only go to Paper/Folia servers and Velocity plugins only to proxies. The replaced jar is kept as a backup for plugin_rollback. With restart=true a running instance is restarted and the result tells whether the plugin loaded.")]
    async fn plugin_deploy(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<DeployArg>,
    ) -> Result<String, String> {
        self.run_locked(
            &parts,
            "plugin_deploy",
            &a.name,
            json!({"upload_id": a.upload_id, "restart": a.restart}),
            async |inst| {
                js(&self
                    .mgr
                    .plugin_deploy(&inst, &a.upload_id, a.restart.unwrap_or(false))
                    .await?)
            },
        )
        .await
    }

    #[tool(description = "Remove a plugin jar from plugins/ (kept as a backup; its config folder stays). Restart to unload it.")]
    async fn plugin_remove(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<PluginArg>,
    ) -> Result<String, String> {
        self.run_locked(&parts, "plugin_remove", &a.name, json!({"plugin": a.plugin}), async |inst| {
            self.mgr.plugin_remove(&inst, &a.plugin)
        })
        .await
    }

    #[tool(description = "Restore the most recent backup of a plugin (the previous version). The current version becomes a backup, so rolling back twice re-applies it.")]
    async fn plugin_rollback(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<RollbackArg>,
    ) -> Result<String, String> {
        self.run_locked(
            &parts,
            "plugin_rollback",
            &a.name,
            json!({"plugin": a.plugin, "restart": a.restart}),
            async |inst| {
                js(&self
                    .mgr
                    .plugin_rollback(&inst, &a.plugin, a.restart.unwrap_or(false))
                    .await?)
            },
        )
        .await
    }

    #[tool(description = "Paper/Folia only. Show the server.properties settings an agent may change: each key with its current value, type/allowed values, when it takes effect (restart or new_world) and a description. Also lists keys managed by the MCP service (not changeable) and other keys found in the file.")]
    async fn properties_get(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<NameArg>,
    ) -> Result<String, String> {
        self.run(&parts, "properties_get", Some(&a.name), json!({}), async |_| {
            let inst = self.mgr.get(&a.name)?;
            js(&self.mgr.properties_get(&inst, self.mask_secrets())?)
        })
        .await
    }

    #[tool(description = "Paper/Folia only. Change server.properties settings with validation (types, ranges, allowed values); nothing is written if any value is invalid. The previous file is backed up. Settings apply on the next start; with restart=true a running instance is restarted now. new_world settings (level-seed, level-type, ...) only apply to a newly generated world (world_reset). Use properties_get to see the supported keys.")]
    async fn properties_set(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<PropertiesSetArg>,
    ) -> Result<String, String> {
        self.run_locked(
            &parts,
            "properties_set",
            &a.name,
            json!({"values": a.values, "restart": a.restart}),
            async |inst| {
                js(&self
                    .mgr
                    .properties_set(&inst, &a.values, a.restart.unwrap_or(false))
                    .await?)
            },
        )
        .await
    }

    #[tool(description = "List files and folders inside an instance folder. World, log and cache folders are not expanded. A proxy servers/ folder (its backends) is not shown: use each backend own instance name.")]
    async fn file_list(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<FileListArg>,
    ) -> Result<String, String> {
        self.run(&parts, "file_list", Some(&a.name), json!({"path": a.path}), async |_| {
            let inst = self.mgr.get(&a.name)?;
            js(&self
                .mgr
                .files_list(&inst, a.path.as_deref().unwrap_or(""), a.depth.unwrap_or(2))?)
        })
        .await
    }

    #[tool(description = "Read a text config file inside an instance folder (server.properties, Paper configs, plugins/*/config.yml, ...). Values whose key names look secret (password, secret, token, *key, account-id, webhook, ...) are shown as __ABMPT_REDACTED__. This is best effort by key name, not a guarantee.")]
    async fn file_read(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<FileArg>,
    ) -> Result<String, String> {
        self.run(&parts, "file_read", Some(&a.name), json!({"path": a.path}), async |_| {
            let inst = self.mgr.get(&a.name)?;
            self.mgr.file_read(&inst, &a.path, self.mask_secrets())
        })
        .await
    }

    #[tool(description = "Stage files from an instance folder so you can download them over HTTP (e.g. logs, configs, crash reports, a world). paths are relative to the instance folder; absolute paths, '..' and symlinks leading outside are rejected, and symlinks inside folders are skipped. One regular file is staged as-is; several paths or any folder become one zip (paths inside are relative to the instance folder). Text config/log files are masked like file_read. Limit 2 GB before compression. The result has download_id and a curl command: GET /download/<id> with the same bearer token. Downloads expire after 24h. For a consistent world copy run 'save-all flush' or stop the instance first.")]
    async fn file_download(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<DownloadArg>,
    ) -> Result<String, String> {
        self.run(&parts, "file_download", Some(&a.name), json!({"paths": a.paths}), async |agent| {
            let inst = self.mgr.get(&a.name)?;
            js(&tokio::task::block_in_place(|| self.mgr.file_download(&inst, &agent, &a.paths, self.mask_secrets()))?)
        })
        .await
    }

    #[tool(description = "Write a whole text config file inside an instance folder. The previous version is backed up automatically. Lines left exactly as read with __ABMPT_REDACTED__ keep their stored secret; to set a secret, write its real value. MCP-managed keys (server-port, server-ip, enable-rcon, rcon.port, rcon.password) cannot be changed.")]
    async fn file_write(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<FileWriteArg>,
    ) -> Result<String, String> {
        // Content is not logged: it may contain secrets supplied by the user.
        self.run_locked(
            &parts,
            "file_write",
            &a.name,
            json!({"path": a.path, "bytes": a.content.len()}),
            async |inst| self.mgr.file_write(&inst, &a.path, &a.content),
        )
        .await
    }

    #[tool(description = "Delete a file or folder inside a plugin's data folder (plugins/<plugin>/..., or plugins/<plugin> itself), e.g. old or test configs. It is copied to the instance's backups first (folders up to 256 MB). Nothing outside plugins/ can be deleted; plugin jars directly in plugins/ go through plugin_remove; symbolic links are refused. Requires confirm=true.")]
    async fn file_delete(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<FileDeleteArg>,
    ) -> Result<String, String> {
        if !a.confirm {
            return Err("file_delete needs confirm=true (the file or folder is backed up first)".into());
        }
        self.run_locked(&parts, "file_delete", &a.name, json!({"path": a.path}), async |inst| {
            tokio::task::block_in_place(|| self.mgr.file_delete(&inst, &a.path))
        })
        .await
    }

    #[tool(description = "Get a one-time URL to upload one jar without using your token: curl --fail --upload-file <file.jar> '<url>' (plus --cacert <ca.crt> over HTTPS). The URL works once, for this file name, within 5 minutes; the reply is the same as PUT /upload (upload_id for core_jar_import or plugin_deploy). Treat the URL like a password until it is used.")]
    async fn upload_url(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<UploadUrlArg>,
    ) -> Result<String, String> {
        let agent = agent_of(&parts);
        let r = self.mgr.upload_tickets.issue(&agent, &a.filename).map_err(|e| format!("{e:#}"));
        // The audit log gets the file name, never the URL.
        let logged = r.as_ref().map(|(_, f)| format!("upload URL issued for '{f}'")).map_err(Clone::clone);
        self.audit.record(&agent, None, "upload_url", json!({"filename": a.filename}), &logged);
        let (ticket, filename) = r?;
        let c = &self.mgr.cfg;
        let (scheme, cacert) = if c.tls_enabled { ("https", "--cacert <ca.crt> ") } else { ("http", "") };
        let url = format!("{scheme}://{}/upload/once/{ticket}", self.public_host(&parts));
        js(&json!({
            "url": url,
            "filename": filename,
            "expires_in_seconds": crate::upload::TICKET_TTL.as_secs(),
            "single_use": true,
            "how_to_upload": format!("curl --fail {cacert}--upload-file '{filename}' '{url}'"),
        }))
        .map_err(|e| e.to_string())
    }

    #[tool(description = "Replace one exact snippet in a text config file (as shown by file_read). Safer than file_write for small changes. Same backup and secret rules as file_write.")]
    async fn file_edit(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<FileEditArg>,
    ) -> Result<String, String> {
        self.run_locked(&parts, "file_edit", &a.name, json!({"path": a.path}), async |inst| {
            self.mgr.file_edit(&inst, &a.path, &a.old_string, &a.new_string, self.mask_secrets())
        })
        .await
    }
}

/// `port`: the MCP port; the container listens on the published host port (compose maps it 1:1).
pub fn upload_help(tls: bool, port: u16) -> String {
    let (cacert, scheme) = if tls { ("--cacert <ca.crt> ", "https") } else { ("", "http") };
    format!(
        "Jars are uploaded with an HTTP PUT, not through tool arguments. Easiest: call upload_url with the \
file name and run the curl command it returns (one-time URL, no token needed). Or with your token: \
curl --fail {cacert}-H \"Authorization: Bearer $ABMPT_TOKEN\" --upload-file <file.jar> \
\"{scheme}://<host>:{port}/upload?filename=<file.jar>\" . The JSON response contains upload_id \
(valid 24h) for core_jar_import or plugin_deploy. Files are fetched from instances with file_download then GET /download/<id> with the same token. Keep the token in the ABMPT_TOKEN environment \
variable; never print it."
    )
}

pub const WORKFLOW_HELP: &str = "1) core_jar_download (or upload a jar + core_jar_import)  2) instance_create (picks the Java the core's version needs and downloads it if missing; installs FreedomChat + LuckPerms from Modrinth by default)  \
3) upload plugins + plugin_deploy  4) instance_initialize  5) properties_set / file_read / file_edit configs  \
6) instance_start  7) console_command / logs_tail / plugin_deploy(restart=true) / plugin_rollback  \
8) world_reset (instance stopped) for a fresh world  9) instance_delete when the user asks.  Velocity network: import a Velocity jar, instance_create the proxy, then instance_create each backend with proxy=<proxy>; start the backends, then the proxy; players join on the proxy game port.";

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TokenNameArg {
    /// Token (agent) name: 1-32 chars of a-z, 0-9, '_' or '-'.
    pub name: String,
}

/// Only on the SSH channel (see `new_admin`); the HTTPS endpoint never lists these.
#[tool_router(router = admin_tool_router)]
impl AbmptMcp {
    #[tool(description = "List AI agent tokens (names and creation time; never the token itself).")]
    async fn token_list(&self, Extension(parts): Extension<Parts>) -> Result<String, String> {
        let store = self.token_store()?;
        self.run(&parts, "token_list", None, json!({}), async |_| {
            let list: Vec<Value> = store
                .list()?
                .into_iter()
                .map(|t| json!({"name": t.name, "created": t.created}))
                .collect();
            js(&list)
        })
        .await
    }

    #[tool(description = "Create a token for an AI agent. The reply holds the token and a ready MCP client entry; it is shown only once and never stored in plain text.")]
    async fn token_create(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<TokenNameArg>,
    ) -> Result<String, String> {
        let store = self.token_store()?;
        let agent = agent_of(&parts);
        let r = store.create(&a.name).map_err(|e| format!("{e:#}"));
        // The audit log gets the outcome, never the token.
        let logged = r.as_ref().map(|_| format!("created token '{}'", a.name)).map_err(Clone::clone);
        self.audit.record(&agent, None, "token_create", json!({"name": a.name}), &logged);
        let token = r?;
        js(&json!({"name": a.name, "token": token, "mcp_entry": self.mcp_entry(&token)})).map_err(|e| e.to_string())
    }

    #[tool(description = "Revoke an AI agent's token; takes effect immediately.")]
    async fn token_revoke(
        &self,
        Extension(parts): Extension<Parts>,
        Parameters(a): Parameters<TokenNameArg>,
    ) -> Result<String, String> {
        let store = self.token_store()?;
        self.run(&parts, "token_revoke", None, json!({"name": a.name}), async |_| {
            store.revoke(&a.name)?;
            Ok(format!("revoked token '{}'", a.name))
        })
        .await
    }
}

// The instance's own router: the SSH channel adds the token_* tools (see new_admin).
#[tool_handler(router = self.tool_router)]
impl ServerHandler for AbmptMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_instructions(
            format!(
                "Manages Paper/Folia Minecraft test servers and Velocity proxies. Every operation goes through these tools; \
                 RCON passwords are handled internally and never needed. State-changing operations on one \
                 instance are exclusive: if another agent is busy with it you get an error naming them. \
                 {} Typical workflow: {WORKFLOW_HELP}",
                upload_help(self.mgr.cfg.tls_enabled, self.mgr.cfg.listen.port())
            ),
        )
    }
}
