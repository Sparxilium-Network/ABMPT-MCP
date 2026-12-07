//! `--features capture`: with ABMPT_GUI_CAPTURE=<dir>, save PNGs of the windows, then quit.
//! For review only. ABMPT_GUI_CAPTURE_SELECT=<instance> also selects that instance, sends
//! `list` to its console and saves each detail tab and the restart confirmation.

use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

use slint::ComponentHandle;

use crate::{AppWindow, SettingsWindow};

type Action = Box<dyn Fn(&AppWindow, &SettingsWindow)>;

enum Step {
    Wait,
    Run(Action),
    SaveMain(&'static str),
    SaveSettings(&'static str),
}

fn run(f: impl Fn(&AppWindow, &SettingsWindow) + 'static) -> Step {
    Step::Run(Box::new(f))
}

fn steps(select: Option<String>) -> Vec<Step> {
    let mut v = vec![Step::Wait, Step::Wait];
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
    v.push(run(|_, sw| crate::settings_ui::show(sw, Some(0))));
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

pub fn start(ui: &AppWindow, sw: &SettingsWindow) {
    let Some(dir) = std::env::var_os("ABMPT_GUI_CAPTURE").map(PathBuf::from) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let steps = steps(std::env::var("ABMPT_GUI_CAPTURE_SELECT").ok());
    let (ui, sw) = (ui.as_weak(), sw.as_weak());
    let next = Rc::new(Cell::new(0));
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(1500), move || {
        let (Some(ui), Some(sw)) = (ui.upgrade(), sw.upgrade()) else { return };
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
            Some(Step::SaveMain(name)) => save(ui.window(), name),
            Some(Step::SaveSettings(name)) => save(sw.window(), name),
            None => {
                let _ = slint::quit_event_loop();
            }
        }
    });
    std::mem::forget(timer);
}
