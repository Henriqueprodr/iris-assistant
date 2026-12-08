//! The global shortcuts: ⌘↩ asks about the screen, ⌘\ shows or hides.

use crate::core::{Ev, UiAction};
use std::io::Write;
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use tauri::AppHandle;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

static TX: Mutex<Option<Sender<Ev>>> = Mutex::new(None);

/// Appends a timestamped diagnostic line to `shortcuts.log`.
pub fn log_line(msg: &str) {
    let dir = crate::paths::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("shortcuts.log")) {
        let _ = writeln!(f, "{} {msg}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"));
    }
}

/// Sends a UI action onto the core event bus from outside `Core` (e.g. shortcuts, window close).
pub fn send(action: UiAction) {
    if let Some(tx) = TX.lock().unwrap().as_ref() {
        let _ = tx.send(Ev::Ui(action));
    }
}

pub fn plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|_app, sc, ev| {
            if ev.state() != ShortcutState::Pressed {
                return;
            }
            let (name, action) = if sc.matches(Modifiers::SUPER, Code::Enter) {
                ("AskScreen", UiAction::AskScreen { source: Some("shortcut".into()) })
            } else if sc.matches(Modifiers::SUPER, Code::Backslash) {
                ("ToggleAll", UiAction::ToggleAll)
            } else {
                log_line(&format!("shortcut={sc:?} action=ignored"));
                return;
            };
            log_line(&format!("shortcut={sc:?} action={name}"));
            send(action);
        })
        .build()
}

pub fn init(tx: Sender<Ev>) {
    *TX.lock().unwrap() = Some(tx);
}

pub fn apply(app: &AppHandle, on: bool) {
    let gs = app.global_shortcut();
    let keys = [Shortcut::new(Some(Modifiers::SUPER), Code::Enter), Shortcut::new(Some(Modifiers::SUPER), Code::Backslash)];
    for k in keys {
        let _ = gs.unregister(k);
        if on {
            if let Err(e) = gs.register(k) {
                eprintln!("couldn't register {k:?}: {e}");
            }
        }
    }
}
