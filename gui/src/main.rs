//! ABMPT desktop GUI: live status of every instance, resource charts, log and console.
//! Logs in to the service over SSH (the `abmpt-mcp` subsystem) with an admin key.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(feature = "capture")]
mod capture;
mod config;
mod i18n;
mod settings_ui;
mod ssh;
mod view;
mod window;

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use serde_json::{Value, json};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};
use tokio::sync::mpsc;

use config::Settings;
use i18n::{tr, trf};
use ssh::{Client, ConnectError, Handle};

slint::include_modules!();

/// Seconds between two status reads; charts keep `HISTORY` points (6 minutes).
const POLL: Duration = Duration::from_secs(3);
const HISTORY: usize = 120;
const LOG_LINES: usize = 300;
/// Command result lines kept per instance.
const TRANSCRIPT_MAX: usize = 500;

pub struct ConnectReq {
    pub host: String,
    pub port: u16,
    pub key_path: PathBuf,
    pub passphrase: String,
    pub known: Option<String>,
}

pub struct CreateReq {
    pub name: String,
    pub core_jar: String,
    pub memory: String,
    /// "" = not behind a proxy
    pub proxy: String,
    pub autostart: bool,
    pub default_plugins: bool,
    /// "" = auto
    pub java: String,
}

pub enum Cmd {
    Connect(ConnectReq),
    /// The connection could not even be tried (missing address, bad port).
    ConnectInvalid(String),
    Disconnect,
    Select(String),
    Action(String, String),
    /// Instance, command, through the console input (stdin) instead of RCON.
    Console(String, String, bool),
    ClearTranscript(String),
    HideRcon(bool),
    Notice(String),
    /// Push everything again (language changed).
    Repaint,
    TokenList,
    TokenCreate(String),
    TokenRevoke(String),
    /// Upload a jar and deploy it to the instance (never restarts).
    PluginUpload(String, PathBuf),
    /// instance, "remove" | "rollback", plugin
    PluginOp(String, String, String),
    /// instance, folder
    FilesLoad(String, String),
    /// instance, path
    FileOpen(String, String),
    /// instance, path, content
    FileSave(String, String, String),
    CoreJars,
    /// jar file, name
    CoreJarUpload(PathBuf, String),
    CoreJarDelete(String),
    /// project ("paper" | "folia" | "velocity"), include unstable builds
    CoreVersions(String, bool),
    /// project, version, allow unstable, name ("" = default)
    CoreDownload(String, String, bool, String),
    Create(CreateReq),
    /// instance, dimensions (empty = whole world), new seed
    WorldReset(String, Vec<String>, Option<String>),
    Delete(String),
    PropsLoad(String),
    PropsSave(String, serde_json::Map<String, Value>),
    /// instance, paths, destination file
    Download(String, Vec<String>, PathBuf),
}

enum Event {
    Connected(u64, String, Box<Result<Client, ConnectError>>),
    ActionDone(String),
    /// Instance, command id, result.
    ConsoleDone(String, u64, Result<String, String>),
    Tokens(Result<Value, String>),
    TokenCreated(String, Result<Value, String>),
    TokenRevoked(String, Result<String, String>),
    PluginDone(Result<String, String>),
    /// instance, folder, file_list reply
    Files(String, String, Result<Value, String>),
    /// instance, path, content
    FileLoaded(String, String, Result<String, String>),
    FileSaved(String, String, Result<String, String>),
    CoreJars(Result<Value, String>),
    CoreJarDone(Result<String, String>),
    /// versions reply, include unstable builds
    CoreVersions(Result<Value, String>, bool),
    Created(String, Result<Value, String>),
    Deleted(String, Result<String, String>),
    Props(String, Result<Value, String>),
    PropsSaved(String, Result<Value, String>),
    Downloaded(Result<String, String>),
}

#[derive(Default)]
pub struct Hist {
    pub cpu: VecDeque<f64>,
    pub rss: VecDeque<f64>,
    pub tps: VecDeque<f64>,
    pub players: VecDeque<f64>,
}

fn push(q: &mut VecDeque<f64>, v: f64) {
    if q.len() >= HISTORY {
        q.pop_front();
    }
    q.push_back(v);
}

#[derive(Default, Clone)]
enum Conn {
    #[default]
    Idle,
    Connecting(String),
    Connected {
        host: String,
        identity: String,
    },
    Failed(String),
}

impl Conn {
    fn state(&self) -> i32 {
        match self {
            Conn::Idle => 0,
            Conn::Connecting(_) => 1,
            Conn::Connected { .. } => 2,
            Conn::Failed(_) => 3,
        }
    }

    fn text(&self) -> String {
        match self {
            Conn::Idle => tr("conn.not_connected").into(),
            Conn::Connecting(h) => trf("conn.connecting", &[("host", h)]),
            Conn::Connected { host, identity } => trf("conn.connected_as", &[("host", host), ("agent", identity)]),
            Conn::Failed(t) => t.clone(),
        }
    }
}

/// What the settings window shows about tokens.
#[derive(Default)]
struct Tokens {
    rows: Option<Vec<TokenRow>>,
    message: String,
    error: bool,
    busy: bool,
    /// name, token, MCP entry: shown once.
    created: Option<(String, String, String)>,
}

#[derive(Default)]
struct Core {
    rows: Option<Vec<CoreJarRow>>,
    /// Versions to offer for a download and a hint for each; pushed once.
    versions: Option<(Vec<String>, Vec<String>)>,
    names: Vec<String>,
    busy: bool,
    message: String,
    error: bool,
}

#[derive(Default)]
struct CreateState {
    busy: bool,
    error: String,
    /// Created: close the dialog and select it.
    done: Option<String>,
}

#[derive(Default)]
struct PropsState {
    /// instance, properties_get reply; pushed once
    loaded: Option<(String, Value)>,
    saved: bool,
    busy: bool,
    /// a reload after a save is running: keep the save's note
    reloading: bool,
    note: String,
    error: bool,
}

/// The Files tab: the list and the open file. `Option` fields are pushed once, so the
/// window keeps what the user typed until something new arrives.
#[derive(Default)]
struct Files {
    /// instance, folder, rows, note
    list: Option<(String, String, Vec<FileRow>, String)>,
    /// path, content
    open: Option<(String, String)>,
    /// The editor content was saved.
    saved: bool,
    busy: bool,
    note: String,
    note_error: bool,
}

