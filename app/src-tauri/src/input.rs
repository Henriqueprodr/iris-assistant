//! Synthetic mouse and keyboard input for computer control (needs Accessibility).
//! Coordinates are global screen points, top-left origin.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Button {
    Left,
    Right,
    Middle,
}

pub const FLAG_SHIFT: u64 = 0x20000;
pub const FLAG_CONTROL: u64 = 0x40000;
pub const FLAG_OPTION: u64 = 0x80000;
pub const FLAG_COMMAND: u64 = 0x100000;
pub const FLAG_NUMPAD: u64 = 0x200000;
pub const FLAG_FN: u64 = 0x800000;
// Which side's modifier is down (NX_DEVICE…KEYMASK), as real key events carry.
pub const FLAG_LCONTROL: u64 = 0x1;
pub const FLAG_LSHIFT: u64 = 0x2;
pub const FLAG_RSHIFT: u64 = 0x4;
pub const FLAG_LCOMMAND: u64 = 0x8;
pub const FLAG_RCOMMAND: u64 = 0x10;
pub const FLAG_LOPTION: u64 = 0x20;
pub const FLAG_ROPTION: u64 = 0x40;
pub const FLAG_RCONTROL: u64 = 0x2000;

/// One key of any kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Key {
    /// A virtual key code (letters, digits, F-keys, keypad, modifiers on their own…).
    Code(u16),
    /// A media / system key (NX_KEYTYPE_*): volume, brightness, play/pause, eject, power…
    Media(u32),
    /// Caps Lock, which toggles the lock itself.
    CapsLock,
    /// A character with no key on the layout, sent as Unicode.
    Char(char),
    /// A mouse button, pressed where the pointer is.
    Mouse(Button),
}

/// The key for a character on the US layout, with shift when it needs it; anything else is
/// sent as the character itself. (key, modifiers, flags)
pub fn char_key(c: char) -> (Key, u64, u64) {
    let letter = |c: char| -> u16 {
        match c {
            'a' => 0, 's' => 1, 'd' => 2, 'f' => 3, 'h' => 4, 'g' => 5, 'z' => 6, 'x' => 7, 'c' => 8, 'v' => 9,
            'b' => 11, 'q' => 12, 'w' => 13, 'e' => 14, 'r' => 15, 'y' => 16, 't' => 17, 'o' => 31, 'u' => 32,
            'i' => 34, 'p' => 35, 'l' => 37, 'j' => 38, 'k' => 40, 'n' => 45, _ => 46, // 'm'
        }
    };
    let (code, shift) = match c {
        'a'..='z' => (letter(c), false),
        'A'..='Z' => (letter(c.to_ascii_lowercase()), true),
        '1' => (18, false), '2' => (19, false), '3' => (20, false), '4' => (21, false), '5' => (23, false),
        '6' => (22, false), '7' => (26, false), '8' => (28, false), '9' => (25, false), '0' => (29, false),
        '!' => (18, true), '@' => (19, true), '#' => (20, true), '$' => (21, true), '%' => (23, true),
        '^' => (22, true), '&' => (26, true), '*' => (28, true), '(' => (25, true), ')' => (29, true),
        '=' => (24, false), '+' => (24, true), '-' => (27, false), '_' => (27, true),
        '[' => (33, false), '{' => (33, true), ']' => (30, false), '}' => (30, true),
        '\\' => (42, false), '|' => (42, true), ';' => (41, false), ':' => (41, true),
        '\'' => (39, false), '"' => (39, true), ',' => (43, false), '<' => (43, true),
        '.' => (47, false), '>' => (47, true), '/' => (44, false), '?' => (44, true),
        '`' => (50, false), '~' => (50, true), '§' => (10, false), '±' => (10, true),
        ' ' => (49, false), '\t' => (48, false), '\n' | '\r' => (36, false),
        _ => return (Key::Char(c), 0, 0),
    };
    (Key::Code(code), if shift { FLAG_SHIFT } else { 0 }, 0)
}

