//! `abmpt tui`: terminal interface for a person to manage instances.
//!
//! It talks to the running service through the admin Unix socket, using the same MCP tools as
//! the AI agents, so locks, the boot queue, secret redaction and the audit log all apply.
//! Operations are recorded as agent `human:tui`.

mod client;

use std::{
    collections::HashSet,
    path::Path,
    time::{Duration, Instant},
};

use anyhow::Result;
use ratatui::{
    DefaultTerminal, Frame,
    crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, List, ListItem, ListState, Paragraph, Tabs, Wrap},
};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use unicode_width::UnicodeWidthChar;

use client::{Client, Handle};

const REFRESH: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Logs,
    Plugins,
    Console,
    Info,
    Output,
}

const TABS: [(Tab, &str); 5] = [
    (Tab::Logs, "1 Log"),
    (Tab::Plugins, "2 Plugins"),
    (Tab::Console, "3 Console"),
    (Tab::Info, "4 Info"),
    (Tab::Output, "5 Result"),
];

const LEVELS: [&str; 4] = ["all", "info", "warn", "error"];

/// What the confirmation prompt will do when accepted.
#[derive(Clone)]
enum Pending {
    WorldReset(String),
    Delete(String),
    PluginRemove(String, String),
    PluginRollback(String, String),
}

enum Input {
    None,
    Console(String),
    /// Type the instance name to confirm (destructive).
    TypeName { what: Pending, typed: String },
    /// y / n.
    YesNo(Pending),
    Help,
}

enum Msg {
    Instances(Result<Value, String>),
    Logs(String, Result<String, String>),
    Plugins(String, Result<Value, String>),
    Info(String, Result<String, String>),
    Console(String, String, Result<String, String>),
    OpDone(String, Result<String, String>),
}

struct App {
    h: Handle,
    tx: mpsc::UnboundedSender<Msg>,
    instances: Vec<Value>,
    list: ListState,
    tab: Tab,
    level: usize,
    logs: String,
    logs_for: String,
    scroll: usize,
    follow: bool,
    plugins: Value,
    plugin_sel: usize,
    info: String,
    console: Vec<String>,
    output: String,
    messages: Vec<(String, bool)>,
    running: Vec<String>,
    inflight: HashSet<&'static str>,
    input: Input,
    last_refresh: Option<Instant>,
    quit_armed: bool,
}

pub async fn run(socket: &Path) -> Result<()> {
    let client = Client::connect(socket).await?;
    let (tx, rx) = mpsc::unbounded_channel();
    let app = App {
        h: client.handle(),
        tx,
        instances: vec![],
        list: ListState::default().with_selected(Some(0)),
        tab: Tab::Logs,
        level: 0,
        logs: String::new(),
        logs_for: String::new(),
        scroll: 0,
        follow: true,
        plugins: Value::Null,
        plugin_sel: 0,
        info: String::new(),
        console: vec![],
        output: "(no operation run yet)".into(),
        messages: vec![("Connected to the service. Press ? for help.".into(), false)],
        running: vec![],
        inflight: HashSet::new(),
        input: Input::None,
        last_refresh: None,
        quit_armed: false,
    };
    let rt = tokio::runtime::Handle::current();
    // The UI loop blocks on terminal input, so it runs on a blocking thread; tool calls run as
    // tasks on the runtime and report back through the channel.
    let res = tokio::task::spawn_blocking(move || {
        let mut terminal = ratatui::init();
        let r = ui_loop(&mut terminal, app, rx, rt);
        ratatui::restore();
        r
    })
    .await?;
    drop(client);
    res
}

fn ui_loop(
    terminal: &mut DefaultTerminal,
    mut app: App,
    mut rx: mpsc::UnboundedReceiver<Msg>,
    rt: tokio::runtime::Handle,
) -> Result<()> {
    let _guard = rt.enter();
    loop {
        while let Ok(m) = rx.try_recv() {
            app.on_msg(m);
        }
        if app.last_refresh.is_none_or(|t| t.elapsed() >= REFRESH) {
            app.refresh();
        }
        terminal.draw(|f| draw(f, &mut app))?;
        if event::poll(Duration::from_millis(150))?
            && let Event::Key(k) = event::read()?
            && k.kind == KeyEventKind::Press
            && !app.on_key(k)
        {
            return Ok(());
        }
    }
}

// ------------------------------------------------------------------ state updates