#[derive(Default)]
struct State {
    client: Option<Client>,
    handle: Option<Handle>,
    conn: Conn,
    /// Counts connection attempts; a late result of an older attempt is dropped.
    attempt: u64,
    selected: Option<String>,
    list: Vec<Value>,
    stats: Value,
    hist: HashMap<String, Hist>,
    logs: Vec<LogLine>,
    log_serial: i32,
    /// Console commands sent per instance, shown inside the log.
    transcripts: HashMap<String, Vec<view::CmdBlock>>,
    next_cmd: u64,
    /// The merged log last sent to the window, to keep the line selection on the same lines.
    shown: Vec<LogLine>,
    shown_serial: i32,
    action_running: bool,
    message: String,
    show_rcon: bool,
    tokens: Tokens,
    /// `plugin_list` of the selected instance.
    plugins: Value,
    plugin_busy: bool,
    files: Files,
    core: Core,
    create: CreateState,
    props: PropsState,
    /// Clear the selection in the window (the instance was deleted).
    deselect: bool,
    /// Host key to confirm: (shown now, trusted before if it changed).
    trust: Option<(String, String)>,
    /// Switch to the settings (connection failed).
    open_settings: bool,
    clear_passphrase: bool,
}

fn main() -> anyhow::Result<()> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        // Skia draws text more sharply than femtovg's grayscale-only antialiasing.
        .renderer_name("skia".into())
        .select()?;
    let (s, notice) = config::load();
    let ui = AppWindow::new()?;
    settings_ui::install_text(&ui);
    settings_ui::apply_language(&ui, &s.language);
    let prefs = Rc::new(RefCell::new(s.clone()));

    let (tx, rx) = mpsc::unbounded_channel::<Cmd>();
    let _ = tx.send(Cmd::HideRcon(s.hide_rcon));
    if let Some(n) = notice {
        let _ = tx.send(Cmd::Notice(n));
    }

    ui.set_follow_log(s.follow_log);
    ui.set_hide_rcon(s.hide_rcon);
    ui.set_console_stdin(s.console_stdin);
    settings_ui::apply_theme(&ui, &s);
    let ctx = settings_ui::Ctx { ui: ui.as_weak(), prefs: prefs.clone(), tx: tx.clone() };
    settings_ui::init(&ctx, &ui, &s);

    let c = ctx.clone();
    window::init(&ui, move || {
        c.save_window_sizes();
        let _ = slint::quit_event_loop();
    });

    let (w, p) = (ui.as_weak(), prefs.clone());
    ui.on_prefs_changed(move || {
        let ui = w.unwrap();
        let mut s = p.borrow_mut();
        s.follow_log = ui.get_follow_log();
        s.console_stdin = ui.get_console_stdin();
        save_quietly(&s, &ui);
    });
    let t = tx.clone();
    ui.on_select(move |name| {
        let _ = t.send(Cmd::Select(name.to_string()));
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_action(move |a| {
        let name = w.unwrap().get_selected().to_string();
        let _ = t.send(Cmd::Action(name, a.to_string()));
    });
    let w = ui.as_weak();
    ui.on_log_text(move |a, b| {
        let lines = w.unwrap().get_log_lines();
        (a.max(0)..=b)
            .filter_map(|i| lines.row_data(i as usize))
            .map(|l| l.text.to_string())
            .collect::<Vec<_>>()
            .join("\n")
            .into()
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_send_command(move |c| {
        let ui = w.unwrap();
        let _ = t.send(Cmd::Console(ui.get_selected().to_string(), c.trim().to_string(), ui.get_console_stdin()));
    });
    let (t, w, p) = (tx.clone(), ui.as_weak(), prefs.clone());
    ui.on_hide_rcon_changed(move |hide| {
        let _ = t.send(Cmd::HideRcon(hide));
        let mut s = p.borrow_mut();
        s.hide_rcon = hide;
        save_quietly(&s, &w.unwrap());
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_upload_plugin(move || {
        let ui = w.unwrap();
        let name = ui.get_selected().to_string();
        // The capture run picks its jar without a dialog.
        #[cfg(feature = "capture")]
        if let Some(jar) = std::env::var_os("ABMPT_GUI_CAPTURE_PLUGIN") {
            let _ = t.send(Cmd::PluginUpload(name, jar.into()));
            return;
        }
        let picked = rfd::FileDialog::new()
            .set_title(trf("plugins.upload_dialog", &[("name", &name)]))
            .add_filter("Plugin (.jar)", &["jar"])
            .pick_file();
        if let Some(path) = picked {
            let _ = t.send(Cmd::PluginUpload(name, path));
        }
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_plugin_op(move |op, plugin| {
        let name = w.unwrap().get_selected().to_string();
        let _ = t.send(Cmd::PluginOp(name, op.to_string(), plugin.to_string()));
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_load_files(move || {
        let ui = w.unwrap();
        let _ = t.send(Cmd::FilesLoad(ui.get_selected().to_string(), ui.get_files_dir().trim().trim_matches('/').to_string()));
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_open_file(move |path| {
        let _ = t.send(Cmd::FileOpen(w.unwrap().get_selected().to_string(), path.to_string()));
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_save_file(move || {
        let ui = w.unwrap();
        let _ = t.send(Cmd::FileSave(ui.get_selected().to_string(), ui.get_edit_path().to_string(), ui.get_edit_text().to_string()));
    });
    // Edited server.properties values, sent on Save; cleared when the form is (re)loaded.
    let prop_edits: Rc<RefCell<serde_json::Map<String, Value>>> = Rc::default();
    let (t, w, e) = (tx.clone(), ui.as_weak(), prop_edits.clone());
    ui.on_load_props(move || {
        e.borrow_mut().clear();
        let ui = w.unwrap();
        ui.set_props_dirty(false);
        let _ = t.send(Cmd::PropsLoad(ui.get_selected().to_string()));
    });
    let (w, e) = (ui.as_weak(), prop_edits.clone());
    ui.on_prop_edited(move |key, kind, value| {
        e.borrow_mut().insert(key.to_string(), view::prop_value(kind, &value));
        w.unwrap().set_props_dirty(true);
    });
    let (t, w, e) = (tx.clone(), ui.as_weak(), prop_edits.clone());
    ui.on_save_props(move || {
        let values = std::mem::take(&mut *e.borrow_mut());
        let _ = t.send(Cmd::PropsSave(w.unwrap().get_selected().to_string(), values));
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_open_create(move || {
        w.unwrap().set_create_error("".into());
        let _ = t.send(Cmd::CoreJars);
    });
    let t = tx.clone();
    ui.on_create_instance(move |name, core, memory, proxy, autostart, plugins, java| {
        let _ = t.send(Cmd::Create(CreateReq {
            name: name.trim().to_string(),
            core_jar: core.to_string(),
            memory: memory.trim().to_string(),
            proxy: proxy.to_string(),
            autostart,
            default_plugins: plugins,
            java: java.to_string(),
        }));
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_reset_world(move |dims, new_seed, seed| {
        let dims = dims.split(',').filter(|d| !d.is_empty()).map(String::from).collect();
        let seed = new_seed.then(|| seed.trim().to_string());
        let _ = t.send(Cmd::WorldReset(w.unwrap().get_selected().to_string(), dims, seed));
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_delete_instance(move || {
        let _ = t.send(Cmd::Delete(w.unwrap().get_selected().to_string()));
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_download(move |what| {
        let ui = w.unwrap();
        let name = ui.get_selected().to_string();
        let (path, default) = if what == "file" {
            let p = ui.get_edit_path().to_string();
            let file = p.rsplit('/').next().unwrap_or("file").to_string();
            (p, file)
        } else {
            let dir = ui.get_files_dir().trim().trim_matches('/').to_string();
            let label = if dir.is_empty() { name.clone() } else { format!("{name}-{}", dir.replace('/', "-")) };
            (dir, format!("{label}.zip"))
        };
        #[cfg(feature = "capture")]
        let dest = std::env::var_os("ABMPT_GUI_CAPTURE_DOWNLOAD").map(|d| PathBuf::from(d).join(&default));
        #[cfg(not(feature = "capture"))]
        let dest = rfd::FileDialog::new().set_title(tr("download.dialog")).set_file_name(&default).save_file();
        if let Some(dest) = dest {
            let _ = t.send(Cmd::Download(name, vec![path], dest));
        }
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_clear_transcript(move || {
        let name = w.unwrap().get_selected().to_string();
        let _ = t.send(Cmd::ClearTranscript(name));
    });

    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(worker(rx, weak));
    });

    let window = s.window.and_then(|w| w.usable(config::WindowSize::MAIN_MIN));
    if let Some(w) = window {
        ui.window().set_size(slint::LogicalSize::new(w.width, w.height));
    }
    ui.show()?;
    if window.is_some_and(|w| w.maximized) {
        ui.window().set_maximized(true);
        ui.global::<WindowCtl>().set_maximized(true);
    }
    // Connect at once when nothing has to be asked; otherwise show the settings.
    if !ctx.auto_connect() {
        ctx.open_settings(Some(0));
    }
    #[cfg(feature = "capture")]
    capture::start(&ui);
    slint::run_event_loop()?;
    Ok(())
}

/// Save after a preference changed; a failure shows in the status bar instead of a dialog.
fn save_quietly(s: &Settings, ui: &AppWindow) {
    if let Err(e) = config::save(s) {
        ui.set_message(trf("settings.save_failed", &[("error", &format!("{e:#}"))]).into());
    }
}

async fn worker(mut rx: mpsc::UnboundedReceiver<Cmd>, ui: Weak<AppWindow>) {
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel::<Event>();
    let mut st = State::default();
    let mut tick = tokio::time::interval(POLL);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { return };
                handle_cmd(&mut st, cmd, &ev_tx);
                if st.handle.is_some() {
                    refresh(&mut st, false).await;
                }
            }
            Some(ev) = ev_rx.recv() => {
                handle_event(&mut st, ev, &ev_tx);
                if st.handle.is_some() {
                    refresh(&mut st, false).await;
                }
            }
            _ = tick.tick() => {
                if st.handle.is_some() {
                    refresh(&mut st, true).await;
                }
            }
        }
        push_ui(&mut st, &ui);
    }
}

fn handle_cmd(st: &mut State, cmd: Cmd, ev: &mpsc::UnboundedSender<Event>) {
    match cmd {
        Cmd::Connect(req) => {
            disconnect(st, String::new());
            st.attempt += 1;
            let host = config::host_id(&req.host, req.port);
            st.conn = Conn::Connecting(host.clone());
            st.message = st.conn.text();
            let (ev, attempt) = (ev.clone(), st.attempt);
            tokio::spawn(async move {
                let r = async {
                    let key = ssh::load_key(&req.key_path, &req.passphrase)?;
                    let o = ssh::ConnectOptions { host: req.host, port: req.port, key, known_fingerprint: req.known };
                    Client::connect(o).await
                }
                .await;
                let _ = ev.send(Event::Connected(attempt, host, Box::new(r)));
            });
        }
        Cmd::ConnectInvalid(text) => {
            disconnect(st, String::new());
            st.conn = Conn::Failed(text);
        }
        Cmd::Disconnect => {
            st.attempt += 1;
            disconnect(st, tr("conn.disconnected").into());
            st.conn = Conn::Idle;
        }
        Cmd::Select(name) => select(st, name),
        Cmd::CoreJars => list_core_jars(st, ev),
        Cmd::CoreJarUpload(path, name) => {
            let Some(h) = st.handle.clone() else { return };
            st.core.busy = true;
            st.core.message = trf("upload.uploading", &[("file", &path.file_name().unwrap_or_default().to_string_lossy())]);
            st.core.error = false;
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = async {
                    let up = h.upload(&path).await?;
                    let id = up["upload_id"].as_str().unwrap_or_default();
                    h.call("core_jar_import", json!({"upload_id": id, "name": name})).await?;
                    Ok(trf("core.imported", &[("name", &name)]))
                }
                .await;
                let _ = ev.send(Event::CoreJarDone(r));
            });
        }
        Cmd::CoreJarDelete(name) => {
            let Some(h) = st.handle.clone() else { return };
            st.core.busy = true;
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call("core_jar_delete", json!({"name": name})).await.map(|_| trf("core.deleted", &[("name", &name)]));
                let _ = ev.send(Event::CoreJarDone(r));
            });
        }
        Cmd::CoreVersions(project, unstable) => {
            let Some(h) = st.handle.clone() else { return };
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call_json("core_jar_versions", json!({"project": project})).await;
                let _ = ev.send(Event::CoreVersions(r, unstable));
            });
        }
        Cmd::CoreDownload(project, version, unstable, name) => {
            let Some(h) = st.handle.clone() else { return };
            st.core.busy = true;
            st.core.message = trf("core.downloading", &[("project", &project), ("version", &version)]);
            st.core.error = false;
            let ev = ev.clone();
            tokio::spawn(async move {
                let mut args = json!({"project": project, "version": version, "allow_unstable": unstable});
                if !name.trim().is_empty() {
                    args["name"] = json!(name.trim());
                }
                let r = h.call_json("core_jar_download", args).await.map(|v| view::core_download_summary(&v));
                let _ = ev.send(Event::CoreJarDone(r));
            });
        }
        Cmd::Create(req) => {
            let Some(h) = st.handle.clone() else { return };
            st.create = CreateState { busy: true, ..Default::default() };
            let ev = ev.clone();
            tokio::spawn(async move {
                let mut args = json!({"name": req.name, "core_jar": req.core_jar, "memory": req.memory, "autostart": req.autostart});
                if !req.default_plugins {
                    args["default_plugins"] = json!([]);
                }
                if !req.proxy.is_empty() {
                    args["proxy"] = json!(req.proxy);
                }
                if !req.java.is_empty() {
                    args["java"] = json!(req.java);
                }
                let r = h.call_json("instance_create", args).await;
                let _ = ev.send(Event::Created(req.name, r));
            });
        }
        Cmd::WorldReset(name, dims, seed) => {
            let Some(h) = st.handle.clone() else { return };
            st.action_running = true;
            st.message = trf("reset.running", &[("name", &name)]);
            let ev = ev.clone();
            tokio::spawn(async move {
                let mut args = json!({"name": name, "confirm": true});
                if !dims.is_empty() {
                    args["dimensions"] = json!(dims);
                }
                if let Some(seed) = seed {
                    args["seed"] = json!(seed);
                }
                let msg = match h.call("world_reset", args).await {
                    Ok(_) if dims.is_empty() => trf("reset.done", &[("name", &name)]),
                    Ok(_) => trf("reset.done_partial", &[("dimensions", &dims.join(", ")), ("name", &name)]),
                    Err(e) => trf("reset.failed", &[("error", &e)]),
                };
                let _ = ev.send(Event::ActionDone(msg));
            });
        }
        Cmd::Delete(name) => {
            let Some(h) = st.handle.clone() else { return };
            st.action_running = true;
            st.message = trf("delete.running", &[("name", &name)]);
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call("instance_delete", json!({"name": name, "confirm": true})).await;
                let _ = ev.send(Event::Deleted(name, r));
            });
        }
        Cmd::PropsLoad(name) => {
            let Some(h) = st.handle.clone() else { return };
            st.props.busy = true;
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call_json("properties_get", json!({"name": name})).await;
                let _ = ev.send(Event::Props(name, r));
            });
        }
        Cmd::PropsSave(name, values) => {
            let Some(h) = st.handle.clone() else { return };
            if values.is_empty() {
                return;
            }
            st.props.busy = true;
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call_json("properties_set", json!({"name": name, "values": values, "restart": false})).await;
                let _ = ev.send(Event::PropsSaved(name, r));
            });
        }
        Cmd::Download(name, paths, dest) => {
            let Some(h) = st.handle.clone() else { return };
            st.message = trf("download.preparing", &[("name", &name)]);
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = async {
                    let v = h.call_json("file_download", json!({"name": name, "paths": paths})).await?;
                    let id = v["download_id"].as_str().unwrap_or_default();
                    let size = h.download(id, &dest).await?;
                    Ok(trf("download.done", &[("size", &view::fmt_size(size)), ("path", &dest.display())]))
                }
                .await;
                let _ = ev.send(Event::Downloaded(r));
            });
        }
        Cmd::Action(name, action) => {
            let Some(h) = st.handle.clone() else { return };
            let tool = match action.as_str() {
                "start" => "instance_start",
                "stop" => "instance_stop",
                "restart" => "instance_restart",
                _ => return,
            };
            st.action_running = true;
            st.message = trf("action.running", &[("action", &view::action_word(&action)), ("name", &name)]);
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call(tool, json!({"name": name})).await;
                let _ = ev.send(Event::ActionDone(view::action_summary(&action, &name, r)));
            });
        }
        Cmd::Console(name, command, stdin) => {
            let Some(h) = st.handle.clone() else { return };
            if command.is_empty() {
                return;
            }
            st.next_cmd += 1;
            let id = st.next_cmd;
            // Placed after the log line that was last when the command was sent.
            let anchor = if st.selected.as_deref() == Some(name.as_str()) { st.logs.last().map(|l| l.text.to_string()) } else { None };
            // Over stdin the output arrives in the log itself, so only the command is shown.
            let echo = LogLine { text: format!("{} {command}", if stdin { "»" } else { ">" }).into(), level: 3 };
            let blocks = st.transcripts.entry(name.clone()).or_default();
            blocks.push(view::CmdBlock { id, anchor, lines: vec![echo] });
            trim_transcript(blocks);
            st.log_serial += 1;
            let ev = ev.clone();
            tokio::spawn(async move {
                let via = if stdin { "stdin" } else { "rcon" };
                let r = h.call("console_command", json!({"name": name, "command": command, "via": via})).await;
                // The service's "sent" note is not shown; errors are.
                let r = if stdin { r.map(|_| String::new()) } else { r };
                let _ = ev.send(Event::ConsoleDone(name, id, r));
            });
        }
        Cmd::ClearTranscript(name) => {
            st.transcripts.remove(&name);
            st.log_serial += 1;
        }
        Cmd::HideRcon(hide) => {
            st.show_rcon = !hide;
            st.logs.clear();
            st.log_serial += 1;
        }
        Cmd::Notice(n) => st.message = n,
        // The loop pushes everything after each command.
        Cmd::Repaint => {}
        Cmd::TokenList => list_tokens(st, ev),
        Cmd::TokenCreate(name) => {
            let Some(h) = st.handle.clone() else { return };
            st.tokens.busy = true;
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call_json("token_create", json!({"name": name})).await;
                let _ = ev.send(Event::TokenCreated(name, r));
            });
        }
        Cmd::PluginUpload(name, path) => {
            let Some(h) = st.handle.clone() else { return };
            st.plugin_busy = true;
            let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            st.message = trf("upload.uploading", &[("file", &file)]);
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = async {
                    let up = h.upload(&path).await?;
                    if up["plugin"].is_null() {
                        return Err(trf("plugins.not_a_plugin", &[("file", &file)]));
                    }
                    let id = up["upload_id"].as_str().unwrap_or_default();
                    let v = h
                        .call_json("plugin_deploy", json!({"name": name, "upload_id": id, "restart": false}))
                        .await?;
                    Ok(view::deploy_summary(&name, &v))
                }
                .await;
                let _ = ev.send(Event::PluginDone(r));
            });
        }
        Cmd::PluginOp(name, op, plugin) => {
            let Some(h) = st.handle.clone() else { return };
            let tool = match op.as_str() {
                "remove" => "plugin_remove",
                "rollback" => "plugin_rollback",
                _ => return,
            };
            st.plugin_busy = true;
            let ev = ev.clone();
            tokio::spawn(async move {
                let args = if op == "rollback" {
                    json!({"name": name, "plugin": plugin, "restart": false})
                } else {
                    json!({"name": name, "plugin": plugin})
                };
                let r = h.call(tool, args).await.map(|_| {
                    if op == "rollback" {
                        trf("plugins.rolled_back", &[("plugin", &plugin)])
                    } else {
                        trf("plugins.removed", &[("plugin", &plugin)])
                    }
                });
                let _ = ev.send(Event::PluginDone(r));
            });
        }
        Cmd::FilesLoad(name, dir) => {
            let Some(h) = st.handle.clone() else { return };
            st.files.busy = true;
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call_json("file_list", json!({"name": name, "path": dir, "depth": 5})).await;
                let _ = ev.send(Event::Files(name, dir, r));
            });
        }
        Cmd::FileOpen(name, path) => {
            let Some(h) = st.handle.clone() else { return };
            st.files.busy = true;
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call("file_read", json!({"name": name, "path": path})).await;
                let _ = ev.send(Event::FileLoaded(name, path, r));
            });
        }
        Cmd::FileSave(name, path, content) => {
            let Some(h) = st.handle.clone() else { return };
            st.files.busy = true;
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call("file_write", json!({"name": name, "path": path, "content": content})).await;
                let _ = ev.send(Event::FileSaved(name, path, r));
            });
        }
        Cmd::TokenRevoke(name) => {
            let Some(h) = st.handle.clone() else { return };
            st.tokens.busy = true;
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call("token_revoke", json!({"name": name})).await;
                let _ = ev.send(Event::TokenRevoked(name, r));
            });
        }
    }
}

