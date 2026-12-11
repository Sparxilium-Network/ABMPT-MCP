//! The settings page of the main window: connection (address, key, trusted host key), AI tokens,
//! preferences and about. Runs on the UI thread; the worker gets commands.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use slint::{ComponentHandle, Model, SharedString, Weak};
use tokio::sync::mpsc::UnboundedSender;

use crate::{
    AppWindow, Cmd, ConnectReq, SettingsState, T, Theme, WindowCtl,
    config::{self, Settings, WindowSize},
    i18n::{self, tr, trf},
    model, ssh,
};

/// Index of the project combo box -> PaperMC project.
const PROJECTS: [&str; 3] = ["paper", "folia", "velocity"];

#[derive(Clone)]
pub struct Ctx {
    pub ui: Weak<AppWindow>,
    pub prefs: Rc<RefCell<Settings>>,
    pub tx: UnboundedSender<Cmd>,
}

pub fn apply_theme(ui: &AppWindow, s: &Settings) {
    let theme = ui.global::<Theme>();
    theme.set_appearance(config::index_of(&config::APPEARANCES, &s.appearance));
    theme.set_font(config::index_of(&config::FONTS, &s.font));
}

/// Answer the window's `T.get` / `T.format` from the JSON catalogs. Once, at start.
pub fn install_text(ui: &AppWindow) {
    let t = ui.global::<T>();
    t.on_lookup(|key, language| i18n::text(i18n::Language::from_index(language), &key).into());
    t.on_lookup_format(|key, language, args| {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        i18n::format_pairs(i18n::Language::from_index(language), &key, &args).into()
    });
}

/// Switch the window and the Rust texts to the language of the preferences.
pub fn apply_language(ui: &AppWindow, code: &str) {
    ui.global::<T>().set_language(i18n::apply(code).index());
}

/// Switch the main window to the settings (at `page`, if given).
pub fn show(ui: &AppWindow, page: Option<i32>) {
    if let Some(p) = page {
        ui.global::<SettingsState>().set_page(p);
    }
    ui.global::<WindowCtl>().set_view(1);
}

fn size_of(w: &slint::Window, old: Option<WindowSize>) -> WindowSize {
    let maximized = w.is_maximized();
    // A maximized window keeps the size it had before, so restoring brings that back.
    let size = w.size().to_logical(w.scale_factor());
    match (maximized, old) {
        (true, Some(old)) => WindowSize { maximized: true, ..old },
        _ => WindowSize { width: size.width.round(), height: size.height.round(), maximized },
    }
}

impl Ctx {
    pub fn open_settings(&self, page: Option<i32>) {
        if let Some(ui) = self.ui.upgrade() {
            show(&ui, page);
        }
    }

    /// Called when the main window closes.
    pub fn save_window_sizes(&self) {
        let mut s = self.prefs.borrow_mut();
        if let Some(ui) = self.ui.upgrade() {
            s.window = Some(size_of(ui.window(), s.window));
        }
        let _ = config::save(&s);
    }

    fn save(&self) {
        let s = self.prefs.borrow();
        if let Err(e) = config::save(&s)
            && let Some(ui) = self.ui.upgrade()
        {
            ui.set_message(trf("settings.save_failed", &[("error", &format!("{e:#}"))]).into());
        }
    }

    /// Host and port as typed; `Err` explains what is wrong.
    fn address(sw: &SettingsState) -> Result<(String, u16), String> {
        let host = sw.get_host().trim().to_string();
        let port = sw.get_port().trim().to_string();
        let port = if port.is_empty() { Ok(config::DEFAULT_PORT) } else { port.parse::<u16>().map_err(|_| ()) };
        match (host.is_empty(), port) {
            (false, Ok(p)) if p > 0 => Ok((host, p)),
            _ => Err(tr("conn.incomplete").into()),
        }
    }

    /// Save address and key from the window, then connect.
    pub fn connect(&self) {
        let Some(ui) = self.ui.upgrade() else { return };
        let sw = ui.global::<SettingsState>();
        let key_path = sw.get_key_path().trim().trim_matches('"').to_string();
        let (host, port) = match Self::address(&sw) {
            Ok(a) if !key_path.is_empty() => a,
            Ok(_) => return self.invalid(tr("conn.incomplete").into()),
            Err(e) => return self.invalid(e),
        };
        let known = {
            let mut s = self.prefs.borrow_mut();
            s.host = host.clone();
            s.port = port;
            s.key_path = key_path.clone();
            s.known_fingerprint().map(str::to_string)
        };
        self.save();
        let _ = self.tx.send(Cmd::Connect(ConnectReq {
            host,
            port,
            key_path: PathBuf::from(key_path),
            passphrase: sw.get_passphrase().to_string(),
            known,
        }));
    }

    fn invalid(&self, text: String) {
        let _ = self.tx.send(Cmd::ConnectInvalid(text));
    }

