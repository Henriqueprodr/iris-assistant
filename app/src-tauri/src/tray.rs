//! The menu-bar icon. Clicking it opens Iris's own popover (ui/menu) instead of
//! a native menu.

use crate::core::{Ev, UiAction};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use tauri::image::Image;
use tauri::tray::{MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

static TX: Mutex<Option<Sender<Ev>>> = Mutex::new(None);

const ICON: &[u8] = include_bytes!("../icons/tray.png");
const ICON_ACTIVE: &[u8] = include_bytes!("../icons/tray-active.png");

#[derive(Clone, Copy, Default)]
pub struct TrayState {
    pub busy: bool,
    pub listening: bool,
    pub show_chat: bool,
    pub invisible: bool,
    pub launch_at_login: bool,
}

fn send(a: UiAction) {
    if let Some(tx) = TX.lock().unwrap().as_ref() {
        let _ = tx.send(Ev::Ui(a));
    }
}

pub fn create(app: &AppHandle, tx: Sender<Ev>) -> tauri::Result<()> {
    *TX.lock().unwrap() = Some(tx);
    let icon = Image::from_bytes(ICON)?;
    let tray = TrayIconBuilder::with_id("main")
        .icon_templated(icon)
        .tooltip("Iris")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { rect, button_state: MouseButtonState::Up, .. } = e {
                let app = tray.app_handle();
                let scale = app.primary_monitor().ok().flatten().map(|m| m.scale_factor()).unwrap_or(2.0);
                let p = rect.position.to_logical::<f64>(scale);
                let s = rect.size.to_logical::<f64>(scale);
                let icon = crate::macos::Rect { x: p.x as f32, y: p.y as f32, w: s.width as f32, h: s.height as f32 };
                crate::windows::toggle_menu(app, icon);
            }
        })
        .build(app)?;
    app.manage(TrayHandle(tray));
    app.manage(TrayMirror(Mutex::new(TrayState::default())));
    Ok(())
}

pub struct TrayHandle(pub TrayIcon);
pub struct TrayMirror(pub Mutex<TrayState>);

pub fn update(app: &AppHandle, st: TrayState) {
    if let Some(m) = app.try_state::<TrayMirror>() {
        *m.0.lock().unwrap() = st;
    }
    let Some(t) = app.try_state::<TrayHandle>() else { return };
    let tray = t.0.clone();
    let _ = app.run_on_main_thread(move || {
        if let Ok(img) = Image::from_bytes(if st.busy { ICON_ACTIVE } else { ICON }) {
            let _ = tray.set_icon_templated(Some(img));
        }
    });
}