impl App {
    fn selected(&self) -> Option<String> {
        self.list
            .selected()
            .and_then(|i| self.instances.get(i))
            .and_then(|v| v["name"].as_str())
            .map(String::from)
    }

    fn note(&mut self, text: impl Into<String>, error: bool) {
        let t = format!("{} {}", chrono::Local::now().format("%H:%M:%S"), text.into());
        self.messages.push((t, error));
        if self.messages.len() > 50 {
            self.messages.remove(0);
        }
    }

    /// Start a background tool call unless the same kind of call is still running.
    fn spawn_refresh<F>(&mut self, key: &'static str, f: F)
    where
        F: Future<Output = Msg> + Send + 'static,
    {
        if !self.inflight.insert(key) {
            return;
        }
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let _ = tx.send(f.await);
        });
    }

    fn refresh(&mut self) {
        self.last_refresh = Some(Instant::now());
        let h = self.h.clone();
        self.spawn_refresh("instances", async move {
            Msg::Instances(h.call_json("instance_list", json!({})).await)
        });
        let Some(name) = self.selected() else { return };
        let h = self.h.clone();
        match self.tab {
            Tab::Logs => {
                let level = LEVELS[self.level];
                self.spawn_refresh("logs", async move {
                    let r = h
                        .call("logs_tail", json!({"name": name, "lines": 300, "level": level}))
                        .await;
                    Msg::Logs(name, r)
                });
            }
            Tab::Plugins => self.spawn_refresh("plugins", async move {
                let r = h.call_json("plugin_list", json!({"name": name})).await;
                Msg::Plugins(name, r)
            }),
            Tab::Info => self.spawn_refresh("info", async move {
                let r = h.call("instance_get", json!({"name": name})).await;
                Msg::Info(name, r)
            }),
            _ => {}
        }
    }

    fn on_msg(&mut self, m: Msg) {
        match m {
            Msg::Instances(r) => {
                self.inflight.remove("instances");
                match r {
                    Ok(Value::Array(mut a)) => {
                        let keep = self.selected();
                        // Backend servers right after their proxy.
                        a.sort_by_key(|v| {
                            let name = v["name"].as_str().unwrap_or("").to_string();
                            match v["proxy"].as_str() {
                                Some(p) => (p.to_string(), 1, name),
                                None => (name, 0, String::new()),
                            }
                        });
                        self.instances = a;
                        let idx = keep
                            .and_then(|n| self.instances.iter().position(|v| v["name"] == n.as_str()))
                            .unwrap_or(0);
                        self.list.select((!self.instances.is_empty()).then_some(idx));
                    }
                    Ok(_) => {}
                    Err(e) => self.note(format!("Failed to read the instance list: {e}"), true),
                }
            }
            Msg::Logs(name, r) => {
                self.inflight.remove("logs");
                if self.selected().as_deref() == Some(&name) {
                    if self.logs_for != name {
                        self.follow = true;
                    }
                    self.logs_for = name;
                    self.logs = r.unwrap_or_else(|e| e);
                }
            }
            Msg::Plugins(name, r) => {
                self.inflight.remove("plugins");
                if self.selected().as_deref() == Some(&name) {
                    self.plugins = r.unwrap_or_else(|e| json!({"error": e}));
                }
            }
            Msg::Info(name, r) => {
                self.inflight.remove("info");
                if self.selected().as_deref() == Some(&name) {
                    self.info = r.unwrap_or_else(|e| e);
                }
            }
            Msg::Console(name, cmd, r) => {
                let (out, err) = match r {
                    Ok(t) => (t, false),
                    Err(e) => (e, true),
                };
                self.console.push(format!("[{name}]> {cmd}"));
                self.console
                    .extend(out.lines().map(|l| if err { format!("  ! {l}") } else { format!("  {l}") }));
                if self.console.len() > 2000 {
                    let cut = self.console.len() - 2000;
                    self.console.drain(..cut);
                }
                self.scroll = 0;
                self.follow = true;
            }
            Msg::OpDone(label, r) => {
                self.running.retain(|x| x != &label);
                let (text, err) = match &r {
                    Ok(t) => (summarize(t), summarize_failed(t)),
                    Err(e) => (e.lines().next().unwrap_or("").to_string(), true),
                };
                self.note(format!("{label}: {}", if err { "FAILED" } else { "done" }), err);
                self.note(format!("  {text}"), err);
                self.output = format!("{label}\n\n{}", r.unwrap_or_else(|e| e));
                self.last_refresh = None;
            }
        }
    }

    /// Run a state-changing tool in the background; the result goes to the Result tab.
    fn op(&mut self, label: String, tool: &'static str, args: Value) {
        if self.running.contains(&label) {
            self.note(format!("{label} is already running"), true);
            return;
        }
        self.running.push(label.clone());
        self.note(format!("{label}: started"), false);
        let h = self.h.clone();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let r = h.call(tool, args).await;
            let _ = tx.send(Msg::OpDone(label, r));
        });
    }

    fn selected_plugin(&self) -> Option<String> {
        self.plugins["installed"]
            .as_array()?
            .get(self.plugin_sel)?
            .get("name")?
            .as_str()
            .map(String::from)
    }

    fn switch_tab(&mut self, t: Tab) {
        self.tab = t;
        self.scroll = 0;
        self.follow = true;
        self.last_refresh = None;
    }

    /// Handle a key; returns false to quit.
    fn on_key(&mut self, k: KeyEvent) -> bool {
        let ctrl_c = k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c');
        match std::mem::replace(&mut self.input, Input::None) {
            Input::None => {}
            Input::Help => return !ctrl_c,
            Input::Console(mut s) => {
                match k.code {
                    KeyCode::Esc => {}
                    KeyCode::Enter => {
                        let cmd = s.trim().to_string();
                        if let (Some(name), false) = (self.selected(), cmd.is_empty()) {
                            let h = self.h.clone();
                            let tx = self.tx.clone();
                            tokio::spawn(async move {
                                let r = h
                                    .call("console_command", json!({"name": name, "command": cmd}))
                                    .await;
                                let _ = tx.send(Msg::Console(name, cmd, r));
                            });
                        }
                    }
                    KeyCode::Backspace => {
                        s.pop();
                        self.input = Input::Console(s);
                    }
                    KeyCode::Char(c) if !ctrl_c => {
                        s.push(c);
                        self.input = Input::Console(s);
                    }
                    _ => self.input = Input::Console(s),
                }
                return !ctrl_c;
            }
            Input::TypeName { what, mut typed } => {
                let expected = match &what {
                    Pending::WorldReset(n) | Pending::Delete(n) => n.clone(),
                    _ => String::new(),
                };
                match k.code {
                    KeyCode::Esc => self.note("Cancelled", false),
                    KeyCode::Enter if typed == expected => self.confirmed(what),
                    KeyCode::Enter => self.note("Name does not match; cancelled", true),
                    KeyCode::Backspace => {
                        typed.pop();
                        self.input = Input::TypeName { what, typed };
                    }
                    KeyCode::Char(c) if !ctrl_c => {
                        typed.push(c);
                        self.input = Input::TypeName { what, typed };
                    }
                    _ => self.input = Input::TypeName { what, typed },
                }
                return !ctrl_c;
            }
            Input::YesNo(what) => {
                match k.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') => self.confirmed(what),
                    _ => self.note("Cancelled", false),
                }
                return !ctrl_c;
            }
        }

        if ctrl_c || k.code == KeyCode::Char('q') {
            if self.running.is_empty() || self.quit_armed {
                return false;
            }
            self.quit_armed = true;
            self.note(
                "Operations are still running. Quitting stops waiting for them (the service may continue them). Press q again to quit.",
                true,
            );
            return true;
        }
        self.quit_armed = false;

        let name = self.selected();
        match k.code {
            KeyCode::Char('?') => self.input = Input::Help,
            KeyCode::Up | KeyCode::Char('k') => self.move_sel(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_sel(1),
            KeyCode::Char('1') => self.switch_tab(Tab::Logs),
            KeyCode::Char('2') => self.switch_tab(Tab::Plugins),
            KeyCode::Char('3') => self.switch_tab(Tab::Console),
            KeyCode::Char('4') => self.switch_tab(Tab::Info),
            KeyCode::Char('5') => self.switch_tab(Tab::Output),
            KeyCode::Tab => {
                let i = TABS.iter().position(|(t, _)| *t == self.tab).unwrap_or(0);
                self.switch_tab(TABS[(i + 1) % TABS.len()].0);
            }
            KeyCode::PageUp => {
                self.follow = false;
                self.scroll += 10;
            }
            KeyCode::PageDown => {
                self.scroll = self.scroll.saturating_sub(10);
                if self.scroll == 0 {
                    self.follow = true;
                }
            }
            KeyCode::End | KeyCode::Char('G') => {
                self.scroll = 0;
                self.follow = true;
            }
            KeyCode::Char('f') if self.tab == Tab::Logs => {
                self.level = (self.level + 1) % LEVELS.len();
                self.last_refresh = None;
            }
            KeyCode::Char('[') if self.tab == Tab::Plugins => {
                self.plugin_sel = self.plugin_sel.saturating_sub(1)
            }
            KeyCode::Char(']') if self.tab == Tab::Plugins => self.plugin_sel += 1,
            _ => {
                let Some(name) = name else {
                    self.note("No instance selected", true);
                    return true;
                };
                self.instance_key(k.code, name);
            }
        }
        true
    }

    fn instance_key(&mut self, code: KeyCode, name: String) {
        let a = json!({"name": name});
        match code {
            KeyCode::Char('s') => self.op(format!("Start {name}"), "instance_start", a),
            KeyCode::Char('x') => self.op(format!("Stop {name}"), "instance_stop", a),
            KeyCode::Char('r') => self.op(format!("Restart {name}"), "instance_restart", a),
            KeyCode::Char('i') => self.op(format!("Initialize {name}"), "instance_initialize", a),
            KeyCode::Char('c') | KeyCode::Char(':') | KeyCode::Enter => {
                self.switch_tab(Tab::Console);
                self.input = Input::Console(String::new());
            }
            KeyCode::Char('W') => {
                self.input = Input::TypeName {
                    what: Pending::WorldReset(name),
                    typed: String::new(),
                }
            }
            KeyCode::Char('D') => {
                self.input = Input::TypeName {
                    what: Pending::Delete(name),
                    typed: String::new(),
                }
            }
            KeyCode::Char('X') | KeyCode::Char('R') if self.tab == Tab::Plugins => {
                match self.selected_plugin() {
                    Some(p) if code == KeyCode::Char('X') => {
                        self.input = Input::YesNo(Pending::PluginRemove(name, p))
                    }
                    Some(p) => self.input = Input::YesNo(Pending::PluginRollback(name, p)),
                    None => self.note("No plugin selected (use [ and ])", true),
                }
            }
            _ => {}
        }
    }

    fn confirmed(&mut self, what: Pending) {
        match what {
            Pending::WorldReset(n) => self.op(
                format!("Reset world of {n}"),
                "world_reset",
                json!({"name": n, "confirm": true}),
            ),
            Pending::Delete(n) => self.op(
                format!("Delete instance {n}"),
                "instance_delete",
                json!({"name": n, "confirm": true}),
            ),
            Pending::PluginRemove(n, p) => self.op(
                format!("Remove plugin {p} ({n})"),
                "plugin_remove",
                json!({"name": n, "plugin": p}),
            ),
            Pending::PluginRollback(n, p) => self.op(
                format!("Roll back plugin {p} ({n})"),
                "plugin_rollback",
                json!({"name": n, "plugin": p, "restart": false}),
            ),
        }
    }

    fn move_sel(&mut self, d: i32) {
        if self.instances.is_empty() {
            return;
        }
        let n = self.instances.len() as i32;
        let i = self.list.selected().unwrap_or(0) as i32;
        let next = (i + d).rem_euclid(n) as usize;
        if Some(next) != self.list.selected() {
            self.list.select(Some(next));
            self.logs.clear();
            self.plugins = Value::Null;
            self.info.clear();
            self.plugin_sel = 0;
            self.scroll = 0;
            self.follow = true;
            self.last_refresh = None;
        }
    }
}