/// The generic and side flags a modifier key sets while it's down.
pub fn modifier_bits(code: u16) -> Option<u64> {
    Some(match code {
        55 => FLAG_COMMAND | FLAG_LCOMMAND,
        54 => FLAG_COMMAND | FLAG_RCOMMAND,
        56 => FLAG_SHIFT | FLAG_LSHIFT,
        60 => FLAG_SHIFT | FLAG_RSHIFT,
        58 => FLAG_OPTION | FLAG_LOPTION,
        61 => FLAG_OPTION | FLAG_ROPTION,
        59 => FLAG_CONTROL | FLAG_LCONTROL,
        62 => FLAG_CONTROL | FLAG_RCONTROL,
        63 => FLAG_FN,
        _ => return None,
    })
}

/// The modifier keys to press for a set of modifier flags (left side unless the right is asked for),
/// in the order a person presses them.
pub fn modifier_keys(mods: u64) -> Vec<u16> {
    let mut v = Vec::new();
    if mods & FLAG_CONTROL != 0 {
        v.push(if mods & FLAG_RCONTROL != 0 { 62 } else { 59 });
    }
    if mods & FLAG_OPTION != 0 {
        v.push(if mods & FLAG_ROPTION != 0 { 61 } else { 58 });
    }
    if mods & FLAG_SHIFT != 0 {
        v.push(if mods & FLAG_RSHIFT != 0 { 60 } else { 56 });
    }
    if mods & FLAG_COMMAND != 0 {
        v.push(if mods & FLAG_RCOMMAND != 0 { 54 } else { 55 });
    }
    if mods & FLAG_FN != 0 {
        v.push(63);
    }
    v
}

fn flags_of(down: &[u16]) -> u64 {
    down.iter().filter_map(|c| modifier_bits(*c)).fold(0, |a, b| a | b)
}

/// A key held down across actions, and the modifier keys pressed for it.
#[derive(Serialize, Deserialize)]
struct Held {
    key: Key,
    extra: u64,
    mods_pressed: Vec<u16>,
}

