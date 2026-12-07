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
use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use tokio::sync::mpsc;

use config::Settings;
use i18n::{tr, trf};
use ssh::{Client, ConnectError, Handle};

slint::include_modules!();

/// Seconds between two status reads; charts keep `HISTORY` points (6 minutes).
const POLL: Duration = Duration::from_secs(3);
const HISTORY: usize = 120;
const LOG_LINES: usize = 300;
const TRANSCRIPT_MAX: usize = 500;

pub struct ConnectReq {
    pub host: String,
    pub port: u16,
    pub key_path: PathBuf,
    pub passphrase: String,
    pub known: Option<String>,
}

pub enum Cmd {
    Connect(ConnectReq),
    /// The connection could not even be tried (missing address, bad port).
    ConnectInvalid(String),
    Disconnect,
    Select(String),
    Action(String, String),
    Console(String, String),
    ClearTranscript(String),
    HideRcon(bool),
    Notice(String),
    /// Push everything again (language changed).
    Repaint,
    TokenList,
    TokenCreate(String),
    TokenRevoke(String),
}

enum Event {
    Connected(u64, String, Box<Result<Client, ConnectError>>),
    ActionDone(String),
    ConsoleDone(String, Result<String, String>),
    Tokens(Result<Value, String>),
    TokenCreated(String, Result<Value, String>),
    TokenRevoked(String, Result<String, String>),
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
            Conn::Idle => tr("Not connected").into(),
            Conn::Connecting(h) => trf("Connecting to {}…", &[h]),
            Conn::Connected { host, identity } => trf("Connected to {} as {}", &[host, identity]),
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
    transcripts: HashMap<String, Vec<LogLine>>,
    action_running: bool,
    message: String,
    show_rcon: bool,
    tokens: Tokens,
    /// Host key to confirm: (shown now, trusted before if it changed).
    trust: Option<(String, String)>,
    /// Bring the settings window up (connection failed).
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
    let sw = SettingsWindow::new()?;
    // Only after a window exists: creating the first one selects the system language.
    i18n::apply(&s.language);
    let prefs = Rc::new(RefCell::new(s.clone()));

    let (tx, rx) = mpsc::unbounded_channel::<Cmd>();
    let _ = tx.send(Cmd::HideRcon(s.hide_rcon));
    if let Some(n) = notice {
        let _ = tx.send(Cmd::Notice(n));
    }

    ui.set_follow_log(s.follow_log);
    ui.set_hide_rcon(s.hide_rcon);
    settings_ui::apply_theme(&ui, &sw, &s);
    let ctx = settings_ui::Ctx { ui: ui.as_weak(), sw: sw.as_weak(), prefs: prefs.clone(), tx: tx.clone() };
    settings_ui::init(&ctx, &sw, &s);

    let c = ctx.clone();
    window::init(&ui, move || {
        c.save_window_sizes();
        let _ = slint::quit_event_loop();
    });
    let c = ctx.clone();
    ui.global::<WindowCtl>().on_open_settings(move || c.open_settings(None));