fn select(st: &mut State, name: String) {
    st.selected = Some(name);
    st.logs.clear();
    st.log_serial += 1;
    st.plugins = Value::Null;
    // An empty owner makes the Config files tab list again when it is shown.
    st.files = Files { list: Some(Default::default()), open: Some(Default::default()), ..Default::default() };
    st.props = PropsState { loaded: Some((String::new(), Value::Null)), ..Default::default() };
}

fn list_core_jars(st: &mut State, ev: &mpsc::UnboundedSender<Event>) {
    let Some(h) = st.handle.clone() else { return };
    st.core.busy = true;
    let ev = ev.clone();
    tokio::spawn(async move {
        let r = h.call_json("core_jar_list", json!({})).await;
        let _ = ev.send(Event::CoreJars(r));
    });
}

fn list_tokens(st: &mut State, ev: &mpsc::UnboundedSender<Event>) {
    let Some(h) = st.handle.clone() else { return };
    st.tokens.busy = true;
    let ev = ev.clone();
    tokio::spawn(async move {
        let r = h.call_json("token_list", json!({})).await;
        let _ = ev.send(Event::Tokens(r));
    });
}

/// Text for a failed connection; asks for trust when the host key is new or changed.
fn connect_failed(st: &mut State, e: ConnectError) {
    let text = match e {
        ConnectError::UnknownHost { fingerprint } => {
            st.trust = Some((fingerprint, String::new()));
            tr("trust.first_status").into()
        }
        ConnectError::HostKeyChanged { expected, actual } => {
            let t = trf("trust.changed_status", &[("expected", &expected), ("actual", &actual)]);
            st.trust = Some((actual, expected));
            t
        }
        ConnectError::AuthRejected => tr("conn.key_refused").into(),
        ConnectError::NeedsPassphrase => tr("conn.needs_passphrase").into(),
        ConnectError::WrongPassphrase => tr("conn.wrong_passphrase").into(),
        ConnectError::NotPrivateKey => trf("conn.key_error", &[("error", &tr("key.not_openssh"))]),
        ConnectError::Unsupported(alg) => {
            trf("conn.key_error", &[("error", &format!("{alg} {}", tr("key.unsupported_hint")))])
        }
        ConnectError::Key(e) => trf("conn.key_error", &[("error", &e)]),
        ConnectError::Network(e) => trf("conn.failed", &[("error", &e)]),
        ConnectError::Timeout => trf("conn.failed", &[("error", &tr("conn.timeout"))]),
    };
    st.message = text.clone();
    st.conn = Conn::Failed(text);
    st.open_settings = true;
}