static HELD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Held keys live in a file, so they stay down across actions, answers and processes (the MCP
/// server for one run, the app) until something lets go of them.
fn held_path() -> std::path::PathBuf {
    crate::paths::data_dir().join("held-keys.json")
}

fn with_held<R>(f: impl FnOnce(&mut Vec<Held>) -> R) -> R {
    let _guard = HELD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let path = held_path();
    let mut held: Vec<Held> = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let had_any = !held.is_empty();
    let r = f(&mut held);
    if held.is_empty() {
        if had_any {
            let _ = std::fs::remove_file(&path);
        }
    } else {
        let _ = std::fs::create_dir_all(crate::paths::data_dir());
        let _ = std::fs::write(&path, serde_json::to_string(&held).unwrap_or_default());
    }
    r
}

/// Modifier keys that are down because of holds.
fn held_modifiers(held: &[Held]) -> Vec<u16> {
    let mut v = Vec::new();
    for h in held {
        for c in h.mods_pressed.iter().copied().chain(match h.key {
            Key::Code(c) if modifier_bits(c).is_some() => Some(c),
            _ => None,
        }) {
            if !v.contains(&c) {
                v.push(c);
            }
        }
    }
    v
}

/// Press the modifiers and the key down; returns the modifier keys it pressed.
fn press_down(key: Key, mods: u64, extra: u64, already: &[u16]) -> Vec<u16> {
    let mut down = already.to_vec();
    let mut pressed = Vec::new();
    for m in modifier_keys(mods) {
        if !down.contains(&m) {
            down.push(m);
            imp::post_key(m, true, flags_of(&down));
            pressed.push(m);
            imp::pause(8);
        }
    }
    match key {
        Key::Code(c) if modifier_bits(c).is_some() => {
            if !down.contains(&c) {
                down.push(c);
                imp::post_key(c, true, flags_of(&down));
            }
        }
        Key::Code(c) => imp::post_key(c, true, flags_of(&down) | extra),
        Key::Char(ch) => imp::post_char(ch, 0, true, flags_of(&down) | extra),
        Key::Media(n) => imp::media(n, true),
        Key::CapsLock => imp::toggle_caps_lock(),
        Key::Mouse(b) => imp::mouse_button(b, true, flags_of(&down) | extra),
    }
    pressed
}

/// Let go of the key, then of the modifiers pressed for it (unless `keep` still needs them).
fn press_up(key: Key, extra: u64, pressed: &[u16], keep: &[u16]) {
    let mut down: Vec<u16> = keep.to_vec();
    for m in pressed {
        if !down.contains(m) {
            down.push(*m);
        }
    }
    match key {
        Key::Code(c) if modifier_bits(c).is_some() => {
            if !keep.contains(&c) {
                imp::post_key(c, false, flags_of(&down));
            }
        }
        Key::Code(c) => imp::post_key(c, false, flags_of(&down) | extra),
        Key::Char(ch) => imp::post_char(ch, 0, false, flags_of(&down) | extra),
        Key::Media(n) => imp::media(n, false),
        Key::CapsLock => {}
        Key::Mouse(b) => imp::mouse_button(b, false, flags_of(&down) | extra),
    }
    for m in pressed.iter().rev() {
        if keep.contains(m) {
            continue;
        }
        imp::pause(8);
        down.retain(|d| d != m);
        imp::post_key(*m, false, flags_of(&down));
    }
}

/// Press and release a key with modifiers (pressed as real keys), on top of any held keys.
/// `extra` are flags the key itself carries (keypad, arrows), not keys to press.
pub fn tap(key: Key, mods: u64, extra: u64) {
    press_for(key, mods, extra, std::time::Duration::from_millis(12));
}

/// Like `tap`, keeping the key down for `how_long` first.
pub fn press_for(key: Key, mods: u64, extra: u64, how_long: std::time::Duration) {
    let held = with_held(|h| held_modifiers(h));
    let pressed = press_down(key, mods, extra, &held);
    std::thread::sleep(how_long);
    press_up(key, extra, &pressed, &held);
}

/// Press a key down and keep it down until `release`/`release_all`. False if it already is.
pub fn hold(key: Key, mods: u64, extra: u64) -> bool {
    with_held(|held| {
        if held.iter().any(|h| h.key == key) {
            return false;
        }
        let already = held_modifiers(held);
        let mods_pressed = press_down(key, mods, extra, &already);
        held.push(Held { key, extra, mods_pressed });
        true
    })
}

/// Let go of a held key. False if it wasn't held.
pub fn release(key: Key) -> bool {
    with_held(|held| {
        let Some(i) = held.iter().position(|h| h.key == key) else { return false };
        let h = held.remove(i);
        let keep = held_modifiers(held);
        press_up(h.key, h.extra, &h.mods_pressed, &keep);
        true
    })
}

/// Let go of every held key, newest first.
pub fn release_all() {
    with_held(|held| {
        while let Some(h) = held.pop() {
            let keep = held_modifiers(held);
            press_up(h.key, h.extra, &h.mods_pressed, &keep);
            imp::pause(8);
        }
    })
}

/// Modifier flags of the keys held down now, for clicks and scrolls made meanwhile.
pub fn held_flags() -> u64 {
    with_held(|held| flags_of(&held_modifiers(held)))
}

/// Keys held down now.
pub fn held_keys() -> Vec<Key> {
    with_held(|held| held.iter().map(|h| h.key).collect())
}

/// Turn the view in apps that capture the pointer (games, 3D views): relative mouse motion of
/// `dx`, `dy` spread over `secs`, while the pointer stays put. With a mouse button held, the
/// motion is a drag of that button, and held modifiers come along.
pub fn look(dx: i32, dy: i32, secs: f64) {
    let (button, flags) = with_held(|held| {
        let b = held.iter().find_map(|h| match h.key {
            Key::Mouse(b) => Some(b),
            _ => None,
        });
        (b, flags_of(&held_modifiers(held)))
    });
    // about 120 small moves a second, each at least one unit
    let steps = ((secs.max(0.0) * 120.0) as i32).clamp(1, dx.abs().max(dy.abs()).max(1));
    let pause = ((secs.max(0.0) * 1000.0) as i32 / steps).max(1) as u64;
    for i in 0..steps {
        let sx = dx * (i + 1) / steps - dx * i / steps;
        let sy = dy * (i + 1) / steps - dy * i / steps;
        imp::relative_move(sx, sy, button, flags);
        imp::pause(pause);
    }
}

/// Click where the pointer is, without moving it.
pub fn click_here(button: Button, count: u32, flags: u64) {
    for _ in 0..count.clamp(1, 3) {
        imp::mouse_button(button, true, flags);
        imp::pause(18);
        imp::mouse_button(button, false, flags);
        imp::pause(18);
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::Button;
    use std::ffi::{c_char, c_void};
    use std::time::Duration;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventCreateMouseEvent(source: *const c_void, kind: u32, at: CGPoint, button: u32) -> *mut c_void;
        fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, down: bool) -> *mut c_void;
        fn CGEventCreateScrollWheelEvent2(source: *const c_void, units: u32, count: u32, w1: i32, w2: i32, w3: i32) -> *mut c_void;
        fn CGEventKeyboardSetUnicodeString(event: *mut c_void, len: usize, chars: *const u16);
        fn CGEventSetIntegerValueField(event: *mut c_void, field: u32, value: i64);
        fn CGEventSetFlags(event: *mut c_void, flags: u64);
        fn CGEventPost(tap: u32, event: *mut c_void);
        fn CGWarpMouseCursorPosition(at: CGPoint) -> i32;
        fn CGEventCreate(source: *const c_void) -> *mut c_void;
        fn CGEventGetLocation(event: *mut c_void) -> CGPoint;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: *const c_void);
    }
    #[link(name = "IOKit", kind = "framework")]
    extern "C" {
        fn IOServiceMatching(name: *const c_char) -> *mut c_void;
        fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> u32;
        fn IOServiceOpen(service: u32, owning_task: u32, kind: u32, connect: *mut u32) -> i32;
        fn IOServiceClose(connect: u32) -> i32;
        fn IOObjectRelease(object: u32) -> i32;
        fn IOHIDGetModifierLockState(handle: u32, selector: i32, state: *mut bool) -> i32;
        fn IOHIDSetModifierLockState(handle: u32, selector: i32, state: bool) -> i32;
    }
    extern "C" {
        static mach_task_self_: u32;
    }
    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }
    // AppKit must be loaded for NSEvent.
    #[link(name = "AppKit", kind = "framework")]
    extern "C" {}

    pub fn post_key(code: u16, down: bool, flags: u64) {
        unsafe { post(CGEventCreateKeyboardEvent(std::ptr::null(), code, down), flags) }
    }

    /// A key event for `code` that types `c` (code 0 for characters with no key).
    pub fn post_char(c: char, code: u16, down: bool, flags: u64) {
        let mut buf = [0u16; 2];
        let units = c.encode_utf16(&mut buf);
        unsafe {
            let ev = CGEventCreateKeyboardEvent(std::ptr::null(), code, down);
            if !ev.is_null() {
                CGEventKeyboardSetUnicodeString(ev, units.len(), units.as_ptr());
            }
            post(ev, flags);
        }
    }

    /// A media / system key (NX_KEYTYPE_*), posted as the NSSystemDefined event the keyboard sends.
    pub fn media(code: u32, down: bool) {
        #[repr(C)]
        #[derive(Clone, Copy)]
        struct NSPoint {
            x: f64,
            y: f64,
        }
        type Make = unsafe extern "C" fn(
            *mut c_void, *mut c_void, usize, NSPoint, usize, f64, isize, *mut c_void, i16, isize, isize,
        ) -> *mut c_void;
        type Get = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
        let state: usize = if down { 0xa00 } else { 0xb00 };
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let class = objc_getClass(c"NSEvent".as_ptr());
            if !class.is_null() {
                let make: Make = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
                let get: Get = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
                let sel = sel_registerName(c"otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:".as_ptr());
                // NSEventTypeSystemDefined, subtype 8 = NX_SUBTYPE_AUX_CONTROL_BUTTONS
                let ev = make(class, sel, 14, NSPoint { x: 0.0, y: 0.0 }, state, 0.0, 0, std::ptr::null_mut(), 8, ((code as isize) << 16) | state as isize, -1);
                if !ev.is_null() {
                    let cg = get(ev, sel_registerName(c"CGEvent".as_ptr()));
                    if !cg.is_null() {
                        CGEventPost(0, cg); // owned by the NSEvent
                    }
                }
            }
            objc_autoreleasePoolPop(pool);
        }
    }

    /// Flip Caps Lock (a synthetic key 57 doesn't change the lock).
    pub fn toggle_caps_lock() {
        unsafe {
            let service = IOServiceGetMatchingService(0, IOServiceMatching(c"IOHIDSystem".as_ptr()));
            if service == 0 {
                return;
            }
            let mut conn = 0u32;
            // kIOHIDParamConnectType
            if IOServiceOpen(service, mach_task_self_, 1, &mut conn) == 0 {
                let mut on = false;
                // kIOHIDCapsLockState
                IOHIDGetModifierLockState(conn, 1, &mut on);
                IOHIDSetModifierLockState(conn, 1, !on);
                IOServiceClose(conn);
            }
            IOObjectRelease(service);
        }
    }

    /// (down, up, dragged, CGMouseButton)
    fn codes(b: Button) -> (u32, u32, u32, u32) {
        match b {
            Button::Left => (1, 2, 6, 0),
            Button::Right => (3, 4, 7, 1),
            Button::Middle => (25, 26, 27, 2),
        }
    }

    unsafe fn post(ev: *mut c_void, flags: u64) {
        if !ev.is_null() {
            CGEventSetFlags(ev, flags);
            CGEventPost(0, ev);
            CFRelease(ev);
        }
    }

    pub fn pause(ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }

    /// Where the pointer is now.
    fn pointer() -> CGPoint {
        unsafe {
            let ev = CGEventCreate(std::ptr::null());
            if ev.is_null() {
                return CGPoint { x: 0.0, y: 0.0 };
            }
            let p = CGEventGetLocation(ev);
            CFRelease(ev);
            p
        }
    }

    /// Press or let go of a mouse button where the pointer is.
    pub fn mouse_button(button: Button, down: bool, flags: u64) {
        let (d, u, _, b) = codes(button);
        unsafe {
            let ev = CGEventCreateMouseEvent(std::ptr::null(), if down { d } else { u }, pointer(), b);
            if !ev.is_null() {
                CGEventSetIntegerValueField(ev, 1, 1); // kCGMouseEventClickState
            }
            post(ev, flags);
        }
    }

    /// One mouse movement by (dx, dy) that leaves the pointer where it is: what apps that
    /// capture the pointer read. A drag when `held` is down.
    pub fn relative_move(dx: i32, dy: i32, held: Option<Button>, flags: u64) {
        let (kind, b) = match held {
            Some(h) => (codes(h).2, codes(h).3),
            None => (5, 0),
        };
        unsafe {
            let ev = CGEventCreateMouseEvent(std::ptr::null(), kind, pointer(), b);
            if !ev.is_null() {
                CGEventSetIntegerValueField(ev, 4, dx as i64); // kCGMouseEventDeltaX
                CGEventSetIntegerValueField(ev, 5, dy as i64); // kCGMouseEventDeltaY
            }
            post(ev, flags);
        }
    }

    pub fn mouse_move(x: f32, y: f32) {
        unsafe {
            let at = CGPoint { x: x as f64, y: y as f64 };
            CGWarpMouseCursorPosition(at);
            post(CGEventCreateMouseEvent(std::ptr::null(), 5, at, 0), 0);
        }
    }

    pub fn click(x: f32, y: f32, button: Button, count: u32, flags: u64) {
        let (down, up, _, b) = codes(button);
        mouse_move(x, y);
        pause(40);
        unsafe {
            let at = CGPoint { x: x as f64, y: y as f64 };
            for n in 1..=count.clamp(1, 3) {
                for kind in [down, up] {
                    let ev = CGEventCreateMouseEvent(std::ptr::null(), kind, at, b);
                    if !ev.is_null() {
                        CGEventSetIntegerValueField(ev, 1, n as i64); // kCGMouseEventClickState
                    }
                    post(ev, flags);
                    pause(18);
                }
            }
        }
    }

    pub fn drag(from: (f32, f32), to: (f32, f32), flags: u64) {
        let (down, up, dragged, b) = codes(Button::Left);
        mouse_move(from.0, from.1);
        unsafe {
            post(CGEventCreateMouseEvent(std::ptr::null(), down, CGPoint { x: from.0 as f64, y: from.1 as f64 }, b), flags);
            let steps = 24;
            for i in 1..=steps {
                let t = i as f32 / steps as f32;
                let p = CGPoint { x: (from.0 + (to.0 - from.0) * t) as f64, y: (from.1 + (to.1 - from.1) * t) as f64 };
                pause(12);
                post(CGEventCreateMouseEvent(std::ptr::null(), dragged, p, b), flags);
            }
            pause(30);
            post(CGEventCreateMouseEvent(std::ptr::null(), up, CGPoint { x: to.0 as f64, y: to.1 as f64 }, b), flags);
        }
    }

    /// One notch; positive `dy` scrolls down, positive `dx` scrolls right.
    pub fn scroll(dx: i32, dy: i32, flags: u64) {
        unsafe {
            post(CGEventCreateScrollWheelEvent2(std::ptr::null(), 1, 2, -dy, -dx, 0), flags);
        }
    }

    pub fn key(code: u16, flags: u64) {
        unsafe {
            for down in [true, false] {
                post(CGEventCreateKeyboardEvent(std::ptr::null(), code, down), flags);
                pause(12);
            }
        }
    }

    /// Types text into the focused field, whatever the keyboard layout: each character comes
    /// as itself, on its own key where it has one, so apps that read key codes see that key.
    pub fn type_text(text: &str) {
        for (i, c) in text.chars().enumerate() {
            let (code, flags) = match super::char_key(c) {
                (super::Key::Code(k), mods, _) => (k, mods),
                _ => (0, 0),
            };
            post_char(c, code, true, flags);
            post_char(c, code, false, flags);
            pause(if i % 16 == 15 { 8 } else { 1 });
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::Button;
    pub fn mouse_move(_x: f32, _y: f32) {}
    pub fn click(_x: f32, _y: f32, _b: Button, _count: u32, _flags: u64) {}
    pub fn drag(_from: (f32, f32), _to: (f32, f32), _flags: u64) {}
    pub fn scroll(_dx: i32, _dy: i32, _flags: u64) {}
    pub fn key(_code: u16, _flags: u64) {}
    pub fn type_text(_text: &str) {}
    pub fn pause(_ms: u64) {}
    pub fn post_key(_code: u16, _down: bool, _flags: u64) {}
    pub fn post_char(_c: char, _code: u16, _down: bool, _flags: u64) {}
    pub fn mouse_button(_b: Button, _down: bool, _flags: u64) {}
    pub fn relative_move(_dx: i32, _dy: i32, _held: Option<Button>, _flags: u64) {}
    pub fn media(_code: u32, _down: bool) {}
    pub fn toggle_caps_lock() {}
}

pub use imp::*;

