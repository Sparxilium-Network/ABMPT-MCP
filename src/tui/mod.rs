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
    widgets::{Block, Clear, List, ListItem, ListState, Paragraph, Tabs},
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
    (Tab::Plugins, "2 插件"),
    (Tab::Console, "3 主控台"),
    (Tab::Info, "4 資訊"),
    (Tab::Output, "5 結果"),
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
        output: "（尚未執行任何操作）".into(),
        messages: vec![("已連線到服務。按 ? 查看按鍵說明。".into(), false)],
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
                    Ok(Value::Array(a)) => {
                        let keep = self.selected();
                        self.instances = a;
                        let idx = keep
                            .and_then(|n| self.instances.iter().position(|v| v["name"] == n.as_str()))
                            .unwrap_or(0);
                        self.list.select((!self.instances.is_empty()).then_some(idx));
                    }
                    Ok(_) => {}
                    Err(e) => self.note(format!("讀取實例列表失敗：{e}"), true),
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
                self.note(format!("{label}：{}", if err { "失敗" } else { "完成" }), err);
                self.note(format!("  {text}"), err);
                self.output = format!("{label}\n\n{}", r.unwrap_or_else(|e| e));
                self.last_refresh = None;
            }
        }
    }

    /// Run a state-changing tool in the background; the result goes to the 結果 tab.
    fn op(&mut self, label: String, tool: &'static str, args: Value) {
        if self.running.contains(&label) {
            self.note(format!("{label} 已在執行中"), true);
            return;
        }
        self.running.push(label.clone());
        self.note(format!("{label}：開始"), false);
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
                    KeyCode::Esc => self.note("已取消", false),
                    KeyCode::Enter if typed == expected => self.confirmed(what),
                    KeyCode::Enter => self.note("名稱不符，已取消", true),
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
                    _ => self.note("已取消", false),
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
                "還有操作在執行中。離開會中斷等待（服務端可能已在進行）。再按一次 q 離開。",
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
                    self.note("沒有選取實例", true);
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
            KeyCode::Char('s') => self.op(format!("開機 {name}"), "instance_start", a),
            KeyCode::Char('x') => self.op(format!("關機 {name}"), "instance_stop", a),
            KeyCode::Char('r') => self.op(format!("重啟 {name}"), "instance_restart", a),
            KeyCode::Char('i') => self.op(format!("初始化 {name}"), "instance_initialize", a),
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
                    None => self.note("沒有選取插件（用 [ ] 選擇）", true),
                }
            }
            _ => {}
        }
    }

    fn confirmed(&mut self, what: Pending) {
        match what {
            Pending::WorldReset(n) => self.op(
                format!("重設世界 {n}"),
                "world_reset",
                json!({"name": n, "confirm": true}),
            ),
            Pending::Delete(n) => self.op(
                format!("刪除實例 {n}"),
                "instance_delete",
                json!({"name": n, "confirm": true}),
            ),
            Pending::PluginRemove(n, p) => self.op(
                format!("移除插件 {p}（{n}）"),
                "plugin_remove",
                json!({"name": n, "plugin": p}),
            ),
            Pending::PluginRollback(n, p) => self.op(
                format!("退回插件 {p}（{n}）"),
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
                parts.push(if ok { "成功".to_string() } else { "失敗".to_string() });
            }
            if let Some(s) = boot.get("seconds").and_then(Value::as_f64) {
                parts.push(format!("{s:.1} 秒"));
            }
            if let Some(f) = boot.get("failure").and_then(Value::as_str) {
                parts.push(f.to_string());
            }
            if let Some(n) = boot.get("error_count").and_then(Value::as_u64).filter(|n| *n > 0) {
                parts.push(format!("{n} 個錯誤"));
            }
            if let Some(m) = v.get("freed_mb").and_then(Value::as_f64) {
                parts.push(format!("釋放 {m} MB"));
            }
            if parts.is_empty() {
                truncate_chars(&v.to_string(), 160)
            } else {
                parts.join("，") + "（詳見 5 結果）"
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

fn status_zh(s: &str) -> &'static str {
    match s {
        "running" => "執行中",
        "starting" => "開機中",
        "stopping" => "關機中",
        "initializing" => "初始化",
        "created" => "未初始化",
        "stopped" => "已停止",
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
    let [left, right] = Layout::horizontal([Constraint::Length(34), Constraint::Min(20)]).areas(main);

    // Instance list.
    let items: Vec<ListItem> = app
        .instances
        .iter()
        .map(|v| {
            let st = v["status"].as_str().unwrap_or("?");
            let players = v["online_players"].as_u64().map(|n| format!(" {n}人")).unwrap_or_default();
            let busy = if v.get("busy").is_some() { " ⏳" } else { "" };
            ListItem::new(Line::from(vec![
                Span::raw(format!("{:<14}", v["name"].as_str().unwrap_or("?"))),
                Span::styled(status_zh(st), status_style(st)),
                Span::raw(format!(" :{}{players}{busy}", v["game_port"])),
            ]))
        })
        .collect();
    let title = format!(" 實例（{}） ", app.instances.len());
    let list = List::new(items)
        .block(Block::bordered().title(title))
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED))
        .highlight_symbol("▶ ");
    if app.instances.is_empty() {
        f.render_widget(
            Paragraph::new("沒有實例。\n建立實例請透過 AI（instance_create）。")
                .block(Block::bordered().title(" 實例 ")),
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
            let title = format!(" {name} log（等級 ≥ {}，f 切換） ", LEVELS[app.level]);
            draw_text(f, body, &title, &app.logs, app.scroll, true);
        }
        Tab::Plugins => draw_plugins(f, body, app, &name),
        Tab::Console => {
            let text = if app.console.is_empty() {
                "按 c 輸入主控台指令（不需要 /），Enter 送出，Esc 取消。\nstop／restart 請改用 x／r。".to_string()
            } else {
                app.console.join("\n")
            };
            draw_text(f, body, &format!(" 主控台 {name} "), &text, app.scroll, false);
        }
        Tab::Info => draw_text(f, body, &format!(" {name} 資訊 "), &app.info, app.scroll, false),
        Tab::Output => draw_text(f, body, " 最近一次操作的完整結果 ", &app.output, app.scroll, false),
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
        " 訊息 ".to_string()
    } else {
        format!(" 訊息 — 執行中：{} ", app.running.join("、"))
    };
    f.render_widget(Paragraph::new(lines).block(Block::bordered().title(running)), msgs);

    f.render_widget(
        Paragraph::new(
            " ↑↓ 選實例  s 開機  x 關機  r 重啟  i 初始化  c 主控台  W 重設世界  D 刪除  1-5/Tab 分頁  ? 說明  q 離開",
        )
        .style(Style::new().fg(Color::Black).bg(Color::Gray)),
        keys,
    );

    // Popups.
    match &app.input {
        Input::Console(s) => popup(f, " 主控台指令（Enter 送出，Esc 取消） ", &format!("> {s}▏"), 3),
        Input::TypeName { what, typed } => {
            let (t, n) = match what {
                Pending::WorldReset(n) => ("永久刪除世界（不備份）", n),
                Pending::Delete(n) => ("永久刪除整個實例（世界、插件、設定、log、備份）", n),
                _ => ("", &String::new()),
            };
            popup(
                f,
                " 確認 ",
                &format!("{t}：{n}\n無法復原。輸入實例名稱 {n} 後按 Enter 確認，Esc 取消。\n\n> {typed}▏"),
                6,
            );
        }
        Input::YesNo(what) => {
            let t = match what {
                Pending::PluginRemove(n, p) => format!("從 {n} 移除插件 {p}？（jar 會保留為備份，重啟後生效）"),
                Pending::PluginRollback(n, p) => format!("把 {n} 的插件 {p} 換回上一個版本？（重啟後生效）"),
                _ => String::new(),
            };
            popup(f, " 確認 ", &format!("{t}\n\ny 確認，其他鍵取消"), 5);
        }
        Input::Help => popup(f, " 按鍵說明（任意鍵關閉） ", HELP, 22),
        Input::None => {}
    }
}

const HELP: &str = "\
↑ ↓ / j k     選擇實例
s / x / r     開機 / 關機 / 重啟（會等到完成，結果在 5 結果）
i             初始化（開機一次產生設定檔，只綁 127.0.0.1）
c / : / Enter 輸入主控台指令
W             重設世界（輸入實例名稱確認，不備份）
D             刪除實例（輸入實例名稱確認）
1 2 3 4 5     Log / 插件 / 主控台 / 資訊 / 結果
Tab           下一個分頁
PgUp PgDn     捲動；End 或 G 回到最新
f             Log 分頁：切換最低等級 all/info/warn/error
[ ]           插件分頁：選擇插件
X / R         插件分頁：移除 / 退回上一版（y 確認）
q / Ctrl-C    離開（有操作執行中時要按兩次）

畫面每 2 秒自動更新。所有操作都會記錄在稽核紀錄，
身分為 human:tui，並和 AI 共用同一套實例鎖：
AI 正在操作的實例會回報誰在進行什麼操作。
建立實例、上傳插件、修改設定檔請透過 AI 或 curl。";

fn popup(f: &mut Frame, title: &str, text: &str, height: u16) {
    let a = f.area();
    let w = a.width.saturating_sub(8).min(90);
    let h = height.min(a.height);
    let r = Rect::new(a.x + (a.width - w) / 2, a.y + (a.height.saturating_sub(h)) / 2, w, h);
    f.render_widget(Clear, r);
    f.render_widget(
        Paragraph::new(text.to_string()).block(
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
        title.push_str(&format!("[往上 {s} 行，End 回到最新] "));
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
            "{} {:<24} {:<16} {}  備份 {backups} 個",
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
        lines.push(Line::raw("沒有安裝插件。部署插件請透過 AI（plugin_deploy）。"));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled(
        "[ ] 選擇   X 移除   R 退回上一版   （重啟後生效）",
        Style::new().fg(Color::DarkGray),
    ));
    f.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(format!(" {name} 插件 "))),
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
        assert!(summarize(boot).starts_with("成功，12.3 秒"));
        assert!(!summarize_failed(boot));
        let restart = r#"{"stop":{},"boot":{"ok":false,"failure":"timeout","seconds":1.0}}"#;
        assert!(summarize(restart).contains("timeout"));
        assert!(summarize_failed(restart));
        assert_eq!(summarize("deleted core jar 'x'"), "deleted core jar 'x'");
    }
}
