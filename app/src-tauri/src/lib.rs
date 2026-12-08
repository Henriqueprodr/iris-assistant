//! Iris: a screen-aware voice companion for the Mac.
//! A small pill sits at the top of the screen. Hold Control+Option and talk, or
//! click Ask and type. It looks at your screen, answers, points and draws.
//! Thinking runs on your Claude subscription through the Claude Code CLI.
#![allow(dead_code)]

mod agent;
mod ai;
mod audio;
mod bridge;
mod chats;
mod claude;
mod control;
mod core;
mod device;
mod hotkeys;
mod input;
mod jobs;
mod library;
mod look;
mod macos;
mod marks;
mod mcp;
mod memory;
mod nbt;
mod paths;
mod projects;
mod screen;
mod settings;
mod shortcuts;
mod skills;
mod sounds;
mod speech;
mod stt;
mod tags;
mod tray;
mod windows;

use crate::core::{Core, Ev, UiAction};
use std::sync::mpsc::{channel, Sender};
use std::time::Duration;
use tauri::{Manager, State};

struct Bus(Sender<Ev>);

#[tauri::command]
fn act(bus: State<Bus>, action: UiAction) {
    let _ = bus.0.send(Ev::Ui(action));
}

/// Async so it waits off the main thread: the core sometimes needs the main thread itself
/// (windows.rs `on_main`) while a window is asking for a snapshot.
#[tauri::command]
async fn snapshot(bus: State<'_, Bus>) -> Result<serde_json::Value, ()> {
    let (tx, rx) = channel();
    let _ = bus.0.send(Ev::Snapshot(tx));
    Ok(rx.recv_timeout(Duration::from_secs(3)).unwrap_or(serde_json::Value::Null))
}

/// Projects, skills and memory notes in full, for the settings window.
#[tauri::command]
async fn library() -> Result<serde_json::Value, ()> {
    Ok(library::snapshot())
}

/// The mouse position in global points (the overlay follows it).
#[tauri::command]
fn cursor() -> (f32, f32) {
    macos::cursor()
}

/// `--selftest-stt <wav> <out>`: transcribe a file from inside the app bundle
/// (so macOS attributes speech access to Iris) and write the result.
fn selftest() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let Some(i) = args.iter().position(|a| a == "--selftest-stt") else { return false };
    let (Some(wav), Some(out)) = (args.get(i + 1), args.get(i + 2)) else { return true };
    if let Some(res) = std::env::current_exe().ok().and_then(|e| e.parent()?.parent().map(|c| c.join("Resources"))) {
        paths::set_resources(res);
    }
    let s = settings::Settings::load();
    let text = match std::fs::read(wav) {
        Ok(bytes) => match stt::transcribe(&s, &bytes, "en") {
            Ok(t) => format!("OK {t}"),
            Err(e) => format!("ERR {e}"),
        },
        Err(e) => format!("ERR {e}"),
    };
    let _ = std::fs::write(out, text);
    true
}

/// `--selftest-look <out> [app]`: read the windows on screen (or one app) the way a
/// question does, and write what was read. Start it with `open -n` so macOS uses the
/// app's own Accessibility permission.
fn selftest_look() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let Some(i) = args.iter().position(|a| a == "--selftest-look") else { return false };
    let Some(out) = args.get(i + 1) else { return true };
    if let Some(res) = std::env::current_exe().ok().and_then(|e| e.parent()?.parent().map(|c| c.join("Resources"))) {
        paths::set_resources(res);
    }
    let shots = screen::capture_all().unwrap_or_default();
    let start = std::time::Instant::now();
    if args.get(i + 2).map(String::as_str) == Some("--scroll") {
        // `--selftest-look <out> --scroll x y`: two pages down at that screenshot point, then back
        let n = |k: usize| args.get(i + k).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        let whole = shots.first().map(|s| s.display).unwrap_or_default();
        let snap = |name: &str| {
            use base64::Engine;
            if let Ok(s) = screen::capture_area(0, whole, String::new()) {
                if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(&s.jpeg_base64) {
                    let _ = std::fs::write(format!("{out}.{name}.jpg"), b);
                }
            }
        };
        snap("before");
        let r = look::scroll_capture(&shots, None, n(3), n(4), 2);
        snap("after");
        let text = match r {
            Ok(p) => {
                use base64::Engine;
                for (k, s) in p.iter().enumerate() {
                    if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(&s.jpeg_base64) {
                        let _ = std::fs::write(format!("{out}.page{}.jpg", k + 1), b);
                    }
                }
                format!("OK {} pages: {}", p.len(), p.iter().map(|s| format!("{}x{} at {:?}", s.width, s.height, s.display)).collect::<Vec<_>>().join(", "))
            }
            Err(e) => format!("ERR {e}"),
        };
        let _ = std::fs::write(out, text);
        return true;
    }
    let r = match args.get(i + 2) {
        Some(app) => look::read_app(app, &shots),
        None => look::context(&shots),
    };
    let text = match r {
        Ok(t) => format!("OK {:?} in {} ms, {} chars, {} screenshots\n{}", t.apps, start.elapsed().as_millis(), t.text.chars().count(), shots.len(), t.text),
        Err(e) => format!("ERR {} (the app itself: trusted={})", e.note(), macos::accessibility_trusted()),
    };
    let _ = std::fs::write(out, text);
    true
}

pub fn run() {
    if mcp::serve_if_asked() || selftest() || selftest_look() {
        return;
    }
    paths::migrate_legacy();
    if bridge::take_over() {
        return;
    }
    let (tx, rx) = channel::<Ev>();
    shortcuts::init(tx.clone());
    let core_tx = tx.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(tauri_plugin_autostart::MacosLauncher::LaunchAgent, None))
        .plugin(shortcuts::plugin())
        .manage(Bus(tx.clone()))
        .invoke_handler(tauri::generate_handler![act, snapshot, cursor, library])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            if let Ok(r) = app.path().resource_dir() {
                paths::set_resources(r);
            }
            let handle = app.handle().clone();
            tray::create(&handle, tx.clone())?;
            bridge::listen(tx.clone());
            let s = settings::Settings::load();
            if s.global_shortcuts {
                shortcuts::apply(&handle, true);
            }
            // the core owns the microphone stream, which must stay on one thread
            let core_tx = core_tx.clone();
            std::thread::spawn(move || Core::new(handle, core_tx).run(rx));
            Ok(())
        })
        .on_window_event(|w, e| {
            match e {
                // closing a window only tucks it away; quit from the menu bar
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    if w.label() == "settings" {
                        shortcuts::send(UiAction::SettingsClosed);
                        return;
                    }
                    api.prevent_close();
                    let _ = w.hide();
                }
                tauri::WindowEvent::Moved(_) if w.label() == "control" => windows::place_widget(w.app_handle()),
                // the menu-bar popover closes when you click anywhere else, like a menu
                tauri::WindowEvent::Focused(false) if w.label() == "menu" => windows::hide_menu(w.app_handle()),
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Iris")
        .run(|_app, e| {
            // a menu-bar app keeps running with no windows open
            if let tauri::RunEvent::ExitRequested { api, code, .. } = e {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