/// One-line summary of an operation result.
fn summarize(t: &str) -> String {
    match serde_json::from_str::<Value>(t) {
        Ok(v) => {
            if let Some(n) = v.get("note").and_then(Value::as_str).filter(|_| v.get("ok").is_none()) {
                return truncate_chars(n, 160);
            }
            let boot = if v.get("boot").is_some() { &v["boot"] } else { &v };
            let mut parts = vec![];
            if let Some(ok) = boot.get("ok").and_then(Value::as_bool) {
                parts.push(if ok { "OK".to_string() } else { "FAILED".to_string() });
            }
            if let Some(s) = boot.get("seconds").and_then(Value::as_f64) {
                parts.push(format!("{s:.1}s"));
            }
            if let Some(f) = boot.get("failure").and_then(Value::as_str) {
                parts.push(f.to_string());
            }
            if let Some(n) = boot.get("error_count").and_then(Value::as_u64).filter(|n| *n > 0) {
                parts.push(format!("{n} errors"));
            }
            if let Some(m) = v.get("freed_mb").and_then(Value::as_f64) {
                parts.push(format!("freed {m} MB"));
            }
            if parts.is_empty() {
                truncate_chars(&v.to_string(), 160)
            } else {
                parts.join(", ") + " (details: 5 Result)"
            }
        }
        Err(_) => truncate_chars(t.lines().next().unwrap_or(""), 160),
    }
}

