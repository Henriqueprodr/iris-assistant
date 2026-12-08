//! The windows: one 690-point widget near the top centre (input on
//! top, toolbar at the bottom; it collapses to a bar and grows downward into the chat), a
//! settings window, the menu-bar popover, and a see-through overlay where the companion cursor
//! flies and draws. The old pill window stays hidden and only anchors where the widget sits.

use crate::macos::Rect;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

pub const PILL_W: f64 = 163.0;
pub const PILL_H: f64 = 50.0;
pub const CHAT_W: f64 = 690.0;
const GAP: f64 = 6.0;

/// NSWindow levels (CGWindowLevelKey values).
const LEVEL_PANEL: isize = 25; // status-bar level: above normal windows and full-screen apps
const LEVEL_OVERLAY: isize = 101; // pop-up-menu level: above the panel
const LEVEL_MENU: isize = 102; // the menu-bar popover, above everything of ours
pub const MENU_W: f64 = 320.0;

fn win(app: &AppHandle, label: &str) -> Option<WebviewWindow> {
    app.get_webview_window(label)
}

/// A non-activating NSPanel subclass. macOS only shows windows over another app's full-screen
/// Space when they're panels like this (Spotlight and Raycast work the same way), and using one
/// never pulls you out of the app you're in. NSPanel adds no instance variables to NSWindow, so
/// Tauri's window object can switch to it in place.
#[cfg(target_os = "macos")]
fn panel_class() -> &'static objc2::runtime::AnyClass {
    use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
    use objc2::sel;
    use std::sync::OnceLock;
    static CLASS: OnceLock<usize> = OnceLock::new();
    let ptr = *CLASS.get_or_init(|| {
        extern "C-unwind" fn yes(_this: *mut AnyObject, _cmd: Sel) -> Bool {
            Bool::YES
        }
        extern "C-unwind" fn no(_this: *mut AnyObject, _cmd: Sel) -> Bool {
            Bool::NO
        }
        let sup = AnyClass::get(c"NSPanel").expect("NSPanel");
        let cls = match ClassBuilder::new(c"IrisPanel", sup) {
            Some(mut b) => {
                unsafe {
                    b.add_method(sel!(canBecomeKeyWindow), yes as extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool);
                    b.add_method(sel!(canBecomeMainWindow), no as extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool);
                }
                b.register()
            }
            None => AnyClass::get(c"IrisPanel").expect("panel class"),
        };
        cls as *const AnyClass as usize
    });
    unsafe { &*(ptr as *const AnyClass) }
}

