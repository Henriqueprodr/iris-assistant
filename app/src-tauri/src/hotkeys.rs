//! Watches the keyboard from a background thread: push to talk, dictation,
//! double-tap Control and Escape. It reads the modifier state the Mac reports,
//! so no key presses are intercepted or changed.

use crate::macos;
use crate::settings::Shortcut;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A Control press is a tap only if Control alone was held, nothing else was pressed meanwhile,
/// and it was released within this many seconds.
pub const TAP_MAX_HOLD: f64 = 0.4;
/// Taps chain when the previous tap was released at most this many seconds earlier.
pub const TAP_CHAIN_WINDOW: f64 = 0.5;

/// The Control tap detector, kept apart from the polling so it can be tested. The 2nd chained
/// tap fires the double-tap at once; a 3rd is the original's always-on voice, which isn't
/// rebuilt, so it's swallowed and the chain starts over.
#[derive(Default)]
pub struct TapDetector {
    press_start: Option<f64>,
    dirty: bool,
    taps: Vec<f64>,
}

impl TapDetector {
    /// Control alone went down at `t` seconds.
    pub fn press(&mut self, t: f64) {
        self.press_start = Some(t);
        self.dirty = false;
    }

    /// Another key or modifier was used during the press.
    pub fn spoil(&mut self) {
        if self.press_start.is_some() {
            self.dirty = true;
        }
    }

    /// Control was let go at `t`; true when that makes a double-tap.
    pub fn release(&mut self, t: f64) -> bool {
        let Some(start) = self.press_start.take() else { return false };
        if self.dirty || t - start > TAP_MAX_HOLD {
            self.taps.clear();
            return false;
        }
        if self.taps.last().is_some_and(|last| t - last > TAP_CHAIN_WINDOW) {
            self.taps.clear();
        }
        self.taps.push(t);
        match self.taps.len() {
            2 => true,
            n if n >= 3 => {
                self.taps.clear();
                false
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HotkeyEvent {
    TalkDown,
    TalkUp,
    DictateDown,
    DictateUp,
    DictateLock,
    DoubleTapControl,
    Escape,
    MouseDown(f32, f32),
}

#[derive(Clone, Copy)]
pub struct Config {
    pub talk: Shortcut,
    pub dictate: Shortcut,
}

fn matches(s: Shortcut, k: &macos::Keys) -> bool {
    let (c, o, sh, f, sp) = s.needs();
    k.control == c && k.option == o && k.shift == sh && k.function == f && !k.command && (!sp || k.space)
}

/// Modifiers still a subset of the shortcut (it stays held while one key is let go a tad late).
fn still_held(s: Shortcut, k: &macos::Keys) -> bool {
    let (c, o, sh, f, _) = s.needs();
    let any = (c && k.control) || (o && k.option) || (sh && k.shift) || (f && k.function);
    let extra = (!c && k.control) || (!o && k.option) || (!sh && k.shift) || k.command;
    // both keys must stay down: releasing either one ends it
    let all = (!c || k.control) && (!o || k.option) && (!sh || k.shift) && (!f || k.function);
    any && all && !extra
}

pub fn spawn(config: Arc<Mutex<Config>>, tx: Sender<HotkeyEvent>) {
    std::thread::spawn(move || {
        let mut talking = false;
        let mut dictating = false;
        let mut locked = false;
        let mut prev = macos::Keys::default();
        let epoch = Instant::now();
        let mut taps = TapDetector::default();
        loop {
            std::thread::sleep(Duration::from_millis(10));
            let cfg = *config.lock().unwrap();
            let k = macos::keys();
            if macos::injecting() {
                // the assistant's own keys and clicks: not shortcuts
                prev = k;
                continue;
            }
            let send = |e: HotkeyEvent| {
                let _ = tx.send(e);
            };

            if k.escape && !prev.escape {
                send(HotkeyEvent::Escape);
            }
            if k.mouse_down && !prev.mouse_down {
                let (x, y) = macos::cursor();
                send(HotkeyEvent::MouseDown(x, y));
            }
            if macos::holding_keys() {
                // keys the assistant is holding down aren't the person's shortcuts
                prev = k;
                continue;
            }

            // push to talk
            if !talking && !dictating && matches(cfg.talk, &k) {
                talking = true;
                send(HotkeyEvent::TalkDown);
            } else if talking && !still_held(cfg.talk, &k) {
                talking = false;
                send(HotkeyEvent::TalkUp);
            }

            // dictation (hold, or lock hands-free with Space)
            if !dictating && !talking && matches(cfg.dictate, &k) {
                dictating = true;
                locked = false;
                send(HotkeyEvent::DictateDown);
            } else if dictating && !locked {
                if !cfg.dictate.uses_space() && k.space && !prev.space && still_held(cfg.dictate, &k) {
                    locked = true;
                    send(HotkeyEvent::DictateLock);
                } else if !still_held(cfg.dictate, &k) {
                    dictating = false;
                    send(HotkeyEvent::DictateUp);
                }
            } else if dictating && locked {
                // pressing the shortcut again ends hands-free dictation
                if matches(cfg.dictate, &k) && !still_held(cfg.dictate, &prev) {
                    dictating = false;
                    locked = false;
                    send(HotkeyEvent::DictateUp);
                }
            }

            // double-tap Control (alone)
            let t = epoch.elapsed().as_secs_f64();
            let ctrl_alone = k.control && !k.option && !k.shift && !k.command && !k.function;
            if k.control && !prev.control {
                taps.press(t);
                if !ctrl_alone {
                    taps.spoil();
                }
            }
            if k.control && (!ctrl_alone || k.other_key) {
                taps.spoil();
            }
            if !k.control && prev.control && taps.release(t) {
                send(HotkeyEvent::DoubleTapControl);
            }
            prev = k;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_quick_taps_make_a_double_tap() {
        let mut d = TapDetector::default();
        d.press(0.0);
        assert!(!d.release(0.1));
        d.press(0.3);
        assert!(d.release(0.4));
    }

    #[test]
    fn a_long_hold_is_not_a_tap() {
        let mut d = TapDetector::default();
        d.press(0.0);
        assert!(!d.release(0.45));
        d.press(0.6);
        assert!(!d.release(0.7));
    }

    #[test]
    fn taps_too_far_apart_do_not_chain() {
        let mut d = TapDetector::default();
        d.press(0.0);
        d.release(0.1);
        d.press(0.65);
        assert!(!d.release(0.7));
        d.press(0.9);
        assert!(d.release(1.0));
    }

    #[test]
    fn a_third_tap_is_swallowed() {
        let mut d = TapDetector::default();
        for (i, want) in [false, true, false].into_iter().enumerate() {
            let t = i as f64 * 0.3;
            d.press(t);
            assert_eq!(d.release(t + 0.1), want);
        }
    }

    #[test]
    fn spoiled_press_is_not_a_tap() {
        let mut d = TapDetector::default();
        d.press(0.0);
        d.release(0.1);
        d.press(0.2);
        d.spoil();
        assert!(!d.release(0.3));
    }
}
