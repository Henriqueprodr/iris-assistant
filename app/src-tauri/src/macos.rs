//! Small bits of the Mac's own APIs: keyboard/mouse state, displays, pasting.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Keys {
    pub control: bool,
    pub option: bool,
    pub shift: bool,
    pub command: bool,
    pub function: bool,
    pub space: bool,
    pub escape: bool,
    pub mouse_down: bool,
    /// Any ordinary key (letters, digits, punctuation, return, tab, space, delete, escape).
    pub other_key: bool,
}

#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use core_graphics::display::CGDisplay;
    use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
    use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceFlagsState(state: i32) -> u64;
        fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
        fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    }
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }

    const COMBINED: i32 = 0;

    pub fn keys() -> Keys {
        unsafe {
            let f = CGEventSourceFlagsState(COMBINED);
            Keys {
                control: f & 0x0004_0000 != 0,
                option: f & 0x0008_0000 != 0,
                shift: f & 0x0002_0000 != 0,
                command: f & 0x0010_0000 != 0,
                function: f & 0x0080_0000 != 0,
                space: CGEventSourceKeyState(COMBINED, 49),
                escape: CGEventSourceKeyState(COMBINED, 53),
                mouse_down: CGEventSourceButtonState(COMBINED, 0),
                // 0..=50 covers letters, digits, punctuation, return, tab, space, delete; 53 = escape
                other_key: (0u16..=53).any(|k| k != 52 && CGEventSourceKeyState(COMBINED, k)),
            }
        }
    }

    pub fn cursor() -> (f32, f32) {
        CGEventSource::new(CGEventSourceStateID::CombinedSessionState)
            .ok()
            .and_then(|s| CGEvent::new(s).ok())
            .map(|e| {
                let p = e.location();
                (p.x as f32, p.y as f32)
            })
            .unwrap_or((0.0, 0.0))
    }

    /// Displays in global points (top-left origin), main display first.
    pub fn displays() -> Vec<Rect> {
        let mut ids = CGDisplay::active_displays().unwrap_or_default();
        let main = CGDisplay::main().id;
        ids.sort_by_key(|id| if *id == main { 0 } else { 1 });
        ids.into_iter()
            .map(|id| {
                let b = CGDisplay::new(id).bounds();
                Rect { x: b.origin.x as f32, y: b.origin.y as f32, w: b.size.width as f32, h: b.size.height as f32 }
            })
            .collect()
    }

    pub fn accessibility_trusted() -> bool {
        unsafe { AXIsProcessTrusted() }
    }

    /// Presses ⌘V in whatever app has focus.
    pub fn press_command_v() -> bool {
        let Ok(src) = CGEventSource::new(CGEventSourceStateID::HIDSystemState) else { return false };
        let (Ok(down), Ok(up)) = (
            CGEvent::new_keyboard_event(src.clone(), 9, true),
            CGEvent::new_keyboard_event(src, 9, false),
        ) else {
            return false;
        };
        down.set_flags(CGEventFlags::CGEventFlagCommand);
        up.set_flags(CGEventFlags::CGEventFlagCommand);
        down.post(CGEventTapLocation::HID);
        up.post(CGEventTapLocation::HID);
        true
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::*;
    pub fn keys() -> Keys {
        Keys::default()
    }
    pub fn cursor() -> (f32, f32) {
        (0.0, 0.0)
    }
    pub fn displays() -> Vec<Rect> {
        vec![Rect { x: 0.0, y: 0.0, w: 1440.0, h: 900.0 }]
    }
    pub fn accessibility_trusted() -> bool {
        false
    }
    pub fn press_command_v() -> bool {
        false
    }
}

pub use imp::*;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The assistant is holding keys down: they're not the person's shortcuts (Esc still counts).
static HOLDING_KEYS: AtomicBool = AtomicBool::new(false);

pub fn set_holding_keys(on: bool) {
    HOLDING_KEYS.store(on, Ordering::Relaxed);
}

pub fn holding_keys() -> bool {
    HOLDING_KEYS.load(Ordering::Relaxed)
}

/// Until when (ms since the epoch) the assistant is pressing keys and clicking itself; the
/// hotkey watcher ignores the keyboard then, so its own keys never trigger shortcuts or Esc.
static INJECTING_UNTIL: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn set_injecting_for(ms: u64) {
    INJECTING_UNTIL.store(now_ms() + ms, Ordering::Relaxed);
}

pub fn injecting() -> bool {
    INJECTING_UNTIL.load(Ordering::Relaxed) > now_ms()
}

/// The app in front, if it isn't this one (pid).
#[cfg(target_os = "macos")]
pub fn frontmost_other_app() -> Option<i32> {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    unsafe {
        let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        if ws.is_null() {
            return None;
        }
        let app: *mut AnyObject = msg_send![ws, frontmostApplication];
        if app.is_null() {
            return None;
        }
        let pid: i32 = msg_send![app, processIdentifier];
        (pid != std::process::id() as i32).then_some(pid)
    }
}