    let (w, p) = (ui.as_weak(), prefs.clone());
    ui.on_prefs_changed(move || {
        let ui = w.unwrap();
        let mut s = p.borrow_mut();
        s.follow_log = ui.get_follow_log();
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
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_send_command(move |c| {
        let name = w.unwrap().get_selected().to_string();
        let _ = t.send(Cmd::Console(name, c.trim().to_string()));
    });
    let (t, w, p) = (tx.clone(), ui.as_weak(), prefs.clone());
    ui.on_hide_rcon_changed(move |hide| {
        let _ = t.send(Cmd::HideRcon(hide));
        let mut s = p.borrow_mut();
        s.hide_rcon = hide;
        save_quietly(&s, &w.unwrap());
    });
    let (t, w) = (tx.clone(), ui.as_weak());
    ui.on_clear_transcript(move || {
        let name = w.unwrap().get_selected().to_string();
        let _ = t.send(Cmd::ClearTranscript(name));
    });

    let (weak, sweak) = (ui.as_weak(), sw.as_weak());
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(worker(rx, weak, sweak));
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
    // Connect at once when nothing has to be asked; otherwise open the settings.
    if !ctx.auto_connect() {
        ctx.open_settings(Some(0));
    }
    #[cfg(feature = "capture")]
    capture::start(&ui, &sw);
    slint::run_event_loop()?;
    Ok(())
}

/// Save after a preference changed; a failure shows in the status bar instead of a dialog.
fn save_quietly(s: &Settings, ui: &AppWindow) {
    if let Err(e) = config::save(s) {
        ui.set_message(trf("Settings not saved: {}", &[&format!("{e:#}")]).into());
    }
}

async fn worker(mut rx: mpsc::UnboundedReceiver<Cmd>, ui: Weak<AppWindow>, sw: Weak<SettingsWindow>) {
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
        push_ui(&mut st, &ui, &sw);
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
            disconnect(st, tr("Disconnected.").into());
            st.conn = Conn::Idle;
        }
        Cmd::Select(name) => {
            st.selected = Some(name);
            st.logs.clear();
            st.log_serial += 1;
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
            st.message = trf("{} '{}'… (starting waits until the server has booted)", &[&view::action_word(&action), &name]);
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call(tool, json!({"name": name})).await;
                let _ = ev.send(Event::ActionDone(view::action_summary(&action, &name, r)));
            });
        }
        Cmd::Console(name, command) => {
            let Some(h) = st.handle.clone() else { return };
            if command.is_empty() {
                return;
            }
            add_transcript(st, &name, vec![LogLine { text: format!("> {command}").into(), level: 3 }]);
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = h.call("console_command", json!({"name": name, "command": command})).await;
                let _ = ev.send(Event::ConsoleDone(name, r));
            });
        }
        Cmd::ClearTranscript(name) => {
            st.transcripts.remove(&name);
        }
        Cmd::HideRcon(hide) => {
            st.show_rcon = !hide;
            st.logs.clear();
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
            tr("First connection: compare the fingerprint, then trust it.").into()
        }
        ConnectError::HostKeyChanged { expected, actual } => {
            let t = trf("The host key changed. Expected {}, got {}.", &[&expected, &actual]);
            st.trust = Some((actual, expected));
            t
        }
        ConnectError::AuthRejected => tr("The service refused this key. Add it with setup.sh (step 5) on the server.").into(),
        ConnectError::NeedsPassphrase => tr("This key needs its passphrase.").into(),
        ConnectError::WrongPassphrase => tr("Wrong passphrase.").into(),
        ConnectError::NotPrivateKey => trf("Key: {}", &[&tr("not an OpenSSH private key")]),
        ConnectError::Unsupported(alg) => {
            trf("Key: {}", &[&format!("{alg} {}", tr("not supported (use Ed25519, ECDSA P-384 or P-521)"))])
        }
        ConnectError::Key(e) => trf("Key: {}", &[&e]),
        ConnectError::Network(e) => trf("Connection failed: {}", &[&e]),
        ConnectError::Timeout => trf("Connection failed: {}", &[&tr("No answer within 15 seconds.")]),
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
                    st.message = trf("Connected to {}.", &[&host]);
                    st.clear_passphrase = true;
                    st.tokens = Tokens::default();
                    list_tokens(st, tx);
                }
                Err(e) => connect_failed(st, e),
            }
        }
        Event::ActionDone(msg) => {
            st.action_running = false;
            st.message = msg;
        }
        Event::ConsoleDone(name, r) => {
            let (text, level) = match r {
                Ok(t) => (t, 0),
                Err(e) => (e, 2),
            };
            let lines = text.lines().map(|l| LogLine { text: l.into(), level }).collect();
            add_transcript(st, &name, lines);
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
                Err(e) => token_message(st, trf("Token list failed: {}", &[&e]), true),
            }
        }
        Event::TokenCreated(name, r) => {
            st.tokens.busy = false;
            match r {
                Ok(v) => {
                    let token = v["token"].as_str().unwrap_or("").to_string();
                    let entry = serde_json::to_string_pretty(&v["mcp_entry"]).unwrap_or_default();
                    token_message(st, trf("Created token '{}'.", &[&name]), false);
                    st.tokens.created = Some((name, token, entry));
                }
                Err(e) => token_message(st, trf("Token creation failed: {}", &[&e]), true),
            }
            list_tokens(st, tx);
        }
        Event::TokenRevoked(name, r) => {
            st.tokens.busy = false;
            match r {
                Ok(_) => token_message(st, trf("Revoked token '{}'.", &[&name]), false),
                Err(e) => token_message(st, trf("Token revoke failed: {}", &[&e]), true),
            }
            list_tokens(st, tx);
        }
    }
}