fn handle_event(st: &mut State, ev: Event, tx: &mpsc::UnboundedSender<Event>) {
    match ev {
        Event::Connected(attempt, host, r) => {
            if attempt != st.attempt {
                // Superseded (disconnect or a newer attempt): close a late success quietly.
                if let Ok(c) = *r {
                    tokio::spawn(c.close());
                }
                return;
            }
            match *r {
                Ok(c) => {
                    st.handle = Some(c.handle());
                    st.conn = Conn::Connected { host: host.clone(), identity: c.identity.clone() };
                    st.client = Some(c);
                    st.message = trf("conn.connected", &[("host", &host)]);
                    st.clear_passphrase = true;
                    st.tokens = Tokens::default();
                    list_tokens(st, tx);
                    list_core_jars(st, tx);
                }
                Err(e) => connect_failed(st, e),
            }
        }
        Event::ActionDone(msg) => {
            st.action_running = false;
            st.message = msg;
        }
        Event::ConsoleDone(name, id, r) => {
            let (text, level) = match r {
                Ok(t) => (t, 0),
                Err(e) => (e, 2),
            };
            if let Some(blocks) = st.transcripts.get_mut(&name) {
                if let Some(b) = blocks.iter_mut().find(|b| b.id == id) {
                    b.lines.extend(text.lines().filter(|l| !l.is_empty()).map(|l| LogLine { text: l.into(), level }));
                }
                trim_transcript(blocks);
                st.log_serial += 1;
            }
        }
        Event::Tokens(r) => {
            st.tokens.busy = false;
            match r {
                Ok(Value::Array(a)) => {
                    st.tokens.rows = Some(
                        a.iter()
                            .map(|t| TokenRow {
                                name: t["name"].as_str().unwrap_or("?").into(),
                                created: t["created"].as_str().unwrap_or("").into(),
                            })
                            .collect(),
                    );
                }
                Ok(_) => {}
                Err(e) => token_message(st, trf("token.list_failed", &[("error", &e)]), true),
            }
        }
        Event::TokenCreated(name, r) => {
            st.tokens.busy = false;
            match r {
                Ok(v) => {
                    let token = v["token"].as_str().unwrap_or("").to_string();
                    let entry = serde_json::to_string_pretty(&v["mcp_entry"]).unwrap_or_default();
                    token_message(st, trf("token.created", &[("name", &name)]), false);
                    st.tokens.created = Some((name, token, entry));
                }
                Err(e) => token_message(st, trf("token.create_failed", &[("error", &e)]), true),
            }
            list_tokens(st, tx);
        }
        Event::TokenRevoked(name, r) => {
            st.tokens.busy = false;
            match r {
                Ok(_) => token_message(st, trf("token.revoked", &[("name", &name)]), false),
                Err(e) => token_message(st, trf("token.revoke_failed", &[("error", &e)]), true),
            }
            list_tokens(st, tx);
        }
        Event::CoreJars(r) => {
            st.core.busy = false;
            match r {
                Ok(v) => {
                    st.core.names = v.as_array().into_iter().flatten().filter_map(|j| j["name"].as_str().map(String::from)).collect();
                    st.core.rows = Some(view::core_rows(&v));
                }
                Err(e) => {
                    st.core.message = trf("core.list_failed", &[("error", &e)]);
                    st.core.error = true;
                }
            }
        }
        Event::CoreVersions(r, unstable) => match r {
            Ok(v) => st.core.versions = Some(view::core_versions(&v, unstable)),
            Err(e) => {
                st.core.message = trf("core.versions_failed", &[("error", &e)]);
                st.core.error = true;
            }
        },
        Event::CoreJarDone(r) => {
            st.core.busy = false;
            match r {
                Ok(t) => {
                    st.core.message = t;
                    st.core.error = false;
                }
                Err(e) => {
                    st.core.message = e;
                    st.core.error = true;
                }
            }
            list_core_jars(st, tx);
        }
        Event::Created(name, r) => {
            st.create.busy = false;
            match r {
                Ok(v) => {
                    st.message = view::create_summary(&name, &v);
                    select(st, name.clone());
                    st.create.done = Some(name);
                }
                Err(e) => st.create.error = e,
            }
        }
        Event::Deleted(name, r) => {
            st.action_running = false;
            match r {
                Ok(_) => {
                    st.message = trf("delete.done", &[("name", &name)]);
                    if is_selected(st, &name) {
                        st.selected = None;
                        st.logs.clear();
                        st.log_serial += 1;
                        st.deselect = true;
                    }
                }
                Err(e) => st.message = trf("delete.failed", &[("error", &e)]),
            }
        }
        Event::Props(name, r) => {
            st.props.busy = false;
            let reloading = std::mem::take(&mut st.props.reloading);
            if !is_selected(st, &name) {
                return;
            }
            match r {
                Ok(v) => {
                    st.props.loaded = Some((name, v));
                    if !reloading {
                        st.props.note = String::new();
                        st.props.error = false;
                    }
                }
                Err(e) => {
                    st.props.note = e;
                    st.props.error = true;
                }
            }
        }
        Event::PropsSaved(name, r) => {
            st.props.busy = false;
            if !is_selected(st, &name) {
                return;
            }
            match r {
                Ok(v) => {
                    st.props.note = view::props_summary(&v);
                    st.props.error = false;
                    st.props.saved = true;
                    // Show the values as the service stored them.
                    if let Some(h) = st.handle.clone() {
                        st.props.busy = true;
                        st.props.reloading = true;
                        let tx = tx.clone();
                        tokio::spawn(async move {
                            let r = h.call_json("properties_get", json!({"name": name})).await;
                            let _ = tx.send(Event::Props(name, r));
                        });
                    }
                }
                Err(e) => {
                    st.props.note = trf("props.not_saved", &[("error", &e)]);
                    st.props.error = true;
                }
            }
        }
        Event::Downloaded(r) => {
            st.message = match r {
                Ok(t) => t,
                Err(e) => trf("download.failed", &[("error", &e)]),
            };
        }
        Event::PluginDone(r) => {
            st.plugin_busy = false;
            st.message = match r {
                Ok(t) => t,
                Err(e) => trf("plugins.failed", &[("error", &e)]),
            };
        }
        Event::Files(name, dir, r) => {
            st.files.busy = false;
            if !is_selected(st, &name) {
                return;
            }
            match r {
                Ok(v) => {
                    let (rows, cut) = view::file_rows(&v);
                    let note = if cut {
                        tr("files.too_many").to_string()
                    } else if rows.is_empty() {
                        tr("files.none").to_string()
                    } else {
                        String::new()
                    };
                    st.files.list = Some((name, dir, rows, note));
                }
                Err(e) => st.files.list = Some((name, dir, Vec::new(), e)),
            }
        }
        Event::FileLoaded(name, path, r) => {
            st.files.busy = false;
            if !is_selected(st, &name) {
                return;
            }
            match r {
                Ok(text) => {
                    st.files.open = Some((path, view::strip_read_note(text)));
                    files_note(st, String::new(), false);
                }
                Err(e) => files_note(st, trf("files.open_failed", &[("file", &path), ("error", &e)]), true),
            }
        }
        Event::FileSaved(name, path, r) => {
            st.files.busy = false;
            if !is_selected(st, &name) {
                return;
            }
            match r {
                Ok(_) => {
                    st.files.saved = true;
                    files_note(st, trf("files.saved", &[("file", &path)]), false);
                }
                Err(e) => files_note(st, trf("props.not_saved", &[("error", &e)]), true),
            }
        }
    }
}