fn summarize_failed(t: &str) -> bool {
    serde_json::from_str::<Value>(t)
        .ok()
        .and_then(|v| {
            let b = if v.get("boot").is_some() { v["boot"].clone() } else { v };
            b.get("ok").and_then(Value::as_bool)
        })
        .is_some_and(|ok| !ok)
}

fn truncate_chars(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

/// Wrap text to `width` display columns (CJK-aware), keeping every line.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(10);
    let mut out = vec![];
    for line in text.lines() {
        let mut cur = String::new();
        let mut w = 0;
        for ch in line.chars() {
            let cw = ch.width().unwrap_or(0);
            if w + cw > width {
                out.push(std::mem::take(&mut cur));
                cur.push_str("  ");
                w = 2;
            }
            cur.push(ch);
            w += cw;
        }
        out.push(cur);
    }
    out
}

// ------------------------------------------------------------------ drawing

fn status_style(s: &str) -> Style {
    match s {
        "running" => Style::new().fg(Color::Green),
        "starting" | "stopping" | "initializing" => Style::new().fg(Color::Yellow),
        "created" => Style::new().fg(Color::Cyan),
        _ => Style::new().fg(Color::DarkGray),
    }
}

fn status_label(s: &str) -> &'static str {
    match s {
        "running" => "running",
        "starting" => "starting",
        "stopping" => "stopping",
        "initializing" => "init",
        "created" => "new",
        "stopped" => "stopped",
        _ => "?",
    }
}