/// Runs `f` with the window's NSWindow on the main thread and waits for it (at most a second).
/// The window server decides whether a window may join another app's full-screen Space when the
/// window is ordered in, so the panel changes must land before the window is shown, not after.
#[cfg(target_os = "macos")]
fn on_main<R: Send + 'static>(w: &WebviewWindow, f: impl FnOnce(*mut objc2::runtime::AnyObject) -> R + Send + 'static) -> Option<R> {
    let ptr = w.ns_window().ok()? as usize;
    if ptr == 0 {
        return None;
    }
    if objc2::MainThreadMarker::new().is_some() {
        return Some(f(ptr as *mut _));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    w.run_on_main_thread(move || {
        let _ = tx.send(f(ptr as *mut _));
    })
    .ok()?;
    rx.recv_timeout(std::time::Duration::from_secs(1)).ok()
}

/// Joins every Space, shows over full-screen apps, never activates the app, stays out of
/// ⌘-Tab and Mission Control.
#[cfg(target_os = "macos")]
fn make_panel(w: &WebviewWindow, level: isize) {
    use objc2::ffi::object_setClass;
    use objc2::runtime::{AnyClass, Bool};
    use objc2::{msg_send, sel};
    on_main(w, move |ns| unsafe {
        let panel = AnyClass::get(c"NSPanel").expect("NSPanel");
        let is_panel: Bool = msg_send![ns, isKindOfClass: panel];
        if !is_panel.as_bool() {
            // NSPanel adds no instance variables, so this is safe even for a KVO subclass
            object_setClass(ns, panel_class());
        }
        // NSWindowStyleMaskNonactivatingPanel
        let mask: usize = msg_send![ns, styleMask];
        let _: () = msg_send![ns, setStyleMask: mask | (1 << 7)];
        // the window server only learns the panel is non-activating through this
        let responds: Bool = msg_send![ns, respondsToSelector: sel!(_setPreventsActivation:)];
        if responds.as_bool() {
            let _: () = msg_send![ns, _setPreventsActivation: true];
        }
        // canJoinAllSpaces | stationary | ignoresCycle | fullScreenAuxiliary
        let behavior: usize = (1 << 0) | (1 << 4) | (1 << 6) | (1 << 8);
        let _: () = msg_send![ns, setCollectionBehavior: behavior];
        let _: () = msg_send![ns, setLevel: level];
        let _: () = msg_send![ns, setHidesOnDeactivate: false];
        // already on screen: order it out and back in so the window server picks up the new tags
        let visible: Bool = msg_send![ns, isVisible];
        if visible.as_bool() {
            let _: () = msg_send![ns, orderOut: std::ptr::null::<objc2::runtime::AnyObject>()];
            let _: () = msg_send![ns, orderFrontRegardless];
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn make_panel(_w: &WebviewWindow, _level: isize) {}

/// Shows a panel without activating the app (so you stay in the full-screen app you're in).
#[cfg(target_os = "macos")]
fn show_panel(w: &WebviewWindow) {
    use objc2::msg_send;
    on_main(w, |ns| unsafe {
        let _: () = msg_send![ns, orderFrontRegardless];
    });
}

#[cfg(not(target_os = "macos"))]
fn show_panel(w: &WebviewWindow) {
    let _ = w.show();
}

/// Gives a panel the keyboard without activating the app or switching Spaces.
#[cfg(target_os = "macos")]
fn focus_panel(w: &WebviewWindow) {
    use objc2::msg_send;
    on_main(w, |ns| unsafe {
        let _: () = msg_send![ns, makeKeyAndOrderFront: std::ptr::null::<objc2::runtime::AnyObject>()];
    });
}

#[cfg(not(target_os = "macos"))]
fn focus_panel(w: &WebviewWindow) {
    let _ = w.set_focus();
}

/// One line about how a window is set up (class, style, Spaces behaviour), for windows.log.
#[cfg(target_os = "macos")]
fn describe(w: &WebviewWindow) -> String {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, Bool};
    let label = w.label().to_string();
    on_main(w, move |ns| unsafe {
        let class = (*ns).class().name().to_string_lossy().into_owned();
        let is_panel: Bool = msg_send![ns, isKindOfClass: AnyClass::get(c"NSPanel").expect("NSPanel")];
        let mask: usize = msg_send![ns, styleMask];
        let behavior: usize = msg_send![ns, collectionBehavior];
        let level: isize = msg_send![ns, level];
        let visible: Bool = msg_send![ns, isVisible];
        let number: isize = msg_send![ns, windowNumber];
        format!(
            "{label}: #{number} class={class} panel={} nonactivating={} behavior={behavior:#x} level={level} visible={}",
            is_panel.as_bool(),
            mask & (1 << 7) != 0,
            visible.as_bool()
        )
    })
    .unwrap_or_else(|| format!("{}: no window", w.label()))
}

#[cfg(not(target_os = "macos"))]
fn describe(w: &WebviewWindow) -> String {
    w.label().to_string()
}

/// Writes how every window is set up to windows.log (looked at when something doesn't show).
pub fn log_setup(app: &AppHandle) {
    let mut lines: Vec<String> = app.webview_windows().values().map(describe).collect();
    lines.sort();
    let text = format!("{}\n{}\n", chrono::Local::now().to_rfc3339(), lines.join("\n"));
    let _ = std::fs::write(crate::paths::data_dir().join("windows.log"), text);
}

/// After a Space change: put the visible panels back in front (a full-screen app that just took
/// over a Space can end up above them).
pub fn reassert(app: &AppHandle, hidden_all: bool) {
    for label in ["control", "chat", "overlay"] {
        if hidden_all && label != "overlay" {
            continue;
        }
        if let Some(w) = win(app, label) {
            if w.is_visible().unwrap_or(false) {
                show_panel(&w);
            }
        }
    }
}

/// Top-centre of the main display's work area, 25 points down.
fn pill_home(app: &AppHandle) -> (f64, f64) {
    if let Some(Some(m)) = win(app, "control").map(|w| w.primary_monitor().ok().flatten()) {
        let s = m.scale_factor();
        let wa = m.work_area();
        let x = wa.position.x as f64 / s + (wa.size.width as f64 / s - PILL_W) / 2.0;
        let y = wa.position.y as f64 / s + 25.0;
        return (x.round(), y.round());
    }
    let d = crate::macos::displays().first().copied().unwrap_or(Rect { x: 0.0, y: 0.0, w: 1440.0, h: 900.0 });
    ((d.x as f64 + (d.w as f64 - PILL_W) / 2.0).round(), d.y as f64 + 25.0 + 25.0)
}

pub fn setup(app: &AppHandle, invisible: bool) {
    let _ = app.run_on_main_thread(crate::macos::force_dark_appearance);
    // every window becomes a panel before it's first shown (make_panel waits for the main thread)
    if let Some(p) = win(app, "control") {
        // never shown: it only anchors the widget
        let (x, y) = pill_home(app);
        let _ = p.set_position(LogicalPosition::new(x, y));
        make_panel(&p, LEVEL_PANEL);
        let _ = p.hide();
    }
    if let Some(c) = win(app, "chat") {
        make_panel(&c, LEVEL_PANEL);
    }
    if let Some(o) = win(app, "overlay") {
        let _ = o.set_ignore_cursor_events(true);
        make_panel(&o, LEVEL_OVERLAY);
        show_panel(&o);
    }
    if let Some(m) = win(app, "menu") {
        make_panel(&m, LEVEL_MENU);
    }
    set_invisible(app, invisible);
    log_setup(app);
}

/// "Invisibility": windows are left out of screen shares and screenshots.
pub fn set_invisible(app: &AppHandle, on: bool) {
    for (_, w) in app.webview_windows() {
        let _ = w.set_content_protected(on);
    }
}

fn pill_pos(app: &AppHandle) -> Option<(f64, f64)> {
    let p = win(app, "control")?;
    let s = p.scale_factor().ok()?;
    let pos = p.outer_position().ok()?.to_logical::<f64>(s);
    Some((pos.x, pos.y))
}

/// Puts the widget under the hidden anchor, centred, 6 points below it.
pub fn place_widget(app: &AppHandle) {
    let (Some((x, y)), Some(c)) = (pill_pos(app), win(app, "chat")) else { return };
    let _ = c.set_position(LogicalPosition::new((x + (PILL_W - CHAT_W) / 2.0).round(), y + PILL_H + GAP));
}

/// Shows the widget at `height`. `focus` gives it the keyboard (without activating the app);
/// otherwise the app in front keeps its keys, captured pointer and focus.
pub fn show_widget(app: &AppHandle, height: f64, focus: bool) {
    let Some(c) = win(app, "chat") else { return };
    let _ = c.set_size(LogicalSize::new(CHAT_W, height));
    place_widget(app);
    make_panel(&c, LEVEL_PANEL);
    if focus {
        focus_panel(&c);
    } else {
        show_panel(&c);
    }
}

/// Puts the keyboard in the widget without leaving the app (or full-screen Space) you're in.
pub fn focus_chat(app: &AppHandle) {
    if let Some(c) = win(app, "chat") {
        focus_panel(&c);
    }
}

/// The widget grows and shrinks downward: its top edge stays put.
pub fn set_widget_height(app: &AppHandle, height: f64) {
    if let Some(c) = win(app, "chat") {
        let _ = c.set_size(LogicalSize::new(CHAT_W, height));
        place_widget(app);
    }
}

/// The widget was dragged: move the anchor with it, so it stays there as it grows and shrinks.
pub fn widget_moved(app: &AppHandle) {
    let (Some(c), Some(p)) = (win(app, "chat"), win(app, "control")) else { return };
    let Ok(s) = c.scale_factor() else { return };
    let Ok(pos) = c.outer_position() else { return };
    let pos = pos.to_logical::<f64>(s);
    let _ = p.set_position(LogicalPosition::new(pos.x - (PILL_W - CHAT_W) / 2.0, pos.y - PILL_H - GAP));
}

pub fn reset_pill(app: &AppHandle) {
    if let Some(p) = win(app, "control") {
        let (x, y) = pill_home(app);
        let _ = p.set_position(LogicalPosition::new(x, y));
    }
    place_widget(app);
}

/// Clamps the visible widget box `(wx, wy, w, h)` to stay on `d` with an 8-pt margin.
pub fn clamp_widget_pos(wx: f64, wy: f64, w: f64, h: f64, d: Rect) -> (f64, f64) {
    let min_x = d.x as f64 + 8.0;
    let max_x = (d.x as f64 + d.w as f64 - w - 8.0).max(min_x);
    let min_y = d.y as f64 + 8.0;
    let max_y = (d.y as f64 + d.h as f64 - h.min((d.h as f64 - 16.0).max(0.0)) - 8.0).max(min_y);
    (wx.clamp(min_x, max_x).round(), wy.clamp(min_y, max_y).round())
}

/// Moves the hidden `control` anchor by `(dx, dy)` logical points, clamped to the display the
/// widget is on, then repositions the widget beneath it.
pub fn nudge(app: &AppHandle, dx: f64, dy: f64) {
    let (Some((px, py)), Some(p), Some(c)) = (pill_pos(app), win(app, "control"), win(app, "chat")) else {
        return;
    };
    let h = c
        .outer_size()
        .ok()
        .and_then(|sz| c.scale_factor().ok().map(|s| sz.to_logical::<f64>(s).height))
        .unwrap_or(120.0);
    let wx = px + (PILL_W - CHAT_W) / 2.0;
    let wy = py + PILL_H + GAP;
    let d = crate::macos::display_at((wx + CHAT_W / 2.0) as f32, (wy + h / 2.0) as f32).1;
    let (nx, ny) = clamp_widget_pos(wx + dx, wy + dy, CHAT_W, h, d);
    let _ = p.set_position(LogicalPosition::new(nx - (PILL_W - CHAT_W) / 2.0, ny - PILL_H - GAP));
    place_widget(app);
}

static PENDING_BUNDLE_ICON: std::sync::Mutex<(Option<crate::settings::AppIcon>, bool)> = std::sync::Mutex::new((None, false));

/// Applies the chosen app icon in memory and syncs the `.app` bundle icon on disk when needed.
pub fn set_app_icon(app: &AppHandle, icon: crate::settings::AppIcon, update_bundle: bool) {
    let _ = app.run_on_main_thread(move || crate::macos::set_app_icon(icon.png_bytes()));
    if !update_bundle {
        return;
    }
    let spawn = {
        let mut g = PENDING_BUNDLE_ICON.lock().unwrap();
        g.0 = Some(icon);
        if g.1 {
            false
        } else {
            g.1 = true;
            true
        }
    };
    if !spawn {
        return;
    }
    let handle = app.clone();
    std::thread::spawn(move || loop {
        let next = {
            let mut g = PENDING_BUNDLE_ICON.lock().unwrap();
            match g.0.take() {
                Some(ic) => ic,
                None => {
                    g.1 = false;
                    return;
                }
            }
        };
        if let Some(bundle) = crate::macos::sync_bundle_icon(&next.icns_bytes()) {
            let _ = handle.run_on_main_thread(move || crate::macos::note_bundle_icon_changed(&bundle));
        }
    });
}

/// ⌘\ hides the widget (the overlay keeps working).
pub fn set_all_hidden(app: &AppHandle, hidden: bool) {
    if let Some(w) = win(app, "chat") {
        if hidden {
            let _ = w.hide();
        } else {
            show_panel(&w);
        }
    }
}

pub fn move_overlay(app: &AppHandle, d: Rect) {
    if let Some(o) = win(app, "overlay") {
        let _ = o.set_position(LogicalPosition::new(d.x as f64, d.y as f64));
        let _ = o.set_size(LogicalSize::new(d.w as f64, d.h as f64));
    }
}

static MENU_HIDDEN_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Opens the menu-bar popover under the icon (`icon` in global points), or closes it.
pub fn toggle_menu(app: &AppHandle, icon: Rect) {
    let Some(m) = win(app, "menu") else { return };
    if m.is_visible().unwrap_or(false) {
        hide_menu(app);
        return;
    }
    // the click that closed it by taking focus away was this same click on the icon
    if MENU_HIDDEN_AT.lock().unwrap().map_or(false, |t| t.elapsed() < std::time::Duration::from_millis(350)) {
        return;
    }
    let d = crate::macos::display_at(icon.x + icon.w / 2.0, icon.y + icon.h / 2.0).1;
    let x = ((icon.x + icon.w / 2.0) as f64 - MENU_W / 2.0).clamp(d.x as f64 + 8.0, (d.x + d.w) as f64 - MENU_W - 8.0);
    let y = (icon.y + icon.h) as f64 + 6.0;
    let _ = m.set_position(LogicalPosition::new(x.round(), y.round()));
    let _ = app.emit_to("menu", "menu-open", ());
    make_panel(&m, LEVEL_MENU);
    focus_panel(&m);
}

pub fn hide_menu(app: &AppHandle) {
    if let Some(m) = win(app, "menu") {
        if m.is_visible().unwrap_or(false) {
            *MENU_HIDDEN_AT.lock().unwrap() = Some(std::time::Instant::now());
            let _ = m.hide();
        }
    }
}

pub fn set_menu_height(app: &AppHandle, height: f64) {
    if let Some(m) = win(app, "menu") {
        let _ = m.set_size(LogicalSize::new(MENU_W, height.clamp(120.0, 900.0)));
    }
}

pub fn open_settings(app: &AppHandle, page: Option<String>) {
    let hash = format!("/settings{}", page.map(|p| format!("?page={p}")).unwrap_or_default());
    if let Some(w) = win(app, "settings") {
        let _ = w.eval(&format!("window.location.hash = {:?}", hash));
        let _ = w.show();
        let _ = w.set_focus();
        return;
    }
    let invisible = crate::settings::Settings::load().invisible;
    let mut b = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App(format!("index.html#{hash}").into()))
        .title("Iris Settings")
        .inner_size(860.0, 670.0)
        .min_inner_size(760.0, 560.0)
        .theme(Some(tauri::Theme::Dark))
        .transparent(true)
        .content_protected(invisible)
        .visible(true)
        .focused(true);
    #[cfg(target_os = "macos")]
    {
        use tauri::window::{Effect, EffectState, EffectsBuilder};
        b = b
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true)
            .traffic_light_position(LogicalPosition::new(20.0, 22.0))
            .effects(EffectsBuilder::new().effect(Effect::Sidebar).state(EffectState::Active).build());
    }
    if let Ok(w) = b.build() {
        let _ = w.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_widget_keeps_bar_inside_display() {
        let d = Rect { x: 0.0, y: 0.0, w: 1440.0, h: 900.0 };
        assert_eq!(clamp_widget_pos(-100.0, -50.0, 690.0, 104.0, d), (8.0, 8.0));
        assert_eq!(clamp_widget_pos(1200.0, 900.0, 690.0, 104.0, d), (742.0, 788.0));
        assert_eq!(clamp_widget_pos(375.0, 105.0, 690.0, 104.0, d), (375.0, 105.0));
    }
}
