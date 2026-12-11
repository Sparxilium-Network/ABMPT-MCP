//! `--features capture`: with ABMPT_GUI_CAPTURE=<dir>, save PNGs of the window's views, then quit.
//! For review only. ABMPT_GUI_CAPTURE_SELECT=<instance> also selects that instance, sends
//! `list` to its console and saves each detail tab and the restart confirmation.

use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

use slint::ComponentHandle;

use crate::{AppWindow, SettingsState, WindowCtl};

type Action = Box<dyn Fn(&AppWindow, &SettingsState)>;

enum Step {
    Wait,
    Run(Action),
    SaveMain(&'static str),
    SaveSettings(&'static str),
}

fn run(f: impl Fn(&AppWindow, &SettingsState) + 'static) -> Step {
    Step::Run(Box::new(f))
}

/// ABMPT_GUI_CAPTURE_ADMIN=<new instance>, with ABMPT_GUI_CAPTURE_ADMIN_CORE=<core jar name>
/// (uploaded first when ABMPT_GUI_CAPTURE_CORE=<jar file> is set): create the instance, edit
/// server.properties, reset its world, download files (into ABMPT_GUI_CAPTURE_DOWNLOAD), then
/// delete it, each through the dialogs' callbacks.
fn admin_steps(name: String, core: String) -> Vec<Step> {
    let mut v = Vec::new();
    if std::env::var_os("ABMPT_GUI_CAPTURE_CORE").is_some() {
        v.push(run(|ui, sw| {
            crate::settings_ui::show(ui, Some(4));
            sw.invoke_refresh_core_jars();
        }));
        v.push(Step::Wait);
        let c = core.clone();
        v.push(run(move |_, sw| sw.invoke_upload_core_jar(c.clone().into())));
        v.extend((0..4).map(|_| Step::Wait));
        v.push(Step::SaveSettings("settings-core-jars.png"));
        v.push(run(|_, sw| sw.set_core_delete_pending(sw.get_new_core_name())));
        v.push(Step::SaveSettings("settings-core-delete-confirm.png"));
        v.push(run(|_, sw| sw.set_core_delete_pending("".into())));
    }
    let n = name.clone();
    v.push(run(move |ui, _| {
        ui.set_create_name(n.clone().into());
        ui.set_create_core(0);
        ui.set_create_memory("1G".into());
        ui.set_dialog("create".into());
        ui.invoke_open_create();
    }));
    v.push(Step::Wait);
    v.push(Step::SaveMain("admin-create-dialog.png"));
    v.push(run(move |ui, _| {
        ui.invoke_create_instance(
            ui.get_create_name(),
            core.clone().into(),
            ui.get_create_memory(),
            "".into(),
            false,
            true,
            "".into(),
        )
    }));
    v.push(Step::SaveMain("admin-create-busy.png"));
    v.extend((0..10).map(|_| Step::Wait));
    v.push(Step::SaveMain("admin-created.png"));
    // server.properties form
    v.push(run(|ui, _| ui.set_detail_tab(4)));
    v.extend((0..2).map(|_| Step::Wait));
    v.push(Step::SaveMain("admin-props.png"));
    v.push(run(|ui, _| {
        ui.invoke_prop_edited("motd".into(), 3, "edited by the GUI".into());
        ui.invoke_prop_edited("difficulty".into(), 1, "hard".into());
        ui.invoke_prop_edited("view-distance".into(), 2, "99".into());
    }));
    v.push(run(|ui, _| ui.invoke_save_props()));
    v.push(Step::Wait);
    v.push(Step::SaveMain("admin-props-invalid.png"));
    v.push(run(|ui, _| {
        ui.invoke_prop_edited("motd".into(), 3, "edited by the GUI".into());
        ui.invoke_prop_edited("difficulty".into(), 1, "hard".into());
        ui.invoke_prop_edited("view-distance".into(), 2, "12".into());
        ui.invoke_save_props();
    }));
    v.push(Step::Wait);
    v.push(Step::SaveMain("admin-props-saved.png"));
    // reset world (the new instance is stopped)
    let n = name.clone();
    v.push(run(move |ui, _| {
        ui.set_detail_tab(0);
        ui.set_reset_whole(true);
        ui.set_reset_new_seed(true);
        ui.set_reset_seed("12345".into());
        ui.set_typed_name(n.clone().into());
        ui.set_dialog("world-reset".into());
    }));
    v.push(Step::SaveMain("admin-reset-dialog.png"));
    v.push(run(|ui, _| {
        ui.set_reset_whole(false);
        ui.set_reset_nether(true);
    }));
    v.push(Step::SaveMain("admin-reset-partial.png"));
    v.push(run(|ui, _| {
        ui.set_reset_whole(true);
        ui.invoke_reset_world("".into(), true, "12345".into());
        ui.set_dialog("".into());
    }));
    v.extend((0..2).map(|_| Step::Wait));
    v.push(Step::SaveMain("admin-reset-done.png"));
    // downloads: one file, one folder
    v.push(run(|ui, _| {
        ui.set_detail_tab(3);
        ui.set_edit_path("server.properties".into());
        ui.invoke_download("file".into());
        ui.set_files_dir("plugins".into());
        ui.invoke_download("folder".into());
    }));
    v.extend((0..3).map(|_| Step::Wait));
    v.push(Step::SaveMain("admin-downloaded.png"));
    // delete
    let n = name;
    v.push(run(move |ui, _| {
        ui.set_typed_name(n.clone().into());
        ui.set_dialog("delete".into());
    }));
    v.push(Step::SaveMain("admin-delete-dialog.png"));
    v.push(run(|ui, _| {
        ui.invoke_delete_instance();
        ui.set_dialog("".into());
    }));
    v.extend((0..3).map(|_| Step::Wait));
    v.push(Step::SaveMain("admin-deleted.png"));
    v
}

fn steps(select: Option<String>) -> Vec<Step> {
    let mut v = vec![Step::Wait, Step::Wait];
    if let (Ok(name), Ok(core)) = (std::env::var("ABMPT_GUI_CAPTURE_ADMIN"), std::env::var("ABMPT_GUI_CAPTURE_ADMIN_CORE")) {
        v.extend(admin_steps(name, core));
    }
    if let Some(name) = select {
        v.push(run(move |ui, _| {
            ui.set_selected(name.clone().into());
            ui.invoke_select(name.clone().into());
        }));
        v.push(run(|ui, _| ui.invoke_send_command("list".into())));
        // let the charts collect a few points (one every 3 s)
        v.extend((0..8).map(|_| Step::Wait));
        v.push(Step::SaveMain("main-console.png"));
        v.push(run(|ui, _| ui.set_detail_tab(1)));
        v.push(Step::SaveMain("main-status.png"));
        v.push(run(|ui, _| ui.set_detail_tab(2)));
        v.push(Step::SaveMain("main-plugins.png"));
        v.push(run(|ui, _| {
            ui.set_detail_tab(0);
            ui.set_confirm_action("restart".into());
        }));
        v.push(Step::SaveMain("main-confirm.png"));
        v.push(run(|ui, _| ui.set_confirm_action("".into())));
        // ABMPT_GUI_CAPTURE_PLUGIN=<jar>: upload it twice (the second makes a backup), roll
        // back, then remove it, through the same callbacks as the buttons.
        if let Ok(jar) = std::env::var("ABMPT_GUI_CAPTURE_PLUGIN") {
            v.extend(plugin_steps(&jar));
        }
        // ABMPT_GUI_CAPTURE_EDIT=<path>: list, open, change and save a config file.
        if let Ok(path) = std::env::var("ABMPT_GUI_CAPTURE_EDIT") {
            v.extend(edit_steps(path));
        }
        // ABMPT_GUI_CAPTURE_ACTION=restart|stop|start: run it as the confirm button would.
        if let Ok(action) = std::env::var("ABMPT_GUI_CAPTURE_ACTION") {
            v.push(run(move |ui, _| ui.invoke_action(action.clone().into())));
            v.push(Step::SaveMain("main-action-running.png"));
            v.extend((0..20).map(|_| Step::Wait));
            v.push(Step::SaveMain("main-action-done.png"));
        }
    } else {
        v.push(Step::SaveMain("main.png"));
    }
    v.push(run(|ui, _| crate::settings_ui::show(ui, Some(0))));
    v.push(Step::SaveSettings("settings-connection.png"));
    v.push(run(|_, sw| sw.set_page(1)));
    v.push(Step::SaveSettings("settings-tokens.png"));
    // ABMPT_GUI_CAPTURE_TOKEN=<name>: create a token through the window, then revoke it.
    if let Ok(name) = std::env::var("ABMPT_GUI_CAPTURE_TOKEN") {
        let n2 = name.clone();
        v.push(run(move |_, sw| {
            sw.set_new_token_name(name.clone().into());
            sw.invoke_create_token(name.clone().into());
        }));
        v.push(Step::Wait);
        v.push(Step::SaveSettings("settings-token-created.png"));
        v.push(run(|_, sw| sw.set_revoke_pending(sw.get_created_name())));
        v.push(Step::SaveSettings("settings-token-revoke-confirm.png"));
        v.push(run(move |_, sw| {
            sw.invoke_revoke_token(n2.clone().into());
            sw.set_revoke_pending("".into());
        }));
        v.push(Step::Wait);
        v.push(Step::SaveSettings("settings-token-revoked.png"));
    }
    v.push(run(|_, sw| sw.set_page(2)));
    v.push(Step::SaveSettings("settings-preferences.png"));
    v.push(run(|_, sw| sw.set_page(3)));
    v.push(Step::SaveSettings("settings-about.png"));
    v
}

/// Name of the plugin row whose file is `file` (the name comes from the jar's plugin.yml).
fn plugin_named(ui: &AppWindow, file: &str) -> slint::SharedString {
    use slint::Model;
    ui.get_plugins().iter().find(|p| p.file == file).map(|p| p.name).unwrap_or_default()
}

fn plugin_steps(jar: &str) -> Vec<Step> {
    let file = std::path::Path::new(jar).file_name().unwrap_or_default().to_string_lossy().into_owned();
    let (f1, f2) = (file.clone(), file);
    let mut v = vec![run(|ui, _| {
        ui.set_detail_tab(2);
        ui.invoke_upload_plugin();
    })];
    v.extend((0..4).map(|_| Step::Wait));
    v.push(Step::SaveMain("main-plugin-uploaded.png"));
    v.push(run(|ui, _| ui.invoke_upload_plugin()));
    v.extend((0..4).map(|_| Step::Wait));
    v.push(Step::SaveMain("main-plugin-redeployed.png"));
    v.push(run(move |ui, _| {
        ui.set_confirm_target(plugin_named(ui, &f1));
        ui.set_confirm_action("plugin-rollback".into());
    }));
    v.push(Step::SaveMain("main-plugin-rollback-confirm.png"));
    v.push(run(|ui, _| {
        ui.invoke_plugin_op("rollback".into(), ui.get_confirm_target());
        ui.set_confirm_action("".into());
    }));
    v.extend((0..3).map(|_| Step::Wait));
    v.push(Step::SaveMain("main-plugin-rolled-back.png"));
    v.push(run(move |ui, _| {
        ui.set_confirm_target(plugin_named(ui, &f2));
        ui.set_confirm_action("plugin-remove".into());
    }));
    v.push(Step::SaveMain("main-plugin-remove-confirm.png"));
    v.push(run(|ui, _| {
        ui.invoke_plugin_op("remove".into(), ui.get_confirm_target());
        ui.set_confirm_action("".into());
    }));
    v.extend((0..3).map(|_| Step::Wait));
    v.push(Step::SaveMain("main-plugin-removed.png"));
    v
}

fn edit_steps(path: String) -> Vec<Step> {
    let folder = path.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
    let mut v = vec![run(|ui, _| ui.set_detail_tab(3)), Step::Wait, Step::Wait];
    v.push(Step::SaveMain("main-files.png"));
    v.push(run(move |ui, _| {
        ui.set_files_dir(folder.clone().into());
        ui.invoke_load_files();
    }));
    v.push(Step::Wait);
    v.push(run(move |ui, _| ui.invoke_open_file(path.clone().into())));
    v.push(Step::Wait);
    v.push(Step::SaveMain("main-file-open.png"));
    v.push(run(|ui, _| {
        let text = format!("# edited in abmpt-gui\n{}", ui.get_edit_text());
        ui.set_edit_text(text.into());
        ui.set_edit_dirty(true);
        ui.set_confirm_target(ui.get_edit_path());
        ui.set_confirm_action("discard".into());
    }));
    v.push(Step::SaveMain("main-file-discard-confirm.png"));
    v.push(run(|ui, _| ui.set_confirm_action("".into())));
    v.push(Step::SaveMain("main-file-dirty.png"));
    v.push(run(|ui, _| ui.invoke_save_file()));
    v.push(Step::Wait);
    v.push(Step::SaveMain("main-file-saved.png"));
    v
}

pub fn start(ui: &AppWindow) {
    let Some(dir) = std::env::var_os("ABMPT_GUI_CAPTURE").map(PathBuf::from) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let steps = steps(std::env::var("ABMPT_GUI_CAPTURE_SELECT").ok());
    let ui = ui.as_weak();
    let next = Rc::new(Cell::new(0));
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(1500), move || {
        let Some(ui) = ui.upgrade() else { return };
        let sw = ui.global::<SettingsState>();
        let save = |w: &slint::Window, name: &str| {
            if let Ok(img) = w.take_snapshot() {
                let _ = image::save_buffer(dir.join(name), img.as_bytes(), img.width(), img.height(), image::ColorType::Rgba8);
            }
        };
        let n = next.get();
        next.set(n + 1);
        match steps.get(n) {
            Some(Step::Wait) => {}
            Some(Step::Run(f)) => f(&ui, &sw),
            Some(Step::SaveMain(name)) => {
                ui.global::<WindowCtl>().set_view(0);
                save(ui.window(), name);
            }
            Some(Step::SaveSettings(name)) => {
                ui.global::<WindowCtl>().set_view(1);
                save(ui.window(), name);
            }
            None => {
                let _ = slint::quit_event_loop();
            }
        }
    });
    std::mem::forget(timer);
}