fn draw(f: &mut Frame, app: &mut App) {
    let [main, msgs, keys] = Layout::vertical([
        Constraint::Min(8),
        Constraint::Length(6),
        Constraint::Length(1),
    ])
    .areas(f.area());
    let [left, right] = Layout::horizontal([Constraint::Length(47), Constraint::Min(20)]).areas(main);

    // Instance list.
    let items: Vec<ListItem> = app
        .instances
        .iter()
        .map(|v| {
            let st = v["status"].as_str().unwrap_or("?");
            let players = v["online_players"].as_u64().map(|n| format!(" {n}p")).unwrap_or_default();
            let busy = if v.get("busy").is_some() { " ⏳" } else { "" };
            // ◆ Velocity proxy, └ backend server of the proxy above.
            let mark = if v["kind"] == "velocity" {
                "◆"
            } else if v.get("proxy").is_some() {
                "└"
            } else {
                " "
            };
            // Names are ASCII (validate_name), so char counts are display widths.
            let name = v["name"].as_str().unwrap_or("?");
            let name = if name.len() > 20 { format!("{}…", &name[..19]) } else { name.to_string() };
            ListItem::new(Line::from(vec![
                Span::raw(format!("{mark}{name:<20} ")),
                Span::styled(format!("{:<8}", status_label(st)), status_style(st)),
                Span::raw(format!(" :{}{players}{busy}", v["game_port"])),
            ]))
        })
        .collect();
    let title = format!(" Instances ({}) ", app.instances.len());
    let list = List::new(items)
        .block(Block::bordered().title(title))
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED))
        .highlight_symbol("▶ ");
    if app.instances.is_empty() {
        f.render_widget(
            Paragraph::new("No instances.\nCreate one through an AI agent (instance_create).")
                .block(Block::bordered().title(" Instances ")),
            left,
        );
    } else {
        f.render_stateful_widget(list, left, &mut app.list);
    }

    // Right pane: tabs + content.
    let [tabs_area, body] = Layout::vertical([Constraint::Length(1), Constraint::Min(3)]).areas(right);
    let sel = TABS.iter().position(|(t, _)| *t == app.tab).unwrap_or(0);
    f.render_widget(
        Tabs::new(TABS.iter().map(|(_, n)| *n))
            .select(sel)
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        tabs_area,
    );
    let name = app.selected().unwrap_or_default();
    match app.tab {
        Tab::Logs => {
            let title = format!(" {name} log (level >= {}, f to change) ", LEVELS[app.level]);
            draw_text(f, body, &title, &app.logs, app.scroll, true);
        }
        Tab::Plugins => draw_plugins(f, body, app, &name),
        Tab::Console => {
            let text = if app.console.is_empty() {
                "Press c to type a console command (no leading /), Enter to send, Esc to cancel.\nUse x / r instead of stop / restart.".to_string()
            } else {
                app.console.join("\n")
            };
            draw_text(f, body, &format!(" Console {name} "), &text, app.scroll, false);
        }
        Tab::Info => draw_text(f, body, &format!(" {name} info "), &app.info, app.scroll, false),
        Tab::Output => draw_text(f, body, " Full result of the last operation ", &app.output, app.scroll, false),
    }

    // Messages.
    let lines: Vec<Line> = app
        .messages
        .iter()
        .rev()
        .take(msgs.height.saturating_sub(2) as usize)
        .rev()
        .map(|(t, err)| {
            Line::styled(
                t.clone(),
                if *err { Style::new().fg(Color::Red) } else { Style::new() },
            )
        })
        .collect();
    let running = if app.running.is_empty() {
        " Messages ".to_string()
    } else {
        format!(" Messages - running: {} ", app.running.join(", "))
    };
    f.render_widget(Paragraph::new(lines).block(Block::bordered().title(running)), msgs);

    f.render_widget(
        Paragraph::new(
            " ↑↓ select  s start  x stop  r restart  i init  c console  W reset world  D delete  1-5/Tab tabs  ? help  q quit",
        )
        .style(Style::new().fg(Color::Black).bg(Color::Gray)),
        keys,
    );

    // Popups.
    match &app.input {
        Input::Console(s) => popup(f, " Console command (Enter to send, Esc to cancel) ", &format!("> {s}▏"), 3),
        Input::TypeName { what, typed } => {
            let (t, n) = match what {
                Pending::WorldReset(n) => (format!("Permanently delete the world of {n} (no backup)."), n),
                Pending::Delete(n) => (
                    format!("Permanently delete instance {n}: world, plugins, configs, logs and backups."),
                    n,
                ),
                _ => (String::new(), &String::new()),
            };
            popup(
                f,
                " Confirm ",
                &format!("{t}\nThis cannot be undone. Type {n} and press Enter to confirm, Esc to cancel.\n\n> {typed}▏"),
                7,
            );
        }
        Input::YesNo(what) => {
            let t = match what {
                Pending::PluginRemove(n, p) => format!("Remove plugin {p} from {n}? (the jar is kept as a backup; applies after a restart)"),
                Pending::PluginRollback(n, p) => format!("Roll plugin {p} of {n} back to the previous version? (applies after a restart)"),
                _ => String::new(),
            };
            popup(f, " Confirm ", &format!("{t}\n\ny to confirm, any other key to cancel"), 6);
        }
        Input::Help => popup(f, " Keys (any key to close) ", HELP, 22),
        Input::None => {}
    }
}

