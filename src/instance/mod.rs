//! Instance registry, lifecycle (create / init / start / stop / delete) and locking.

mod download;
mod files;
mod plugins;
mod process;
mod properties;
mod stats;
mod velocity;
mod world;

pub use download::Downloads;
pub use world::Dimension;

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex, RwLock},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use rand::RngCore;
use regex::Regex;
use serde::{Deserialize, Serialize};

use process::{ProcHandle, SpawnSpec};

use crate::{
    config::{Config, DataPaths},
    jarinfo,
    fill::{self, Fill},
    java::{self as javas, Javas},
    modrinth::{DefaultPluginResult, Modrinth, default_plugins_for},
    props,
    redact::Redactor,
    store::{CoreJars, Uploads},
    util::{self, validate_name},
};

/// Keys in server.properties owned by the MCP service.
pub const MANAGED_PROPS: &[&str] = &[
    "server-port",
    "server-ip",
    "enable-rcon",
    "rcon.port",
    "rcon.password",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstanceMeta {
    pub name: String,
    pub core_jar: String,
    pub memory: String,
    pub autostart: bool,
    pub game_port: u16,
    pub rcon_port: u16,
    /// Never returned to callers.
    pub rcon_password: String,
    pub java: String,
    pub initialized: bool,
    pub created_at: String,
    pub created_by: String,
    pub eula_accepted_by: String,
    /// Paper/Folia server or Velocity proxy (decided by the core jar at creation).
    #[serde(default)]
    pub kind: Kind,
    /// For a backend server: the Velocity proxy it belongs to. Its folder is then
    /// `instances/<proxy>/servers/<name>/` and it only listens on 127.0.0.1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Paper or Folia game server.
    #[default]
    Server,
    /// Velocity proxy.
    Velocity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Created but never initialized.
    Created,
    Stopped,
    Initializing,
    Starting,
    Running,
    Stopping,
}

struct Runtime {
    status: Status,
    proc: Option<Arc<ProcHandle>>,
    generation: u64,
    last_exit: Option<String>,
}

#[derive(Debug, Clone)]
struct BusyInfo {
    agent: String,
    op: String,
    since: String,
}

pub struct Instance {
    pub name: String,
    meta: Mutex<InstanceMeta>,
    rt: Mutex<Runtime>,
    busy: Mutex<Option<BusyInfo>>,
}

/// Held while a state-changing operation runs on an instance.
pub struct BusyGuard {
    inst: Arc<Instance>,
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        *self.inst.busy.lock().unwrap() = None;
    }
}

impl Instance {
    fn new(meta: InstanceMeta) -> Self {
        let status = if meta.initialized {
            Status::Stopped
        } else {
            Status::Created
        };
        Self {
            name: meta.name.clone(),
            meta: Mutex::new(meta),
            rt: Mutex::new(Runtime {
                status,
                proc: None,
                generation: 0,
                last_exit: None,
            }),
            busy: Mutex::new(None),
        }
    }

    pub fn meta(&self) -> InstanceMeta {
        self.meta.lock().unwrap().clone()
    }

    pub fn status(&self) -> Status {
        self.rt.lock().unwrap().status
    }

    fn set_status(&self, s: Status) {
        self.rt.lock().unwrap().status = s;
    }

    fn idle_status(&self) -> Status {
        if self.meta.lock().unwrap().initialized {
            Status::Stopped
        } else {
            Status::Created
        }
    }

    fn proc(&self) -> Option<Arc<ProcHandle>> {
        self.rt.lock().unwrap().proc.clone()
    }

    pub fn acquire(self: &Arc<Self>, agent: &str, op: &str) -> Result<BusyGuard> {
        let mut b = self.busy.lock().unwrap();
        if let Some(cur) = b.as_ref() {
            bail!(
                "instance '{}' is busy: '{}' requested by agent '{}' is in progress since {}. Try again after it finishes.",
                self.name,
                cur.op,
                cur.agent,
                cur.since
            );
        }
        *b = Some(BusyInfo {
            agent: agent.to_string(),
            op: op.to_string(),
            since: util::now_rfc3339(),
        });
        Ok(BusyGuard { inst: self.clone() })
    }

    fn busy_info(&self) -> Option<String> {
        self.busy
            .lock()
            .unwrap()
            .as_ref()
            .map(|b| format!("{} by {} since {}", b.op, b.agent, b.since))
    }
}

