//! ABMPT desktop GUI: live status of every instance, resource charts, log and console.
//! Connects to the service's MCP endpoint with a token, like an AI agent.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod client;
mod config;
mod view;

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    rc::Rc,
    time::Duration,
};

use serde_json::{Value, json};
use slint::{ComponentHandle, ModelRc, VecModel, Weak};
use tokio::sync::mpsc;

use client::{Client, Handle};
use config::Settings;

slint::include_modules!();

/// Seconds between two status reads; charts keep `HISTORY` points (6 minutes).
const POLL: Duration = Duration::from_secs(3);
const HISTORY: usize = 120;
const LOG_LINES: usize = 300;
const TRANSCRIPT_MAX: usize = 500;

enum Cmd {
    Connect(Settings),
    Disconnect,
    Select(String),
    Action(String, String),
    Console(String, String),
    ClearTranscript(String),
    HideRcon(bool),
    Notice(String),
}

enum Event {
    Connected(Result<Client, String>),
    ActionDone(String),
    ConsoleDone(String, Result<String, String>),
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

#[derive(Default)]
struct State {
    client: Option<Client>,
    handle: Option<Handle>,
    url: String,
    selected: Option<String>,
    list: Vec<Value>,
    stats: Value,
    hist: HashMap<String, Hist>,
    logs: Vec<LogLine>,
    log_serial: i32,
    transcripts: HashMap<String, Vec<LogLine>>,
    action_running: bool,
    message: String,
    /// Shown once in the connection dialog (connection failed or lost).
    dialog_error: Option<String>,
    show_rcon: bool,
}

fn main() -> anyhow::Result<()> {
    // ring, as in the service: builds without cmake/NASM (aws-lc) on Windows.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    slint::BackendSelector::new()
        .backend_name("winit".into())
        // Skia draws text more sharply than femtovg's grayscale-only antialiasing.
        .renderer_name("skia".into())
        .select()?;
    let ui = AppWindow::new()?;
    let (s, notice) = config::load();
    ui.set_url(s.url.clone().into());
    ui.set_token(s.token.clone().into());
    ui.set_ca_path(s.ca_path.clone().into());
    ui.set_remember_token(s.save_token);
    ui.set_appearance(config::appearance_index(&s.appearance));
    ui.set_follow_log(s.follow_log);
    ui.set_hide_rcon(s.hide_rcon);
    ui.set_config_path(config::path().map(|p| p.display().to_string()).unwrap_or_default().into());
    let window = s.window.and_then(config::WindowSize::usable);
    // Settings as the user left them; every change is saved at once (the token only if remembered).
    let prefs = Rc::new(RefCell::new(s.clone()));

    let (tx, rx) = mpsc::unbounded_channel::<Cmd>();
    let _ = tx.send(Cmd::HideRcon(s.hide_rcon));
    if let Some(n) = notice {
        let _ = tx.send(Cmd::Notice(n));
    }

    let (w, t, p) = (ui.as_weak(), tx.clone(), prefs.clone());
    ui.on_connect(move || {
        let ui = w.unwrap();
        let s = {
            let mut s = p.borrow_mut();
            s.url = ui.get_url().trim().to_string();
            s.token = ui.get_token().trim().to_string();
            s.save_token = ui.get_remember_token();
            s.ca_path = ui.get_ca_path().trim().trim_matches('"').to_string();
            s.clone()
        };
        if let Err(e) = config::save(&s) {
            ui.set_settings_error(format!("Settings not saved: {e:#}").into());
        } else {
            ui.set_settings_error("Connecting…".into());
        }
        let _ = t.send(Cmd::Connect(s));
    });
    let (w, p) = (ui.as_weak(), prefs.clone());
    ui.on_prefs_changed(move || {
        let ui = w.unwrap();
        let mut s = p.borrow_mut();
        s.appearance = config::appearance_code(ui.get_appearance()).into();
        s.follow_log = ui.get_follow_log();
        s.hide_rcon = ui.get_hide_rcon();
        save_quietly(&s, &ui);
    });
    let (w, p) = (ui.as_weak(), prefs.clone());
    ui.window().on_close_requested(move || {
        let ui = w.unwrap();
        let win = ui.window();
        let mut s = p.borrow_mut();
        let maximized = win.is_maximized();
        // A maximized window keeps the size it had before, so restoring brings that back.
        let size = win.size().to_logical(win.scale_factor());
        s.window = Some(match (maximized, s.window) {
            (true, Some(old)) => config::WindowSize { maximized: true, ..old },
            _ => config::WindowSize { width: size.width.round(), height: size.height.round(), maximized },
        });
        let _ = config::save(&s);
        slint::CloseRequestResponse::HideWindow
    });
    let t = tx.clone();
    ui.on_disconnect(move || {
        let _ = t.send(Cmd::Disconnect);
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

    // Connect at once when everything needed was saved.
    if !s.url.is_empty() && !s.token.is_empty() {
        ui.set_settings_error("Connecting…".into());
        let _ = tx.send(Cmd::Connect(s));
    }

    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(worker(rx, weak));
    });
    if let Some(w) = window {
        ui.window().set_size(slint::LogicalSize::new(w.width, w.height));
    }
    ui.show()?;
    if window.is_some_and(|w| w.maximized) {
        ui.window().set_maximized(true);
    }
    slint::run_event_loop()?;
    Ok(())
}

/// Save after a preference changed; a failure shows in the status bar instead of a dialog.
fn save_quietly(s: &Settings, ui: &AppWindow) {
    if let Err(e) = config::save(s) {
        ui.set_message(format!("Settings not saved: {e:#}").into());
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
                handle_event(&mut st, ev);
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
        Cmd::Connect(s) => {
            st.message = format!("Connecting to {}…", s.url);
            st.url = s.url.clone();
            let ev = ev.clone();
            tokio::spawn(async move {
                let r = Client::connect(&s).await.map_err(|e| format!("{e:#}"));
                let _ = ev.send(Event::Connected(r));
            });
        }
        Cmd::Disconnect => {
            disconnect(st, "Disconnected.".into());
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
            st.message = format!("{action} '{name}'… (starting waits until the server has booted)");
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
    }
}

fn handle_event(st: &mut State, ev: Event) {
    match ev {
        Event::Connected(Ok(c)) => {
            st.handle = Some(c.handle());
            st.client = Some(c);
            st.message = format!("Connected to {}.", st.url);
        }
        Event::Connected(Err(e)) => {
            disconnect(st, format!("Connection failed: {e}"));
            st.dialog_error = Some(st.message.clone());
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
    }
}

fn add_transcript(st: &mut State, name: &str, lines: Vec<LogLine>) {
    let t = st.transcripts.entry(name.to_string()).or_default();
    t.extend(lines);
    if t.len() > TRANSCRIPT_MAX {
        t.drain(..t.len() - TRANSCRIPT_MAX);
    }
}

fn disconnect(st: &mut State, message: String) {
    st.handle = None;
    st.client = None;
    st.list.clear();
    st.stats = Value::Null;
    st.logs.clear();
    st.selected = None;
    st.action_running = false;
    st.message = message;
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
                disconnect(st, format!("Connection lost: {e}"));
                st.dialog_error = Some(st.message.clone());
                return;
            }
            st.message = format!("instance_list failed: {e}");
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

/// Copy the state into the window (models must be created on the UI thread).
fn push_ui(st: &mut State, ui: &Weak<AppWindow>) {
    let dialog_error = st.dialog_error.take();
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
    let conn_text = if connected { format!("Connected: {}", st.url) } else { "Not connected".to_string() };
    let ui = ui.clone();
    let _ = slint::invoke_from_event_loop(move || {
        let Some(ui) = ui.upgrade() else { return };
        fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
            ModelRc::from(Rc::new(VecModel::from(v)))
        }
        ui.set_connected(connected);
        ui.set_conn_text(conn_text.into());
        ui.set_host_text(host.into());
        ui.set_instances(model(rows));
        ui.set_d_status(status.clone().into());
        ui.set_d_status_color(view::status_color(&status));
        ui.set_facts(model(facts));
        ui.set_plugins(model(plugins));
        ui.set_charts(model(charts));
        ui.set_log_lines(model(logs));
        ui.set_transcript(model(transcript));
        ui.set_action_running(running);
        ui.set_message(message.into());
        if connected {
            ui.set_settings_error("".into());
            ui.set_show_settings(false);
        } else {
            ui.set_selected("".into());
            if let Some(e) = dialog_error {
                ui.set_settings_error(e.into());
                ui.set_show_settings(true);
            }
        }
        if ui.get_log_serial() != serial {
            ui.set_log_serial(serial);
        }
    });
}