const HELP: &str = "\
↑ ↓ / j k     select instance
s / x / r     start / stop / restart (waits until done; details in 5 Result)
i             initialize (boot once to generate configs, bound to 127.0.0.1)
c / : / Enter type a console command
W             reset the world (type the instance name to confirm; no backup)
D             delete the instance (type the instance name to confirm)
1 2 3 4 5     Log / Plugins / Console / Info / Result
Tab           next tab
PgUp PgDn     scroll; End or G back to the newest lines
f             Log tab: cycle minimum level all/info/warn/error
[ ]           Plugins tab: select a plugin
X / R         Plugins tab: remove / roll back to previous version (y to confirm)
q / Ctrl-C    quit (press twice while operations are running)

The screen refreshes every 2 seconds. Operations are recorded in the audit
log as agent human:tui and use the same instance locks as the AI agents:
an instance an agent is working on reports who is doing what.
Create instances, upload plugins and edit config files through an AI agent or curl.";

fn popup(f: &mut Frame, title: &str, text: &str, height: u16) {
    let a = f.area();
    let w = a.width.saturating_sub(8).min(90);
    let h = height.min(a.height);
    let r = Rect::new(a.x + (a.width - w) / 2, a.y + (a.height.saturating_sub(h)) / 2, w, h);
    f.render_widget(Clear, r);
    f.render_widget(
        Paragraph::new(text.to_string()).wrap(Wrap { trim: false }).block(
            Block::bordered()
                .title(title.to_string())
                .border_style(Style::new().fg(Color::Yellow)),
        ),
        r,
    );
}

