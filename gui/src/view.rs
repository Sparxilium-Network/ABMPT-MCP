//! Turning the service's JSON replies into rows, facts and chart paths for the window.

use serde_json::Value;
use slint::{Color, ModelRc, SharedString, VecModel};

use crate::{
    Chart, CoreJarRow, Fact, FileRow, Hist, InstRow, LogLine, PluginRow, PropRow,
    i18n::{tr, trf},
};

pub fn status_color(status: &str) -> Color {
    match status {
        "running" => Color::from_rgb_u8(0x3c, 0xb3, 0x71),
        "starting" | "stopping" | "initializing" => Color::from_rgb_u8(0xe0, 0xa0, 0x20),
        "created" => Color::from_rgb_u8(0x50, 0x90, 0xe0),
        _ => Color::from_rgb_u8(0x90, 0x90, 0x90),
    }
}

/// Current TPS: Paper's 1-minute average, or Folia's median region.
pub fn tps_now(s: &Value) -> Option<f64> {
    s["tps"][0].as_f64().or_else(|| s["region_tps"][1].as_f64())
}

pub fn stats_of<'a>(stats: &'a Value, name: &str) -> Option<&'a Value> {
    stats["instances"].as_array()?.iter().find(|s| s["name"] == name)
}

/// "2G" / "512M" -> MB.
pub fn memory_mb(m: &str) -> Option<f64> {
    let m = m.trim();
    let (n, unit) = m.split_at(m.len().checked_sub(1)?);
    let n: f64 = n.parse().ok()?;
    match unit {
        "G" | "g" => Some(n * 1024.0),
        "M" | "m" => Some(n),
        _ => None,
    }
}

fn fmt_mb(mb: f64) -> String {
    if mb >= 1024.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{mb:.0} MB") }
}

fn fmt_uptime(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m {}s", secs % 60)
    }
}

/// Position of a row in the proxy tree.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    Top { children: bool },
    Child { last: bool },
}

/// Instances in list order: each proxy followed by its backends, indented under it.
pub fn rows(list: &[Value], stats: &Value) -> Vec<InstRow> {
    let name = |i: &Value| i["name"].as_str().unwrap_or("").to_string();
    let has_proxy = |i: &Value| i["proxy"].as_str().is_some_and(|p| list.iter().any(|x| x["name"] == p));
    let mut ordered: Vec<(&Value, Place)> = Vec::new();
    for top in list.iter().filter(|i| !has_proxy(i)) {
        let kids: Vec<&Value> = list.iter().filter(|i| i["proxy"] == top["name"]).collect();
        ordered.push((top, Place::Top { children: !kids.is_empty() }));
        for (n, b) in kids.iter().enumerate() {
            ordered.push((b, Place::Child { last: n + 1 == kids.len() }));
        }
    }
    ordered
        .into_iter()
        .enumerate()
        .map(|(idx, (i, place))| {
            let n = name(i);
            let s = stats_of(stats, &n);
            let status = i["status"].as_str().unwrap_or("?").to_string();
            let busy = i["busy"].as_str().map(|b| format!(" · {b}")).unwrap_or_default();
            InstRow {
                depth: matches!(place, Place::Child { .. }) as i32,
                proxy: i["kind"] == "velocity",
                has_children: place == Place::Top { children: true },
                last_child: place == Place::Child { last: true },
                group_start: idx > 0 && matches!(place, Place::Top { .. }),
                status_color: status_color(&status),
                status: format!("{}{busy}", crate::i18n::status(&status)).into(),
                players: i["online_players"].as_u64().map(|p| p.to_string()).unwrap_or("-".into()).into(),
                cpu: s.and_then(|s| s["cpu_percent"].as_f64()).map(|c| format!("{c:.0}%")).unwrap_or("-".into()).into(),
                mem: s.and_then(|s| s["rss_mb"].as_f64()).map(fmt_mb).unwrap_or("-".into()).into(),
                tps: s.and_then(tps_now).map(|t| format!("{t:.1}")).unwrap_or("-".into()).into(),
                name: n.into(),
            }
        })
        .collect()
}

