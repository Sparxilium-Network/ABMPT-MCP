//! `--features capture`: with ABMPT_GUI_CAPTURE=<dir>, save PNGs of the main window and of
//! each settings page (after the connection had time to finish), then quit. For review only.

use std::{cell::Cell, path::PathBuf, rc::Rc, time::Duration};

use slint::ComponentHandle;

use crate::{AppWindow, SettingsWindow};

pub fn start(ui: &AppWindow, sw: &SettingsWindow) {
    let Some(dir) = std::env::var_os("ABMPT_GUI_CAPTURE").map(PathBuf::from) else { return };
    let _ = std::fs::create_dir_all(&dir);
    let (ui, sw) = (ui.as_weak(), sw.as_weak());
    let step = Rc::new(Cell::new(0));
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(1500), move || {
        let (Some(ui), Some(sw)) = (ui.upgrade(), sw.upgrade()) else { return };
        let save = |w: &slint::Window, name: &str| {
            if let Ok(img) = w.take_snapshot() {
                let _ = image::save_buffer(
                    dir.join(name),
                    img.as_bytes(),
                    img.width(),
                    img.height(),
                    image::ColorType::Rgba8,
                );
            }
        };
        let n = step.get();
        step.set(n + 1);
        match n {
            // let the connection finish first
            0 | 1 => {}
            2 => save(ui.window(), "main.png"),
            3 => crate::settings_ui::show(&sw, Some(0)),
            4 => save(sw.window(), "settings-connection.png"),
            5 => sw.set_page(1),
            6 => save(sw.window(), "settings-tokens.png"),
            7 => sw.set_page(2),
            8 => save(sw.window(), "settings-preferences.png"),
            9 => sw.set_page(3),
            10 => save(sw.window(), "settings-about.png"),
            // Layout of the states that need a service action, filled in directly.
            11 => {
                sw.set_page(1);
                sw.set_created_name("claude".into());
                sw.set_created_token("abmpt_EXAMPLE0000000000000000000000000000000".into());
                sw.set_created_entry("{
  \"abmpt\": {
    \"type\": \"http\"
  }
}".into());
            }
            12 => save(sw.window(), "settings-token-created.png"),
            13 => {
                sw.set_page(0);
                sw.set_trust_old("SHA256:OLD0000000000000000000000000000000000000000".into());
                sw.set_trust_fingerprint("SHA256:NEW0000000000000000000000000000000000000000".into());
            }
            14 => save(sw.window(), "settings-key-changed.png"),
            _ => {
                let _ = slint::quit_event_loop();
            }
        }
    });
    std::mem::forget(timer);
}