/// Results that belong to the instance shown now; a late reply for another one is dropped.
fn is_selected(st: &State, name: &str) -> bool {
    st.selected.as_deref() == Some(name)
}

fn files_note(st: &mut State, text: String, error: bool) {
    st.files.note = text;
    st.files.note_error = error;
}

fn token_message(st: &mut State, text: String, error: bool) {
    st.tokens.message = text;
    st.tokens.error = error;
}

/// Drop the oldest commands once their lines pass `TRANSCRIPT_MAX` (the newest is always kept).
fn trim_transcript(blocks: &mut Vec<view::CmdBlock>) {
    let mut total: usize = blocks.iter().map(|b| b.lines.len()).sum();
    while total > TRANSCRIPT_MAX && blocks.len() > 1 {
        total -= blocks.remove(0).lines.len();
    }
}

/// Drop the session; an empty `message` keeps the current one.
fn disconnect(st: &mut State, message: String) {
    st.handle = None;
    if let Some(c) = st.client.take() {
        tokio::spawn(c.close());
    }
    st.list.clear();
    st.stats = Value::Null;
    st.logs.clear();
    st.log_serial += 1;
    st.selected = None;
    st.action_running = false;
    st.plugin_busy = false;
    st.plugins = Value::Null;
    st.core = Core { rows: Some(Vec::new()), ..Default::default() };
    st.create = CreateState::default();
    st.props = PropsState { loaded: Some((String::new(), Value::Null)), ..Default::default() };
    st.files = Files { list: Some(Default::default()), open: Some(Default::default()), ..Default::default() };
    st.tokens = Tokens { rows: Some(Vec::new()), ..Default::default() };
    if !message.is_empty() {
        st.message = message;
    }
}