    /// Connect at start when the saved key needs no passphrase and the host key is trusted.
    /// Returns false when the user has to do something first.
    pub fn auto_connect(&self) -> bool {
        let ready = {
            let s = self.prefs.borrow();
            !s.host.is_empty()
                && s.known_fingerprint().is_some()
                && ssh::inspect_key(std::path::Path::new(&s.key_path)).is_ok_and(|k| k.supported && !k.encrypted)
        };
        if ready {
            self.connect();
        }
        ready
    }

    /// The trusted fingerprint for the address in the window.
    fn show_known(&self, sw: &SettingsState) {
        let fp = Self::address(sw)
            .ok()
            .and_then(|(h, p)| self.prefs.borrow().known_hosts.get(&config::host_id(&h, p)).cloned())
            .filter(|f| !f.is_empty())
            .unwrap_or_default();
        sw.set_known_fingerprint(fp.into());
    }
}

/// Facts about the key file in the window.
fn show_key_info(sw: &SettingsState) {
    let path = sw.get_key_path().trim().trim_matches('"').to_string();
    let (info, error, encrypted) = if path.is_empty() {
        (String::new(), false, false)
    } else {
        match ssh::inspect_key(std::path::Path::new(&path)) {
            Ok(k) => (key_description(&k), !k.supported, k.encrypted),
            Err(ssh::ConnectError::NotPrivateKey) => (tr("key.not_openssh").into(), true, false),
            Err(ssh::ConnectError::Key(e)) => (e, true, false),
            Err(_) => (String::new(), true, false),
        }
    };
    sw.set_key_info(info.into());
    sw.set_key_info_error(error);
    sw.set_key_encrypted(encrypted);
    let index = sw.get_key_paths().iter().position(|p| p.as_str() == path);
    sw.set_key_index(index.map_or(-1, |i| i as i32));
    sw.set_key_label(index.and_then(|i| sw.get_key_labels().row_data(i)).unwrap_or_default());
}

fn key_description(k: &ssh::FoundKey) -> String {
    let comment = if k.comment.is_empty() { tr("key.no_comment") } else { k.comment.as_str() };
    let mut parts = vec![k.algorithm.clone(), comment.to_string(), k.fingerprint.clone()];
    if k.encrypted {
        parts.push(tr("key.passphrase_protected").into());
    }
    if !k.supported {
        parts.push(tr("key.unsupported_hint").into());
    }
    parts.join(" · ")
}

/// Fill the key list from `~/.ssh`, plus the chosen file when it is elsewhere.
fn scan(sw: &SettingsState) {
    let mut keys = config::ssh_dir().map(|d| ssh::scan_keys(&d)).unwrap_or_default();
    let chosen = PathBuf::from(sw.get_key_path().trim().trim_matches('"'));
    if !keys.iter().any(|k| k.path == chosen)
        && let Ok(k) = ssh::inspect_key(&chosen)
    {
        keys.push(k);
    }
    let labels: Vec<SharedString> = keys
        .iter()
        .map(|k| {
            let file = k.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            let mut l = format!("{file}  ({} {})", k.algorithm, k.comment);
            if !k.supported {
                l.push_str(" — ");
                l.push_str(tr("key.unsupported"));
            }
            l.into()
        })
        .collect();
    let paths: Vec<SharedString> = keys.iter().map(|k| k.path.display().to_string().into()).collect();
    sw.set_key_labels(model(labels));
    sw.set_key_paths(model(paths));
    show_key_info(sw);
}