#[derive(Debug, Serialize)]
pub struct BootReport {
    pub ok: bool,
    pub status: Status,
    pub seconds: f64,
    pub game_port: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    pub error_count: usize,
    pub warning_count: usize,
    /// First error entries seen while booting (stack traces shortened).
    pub errors: Vec<String>,
    /// Last console lines, included only on failure.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub console_tail: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct StopReport {
    pub was_running: bool,
    pub forced_kill: bool,
    pub seconds: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct InitReport {
    pub ok: bool,
    pub boot: BootReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shutdown: Option<StopReport>,
    pub new_config_files: Vec<String>,
    pub modified_config_files: Vec<String>,
    pub status: Status,
}

#[derive(Debug, Serialize)]
pub struct InstanceSummary {
    pub name: String,
    /// "server" (Paper/Folia) or "velocity" (proxy).
    pub kind: Kind,
    /// Backend server: the proxy it belongs to (only reachable through that proxy).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    /// Proxy: its backend servers.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub backends: Vec<String>,
    pub status: Status,
    pub core_jar: String,
    pub game_port: u16,
    pub memory: String,
    pub autostart: bool,
    pub java: String,
    pub online_players: Option<u32>,
    pub plugins: Vec<plugins::InstalledPlugin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub busy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_exit: Option<String>,
}

/// server.properties values written when an instance is created (not enforced afterwards).
pub const DEFAULT_PROPS: &[(&str, &str)] = &[
    ("online-mode", "false"),
    ("enforce-secure-profile", "false"),
    ("difficulty", "peaceful"),
];

#[derive(Debug, Serialize)]
pub struct CoreDownloadReport {
    pub core_jar: crate::store::CoreJar,
    pub build: fill::Build,
    /// The same file was already stored under this name.
    pub already_present: bool,
    /// Java feature version instance_create will pick for this core ("auto").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub java: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct CreateReport {
    #[serde(flatten)]
    pub instance: InstanceSummary,
    pub default_plugins: Vec<DefaultPluginResult>,
    pub note: String,
}

pub struct Manager {
    pub cfg: Config,
    pub paths: DataPaths,
    pub jars: CoreJars,
    pub uploads: Uploads,
    pub downloads: Downloads,
    pub upload_tickets: crate::upload::Tickets,
    pub redactor: Redactor,
    modrinth: Modrinth,
    /// Java runtimes: built in, or downloaded from Adoptium on first use.
    pub java: Javas,
    /// Paper / Folia / Velocity jars from PaperMC.
    pub fill: Fill,
    instances: RwLock<BTreeMap<String, Arc<Instance>>>,
    /// Serialises server boots so only one instance starts at a time.
    boot_queue: tokio::sync::Mutex<()>,
    /// Serialises create/delete (name + port allocation).
    registry_lock: tokio::sync::Mutex<()>,
    /// Recent replies of status commands (`list`, `glist`, `tps`), keyed by (instance, command).
    status_cache: Mutex<HashMap<StatusKey, (Instant, String)>>,
}

/// (instance name, status command).
type StatusKey = (String, &'static str);

/// How long a status command reply is reused. Every RCON connection writes two lines to the
/// server log, and the TUI and GUI poll every few seconds.
const STATUS_CACHE_TTL: Duration = Duration::from_secs(10);

static MEMORY_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([1-9][0-9]{0,5})([MG])$").unwrap());

pub fn normalize_memory(m: &str) -> Result<String> {
    let up = m.trim().to_ascii_uppercase();
    let up = up.trim_end_matches('B').to_string();
    let c = MEMORY_RE
        .captures(&up)
        .with_context(|| format!("invalid memory '{m}': use e.g. 2G or 1536M"))?;
    let n: u64 = c[1].parse()?;
    let mb = if &c[2] == "G" { n * 1024 } else { n };
    if mb < 512 {
        bail!("memory must be at least 512M");
    }
    Ok(up)
}

/// Paper `list` ("There are 0 of a max of 20") and Velocity `glist`
/// ("0 players are currently connected to the proxy.").
static PLAYERS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)there are (\d+)|(\d+)\s*(?:/|of a max)|(\d+) players? (?:is|are) currently connected").unwrap()
});

impl Manager {
    pub fn new(cfg: Config, redactor: Redactor) -> Result<Arc<Self>> {
        let paths = cfg.paths();
        paths.ensure()?;
        let mgr = Self {
            jars: CoreJars::new(paths.jars_dir()),
            uploads: Uploads::new(paths.uploads_dir()),
            downloads: Downloads::new(paths.downloads_dir()),
            upload_tickets: Default::default(),
            modrinth: Modrinth::new(paths.modrinth_cache_dir())?,
            java: Javas::new(cfg.javas.clone(), paths.java_dir())?,
            fill: Fill::new()?,
            paths,
            cfg,
            redactor,
            instances: RwLock::new(BTreeMap::new()),
            boot_queue: tokio::sync::Mutex::new(()),
            registry_lock: tokio::sync::Mutex::new(()),
            status_cache: Mutex::new(HashMap::new()),
        };
        mgr.load()?;
        Ok(Arc::new(mgr))
    }