/// Scrollable text; `scroll` counts lines up from the bottom.
fn draw_text(f: &mut Frame, area: Rect, title: &str, text: &str, scroll: usize, color_levels: bool) {
    let inner_w = area.width.saturating_sub(2) as usize;
    let inner_h = area.height.saturating_sub(2) as usize;
    let lines = wrap(text, inner_w);
    let max_scroll = lines.len().saturating_sub(inner_h);
    let s = scroll.min(max_scroll);
    let start = lines.len().saturating_sub(inner_h + s);
    let shown: Vec<Line> = lines
        .iter()
        .skip(start)
        .take(inner_h)
        .map(|l| {
            let style = if !color_levels {
                Style::new()
            } else if l.contains("/ERROR]") || l.contains(" ERROR") {
                Style::new().fg(Color::Red)
            } else if l.contains("/WARN]") {
                Style::new().fg(Color::Yellow)
            } else {
                Style::new()
            };
            Line::styled(l.clone(), style)
        })
        .collect();
    let mut title = title.to_string();
    if s > 0 {
        title.push_str(&format!("[{s} lines up, End for newest] "));
    }
    f.render_widget(Paragraph::new(shown).block(Block::bordered().title(title)), area);
}

fn draw_plugins(f: &mut Frame, area: Rect, app: &mut App, name: &str) {
    let mut lines = vec![];
    if let Some(e) = app.plugins.get("error").and_then(Value::as_str) {
        lines.push(Line::styled(e.to_string(), Style::new().fg(Color::Red)));
    }
    let installed = app.plugins["installed"].as_array().cloned().unwrap_or_default();
    if !installed.is_empty() {
        app.plugin_sel = app.plugin_sel.min(installed.len() - 1);
    }
    for (i, p) in installed.iter().enumerate() {
        let pname = p["name"].as_str().unwrap_or("?");
        let backups = app.plugins["backups"]
            .as_array()
            .and_then(|a| a.iter().find(|b| b["plugin"] == pname))
            .and_then(|b| b["backups"].as_array())
            .map(|a| a.len())
            .unwrap_or(0);
        let text = format!(
            "{} {:<24} {:<16} {}  {backups} backup(s)",
            if i == app.plugin_sel { "▶" } else { " " },
            pname,
            p["version"].as_str().unwrap_or("-"),
            p["file"].as_str().unwrap_or(""),
        );
        let style = if i == app.plugin_sel {
            Style::new().add_modifier(Modifier::REVERSED)
        } else {
            Style::new()
        };
        lines.push(Line::styled(text, style));
    }
    if installed.is_empty() && app.plugins.get("error").is_none() {
        lines.push(Line::raw("No plugins installed. Deploy plugins through an AI agent (plugin_deploy)."));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled(
        "[ ] select   X remove   R roll back to previous version   (applies after a restart)",
        Style::new().fg(Color::DarkGray),
    ));
    f.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(format!(" {name} plugins "))),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_by_display_width() {
        assert_eq!(wrap("abcdefghijkl", 10), ["abcdefghij", "  kl"]);
        assert_eq!(wrap("中文中文中文", 10), ["中文中文中", "  文"]);
        assert_eq!(wrap("a\n\nb", 10), ["a", "", "b"]);
    }

    #[test]
    fn summaries() {
        let boot = r#"{"ok":true,"status":"running","seconds":12.34,"error_count":0}"#;
        assert!(summarize(boot).starts_with("OK, 12.3s"));
        assert!(!summarize_failed(boot));
        let restart = r#"{"stop":{},"boot":{"ok":false,"failure":"timeout","seconds":1.0}}"#;
        assert!(summarize(restart).contains("timeout"));
        assert!(summarize_failed(restart));
        assert_eq!(summarize("deleted core jar 'x'"), "deleted core jar 'x'");
    }
}