pub fn host_text(stats: &Value) -> String {
    let h = &stats["host"];
    let mut parts = Vec::new();
    if let Some(c) = h["cpus"].as_u64() {
        parts.push(trf("host.cpus", &[("count", &c)]));
    }
    if let Some(l) = h["load_avg"][0].as_f64() {
        parts.push(trf("host.load", &[("load", &format!("{l:.2}"))]));
    }
    if let (Some(t), Some(a)) = (h["mem_total_mb"].as_f64(), h["mem_available_mb"].as_f64()) {
        parts.push(trf("host.memory", &[("free", &fmt_mb(a)), ("total", &fmt_mb(t))]));
    }
    if parts.is_empty() { String::new() } else { trf("host.line", &[("parts", &parts.join(" · "))]) }
}

pub fn facts(d: &Value, s: Option<&Value>) -> Vec<Fact> {
    let mut f = Vec::new();
    let mut add = |k: &'static str, v: String| {
        if !v.is_empty() {
            f.push(Fact { key: tr(k).into(), value: v.into() });
        }
    };
    let str_of = |k: &str| d[k].as_str().unwrap_or("").to_string();
    let kind = tr(if d["kind"] == "velocity" { "fact.kind_proxy" } else { "fact.kind_server" });
    add("fact.kind", kind.into());
    add("fact.proxy", str_of("proxy"));
    let backends: Vec<_> = d["backends"].as_array().into_iter().flatten().filter_map(|b| b.as_str()).collect();
    add("fact.backends", backends.join(", "));
    add("fact.core_jar", str_of("core_jar"));
    add("fact.game_port", d["game_port"].as_u64().map(|p| p.to_string()).unwrap_or_default());
    add("fact.memory", str_of("memory"));
    add("fact.java", str_of("java"));
    add("fact.autostart", tr(if d["autostart"].as_bool() == Some(true) { "common.yes" } else { "common.no" }).into());
    add("fact.online_players", d["online_players"].as_u64().map(|p| p.to_string()).unwrap_or_default());
    if let Some(s) = s {
        add("fact.uptime", s["uptime_secs"].as_u64().map(fmt_uptime).unwrap_or_default());
        add("fact.pid", s["pid"].as_u64().map(|p| p.to_string()).unwrap_or_default());
        add("fact.threads", s["threads"].as_u64().map(|p| p.to_string()).unwrap_or_default());
        let three = |k: &str| {
            let t: Vec<_> = s[k].as_array().into_iter().flatten().filter_map(|x| x.as_f64()).map(|x| format!("{x:.2}")).collect();
            t.join(" / ")
        };
        add("fact.tps", three("tps"));
        add("fact.region_tps", three("region_tps"));
    }
    add("fact.busy", str_of("busy"));
    add("fact.last_exit", str_of("last_exit"));
    f
}

/// Rows of the Plugins tab from `plugin_list` (installed jars and their backups).
pub fn plugin_rows(v: &Value) -> Vec<PluginRow> {
    let backups = |name: &str| {
        v["backups"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|b| b["plugin"] == name)
            .and_then(|b| b["backups"].as_array())
            .map_or(0, Vec::len)
    };
    v["installed"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let name = p["name"].as_str().unwrap_or("?");
            PluginRow {
                name: name.into(),
                version: p["version"].as_str().unwrap_or(tr("plugins.no_version")).into(),
                file: p["file"].as_str().unwrap_or("").into(),
                backups: backups(name) as i32,
            }
        })
        .collect()
}