/// Read the list, stats and the selected instance's log. `sample` adds a chart point.
async fn refresh(st: &mut State, sample: bool) {
    let Some(h) = st.handle.clone() else { return };
    let (list, stats) = tokio::join!(h.call_json("instance_list", json!({})), h.call_json("instance_stats", json!({})));
    match list {
        Ok(Value::Array(a)) => st.list = a,
        Ok(_) => {}
        Err(e) => {
            if h.is_closed() {
                let text = trf("conn.lost", &[("error", &e)]);
                disconnect(st, text.clone());
                st.conn = Conn::Failed(text);
                return;
            }
            st.message = trf("conn.list_failed", &[("error", &e)]);
        }
    }
    if let Ok(s) = stats {
        st.stats = s;
    }
    if sample {
        for i in st.list.clone() {
            let name = i["name"].as_str().unwrap_or("").to_string();
            let s = view::stats_of(&st.stats, &name);
            let hist = st.hist.entry(name).or_default();
            push(&mut hist.cpu, s.and_then(|s| s["cpu_percent"].as_f64()).unwrap_or(0.0));
            push(&mut hist.rss, s.and_then(|s| s["rss_mb"].as_f64()).unwrap_or(0.0));
            push(&mut hist.tps, s.and_then(view::tps_now).unwrap_or(0.0));
            push(&mut hist.players, i["online_players"].as_f64().unwrap_or(0.0));
        }
        let names: Vec<_> = st.list.iter().filter_map(|i| i["name"].as_str()).collect();
        st.hist.retain(|k, _| names.contains(&k.as_str()));
    }
    if let Some(name) = st.selected.clone() {
        if !st.list.iter().any(|i| i["name"] == name.as_str()) {
            st.selected = None;
            st.logs.clear();
            st.log_serial += 1;
            return;
        }
        // Polled like the log: plugin_list from the GUI is not audited.
        let (r, plugins) = tokio::join!(
            h.call("logs_tail", json!({"name": name, "lines": LOG_LINES})),
            h.call_json("plugin_list", json!({"name": name}))
        );
        if let Ok(p) = plugins {
            st.plugins = p;
        }
        let lines = match r {
            Ok(t) => view::log_lines(&t, !st.show_rcon),
            Err(e) => vec![LogLine { text: e.into(), level: 1 }],
        };
        let changed = lines.len() != st.logs.len() || lines.last().map(|l| &l.text) != st.logs.last().map(|l| &l.text);
        if changed {
            st.logs = lines;
            st.log_serial += 1;
        }
    }
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(v)))
}