    /// Download a Paper, Folia or Velocity build from PaperMC and store it as a core jar.
    pub async fn download_core(
        &self,
        project: &str,
        version: Option<&str>,
        build: Option<u32>,
        allow_unstable: bool,
        name: Option<&str>,
        agent: &str,
    ) -> Result<CoreDownloadReport> {
        let b = self.fill.resolve(project, version, build, allow_unstable).await?;
        let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => n.to_string(),
            None => fill::default_name(&b),
        };
        validate_name("core jar", &name)?;
        let java = if project == "velocity" { None } else { javas::feature_for_minecraft(&b.version) };
        if self.jars.exists(&name) {
            let same = self.jars.list().into_iter().find(|j| j.name == name).filter(|j| j.sha256 == b.sha256);
            return match same {
                Some(core_jar) => Ok(CoreDownloadReport { core_jar, build: b, already_present: true, java }),
                None => bail!("core jar '{name}' already exists with other content; choose another name"),
            };
        }
        let id = self.uploads.new_id();
        let tmp = self.uploads.temp_path(&id);
        let result = async {
            self.fill.download(&b, &tmp, self.cfg.max_upload_bytes).await?;
            let info = jarinfo::server_jar_info(&tmp).context("the downloaded file is not a Paper, Folia or Velocity jar")?;
            if info.loader != project {
                bail!("the downloaded jar is {}, not {project}", info.loader);
            }
            let up = crate::store::UploadMeta {
                upload_id: id.clone(),
                filename: b.file.clone(),
                size: b.size,
                sha256: b.sha256.clone(),
                uploaded_by: agent.to_string(),
                uploaded_at: util::now_rfc3339(),
            };
            self.jars.import(&name, &tmp, &up, agent)
        }
        .await;
        let _ = std::fs::remove_file(&tmp);
        Ok(CoreDownloadReport { core_jar: result?, build: b, already_present: false, java })
    }

    /// The Java to use: as requested, or for "auto"/none the one the core's Minecraft version
    /// needs (Velocity and unknown versions: the default).
    fn pick_java(&self, requested: Option<&str>, server: Option<&jarinfo::ServerJar>) -> String {
        match requested.map(str::trim) {
            Some(l) if !l.is_empty() && !l.eq_ignore_ascii_case("auto") => l.to_string(),
            _ => server
                .filter(|s| !s.is_velocity())
                .and_then(|s| javas::feature_for_minecraft(&s.game_version))
                .map(|f| f.to_string())
                .filter(|l| self.java.check_label(l).is_ok())
                .unwrap_or_else(|| self.cfg.default_java.clone()),
        }
    }

    fn meta_path(&self, name: &str) -> PathBuf {
        self.paths.meta_dir().join(format!("{name}.json"))
    }

    fn load(&self) -> Result<()> {
        let mut map = self.instances.write().unwrap();
        for e in std::fs::read_dir(self.paths.meta_dir())?.flatten() {
            let p = e.path();
            if p.extension().is_none_or(|x| x != "json") {
                continue;
            }
            match std::fs::read(&p)
                .map_err(anyhow::Error::from)
                .and_then(|b| Ok(serde_json::from_slice::<InstanceMeta>(&b)?))
            {
                Ok(mut m) => {
                    self.redactor.add(&m.rcon_password);
                    // Started before a normal start marked it (older versions only did so in
                    // instance_initialize): the server writes logs/ when it boots.
                    if !m.initialized && self.paths.instance_dir(&m.name).join("logs").is_dir() {
                        m.initialized = true;
                        if let Err(err) = self.save_meta(&m) {
                            tracing::warn!("{}: could not mark as initialized: {err:#}", m.name);
                        }
                    }
                    if m.kind == Kind::Velocity
                        && let Ok(s) = std::fs::read_to_string(
                            self.paths.instance_dir(&m.name).join(velocity::SECRET_FILE),
                        )
                    {
                        self.redactor.add(s.trim());
                    }
                    map.insert(m.name.clone(), Arc::new(Instance::new(m)));
                }
                Err(err) => tracing::error!("skipping {}: {err:#}", p.display()),
            }
        }
        tracing::info!("loaded {} instance(s)", map.len());
        Ok(())
    }

    fn save_meta(&self, m: &InstanceMeta) -> Result<()> {
        util::write_private(&self.meta_path(&m.name), &serde_json::to_vec_pretty(m)?)
    }

    /// After the first successful boot: the instance is no longer "created" once it stops.
    fn mark_initialized(&self, inst: &Instance) {
        let mut m = inst.meta();
        if m.initialized {
            return;
        }
        m.initialized = true;
        match self.save_meta(&m) {
            Ok(()) => *inst.meta.lock().unwrap() = m,
            Err(err) => tracing::warn!("{}: could not mark as initialized: {err:#}", inst.name),
        }
    }

    pub fn get(&self, name: &str) -> Result<Arc<Instance>> {
        self.instances
            .read()
            .unwrap()
            .get(name)
            .cloned()
            .with_context(|| format!("instance '{name}' not found"))
    }

    /// Folder of an instance: `instances/<name>/`, or `instances/<proxy>/servers/<name>/` for
    /// a backend server of a Velocity proxy.
    pub fn dir(&self, name: &str) -> PathBuf {
        let proxy = self.instances.read().unwrap().get(name).and_then(|i| i.meta().proxy);
        self.dir_for(name, proxy.as_deref())
    }

    fn dir_for(&self, name: &str, proxy: Option<&str>) -> PathBuf {
        match proxy {
            Some(p) => self.paths.instance_dir(p).join(velocity::SERVERS_DIR).join(name),
            None => self.paths.instance_dir(name),
        }
    }

    /// Subfolder of an instance that its file tools must not reach: a proxy's backends.
    pub fn hidden_dir(&self, inst: &Instance) -> Option<PathBuf> {
        (inst.meta().kind == Kind::Velocity)
            .then(|| self.paths.instance_dir(&inst.name).join(velocity::SERVERS_DIR))
    }

    /// Backend servers of a proxy, sorted by name: (name, game port).
    fn backends_of(&self, proxy: &str) -> Vec<(String, u16)> {
        self.all()
            .iter()
            .map(|i| i.meta())
            .filter(|m| m.proxy.as_deref() == Some(proxy))
            .map(|m| (m.name, m.game_port))
            .collect()
    }

    fn require_server(inst: &Instance, what: &str) -> Result<()> {
        if inst.meta().kind == Kind::Velocity {
            bail!(
                "'{}' is a Velocity proxy: {what} only applies to Paper/Folia servers (edit velocity.toml with file_read / file_edit instead)",
                inst.name
            );
        }
        Ok(())
    }

    pub fn all(&self) -> Vec<Arc<Instance>> {
        self.instances.read().unwrap().values().cloned().collect()
    }

    // ---------------------------------------------------------------- listing

    async fn online_players(&self, inst: &Instance) -> Option<u32> {
        if inst.status() != Status::Running {
            return None;
        }
        let m = inst.meta();
        let cmd = match m.kind {
            Kind::Server => "list",
            Kind::Velocity if self.has_rcon_plugin(&m.name) => "glist",
            Kind::Velocity => return None,
        };
        let out = self.status_rcon(&m, cmd).await?;
        let c = PLAYERS_RE.captures(&out)?;
        c.get(1).or(c.get(2)).or(c.get(3))?.as_str().parse().ok()
    }

    pub async fn summary(&self, inst: &Arc<Instance>) -> InstanceSummary {
        let m = inst.meta();
        let (status, last_exit) = {
            let rt = inst.rt.lock().unwrap();
            (rt.status, rt.last_exit.clone())
        };
        InstanceSummary {
            name: m.name.clone(),
            kind: m.kind,
            proxy: m.proxy.clone(),
            backends: self.backends_of(&m.name).into_iter().map(|(n, _)| n).collect(),
            status,
            core_jar: m.core_jar.clone(),
            game_port: m.game_port,
            memory: m.memory.clone(),
            autostart: m.autostart,
            java: m.java.clone(),
            online_players: self.online_players(inst).await,
            plugins: self.installed_plugins(&m.name),
            busy: inst.busy_info(),
            last_exit,
        }
    }

    pub async fn list(&self) -> Vec<InstanceSummary> {
        let mut out = Vec::new();
        for i in self.all() {
            out.push(self.summary(&i).await);
        }
        out
    }

    // ---------------------------------------------------------------- create

    #[allow(clippy::too_many_arguments)]
    pub async fn create(
        &self,
        agent: &str,
        name: &str,
        core_jar: &str,
        memory: &str,
        autostart: bool,
        default_plugins: Option<&[String]>,
        proxy: Option<&str>,
        java: Option<&str>,
    ) -> Result<CreateReport> {
        validate_name("instance", name)?;
        if !self.cfg.eula_accepted {
            bail!(
                "the operator has not accepted the Minecraft EULA (https://aka.ms/MinecraftEULA) for this service. \
                 Ask the user to run setup.sh on the host (or set ABMPT_EULA_ACCEPTED=true after agreeing) and restart the container."
            );
        }
        let memory = normalize_memory(memory)?;
        if !self.jars.exists(core_jar) {
            bail!("core jar '{core_jar}' not found; see core_jar_list / core_jar_import");
        }
        let server = jarinfo::server_jar_info(&self.jars.path(core_jar));
        let kind = if server.as_ref().is_some_and(jarinfo::ServerJar::is_velocity) {
            Kind::Velocity
        } else {
            Kind::Server
        };
        // Before anything is written: a failed Java download leaves no half-made instance.
        let java = self.pick_java(java, server.as_ref());
        let java_install = self.java.ensure(&java, agent).await?;
        if let Some(p) = proxy {
            let pi = self
                .get(p)
                .with_context(|| format!("proxy '{p}' not found; create the Velocity proxy first"))?;
            if pi.meta().kind != Kind::Velocity {
                bail!("'{p}' is not a Velocity proxy");
            }
            if kind == Kind::Velocity {
                bail!("a backend server behind proxy '{p}' needs a Paper/Folia core jar, not Velocity");
            }
        }
        let defaults = default_plugins_for(server.as_ref());
        let wanted: Vec<(&str, &str)> = match default_plugins {
            None => defaults.to_vec(),
            Some(list) => {
                let mut out = Vec::new();
                for k in list {
                    let k = k.trim().to_ascii_lowercase();
                    let Some(e) = defaults.iter().find(|(key, _)| *key == k) else {
                        bail!(
                            "unknown default plugin '{k}' for this core jar; allowed: {}",
                            defaults.iter().map(|(k, _)| *k).collect::<Vec<_>>().join(", ")
                        );
                    };
                    if !out.contains(e) {
                        out.push(*e);
                    }
                }
                out
            }
        };
        if self.instances.read().unwrap().contains_key(name) || self.paths.instance_dir(name).exists() {
            bail!("an instance named '{name}' already exists");
        }

        // Download default plugins before taking the registry lock (network can be slow).
        let mut results: Vec<DefaultPluginResult> = Vec::new();
        let mut fetched = Vec::new();
        if !wanted.is_empty() {
            match &server {
                None => {
                    for (k, _) in &wanted {
                        results.push(DefaultPluginResult {
                            plugin: k.to_string(),
                            installed: false,
                            version: None,
                            file: None,
                            error: Some(format!(
                                "cannot detect the Minecraft version of '{core_jar}' (no META-INF/versions.list); install it manually with plugin_deploy"
                            )),
                        });
                    }
                }
                Some(server) => {
                    let jobs = wanted.iter().map(|(k, slug)| self.modrinth.fetch(k, slug, server));
                    for ((k, _), r) in wanted.iter().zip(futures::future::join_all(jobs).await) {
                        match r {
                            Ok(f) => fetched.push(f),
                            Err(e) => results.push(DefaultPluginResult {
                                plugin: k.to_string(),
                                installed: false,
                                version: None,
                                file: None,
                                error: Some(format!("{e:#}; install it manually with plugin_deploy")),
                            }),
                        }
                    }
                }
            }
        }

        let _g = self.registry_lock.lock().await;
        if self.instances.read().unwrap().contains_key(name) || self.paths.instance_dir(name).exists() {
            bail!("an instance named '{name}' already exists");
        }
        if let Some(p) = proxy
            && self.get(p).is_err()
        {
            bail!("proxy '{p}' was deleted meanwhile");
        }
        if self.dir_for(name, proxy).exists() {
            bail!("folder of '{name}' already exists");
        }
        let used: Vec<u16> = self.all().iter().map(|i| i.meta().game_port).collect();
        let game_port = (self.cfg.game_port_min..=self.cfg.game_port_max)
            .find(|p| !used.contains(p))
            .with_context(|| {
                format!(
                    "no free game port: all {} ports in {}-{} are in use. Delete an instance first.",
                    self.cfg.game_port_max - self.cfg.game_port_min + 1,
                    self.cfg.game_port_min,
                    self.cfg.game_port_max
                )
            })?;
        let mut pw = [0u8; 24];
        rand::rng().fill_bytes(&mut pw);
        let meta = InstanceMeta {
            name: name.to_string(),
            core_jar: core_jar.to_string(),
            memory,
            autostart,
            game_port,
            rcon_port: self.cfg.rcon_port_for(game_port),
            rcon_password: hex::encode(pw),
            java: java.clone(),
            initialized: false,
            created_at: util::now_rfc3339(),
            created_by: agent.to_string(),
            eula_accepted_by: format!("operator (setup, {})", self.cfg.eula_accepted_at),
            kind,
            proxy: proxy.map(str::to_string),
        };

        let dir = self.dir_for(name, proxy);
        let mut secret = None;
        let res: Result<()> = (|| {
            std::fs::create_dir_all(dir.join("plugins"))?;
            match kind {
                Kind::Server => {
                    std::fs::write(
                        dir.join("eula.txt"),
                        format!(
                            "# EULA (https://aka.ms/MinecraftEULA) accepted by the service operator during setup ({}).\n# Instance created by agent '{agent}' at {}\neula=true\n",
                            self.cfg.eula_accepted_at, meta.created_at
                        ),
                    )?;
                    let mut base = format!("#Minecraft server properties\nmotd={name}\n");
                    for (k, v) in DEFAULT_PROPS {
                        base.push_str(&format!("{k}={v}\n"));
                    }
                    let local = proxy.is_some();
                    std::fs::write(dir.join("server.properties"), self.managed_props(&base, &meta, local))?;
                }
                Kind::Velocity => {
                    std::fs::create_dir_all(dir.join(velocity::SERVERS_DIR))?;
                    let mut s = [0u8; 24];
                    rand::rng().fill_bytes(&mut s);
                    let s = hex::encode(s);
                    util::write_private(&dir.join(velocity::SECRET_FILE), s.as_bytes())?;
                    secret = Some(s);
                    let toml = jarinfo::velocity_default_config(&self.jars.path(core_jar))?;
                    let toml = velocity::with_create_defaults(&toml)?;
                    let toml = velocity::managed_toml(&toml, &format!("0.0.0.0:{game_port}"), &[])?;
                    std::fs::write(dir.join("velocity.toml"), toml)?;
                }
            }
            for f in &fetched {
                std::fs::copy(&f.path, dir.join("plugins").join(&f.filename))?;
            }
            self.save_meta(&meta)?;
            Ok(())
        })();
        if let Err(e) = res {
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::remove_file(self.meta_path(name));
            return Err(e);
        }
        for f in fetched {
            results.push(DefaultPluginResult {
                plugin: f.key,
                installed: true,
                version: Some(f.version),
                file: Some(f.filename),
                error: None,
            });
        }
        let order = |k: &str| defaults.iter().position(|(d, _)| *d == k);
        results.sort_by_key(|r| order(&r.plugin));
        self.redactor.add(&meta.rcon_password);
        if let Some(s) = &secret {
            self.redactor.add(s);
        }
        let inst = Arc::new(Instance::new(meta));
        self.instances
            .write()
            .unwrap()
            .insert(name.to_string(), inst.clone());
        let mut note = match (kind, proxy) {
            (Kind::Velocity, _) => format!(
                "Velocity proxy: players join on game port {game_port}. Defaults written to velocity.toml: online-mode=false, force-key-authentication=false; \
                 bind, modern forwarding and [servers] are managed by the service. Create backend servers with instance_create proxy=\"{name}\"."
            ),
            (Kind::Server, Some(p)) => format!(
                "Backend server of proxy '{p}': it only listens on 127.0.0.1 and accepts players through the proxy (modern forwarding is configured on every start). \
                 Restart '{p}' to add it to the proxy's [servers]. Defaults written to server.properties: online-mode=false, enforce-secure-profile=false, difficulty=peaceful."
            ),
            (Kind::Server, None) => String::from(
                "Defaults written to server.properties: online-mode=false, enforce-secure-profile=false, difficulty=peaceful (change with properties_set before first boot).",
            ),
        };
        if let Some(rel) = &java_install.release {
            note.push_str(&format!(" Java {java} ({rel}) was downloaded from Adoptium and verified."));
        }
        if results.iter().any(|r| !r.installed) {
            note.push_str(" Some default plugins were not installed; see default_plugins[].error.");
        }
        if kind == Kind::Velocity && !results.iter().any(|r| r.installed && r.plugin == velocity::RCON_PLUGIN) {
            note.push_str(" Without the velocircon plugin console_command is unavailable on this proxy; use logs_tail.");
        }
        Ok(CreateReport { instance: self.summary(&inst).await, default_plugins: results, note })
    }


    fn managed_props(&self, text: &str, m: &InstanceMeta, local_only: bool) -> String {
        props::set_many(
            text,
            &[
                ("server-port", m.game_port.to_string()),
                (
                    "server-ip",
                    if local_only { "127.0.0.1".into() } else { String::new() },
                ),
                ("enable-rcon", "true".into()),
                ("rcon.port", m.rcon_port.to_string()),
                ("rcon.password", m.rcon_password.clone()),
                (properties::FORCED_PROPS[0].0, properties::FORCED_PROPS[0].1.into()),
                (properties::FORCED_PROPS[1].0, properties::FORCED_PROPS[1].1.into()),
            ],
        )
    }

    /// Rewrite the service-owned settings before a boot (and after initializing).
    /// `local_only`: listen on 127.0.0.1 only (initialization). Backends of a proxy always do.
    fn apply_managed_props(&self, m: &InstanceMeta, local_only: bool) -> Result<()> {
        let dir = self.dir(&m.name);
        match m.kind {
            Kind::Server => {
                let p = dir.join("server.properties");
                let cur = std::fs::read_to_string(&p).unwrap_or_default();
                let new = self.managed_props(&cur, m, local_only || m.proxy.is_some());
                if new != cur {
                    util::write_atomic(&p, new.as_bytes())?;
                }
                if let Some(proxy) = &m.proxy {
                    let secret = self.forwarding_secret(proxy)?;
                    let p = dir.join("config").join("paper-global.yml");
                    let cur = std::fs::read_to_string(&p).unwrap_or_default();
                    if let Some(new) = velocity::paper_global_velocity(&cur, &secret)? {
                        util::write_atomic(&p, new.as_bytes())?;
                    }
                }
            }
            Kind::Velocity => {
                let p = dir.join("velocity.toml");
                let cur = std::fs::read_to_string(&p).context("velocity.toml is missing")?;
                let host = if local_only { "127.0.0.1" } else { "0.0.0.0" };
                let new = velocity::managed_toml(&cur, &format!("{host}:{}", m.game_port), &self.backends_of(&m.name))?;
                if new != cur {
                    util::write_atomic(&p, new.as_bytes())?;
                }
                let sp = dir.join(velocity::SECRET_FILE);
                if std::fs::read_to_string(&sp).map(|s| s.trim().is_empty()).unwrap_or(true) {
                    bail!("{} of proxy '{}' is missing or empty", velocity::SECRET_FILE, m.name);
                }
            }
        }
        Ok(())
    }

    fn forwarding_secret(&self, proxy: &str) -> Result<String> {
        let p = self.paths.instance_dir(proxy).join(velocity::SECRET_FILE);
        let s = std::fs::read_to_string(&p)
            .with_context(|| format!("cannot read the forwarding secret of proxy '{proxy}'"))?;
        let s = s.trim().to_string();
        if s.is_empty() {
            bail!("the forwarding secret of proxy '{proxy}' is empty");
        }
        self.redactor.add(&s);
        Ok(s)
    }

    /// Environment for the child process: Velocircon reads its RCON settings from it, so the
    /// password never has to be written to plugins/velocircon/rcon.yml.
    fn child_env(m: &InstanceMeta) -> Vec<(String, String)> {
        if m.kind != Kind::Velocity {
            return Vec::new();
        }
        [
            ("VELOCIRCON__ENABLE", "true".to_string()),
            ("VELOCIRCON__HOST", "127.0.0.1".to_string()),
            ("VELOCIRCON__PORT", m.rcon_port.to_string()),
            ("VELOCIRCON__PASSWORD", m.rcon_password.clone()),
            ("VELOCIRCON__COLORS", "false".to_string()),
            ("VELOCIRCON__PERMISSIONS__LUCK_PERMS__ENABLE", "false".to_string()),
            ("VELOCIRCON__PERMISSIONS__REGEX__ENABLE", "false".to_string()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect()
    }

    /// RCON command: Paper/Folia built-in RCON, or Velocircon on a proxy.
    /// Output of a read-only status command (colors removed), reused for STATUS_CACHE_TTL.
    /// None when RCON fails or takes longer than 3 seconds.
    pub(super) async fn status_rcon(&self, m: &InstanceMeta, cmd: &'static str) -> Option<String> {
        let key = (m.name.clone(), cmd);
        if let Some((at, out)) = self.status_cache.lock().unwrap().get(&key)
            && at.elapsed() < STATUS_CACHE_TTL
        {
            return Some(out.clone());
        }
        let out = tokio::time::timeout(Duration::from_secs(3), Self::rcon(m, cmd)).await.ok()?.ok()?;
        let out = util::strip_colors(&out);
        let mut c = self.status_cache.lock().unwrap();
        c.retain(|_, (at, _)| at.elapsed() < STATUS_CACHE_TTL);
        c.insert(key, (Instant::now(), out.clone()));
        Some(out)
    }

    async fn rcon(m: &InstanceMeta, cmd: &str) -> Result<String> {
        match m.kind {
            Kind::Server => crate::rcon::exec(m.rcon_port, &m.rcon_password, cmd).await,
            Kind::Velocity => crate::rcon::exec_async_server(m.rcon_port, &m.rcon_password, cmd).await,
        }
    }

    /// Whether `name` is a Velocity proxy (decides which descriptor of a multi-platform
    /// plugin jar applies).
    fn is_proxy(&self, name: &str) -> bool {
        self.instances.read().unwrap().get(name).is_some_and(|i| i.meta().kind == Kind::Velocity)
    }

    fn has_rcon_plugin(&self, name: &str) -> bool {
        self.installed_plugins(name)
            .iter()
            .any(|p| p.name.eq_ignore_ascii_case(velocity::RCON_PLUGIN))
    }

    // ---------------------------------------------------------------- update / delete

    pub async fn update(
        &self,
        inst: &Arc<Instance>,
        memory: Option<&str>,
        autostart: Option<bool>,
        core_jar: Option<&str>,
        java: Option<&str>,
        agent: &str,
    ) -> Result<InstanceSummary> {
        if (memory.is_some() || core_jar.is_some() || java.is_some()) && inst.proc().is_some() {
            bail!(
                "instance '{}' is {:?}; stop it before changing memory, core jar or java",
                inst.name,
                inst.status()
            );
        }
        let mut m = inst.meta();
        if let Some(mem) = memory {
            m.memory = normalize_memory(mem)?;
        }
        if let Some(j) = core_jar {
            if !self.jars.exists(j) {
                bail!("core jar '{j}' not found");
            }
            let is_velocity = jarinfo::server_jar_info(&self.jars.path(j)).is_some_and(|s| s.is_velocity());
            if is_velocity != (m.kind == Kind::Velocity) {
                bail!(
                    "core jar '{j}' is {}; instance '{}' is a {}",
                    if is_velocity { "a Velocity proxy jar" } else { "not a Velocity jar" },
                    m.name,
                    if m.kind == Kind::Velocity { "Velocity proxy" } else { "Paper/Folia server" }
                );
            }
            m.core_jar = j.to_string();
        }
        if let Some(a) = autostart {
            m.autostart = a;
        }
        if let Some(j) = java {
            let server = jarinfo::server_jar_info(&self.jars.path(&m.core_jar));
            let label = self.pick_java(Some(j), server.as_ref());
            self.java.ensure(&label, agent).await?;
            m.java = label;
        }
        self.save_meta(&m)?;
        *inst.meta.lock().unwrap() = m;
        Ok(self.summary(inst).await)
    }

    pub async fn delete(&self, inst: &Arc<Instance>) -> Result<String> {
        let _g = self.registry_lock.lock().await;
        let backends = self.backends_of(&inst.name);
        if !backends.is_empty() {
            bail!(
                "proxy '{}' still has backend servers: {}. Delete them first (each needs its own confirmation).",
                inst.name,
                backends.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ")
            );
        }
        let stop = if inst.proc().is_some() {
            Some(self.stop_locked(inst).await)
        } else {
            None
        };
        let m = inst.meta();
        let dir = self.dir(&m.name);
        if dir.exists() {
            std::fs::remove_dir_all(&dir).with_context(|| format!("remove {}", dir.display()))?;
        }
        let b = self.paths.backups_dir(&m.name);
        if b.exists() {
            std::fs::remove_dir_all(&b)?;
        }
        std::fs::remove_file(self.meta_path(&m.name))?;
        self.instances.write().unwrap().remove(&m.name);
        self.redactor.remove(&m.rcon_password);
        let mut msg = format!(
            "Instance '{}' was PERMANENTLY DELETED: its world, plugins, configs, logs and backups are gone and cannot be recovered. Game port {} is free again.",
            m.name, m.game_port
        );
        if let Some(s) = stop {
            msg.push_str(&format!(
                " It was running and was shut down first{}.",
                if s.forced_kill { " (forced kill after timeout)" } else { "" }
            ));
        }
        if let Some(p) = &m.proxy {
            msg.push_str(&format!(" Restart proxy '{p}' to remove it from the proxy's [servers]."));
        }
        Ok(msg)
    }

    // ---------------------------------------------------------------- start / stop

    /// Spawn the server and wait until it finishes booting. Caller holds the busy guard.
    async fn boot_locked(&self, inst: &Arc<Instance>, init: bool) -> Result<BootReport> {
        if let Some(p) = inst.proc()
            && !p.has_exited()
        {
            bail!("instance '{}' is already {:?}", inst.name, inst.status());
        }
        let booting = if init { Status::Initializing } else { Status::Starting };
        inst.set_status(booting);
        let queue = self.boot_queue.lock().await;

        let m = inst.meta();
        let result = (|| -> Result<Arc<ProcHandle>> {
            let java = &self.java.path(&m.java).with_context(|| {
                format!("java runtime '{}' is not installed; choose another with instance_update java", m.java)
            })?;
            let jar = self.jars.path(&m.core_jar);
            if !jar.exists() {
                bail!("core jar '{}' is missing", m.core_jar);
            }
            self.apply_managed_props(&m, init)?;
            let dir = self.dir(&m.name);
            let my_gen = {
                let mut rt = inst.rt.lock().unwrap();
                rt.generation += 1;
                rt.generation
            };
            let weak = Arc::downgrade(inst);
            let proc = ProcHandle::spawn(
                SpawnSpec {
                    java,
                    dir: &dir,
                    jar: &jar,
                    memory: &m.memory,
                    velocity: m.kind == Kind::Velocity,
                    env: Self::child_env(&m),
                },
                move |desc| {
                    if let Some(inst) = weak.upgrade() {
                        let idle = inst.idle_status();
                        let mut rt = inst.rt.lock().unwrap();
                        if rt.generation == my_gen {
                            if rt.status == Status::Running {
                                tracing::warn!("instance '{}' exited unexpectedly: {desc}", inst.name);
                            }
                            rt.proc = None;
                            rt.status = idle;
                            rt.last_exit = Some(desc);
                        }
                    }
                },
            )?;
            inst.rt.lock().unwrap().proc = Some(proc.clone());
            Ok(proc)
        })();
        let proc = match result {
            Ok(p) => p,
            Err(e) => {
                inst.set_status(inst.idle_status());
                return Err(e);
            }
        };

        let timeout = self.cfg.boot_timeout;
        let outcome = tokio::select! {
            _ = proc.wait_ready() => None,
            d = proc.wait_exit() => Some(format!("server process ended during boot ({d})")),
            _ = tokio::time::sleep(timeout) => Some(format!("server did not finish booting within {}s", timeout.as_secs())),
        };
        let mut failure = outcome;
        if failure.is_some() && !proc.has_exited() {
            inst.set_status(Status::Stopping);
            let (forced, _) = proc.stop(self.cfg.stop_timeout).await;
            if forced
                && let Some(f) = failure.as_mut()
            {
                f.push_str("; it was then force-killed");
            }
        }
        drop(queue);
        if failure.is_none() {
            self.mark_initialized(inst);
            if !init {
                inst.set_status(Status::Running);
            }
        }
        let (errors, error_count, warning_count) = proc.boot_summary(15);
        let ok = failure.is_none();
        Ok(BootReport {
            ok,
            status: inst.status(),
            seconds: (proc.started.elapsed().as_millis() as f64 / 1000.0),
            game_port: m.game_port,
            failure,
            error_count,
            warning_count,
            errors: errors.into_iter().map(|e| self.redactor.redact(&e)).collect(),
            console_tail: if ok {
                Vec::new()
            } else {
                proc.tail(40).into_iter().map(|l| self.redactor.redact(&l)).collect()
            },
        })
    }

    async fn stop_locked(&self, inst: &Arc<Instance>) -> StopReport {
        let Some(proc) = inst.proc() else {
            return StopReport {
                was_running: false,
                forced_kill: false,
                seconds: 0.0,
                exit: None,
            };
        };
        inst.set_status(Status::Stopping);
        let t = std::time::Instant::now();
        let (forced, desc) = proc.stop(self.cfg.stop_timeout).await;
        // on_exit normally resets this; make sure we never stay in Stopping.
        if inst.status() == Status::Stopping {
            inst.set_status(inst.idle_status());
        }
        StopReport {
            was_running: true,
            forced_kill: forced,
            seconds: t.elapsed().as_millis() as f64 / 1000.0,
            exit: Some(desc),
        }
    }

    pub async fn start(&self, inst: &Arc<Instance>) -> Result<BootReport> {
        self.boot_locked(inst, false).await
    }

    pub async fn stop(&self, inst: &Arc<Instance>) -> StopReport {
        self.stop_locked(inst).await
    }

    pub async fn restart(&self, inst: &Arc<Instance>) -> Result<(StopReport, BootReport)> {
        let s = self.stop_locked(inst).await;
        let b = self.boot_locked(inst, false).await?;
        Ok((s, b))
    }

    pub async fn initialize(&self, inst: &Arc<Instance>) -> Result<InitReport> {
        if inst.proc().is_some() {
            bail!("instance '{}' is {:?}; stop it before initializing", inst.name, inst.status());
        }
        let dir = self.dir(&inst.name);
        let before = files::config_snapshot(&dir, self.hidden_dir(inst).as_deref());
        let boot = self.boot_locked(inst, true).await?;
        let shutdown = if boot.ok {
            let s = self.stop_locked(inst).await;
            let mut m = inst.meta();
            m.initialized = true;
            self.save_meta(&m)?;
            *inst.meta.lock().unwrap() = m;
            if inst.status() == Status::Created {
                inst.set_status(Status::Stopped);
            }
            Some(s)
        } else {
            None
        };
        // Back to the normal binding (players allowed) for the next real start.
        self.apply_managed_props(&inst.meta(), false)?;
        let after = files::config_snapshot(&dir, self.hidden_dir(inst).as_deref());
        let mut new_files = Vec::new();
        let mut modified = Vec::new();
        for (k, v) in &after {
            match before.get(k) {
                None => new_files.push(k.clone()),
                Some(old) if old != v => modified.push(k.clone()),
                _ => {}
            }
        }
        Ok(InitReport {
            ok: boot.ok,
            status: inst.status(),
            boot,
            shutdown,
            new_config_files: new_files,
            modified_config_files: modified,
        })
    }

    // ---------------------------------------------------------------- console

    /// Runs a console command over RCON (output returned), or with `stdin` writes it to the
    /// server's console input: the console is then the sender, so replies sent later (e.g. a
    /// LuckPerms editor link) reach the log too, but nothing is returned.
    /// With `colors` the RCON reply keeps its `§` color codes.
    pub async fn console(&self, inst: &Arc<Instance>, command: &str, stdin: bool, colors: bool) -> Result<String> {
        let st = inst.status();
        if st != Status::Running {
            bail!("instance '{}' is not running (status: {st:?}); start it first", inst.name);
        }
        let cmd = command.trim().trim_start_matches('/');
        if cmd.is_empty() {
            bail!("command is empty");
        }
        // One command per call: a line break would let a second (blocked) command through stdin.
        if cmd.chars().any(char::is_control) {
            bail!("command must be a single line without control characters");
        }
        let first = cmd.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        let m = inst.meta();
        let blocked: &[&str] = match m.kind {
            Kind::Server => &["stop", "restart", "minecraft:stop"],
            Kind::Velocity => &["stop", "shutdown", "end", "velocity:shutdown"],
        };
        if blocked.contains(&first.as_str()) {
            bail!("use the instance_stop / instance_restart tools instead of the '{first}' console command");
        }
        if stdin {
            let proc = inst.proc().context("instance is not running")?;
            proc.send_line(cmd).await.map_err(|e| anyhow::anyhow!("console command failed: {e}"))?;
            return Ok("sent to the server console; its output appears in the log (logs_tail)".to_string());
        }
        if m.kind == Kind::Velocity && !self.has_rcon_plugin(&m.name) {
            bail!(
                "proxy '{}' has no RCON plugin (velocircon), so console commands over RCON are unavailable; use via=\"stdin\" \
                 and read the output with logs_tail. To get output returned directly, deploy Velocircon (https://modrinth.com/plugin/velocircon) with plugin_deploy and restart the proxy.",
                m.name
            );
        }
        let out = Self::rcon(&m, cmd)
            .await
            .map_err(|e| anyhow::anyhow!("console command failed: {e}"))?;
        let out = if colors { out } else { util::strip_colors(&out) };
        Ok(if util::strip_colors(&out).trim().is_empty() {
            "(no output)".to_string()
        } else {
            util::truncate_head(&out, 32 * 1024)
        })
    }

    // ---------------------------------------------------------------- autostart / shutdown

    pub async fn autostart_all(self: Arc<Self>) {
        for inst in self.all() {
            if !inst.meta().autostart {
                continue;
            }
            tokio::time::sleep(self.cfg.autostart_delay).await;
            let Ok(_g) = inst.acquire("system:autostart", "autostart") else {
                continue;
            };
            match self.boot_locked(&inst, false).await {
                Ok(r) if r.ok => tracing::info!("autostarted '{}' in {:.1}s", inst.name, r.seconds),
                Ok(r) => tracing::error!("autostart of '{}' failed: {:?}", inst.name, r.failure),
                Err(e) => tracing::error!("autostart of '{}' failed: {e:#}", inst.name),
            }
        }
    }

    /// Gracefully stop every running server (used on container shutdown).
    pub async fn shutdown_all(&self) {
        let procs: Vec<_> = self
            .all()
            .into_iter()
            .filter_map(|i| i.proc().map(|p| (i, p)))
            .collect();
        if procs.is_empty() {
            return;
        }
        tracing::info!("stopping {} running server(s)", procs.len());
        let grace = self.cfg.stop_timeout;
        futures::future::join_all(procs.into_iter().map(|(i, p)| async move {
            i.set_status(Status::Stopping);
            let (forced, d) = p.stop(grace).await;
            tracing::info!("'{}' stopped ({d}{})", i.name, if forced { ", forced" } else { "" });
        }))
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory() {
        assert_eq!(normalize_memory("2g").unwrap(), "2G");
        assert_eq!(normalize_memory("1536M").unwrap(), "1536M");
        assert_eq!(normalize_memory("2GB").unwrap(), "2G");
        assert!(normalize_memory("256M").is_err());
        assert!(normalize_memory("2T").is_err());
        assert!(normalize_memory("-Xmx2G").is_err());
    }
}