/// Status line after `plugin_deploy` (always without restart).
pub fn deploy_summary(name: &str, v: &Value) -> String {
    let plugin = v["plugin"].as_str().unwrap_or("?");
    let version = v["version"].as_str().unwrap_or("");
    let mut t = trf("plugins.deployed", &[("plugin", &plugin), ("version", &version), ("name", &name)]);
    let replaced: Vec<&str> = v["replaced"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if !replaced.is_empty() {
        t.push(' ');
        t.push_str(&trf("plugins.replaced", &[("files", &replaced.join(", "))]));
    }
    t
}

/// Rows of the server.properties form from `properties_get`'s `settable` list. The type
/// label is `boolean`, `integer LO..HI`, `one of: a, b` or `text (...)`.
/// After a language change: the property descriptions shown in the form, in the new language.
pub fn retranslate_props(props: &ModelRc<PropRow>) {
    use slint::Model;
    for i in 0..props.row_count() {
        if let Some(mut row) = props.row_data(i)
            && let Some(desc) = crate::i18n::prop_desc(&row.key)
        {
            row.desc = desc.into();
            props.set_row_data(i, row);
        }
    }
}

pub fn prop_rows(v: &Value) -> Vec<PropRow> {
    v["settable"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| {
            let ty = p["type"].as_str().unwrap_or("");
            let (kind, options, hint): (i32, Vec<SharedString>, String) = if ty == "boolean" {
                (0, vec![], String::new())
            } else if let Some(list) = ty.strip_prefix("one of: ") {
                (1, list.split(", ").map(SharedString::from).collect(), String::new())
            } else if let Some(range) = ty.strip_prefix("integer ") {
                (2, vec![], range.replace("..", " – "))
            } else {
                (3, vec![], String::new())
            };
            let value = p["value"].as_str();
            let mut options = options;
            // The combo box needs its value in the list (an unset field has "").
            if kind == 1 && !options.iter().any(|o| o == value.unwrap_or("")) {
                options.insert(0, value.unwrap_or("").into());
            }
            PropRow {
                key: p["key"].as_str().unwrap_or("?").into(),
                value: value.unwrap_or("").into(),
                unset: value.is_none(),
                kind,
                options: ModelRc::from(std::rc::Rc::new(VecModel::from(options))),
                hint: hint.into(),
                new_world: p["effect"] == "new_world",
                desc: crate::i18n::prop_desc(p["key"].as_str().unwrap_or(""))
                    .or(p["description"].as_str())
                    .unwrap_or("")
                    .into(),
            }
        })
        .collect()
}

/// The value `properties_set` expects for an edited field.
pub fn prop_value(kind: i32, text: &str) -> Value {
    match kind {
        0 => Value::Bool(text == "true"),
        _ => Value::String(text.to_string()),
    }
}

/// Status line after `properties_set`.
pub fn props_summary(v: &Value) -> String {
    let changed = v["changed"].as_array().map_or(0, Vec::len);
    let mut t = if changed == 0 {
        tr("props.unchanged").to_string()
    } else {
        trf("props.saved", &[("count", &changed)])
    };
    if v["changed"].as_array().into_iter().flatten().any(|c| c["effect"] == "new_world") {
        t.push(' ');
        t.push_str(tr("props.new_world_note"));
    }
    t
}

pub fn core_rows(v: &Value) -> Vec<CoreJarRow> {
    v.as_array()
        .into_iter()
        .flatten()
        .map(|j| CoreJarRow {
            name: j["name"].as_str().unwrap_or("?").into(),
            label: j["original_filename"].as_str().or(j["label"].as_str()).unwrap_or("").into(),
            size: fmt_size(j["size"].as_u64().unwrap_or(0)).into(),
            imported: j["imported_at"].as_str().unwrap_or("").into(),
        })
        .collect()
}

/// A core jar name from a file name: `Folia-26.3-26.jar` -> `folia-26-3-26`.
pub fn jar_name_from_file(file: &str) -> String {
    let stem = file.strip_suffix(".jar").or(file.strip_suffix(".JAR")).unwrap_or(file);
    let mut out = String::new();
    for c in stem.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(32).collect::<String>().trim_end_matches('-').to_string()
}

/// Status line after `instance_create`.
/// Versions offered for a download (newest first; pre-releases only with `unstable`) and a
/// hint for each: the Java it needs and whether PaperMC still supports it.
pub fn core_versions(v: &Value, unstable: bool) -> (Vec<String>, Vec<String>) {
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|e| unstable || e["prerelease"] != true)
        .filter(|e| e["builds"].as_u64().unwrap_or(0) > 0)
        .filter_map(|e| {
            let id = e["version"].as_str()?.to_string();
            let mut hint = e["java_minimum"].as_u64().map(|j| trf("core.hint_java", &[("java", &j)])).unwrap_or_default();
            if e["support"] == "UNSUPPORTED" {
                if !hint.is_empty() {
                    hint.push_str(" · ");
                }
                hint.push_str(tr("core.hint_unsupported"));
            }
            Some((id, hint))
        })
        .unzip()
}