pub fn init(ctx: &Ctx, ui: &AppWindow, s: &Settings) {
    let sw = &ui.global::<SettingsState>();
    sw.set_host(s.host.clone().into());
    sw.set_port(s.port.to_string().into());
    sw.set_key_path(s.key_path.clone().into());
    sw.set_appearance(config::index_of(&config::APPEARANCES, &s.appearance));
    sw.set_font(config::index_of(&config::FONTS, &s.font));
    sw.set_language(config::index_of(&config::LANGUAGES, &s.language));
    sw.set_version(env!("CARGO_PKG_VERSION").into());
    sw.set_config_path(config::path().map(|p| p.display().to_string()).unwrap_or_default().into());
    sw.set_conn_text(tr("conn.not_connected").into());
    scan(sw);
    ctx.show_known(sw);

    let c = ctx.clone();
    sw.on_connect(move || c.connect());
    let t = ctx.tx.clone();
    sw.on_disconnect(move || {
        let _ = t.send(Cmd::Disconnect);
    });
    let w = ui.as_weak();
    sw.on_rescan_keys(move || scan(&w.unwrap().global::<SettingsState>()));
    let w = ui.as_weak();
    sw.on_key_path_edited(move || show_key_info(&w.unwrap().global::<SettingsState>()));
    let (c, w) = (ctx.clone(), ui.as_weak());
    sw.on_address_edited(move || c.show_known(&w.unwrap().global::<SettingsState>()));
    let w = ui.as_weak();
    sw.on_browse_key(move || {
        let ui = w.unwrap();
        let sw = ui.global::<SettingsState>();
        let mut dialog = rfd::FileDialog::new().set_title(tr("conn.private_key"));
        if let Some(d) = config::ssh_dir().filter(|d| d.is_dir()) {
            dialog = dialog.set_directory(d);
        }
        if let Some(p) = dialog.pick_file() {
            sw.set_key_path(p.display().to_string().into());
            sw.set_passphrase("".into());
            scan(&sw);
        }
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    sw.on_trust(move || {
        let ui = w.unwrap();
        let sw = ui.global::<SettingsState>();
        let fp = sw.get_trust_fingerprint().to_string();
        sw.set_trust_fingerprint("".into());
        let Ok((host, port)) = Ctx::address(&sw) else { return };
        c.prefs.borrow_mut().known_hosts.insert(config::host_id(&host, port), fp);
        c.save();
        c.show_known(&sw);
        c.connect();
    });
    let (c, w) = (ctx.clone(), ui.as_weak());
    sw.on_forget_fingerprint(move || {
        let ui = w.unwrap();
        let sw = ui.global::<SettingsState>();
        if let Ok((host, port)) = Ctx::address(&sw) {
            c.prefs.borrow_mut().known_hosts.remove(&config::host_id(&host, port));
            c.save();
        }
        c.show_known(&sw);
    });

    let t = ctx.tx.clone();
    sw.on_refresh_tokens(move || {
        let _ = t.send(Cmd::TokenList);
    });
    let t = ctx.tx.clone();
    sw.on_create_token(move |name| {
        let name = name.trim().to_string();
        if !name.is_empty() {
            let _ = t.send(Cmd::TokenCreate(name));
        }
    });
    let t = ctx.tx.clone();
    sw.on_revoke_token(move |name| {
        let _ = t.send(Cmd::TokenRevoke(name.to_string()));
    });

    let (t, w) = (ctx.tx.clone(), ui.as_weak());
    sw.on_refresh_core_jars(move || {
        let _ = t.send(Cmd::CoreJars);
        // The download list is loaded the first time the page is shown.
        let ui = w.unwrap();
        let sw = ui.global::<SettingsState>();
        if sw.get_dl_versions().row_count() == 0 {
            let _ = t.send(Cmd::CoreVersions(PROJECTS[sw.get_dl_project().clamp(0, 2) as usize].into(), sw.get_dl_unstable()));
        }
    });
    let t = ctx.tx.clone();
    sw.on_load_versions(move |project, unstable| {
        let _ = t.send(Cmd::CoreVersions(PROJECTS[project.clamp(0, 2) as usize].into(), unstable));
    });
    let t = ctx.tx.clone();
    sw.on_download_core(move |project, version, unstable, name| {
        let _ = t.send(Cmd::CoreDownload(PROJECTS[project.clamp(0, 2) as usize].into(), version.to_string(), unstable, name.to_string()));
    });
    let (t, w) = (ctx.tx.clone(), ui.as_weak());
    sw.on_upload_core_jar(move |name| {
        let ui = w.unwrap();
        let sw = ui.global::<SettingsState>();
        #[cfg(feature = "capture")]
        let picked = std::env::var_os("ABMPT_GUI_CAPTURE_CORE").map(std::path::PathBuf::from);
        #[cfg(not(feature = "capture"))]
        let picked = rfd::FileDialog::new()
            .set_title(tr("core.upload_dialog"))
            .add_filter("Server jar (.jar)", &["jar"])
            .pick_file();
        let Some(path) = picked else { return };
        let mut name = name.trim().to_string();
        if name.is_empty() {
            name = crate::view::jar_name_from_file(&path.file_name().unwrap_or_default().to_string_lossy());
        }
        sw.set_new_core_name(name.clone().into());
        let _ = t.send(Cmd::CoreJarUpload(path, name));
    });
    let t = ctx.tx.clone();
    sw.on_delete_core_jar(move |name| {
        let _ = t.send(Cmd::CoreJarDelete(name.to_string()));
    });

    let (c, w) = (ctx.clone(), ui.as_weak());
    sw.on_prefs_changed(move || {
        let Some(ui) = w.upgrade() else { return };
        let sw = ui.global::<SettingsState>();
        let language_changed = {
            let mut s = c.prefs.borrow_mut();
            s.appearance = config::code_at(&config::APPEARANCES, sw.get_appearance()).into();
            s.font = config::code_at(&config::FONTS, sw.get_font()).into();
            let language = config::code_at(&config::LANGUAGES, sw.get_language());
            let changed = s.language != language;
            s.language = language.into();
            apply_theme(&ui, &s);
            changed
        };
        if language_changed {
            apply_language(&ui, &c.prefs.borrow().language);
            // Texts made in Rust: key facts here, the rest from the worker.
            show_key_info(&sw);
            crate::view::retranslate_props(&ui.get_props());
            let _ = c.tx.send(Cmd::Repaint);
        }
        c.save();
    });
}