/// Copy the state into the window (models must be created on the UI thread).
fn push_ui(st: &mut State, ui: &Weak<AppWindow>) {
    let connected = st.handle.is_some();
    let rows = view::rows(&st.list, &st.stats);
    let host = if connected { view::host_text(&st.stats) } else { String::new() };
    let sel = st.selected.clone().unwrap_or_default();
    let detail = st.list.iter().find(|i| i["name"] == sel.as_str()).cloned();
    let facts = detail.as_ref().map(|d| view::facts(d, view::stats_of(&st.stats, &sel))).unwrap_or_default();
    let plugins = view::plugin_rows(&st.plugins);
    let plugin_busy = st.plugin_busy;
    let kind = detail.as_ref().and_then(|d| d["kind"].as_str()).unwrap_or("").to_string();
    let core_rows = st.core.rows.take();
    let core_names = st.core.names.clone();
    let (core_msg, core_err, core_busy) = (st.core.message.clone(), st.core.error, st.core.busy);
    let core_versions = st.core.versions.take();
    let mut proxies = vec![tr("create.no_proxy").to_string()];
    proxies.extend(st.list.iter().filter(|i| i["kind"] == "velocity").filter_map(|i| i["name"].as_str().map(String::from)));
    let (create_busy, create_err, create_done) = (st.create.busy, st.create.error.clone(), st.create.done.take());
    let props_loaded = st.props.loaded.take();
    let props_saved = std::mem::take(&mut st.props.saved);
    let (props_busy, props_note, props_err) = (st.props.busy, st.props.note.clone(), st.props.error);
    let deselect = std::mem::take(&mut st.deselect);
    let files_list = st.files.list.take();
    let files_open = st.files.open.take();
    let files_saved = std::mem::take(&mut st.files.saved);
    let (files_busy, files_note, files_err) = (st.files.busy, st.files.note.clone(), st.files.note_error);
    let charts = detail
        .as_ref()
        .map(|d| view::charts(d, st.hist.get(&sel), view::stats_of(&st.stats, &sel)))
        .unwrap_or_default();
    let status = detail.as_ref().and_then(|d| d["status"].as_str()).unwrap_or("").to_string();
    // Merged again only when something changed; `shift` = lines that dropped off the top
    // (None: unrelated to before, e.g. another instance), to move the selection with the text.
    let merged = if st.shown_serial == st.log_serial {
        None
    } else {
        let blocks = st.transcripts.get(&sel).map(Vec::as_slice).unwrap_or_default();
        let new = view::merge_log(&st.logs, blocks);
        let shift = view::line_shift(&st.shown, &new);
        st.shown = new.clone();
        st.shown_serial = st.log_serial;
        Some((new, shift))
    };
    let (serial, running, message) = (st.log_serial, st.action_running, st.message.clone());
    let (conn_state, conn_text) = (st.conn.state(), st.conn.text());
    let token_rows = st.tokens.rows.take();
    let (token_msg, token_err, token_busy) = (st.tokens.message.clone(), st.tokens.error, st.tokens.busy);
    let created = st.tokens.created.take();
    let trust = st.trust.take();
    let open_settings = std::mem::take(&mut st.open_settings);
    let clear_passphrase = std::mem::take(&mut st.clear_passphrase);
    let ui = ui.clone();
    let _ = slint::invoke_from_event_loop(move || {
        let Some(ui) = ui.upgrade() else { return };
        let sw = ui.global::<SettingsState>();
        ui.set_connected(connected);
        ui.set_host_text(host.into());
        ui.set_instances(model(rows));
        ui.set_d_status(status.clone().into());
        ui.set_d_status_text(i18n::status(&status).into());
        ui.set_d_status_color(view::status_color(&status));
        ui.set_facts(model(facts));
        ui.set_plugins(model(plugins));
        ui.set_d_kind(kind.into());
        ui.set_core_names(model(core_names.iter().map(SharedString::from).collect()));
        ui.set_proxies(model(proxies.into_iter().map(SharedString::from).collect()));
        ui.set_create_busy(create_busy);
        ui.set_create_error(create_err.into());
        if let Some(name) = create_done {
            ui.set_dialog("".into());
            ui.set_selected(name.into());
        }
        if deselect {
            ui.set_selected("".into());
        }
        if let Some((name, v)) = props_loaded {
            ui.set_props_for(name.into());
            ui.set_props(model(view::prop_rows(&v)));
            ui.set_props_dirty(false);
        }
        if props_saved {
            ui.set_props_dirty(false);
        }
        ui.set_props_busy(props_busy);
        ui.set_props_note(props_note.into());
        ui.set_props_note_error(props_err);
        if let Some(rows) = core_rows {
            sw.set_core_jars(model(rows));
        }
        sw.set_core_message(core_msg.into());
        sw.set_core_message_error(core_err);
        sw.set_core_busy(core_busy);
        if let Some((versions, hints)) = core_versions {
            sw.set_dl_versions(model(versions.into_iter().map(SharedString::from).collect()));
            sw.set_dl_hints(model(hints.into_iter().map(SharedString::from).collect()));
            sw.set_dl_version(0);
        }
        ui.set_plugin_busy(plugin_busy);
        if let Some((name, dir, rows, note)) = files_list {
            ui.set_files_for(name.into());
            ui.set_files_dir(dir.into());
            ui.set_files(model(rows));
            ui.set_files_list_note(note.into());
        }
        if let Some((path, text)) = files_open {
            ui.set_edit_path(path.into());
            ui.set_edit_text(text.into());
            ui.set_edit_dirty(false);
        }
        if files_saved {
            ui.set_edit_dirty(false);
        }
        ui.set_files_busy(files_busy);
        ui.set_files_note(files_note.into());
        ui.set_files_note_error(files_err);
        ui.set_charts(model(charts));
        // Replace the lines only when they changed: a new model lays the list out again,
        // which moves it while the user is scrolling.
        if let Some((lines, shift)) = merged {
            let n = lines.len() as i32;
            ui.set_log_lines(model(lines));
            let (a, b) = view::shift_selection(ui.get_log_sel_a(), ui.get_log_sel_b(), shift, n);
            ui.set_log_sel_a(a);
            ui.set_log_sel_b(b);
        }
        ui.set_action_running(running);
        ui.set_message(message.into());
        if !connected {
            ui.set_selected("".into());
        }
        if ui.get_log_serial() != serial {
            ui.set_log_serial(serial);
        }

        sw.set_conn_state(conn_state);
        sw.set_conn_text(conn_text.into());
        if let Some(rows) = token_rows {
            sw.set_tokens(model(rows));
        }
        sw.set_token_message(token_msg.into());
        sw.set_token_message_error(token_err);
        sw.set_token_busy(token_busy);
        if let Some((name, token, entry)) = created {
            sw.set_created_name(name.into());
            sw.set_created_token(token.into());
            sw.set_created_entry(entry.into());
            sw.set_new_token_name("".into());
        }
        if !connected {
            sw.set_created_token("".into());
            sw.set_created_entry("".into());
            sw.set_revoke_pending("".into());
        }
        if clear_passphrase {
            sw.set_passphrase("".into());
        }
        if let Some((now, old)) = trust {
            sw.set_trust_old(old.into());
            sw.set_trust_fingerprint(now.into());
        }
        if open_settings && ui.global::<WindowCtl>().get_view() != 1 {
            settings_ui::show(&ui, Some(0));
        }
    });
}