/// Status line after core_jar_download.
pub fn core_download_summary(v: &Value) -> String {
    let name = v["core_jar"]["name"].as_str().unwrap_or("?");
    if v["already_present"] == true {
        return trf("core.already_present", &[("name", &name)]);
    }
    let b = &v["build"];
    trf(
        "core.downloaded",
        &[
            ("name", &name),
            ("project", &b["project"].as_str().unwrap_or("?")),
            ("version", &b["version"].as_str().unwrap_or("?")),
            ("build", &b["build"].as_u64().unwrap_or(0)),
        ],
    )
}

pub fn create_summary(name: &str, v: &Value) -> String {
    // The instance summary is flattened into the reply.
    let port = v["game_port"].as_u64().unwrap_or(0);
    let mut t = trf("create.done", &[("name", &name), ("port", &port)]);
    let all = v["default_plugins"].as_array().cloned().unwrap_or_default();
    let ok: Vec<String> = all
        .iter()
        .filter(|p| p["installed"] == true)
        .map(|p| format!("{} {}", p["plugin"].as_str().unwrap_or("?"), p["version"].as_str().unwrap_or("")).trim().to_string())
        .collect();
    let failed: Vec<&str> = all.iter().filter(|p| p["installed"] != true).filter_map(|p| p["plugin"].as_str()).collect();
    if !ok.is_empty() {
        t.push(' ');
        t.push_str(&trf("create.plugins", &[("plugins", &ok.join(", "))]));
    }
    if !failed.is_empty() {
        t.push(' ');
        t.push_str(&trf("create.not_installed", &[("plugins", &failed.join(", "))]));
    }
    t
}

/// `file_read` puts a note above a file with masked values; the editor shows the file without
/// it (the hint under the editor says the same). The service also drops it on write.
pub fn strip_read_note(text: String) -> String {
    match text.split_once('\n') {
        Some((first, rest)) if first.starts_with("# [abmpt] ") && first.contains("__ABMPT_REDACTED__") => rest.to_string(),
        _ => text,
    }
}

/// Text files the service lets you edit (same list as the service's file_write).
const CONFIG_EXTS: &[&str] = &[
    "yml", "yaml", "json", "json5", "properties", "toml", "conf", "hocon", "cfg", "ini", "txt", "xml", "lang", "csv",
];

pub fn is_config_file(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, x)| CONFIG_EXTS.contains(&x.to_ascii_lowercase().as_str()))
}

pub fn fmt_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / 1024.0 / 1024.0)
    }
}

/// Editable files from a `file_list` reply: entries look like `path  (123 bytes)` for files
/// and `path/` for folders. Returns the rows and whether the listing was cut short.
pub fn file_rows(v: &Value) -> (Vec<FileRow>, bool) {
    let rows = v["entries"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let (path, rest) = e.as_str()?.rsplit_once("  (")?;
            let bytes: u64 = rest.strip_suffix(" bytes)")?.parse().ok()?;
            is_config_file(path).then(|| FileRow { path: path.into(), size: fmt_size(bytes).into() })
        })
        .collect();
    (rows, v["truncated"].as_bool().unwrap_or(false))
}