fn token_message(st: &mut State, text: String, error: bool) {
    st.tokens.message = text;
    st.tokens.error = error;
}

fn add_transcript(st: &mut State, name: &str, lines: Vec<LogLine>) {
    let t = st.transcripts.entry(name.to_string()).or_default();
    t.extend(lines);
    if t.len() > TRANSCRIPT_MAX {
        t.drain(..t.len() - TRANSCRIPT_MAX);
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
    st.selected = None;
    st.action_running = false;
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
                let text = trf("Connection lost: {}", &[&e]);
                disconnect(st, text.clone());
                st.conn = Conn::Failed(text);
                return;
            }
            st.message = trf("instance_list failed: {}", &[&e]);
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
            return;
        }
        let r = h.call("logs_tail", json!({"name": name, "lines": LOG_LINES})).await;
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

/// Copy the state into both windows (models must be created on the UI thread).
fn push_ui(st: &mut State, ui: &Weak<AppWindow>, sw: &Weak<SettingsWindow>) {
    let connected = st.handle.is_some();
    let rows = view::rows(&st.list, &st.stats);
    let host = if connected { view::host_text(&st.stats) } else { String::new() };
    let sel = st.selected.clone().unwrap_or_default();
    let detail = st.list.iter().find(|i| i["name"] == sel.as_str()).cloned();
    let facts = detail.as_ref().map(|d| view::facts(d, view::stats_of(&st.stats, &sel))).unwrap_or_default();
    let plugins = detail.as_ref().map(view::plugins).unwrap_or_default();
    let charts = detail
        .as_ref()
        .map(|d| view::charts(d, st.hist.get(&sel), view::stats_of(&st.stats, &sel)))
        .unwrap_or_default();
    let status = detail.as_ref().and_then(|d| d["status"].as_str()).unwrap_or("").to_string();
    let logs = st.logs.clone();
    let transcript = st.transcripts.get(&sel).cloned().unwrap_or_default();
    let (serial, running, message) = (st.log_serial, st.action_running, st.message.clone());
    let (conn_state, conn_text) = (st.conn.state(), st.conn.text());
    let token_rows = st.tokens.rows.take();
    let (token_msg, token_err, token_busy) = (st.tokens.message.clone(), st.tokens.error, st.tokens.busy);
    let created = st.tokens.created.take();
    let trust = st.trust.take();
    let open_settings = std::mem::take(&mut st.open_settings);
    let clear_passphrase = std::mem::take(&mut st.clear_passphrase);
    let (ui, sw) = (ui.clone(), sw.clone());
    let _ = slint::invoke_from_event_loop(move || {
        let (Some(ui), Some(sw)) = (ui.upgrade(), sw.upgrade()) else { return };
        ui.set_connected(connected);
        ui.set_host_text(host.into());
        ui.set_instances(model(rows));
        ui.set_d_status(status.clone().into());
        ui.set_d_status_text(i18n::status(&status).into());
        ui.set_d_status_color(view::status_color(&status));
        ui.set_facts(model(facts));
        ui.set_plugins(model(plugins));
        ui.set_charts(model(charts));
        ui.set_log_lines(model(logs));
        ui.set_transcript(model(transcript));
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
        if open_settings && !sw.window().is_visible() {
            settings_ui::show(&sw, Some(0));
        }
    });
}