/// Bring an app (and its key window) to the front, so typed keys land there.
#[cfg(target_os = "macos")]
pub fn activate_app(pid: i32) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSRunningApplication), runningApplicationWithProcessIdentifier: pid];
        if !app.is_null() {
            // NSApplicationActivateAllWindows
            let _: bool = msg_send![app, activateWithOptions: 1usize];
        }
    }
}

/// The Space on screen now (an id from the window server's private SkyLight API, looked up at
/// runtime so a missing symbol just means "unknown"). Used to notice Space changes.
#[cfg(target_os = "macos")]
pub fn active_space() -> u64 {
    use std::ffi::c_void;
    use std::sync::OnceLock;
    extern "C" {
        fn dlopen(path: *const std::ffi::c_char, mode: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const std::ffi::c_char) -> *mut c_void;
    }
    type ConnFn = unsafe extern "C" fn() -> i32;
    type SpaceFn = unsafe extern "C" fn(i32) -> u64;
    static FNS: OnceLock<Option<(usize, usize)>> = OnceLock::new();
    let fns = FNS.get_or_init(|| unsafe {
        let h = dlopen(c"/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics".as_ptr(), 1);
        if h.is_null() {
            return None;
        }
        let conn = dlsym(h, c"CGSMainConnectionID".as_ptr());
        let space = dlsym(h, c"CGSGetActiveSpace".as_ptr());
        (!conn.is_null() && !space.is_null()).then_some((conn as usize, space as usize))
    });
    match fns {
        Some((conn, space)) => unsafe {
            let conn: ConnFn = std::mem::transmute(*conn);
            let space: SpaceFn = std::mem::transmute(*space);
            space(conn())
        },
        None => 0,
    }
}

/// Forces the whole app to dark appearance so vibrancy (Settings sidebar, menu popover) and
/// native controls never flip white when macOS is in light mode. Call on the main thread.
#[cfg(target_os = "macos")]
pub fn force_dark_appearance() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let name: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: c"NSAppearanceNameDarkAqua".as_ptr()];
        let appearance: *mut AnyObject = msg_send![class!(NSAppearance), appearanceNamed: name];
        if !app.is_null() && !appearance.is_null() {
            let _: () = msg_send![app, setAppearance: appearance];
        }
    }
}

/// Switches the running app's in-memory macOS icon (`NSApp.setApplicationIconImage`) without
/// modifying the code-signed `.app` bundle on disk. Call on the main thread.
#[cfg(target_os = "macos")]
pub fn set_app_icon(png_bytes: &[u8]) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    unsafe {
        let data: *mut AnyObject = msg_send![
            class!(NSData),
            dataWithBytes: png_bytes.as_ptr() as *const std::ffi::c_void,
            length: png_bytes.len()
        ];
        if data.is_null() {
            return;
        }
        let alloc: *mut AnyObject = msg_send![class!(NSImage), alloc];
        let img: *mut AnyObject = msg_send![alloc, initWithData: data];
        if !img.is_null() {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            if !app.is_null() {
                let _: () = msg_send![app, setApplicationIconImage: img];
            }
            let _: () = msg_send![img, release];
        }
    }
}

/// Clears custom icon metadata and notifies Finder/Workspace that the `.app` icon changed. Call on main thread.
#[cfg(target_os = "macos")]
pub fn note_bundle_icon_changed(bundle: &std::path::Path) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    let Some(s) = bundle.to_str() else { return };
    let Ok(cstr) = std::ffi::CString::new(s) else { return };
    unsafe {
        let ws: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        let ns_path: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: cstr.as_ptr()];
        if !ws.is_null() && !ns_path.is_null() {
            let null_img: *mut AnyObject = std::ptr::null_mut();
            let _: bool = msg_send![ws, setIcon: null_img, forFile: ns_path, options: 0usize];
            let _: () = msg_send![ws, noteFileSystemChanged: ns_path];
        }
    }
}