/// SVG path through `v` scaled to 0..max, newest point at the right edge of a 120 x 100 box.
pub fn path(v: &[f64], max: f64) -> String {
    if v.len() < 2 || max <= 0.0 {
        return String::new();
    }
    let x0 = 120.0 - (v.len() - 1) as f64;
    v.iter()
        .enumerate()
        .map(|(i, y)| {
            let y = 100.0 - (y / max).clamp(0.0, 1.0) * 100.0;
            format!("{} {:.1} {:.1}", if i == 0 { "M" } else { "L" }, x0 + i as f64, y)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn nice_max(m: f64, step: f64) -> f64 {
    ((m / step).ceil() * step).max(step)
}

pub fn charts(d: &Value, h: Option<&Hist>, s: Option<&Value>) -> Vec<Chart> {
    let empty = Hist::default();
    let h = h.unwrap_or(&empty);
    let v = |q: &std::collections::VecDeque<f64>| q.iter().copied().collect::<Vec<f64>>();
    let peak = |q: &[f64]| q.iter().copied().fold(0.0, f64::max);
    let (cpu, rss, tps, players) = (v(&h.cpu), v(&h.rss), v(&h.tps), v(&h.players));
    let cur = |k: &str| s.and_then(|s| s[k].as_f64());

    let cpu_max = nice_max(peak(&cpu).max(100.0), 100.0);
    let limit = d["memory"].as_str().and_then(memory_mb).unwrap_or(0.0);
    let mem_max = nice_max(peak(&rss).max(limit * 1.3), 512.0);
    let limit_path = if limit > 0.0 {
        let y = 100.0 - limit / mem_max * 100.0;
        format!("M 0 {y:.1} L 120 {y:.1}")
    } else {
        String::new()
    };
    let players_max = nice_max(peak(&players), 5.0);
    let is_proxy = d["kind"] == "velocity";

    vec![
        Chart {
            title: tr("chart.cpu").into(),
            now: cur("cpu_percent").map(|c| format!("{c:.1}%")).unwrap_or("-".into()).into(),
            path: path(&cpu, cpu_max).into(),
            limit_path: "".into(),
            top: format!("{cpu_max:.0}%").into(),
            bottom: "0".into(),
            line_color: Color::from_rgb_u8(0x40, 0x90, 0xe0),
        },
        Chart {
            title: tr("chart.memory").into(),
            now: cur("rss_mb").map(fmt_mb).unwrap_or("-".into()).into(),
            path: path(&rss, mem_max).into(),
            limit_path: limit_path.into(),
            top: fmt_mb(mem_max).into(),
            bottom: "0".into(),
            line_color: Color::from_rgb_u8(0x9a, 0x60, 0xd0),
        },
        Chart {
            title: tr(if is_proxy {
                "chart.tps_proxy"
            } else if s.is_some_and(|s| s["region_tps"].is_array()) {
                "chart.tps_folia"
            } else {
                "chart.tps_paper"
            })
            .into(),
            now: s.and_then(tps_now).map(|t| format!("{t:.2}")).unwrap_or("-".into()).into(),
            path: if is_proxy { String::new() } else { path(&tps, 20.0) }.into(),
            limit_path: "".into(),
            top: "20".into(),
            bottom: "0".into(),
            line_color: Color::from_rgb_u8(0x3c, 0xb3, 0x71),
        },
        Chart {
            title: tr("chart.players").into(),
            now: d["online_players"].as_u64().map(|p| p.to_string()).unwrap_or("-".into()).into(),
            path: path(&players, players_max).into(),
            limit_path: "".into(),
            top: format!("{players_max:.0}").into(),
            bottom: "0".into(),
            line_color: Color::from_rgb_u8(0xe0, 0x90, 0x30),
        },
    ]
}

/// Paper logs two lines for every RCON connection, including the service's own status reads.
/// Velocircon (RCON on a Velocity proxy) logs every connection, its login, the command and the
/// command's output at INFO; the service's own status reads (`glist`) cause most of them.
fn is_rcon_noise(l: &str) -> bool {
    (l.contains("Thread RCON Client") && (l.ends_with(" started") || l.ends_with(" shutting down")))
        || l.contains("/INFO] [velocircon]:")
}

/// Log text from logs_tail -> colored lines. A stack trace keeps the level of its entry.
pub fn log_lines(text: &str, hide_rcon: bool) -> Vec<LogLine> {
    let mut level = 0;
    text.lines()
        .filter(|l| !l.starts_with("# logs/latest.log:"))
        .filter(|l| !(hide_rcon && is_rcon_noise(l)))
        .map(|l| {
            if l.starts_with('[') {
                level = if l.contains("ERROR]") || l.contains("FATAL]") {
                    2
                } else if l.contains("WARN]") {
                    1
                } else {
                    0
                };
            }
            LogLine { text: l.into(), level }
        })
        .collect()
}

/// A console command sent from the window, shown inside the log.
#[derive(Clone)]
pub struct CmdBlock {
    pub id: u64,
    /// Text of the log line that was last when the command was sent (None: the log was empty).
    pub anchor: Option<String>,
    /// The echoed command, then its result.
    pub lines: Vec<LogLine>,
}

/// The server log with each command block placed after its anchor line. A block whose anchor
/// is no longer in the log tail (or was empty) is older than every line shown, so it goes on top.
pub fn merge_log(logs: &[LogLine], blocks: &[CmdBlock]) -> Vec<LogLine> {
    // position = number of log lines before the block
    let mut placed: Vec<(usize, &CmdBlock)> = blocks
        .iter()
        .map(|b| {
            let at = b.anchor.as_deref().and_then(|a| logs.iter().rposition(|l| l.text.as_str() == a)).map_or(0, |i| i + 1);
            (at, b)
        })
        .collect();
    placed.sort_by_key(|(at, _)| *at);
    let mut out = Vec::with_capacity(logs.len() + placed.iter().map(|(_, b)| b.lines.len()).sum::<usize>());
    let mut next = placed.into_iter().peekable();
    for i in 0..=logs.len() {
        while let Some((_, b)) = next.next_if(|(at, _)| *at == i) {
            out.extend(b.lines.iter().cloned());
        }
        if let Some(l) = logs.get(i) {
            out.push(l.clone());
        }
    }
    out
}

/// Color of a log line level (1 warning, 2 error, 3 command echo); None = default text color.
fn level_color(level: i32) -> Option<&'static str> {
    match level {
        1 => Some("#d09020"),
        2 => Some("#e05050"),
        3 => Some("#4090e0"),
        _ => None,
    }
}

/// One log line as markdown text that shows exactly as written: ASCII punctuation is
/// backslash-escaped (no emphasis, links, HTML or entities), leading spaces and tabs become
/// no-break spaces (markdown would drop them), and an empty line becomes one no-break space.
fn escape_markdown(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    let mut leading = true;
    for ch in line.chars() {
        if leading && (ch == ' ' || ch == '\t') {
            out.push_str(if ch == '\t' { "\u{a0}\u{a0}\u{a0}\u{a0}" } else { "\u{a0}" });
            continue;
        }
        leading = false;
        if ch.is_ascii_punctuation() {
            out.push('\\');
        }
        if !ch.is_control() {
            out.push(ch);
        }
    }
    if out.is_empty() {
        out.push('\u{a0}');
    }
    out
}

/// The log as markdown for a `StyledText`: one paragraph per line, colored by level.
pub fn log_markdown(lines: &[LogLine]) -> String {
    lines
        .iter()
        .map(|l| {
            let text = escape_markdown(&l.text);
            match level_color(l.level) {
                Some(c) => format!("<font color=\"{c}\">{text}</font>"),
                None => text,
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The verb of an action ("start", "stop", "restart") in the window's language.
pub fn action_word(action: &str) -> &'static str {
    match action {
        "start" => tr("action.start"),
        "stop" => tr("action.stop"),
        "restart" => tr("action.restart"),
        _ => "?",
    }
}

pub fn action_summary(action: &str, name: &str, r: Result<String, String>) -> String {
    let failed = |why: &str| trf("action.failed", &[("action", &action_word(action)), ("name", &name), ("error", &why)]);
    let t = match r {
        Err(e) => return failed(e.lines().next().unwrap_or("")),
        Ok(t) => t,
    };
    let v: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
    let boot = if action == "restart" { &v["boot"] } else { &v };
    let secs = |x: &Value| format!("{:.1}", x["seconds"].as_f64().unwrap_or(0.0));
    match action {
        "stop" if v["forced_kill"] == true => trf("action.stopped_forced", &[("name", &name), ("seconds", &secs(&v))]),
        "stop" => trf("action.stopped", &[("name", &name), ("seconds", &secs(&v))]),
        _ if boot["ok"] == true => trf(
            if action == "restart" {
                "action.restarted"
            } else {
                "action.started"
            },
            &[
                ("name", &name),
                ("seconds", &secs(boot)),
                ("errors", &boot["error_count"].as_u64().unwrap_or(0)),
                ("warnings", &boot["warning_count"].as_u64().unwrap_or(0)),
            ],
        ),
        _ => failed(boot["failure"].as_str().unwrap_or(tr("action.see_log"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ln(t: &str) -> LogLine {
        LogLine { text: t.into(), level: 0 }
    }
    fn texts(v: &[LogLine]) -> Vec<String> {
        v.iter().map(|l| l.text.to_string()).collect()
    }

    #[test]
    fn command_output_goes_after_its_anchor() {
        let logs = [ln("a"), ln("b"), ln("c")];
        let blocks = [
            CmdBlock { id: 1, anchor: Some("b".into()), lines: vec![ln("> list"), ln("0 players")] },
            CmdBlock { id: 2, anchor: Some("gone".into()), lines: vec![ln("> old")] },
            CmdBlock { id: 3, anchor: Some("c".into()), lines: vec![ln("> tps")] },
            CmdBlock { id: 4, anchor: Some("c".into()), lines: vec![ln("> next")] },
        ];
        assert_eq!(texts(&merge_log(&logs, &blocks)), ["> old", "a", "b", "> list", "0 players", "c", "> tps", "> next"]);
        assert_eq!(texts(&merge_log(&[], &blocks[..1])), ["> list", "0 players"]);
    }

    #[test]
    fn log_markdown_keeps_text_as_written() {
        let plain = |t: &str| slint::StyledText::from_plain_text(t);
        let md = |t: &str| slint::StyledText::from_markdown(&escape_markdown(t)).expect("parses");
        let tricky = "[12:00] *a* _b_ <b>c</b> &amp; [d](e) `f` # g 1. h \\ ~~i~~ ---";
        assert_eq!(md(tricky), plain(tricky));
        assert_eq!(md("- 1. ==="), plain("- 1. ==="));
        assert_eq!(md("\tat x.Y(Z.java:1)"), plain("\u{a0}\u{a0}\u{a0}\u{a0}at x.Y(Z.java:1)"));
        assert_eq!(md(""), plain("\u{a0}"));
        let lines = [
            LogLine { text: "warn".into(), level: 1 },
            LogLine { text: "plain".into(), level: 0 },
            LogLine { text: "> list".into(), level: 3 },
        ];
        let all = log_markdown(&lines);
        assert_eq!(all, "<font color=\"#d09020\">warn</font>\n\nplain\n\n<font color=\"#4090e0\">\\> list</font>");
        assert!(slint::StyledText::from_markdown(&all).is_ok());
    }



    #[test]
    fn plugin_rows_count_backups() {
        let v = json!({
            "installed": [{"name": "LuckPerms", "version": "5.4", "file": "LuckPerms.jar"}, {"name": "X", "file": "x.jar"}],
            "backups": [{"plugin": "LuckPerms", "backups": ["a.jar", "b.jar"]}, {"plugin": "X", "backups": []}],
        });
        let r = plugin_rows(&v);
        assert_eq!((r[0].name.as_str(), r[0].backups), ("LuckPerms", 2));
        assert_eq!(r[1].backups, 0);
        assert_eq!(r[1].version.as_str(), "(no version)");
    }

    #[test]
    fn prop_rows_from_types() {
        let v = json!({"settable": [
            {"key": "pvp", "value": "true", "type": "boolean", "effect": "restart", "description": "d"},
            {"key": "difficulty", "value": "peaceful", "type": "one of: peaceful, easy, normal, hard", "effect": "new_world", "description": "d"},
            {"key": "view-distance", "value": null, "type": "integer 3..32", "effect": "restart", "description": "d"},
            {"key": "motd", "value": "hi", "type": "text (single line, max 512 chars)", "effect": "restart", "description": "d"},
        ]});
        let r = prop_rows(&v);
        assert_eq!(r.iter().map(|p| p.kind).collect::<Vec<_>>(), [0, 1, 2, 3]);
        use slint::Model;
        assert_eq!(r[1].options.row_count(), 4);
        assert!(r[1].new_world && !r[0].new_world);
        assert!(r[2].unset);
        assert_eq!(r[2].hint.as_str(), "3 – 32");
        assert_eq!(prop_value(0, "true"), json!(true));
        assert_eq!(prop_value(2, "12"), json!("12"));
    }

    #[test]
    fn jar_names() {
        assert_eq!(jar_name_from_file("Folia-26.3-26.jar"), "folia-26-3-26");
        assert_eq!(jar_name_from_file("velocity 4.3.1 (45).jar"), "velocity-4-3-1-45");
        assert_eq!(jar_name_from_file("-x-.jar"), "x");
    }

    #[test]
    fn create_summary_lists_plugins() {
        let v = json!({"game_port": 65001, "default_plugins": [
            {"plugin": "luckperms", "installed": true, "version": "5.5"},
            {"plugin": "freedomchat", "installed": false, "error": "x"},
        ]});
        let t = create_summary("a", &v);
        assert!(t.contains("65001") && t.contains("luckperms 5.5") && t.contains("freedomchat"), "{t}");
    }

    #[test]
    fn read_note_stripped() {
        let t = "# [abmpt] 1 sensitive value(s) shown as __ABMPT_REDACTED__. Leave ...\na: 1\n";
        assert_eq!(strip_read_note(t.into()), "a: 1\n");
        assert_eq!(strip_read_note("# [abmpt] mine\na: 1\n".into()), "# [abmpt] mine\na: 1\n");
    }

    #[test]
    fn file_rows_keep_editable_files() {
        let v = json!({"path": "", "truncated": true, "entries": [
            "plugins/",
            "plugins/LuckPerms/  ",
            "plugins/LuckPerms/config.yml  (2048 bytes)",
            "plugins/LuckPerms.jar  (100 bytes)",
            "world/  (not expanded)",
            "server.properties  (900 bytes)",
            "weird name (1).yml  (5 bytes)",
        ]});
        let (rows, cut) = file_rows(&v);
        let paths: Vec<_> = rows.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, ["plugins/LuckPerms/config.yml", "server.properties", "weird name (1).yml"]);
        assert_eq!(rows[0].size.as_str(), "2.0 KB");
        assert!(cut);
    }

    #[test]
    fn memory_units() {
        assert_eq!(memory_mb("2G"), Some(2048.0));
        assert_eq!(memory_mb("512M"), Some(512.0));
        assert_eq!(memory_mb(""), None);
    }

    #[test]
    fn path_scales_and_right_aligns() {
        assert_eq!(path(&[0.0], 10.0), "");
        assert_eq!(path(&[0.0, 10.0], 10.0), "M 119.0 100.0 L 120.0 0.0");
    }

    #[test]
    fn rows_put_backends_under_their_proxy() {
        let list = json!([
            {"name": "a", "kind": "server", "status": "stopped"},
            {"name": "lobby", "kind": "server", "proxy": "proxy", "status": "running"},
            {"name": "proxy", "kind": "velocity", "status": "running"},
        ]);
        let r = rows(list.as_array().unwrap(), &Value::Null);
        let names: Vec<_> = r.iter().map(|r| (r.name.to_string(), r.depth, r.proxy)).collect();
        assert_eq!(names, [("a".into(), 0, false), ("proxy".into(), 0, true), ("lobby".into(), 1, false)]);
        assert!(r[1].has_children && r[1].group_start && !r[0].group_start);
        assert!(r[2].last_child && !r[2].group_start);
    }

    #[test]
    fn log_levels_carry_to_stack_lines() {
        let l = log_lines("# logs/latest.log: showing 2 of 2\n[12:00:00 WARN]: w\n[12:00:01 ERROR]: e\n\tat x.y\n[12:00:02 INFO]: i", true);
        let lv: Vec<_> = l.iter().map(|l| l.level).collect();
        assert_eq!(lv, [1, 2, 2, 0]);
    }

    #[test]
    fn velocircon_info_hidden_but_not_warnings() {
        let t = "[23:02:04] [Netty epoll Worker #3/INFO] [velocircon]: New connection from /127.0.0.1:42850
                 [23:02:04] [Velocity - Task Executor #2/INFO] [velocircon]: [/glist] 0 players are currently connected to the proxy.
                 [23:02:05] [Netty epoll Worker #3/WARN] [velocircon]: something odd
                 [23:02:06] [Velocity - Task Executor #2/INFO] [luckperms]: hello";
        let lines = log_lines(t, true);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].text.contains("something odd") && lines[1].text.contains("luckperms"));
        assert_eq!(log_lines(t, false).len(), 4);
    }

    #[test]
    fn rcon_noise_hidden_on_request() {
        let t = "[12:58:26 INFO]: Thread RCON Client /127.0.0.1 started\n\
                 [12:58:26 INFO]: Thread RCON Client /127.0.0.1 shutting down\n[12:58:27 INFO]: hello";
        assert_eq!(log_lines(t, true).len(), 1);
        assert_eq!(log_lines(t, false).len(), 3);
    }
}