/// Replaces `Contents/Resources/icon.icns` in the running `.app` bundle via an APFS staging copy,
/// re-signs with the matching Team identity (so TCC permissions stay intact), and refreshes
/// LaunchServices. Returns `Some(bundle_path)` when the bundle on disk was updated.
#[cfg(target_os = "macos")]
pub fn sync_bundle_icon(icns_bytes: &[u8]) -> Option<std::path::PathBuf> {
    use std::process::Command;
    let exe = std::env::current_exe().ok()?;
    let bundle = bundle_for_exe(&exe)?;
    let icns_path = bundle.join("Contents/Resources/icon.icns");
    if std::fs::read(&icns_path).ok().as_deref() == Some(icns_bytes) {
        return None;
    }
    let _team = signed_team_id(&bundle)?;
    let out = Command::new("/usr/bin/security").args(["find-identity", "-v", "-p", "codesigning"]).output().ok()?;
    let id = parse_signing_identity(&String::from_utf8_lossy(&out.stdout))?;

    let parent = bundle.parent()?;
    let name = bundle.file_name()?.to_string_lossy();
    let stage = parent.join(format!(".{name}.icon-stage"));
    let backup = parent.join(format!(".{name}.icon-old"));
    let _ = std::fs::remove_dir_all(&stage);
    let _ = std::fs::remove_dir_all(&backup);

    let copied = Command::new("/bin/cp").args(["-cR"]).arg(&bundle).arg(&stage).status().is_ok_and(|s| s.success())
        || Command::new("/bin/cp").args(["-R"]).arg(&bundle).arg(&stage).status().is_ok_and(|s| s.success());
    if !copied {
        let _ = std::fs::remove_dir_all(&stage);
        return None;
    }

    let stage_icns = stage.join("Contents/Resources/icon.icns");
    if std::fs::write(&stage_icns, icns_bytes).is_err() {
        let _ = std::fs::remove_dir_all(&stage);
        return None;
    }
    let _ = Command::new("/usr/bin/touch").arg(&stage_icns).arg(stage.join("Contents")).arg(&stage).status();

    let signed = Command::new("/usr/bin/codesign")
        .args(["--force", "--deep", "-s", &id])
        .arg(&stage)
        .status()
        .is_ok_and(|s| s.success());
    if !signed {
        let _ = std::fs::remove_dir_all(&stage);
        return None;
    }

    if std::fs::rename(&bundle, &backup).is_err() {
        let _ = std::fs::remove_dir_all(&stage);
        return None;
    }
    if std::fs::rename(&stage, &bundle).is_err() {
        let _ = std::fs::rename(&backup, &bundle);
        let _ = std::fs::remove_dir_all(&stage);
        return None;
    }
    let _ = std::fs::remove_dir_all(&backup);

    let _ = Command::new("/usr/bin/touch").arg(bundle.join("Contents/Resources/icon.icns")).arg(&bundle).status();
    let _ = Command::new("/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister")
        .args(["-f"])
        .arg(&bundle)
        .status();
    let _ = Command::new("/usr/bin/killall").arg("iconservicesagent").status();
    Some(bundle)
}

#[cfg(target_os = "macos")]
fn signed_team_id(bundle: &std::path::Path) -> Option<String> {
    let out = std::process::Command::new("/usr/bin/codesign").args(["-dvv"]).arg(bundle).output().ok()?;
    let info = String::from_utf8_lossy(&out.stderr);
    info.lines()
        .find_map(|l| l.strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != "not set")
        .map(str::to_string)
}

fn bundle_for_exe(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    let macos = exe.parent().filter(|p| p.file_name().is_some_and(|n| n == "MacOS"))?;
    let contents = macos.parent().filter(|p| p.file_name().is_some_and(|n| n == "Contents"))?;
    contents.parent().filter(|p| p.extension().is_some_and(|e| e == "app")).map(|p| p.to_path_buf())
}

fn parse_signing_identity(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        if !line.contains("Apple Development") && !line.contains("Developer ID Application") {
            return None;
        }
        line.split_whitespace().find(|tok| tok.len() == 40 && tok.chars().all(|c| c.is_ascii_hexdigit())).map(str::to_string)
    })
}

#[cfg(not(target_os = "macos"))]
pub fn force_dark_appearance() {}

#[cfg(not(target_os = "macos"))]
pub fn set_app_icon(_png_bytes: &[u8]) {}

#[cfg(not(target_os = "macos"))]
pub fn note_bundle_icon_changed(_bundle: &std::path::Path) {}

#[cfg(not(target_os = "macos"))]
pub fn sync_bundle_icon(_icns_bytes: &[u8]) -> Option<std::path::PathBuf> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn active_space() -> u64 {
    0
}

#[cfg(not(target_os = "macos"))]
pub fn frontmost_other_app() -> Option<i32> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn activate_app(_pid: i32) {}

pub fn display_at(x: f32, y: f32) -> (usize, Rect) {
    let ds = displays();
    for (i, d) in ds.iter().enumerate() {
        if d.contains(x, y) {
            return (i, *d);
        }
    }
    (0, ds.first().copied().unwrap_or(Rect { x: 0.0, y: 0.0, w: 1440.0, h: 900.0 }))
}

pub fn open_settings_pane(pane: &str) {
    let url = format!("x-apple.systempreferences:com.apple.preference.security?{pane}");
    let _ = std::process::Command::new("open").arg(url).spawn();
}

pub fn open_path(path: &str) {
    let _ = std::process::Command::new("open").arg(path).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_bundle_root_and_signing_sha() {
        let exe = std::path::Path::new("/Applications/Iris.app/Contents/MacOS/iris");
        assert_eq!(bundle_for_exe(exe).as_deref(), Some(std::path::Path::new("/Applications/Iris.app")));
        assert_eq!(bundle_for_exe(std::path::Path::new("/usr/local/bin/iris")), None);

        let ids = "  1) 35037A98CEE04F2526BB9B29D70A49D276BC0BC3 \"Apple Development: user@example.com (123)\"\n";
        assert_eq!(parse_signing_identity(ids).as_deref(), Some("35037A98CEE04F2526BB9B29D70A49D276BC0BC3"));
        assert_eq!(parse_signing_identity("0 valid identities found\n"), None);
    }
}
