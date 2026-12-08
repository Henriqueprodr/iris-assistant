//! Computer control: the actions the assistant can take on the Mac (mouse, keyboard, apps and
//! windows, on-screen elements, scripts, terminal, files, clipboard) described as tools for the
//! AI, and carried out here. Every action belongs to a `Capability` the person can switch off in
//! Settings, and risky ones can be set to ask first. The core decides whether each action may go
//! ahead (`ControlReq::Begin`); the actions themselves run in the MCP server process (mcp.rs) for
//! the Claude subscription, or in the app for API keys (agent.rs).

use crate::input::{self, Button, Key};
use crate::macos::{self, Rect};
use crate::paths;
use crate::screen::Shot;
use crate::settings::{Capability, Settings};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// Asks the core about an action, wherever it runs.
pub enum ControlReq {
    /// About to act: may it go ahead? `at` is where on screen (global points).
    Begin { tool: String, desc: String, caption: String, risky: bool, at: Option<(f32, f32)>, reply: Sender<Gate> },
    /// The action finished.
    End,
    /// About to take a screenshot: hide the companion for a moment.
    Hide { reply: Sender<()> },
    /// A look-up that needs no permission (searching or reading files) is happening: show it.
    Note { desc: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "gate", content = "reason", rename_all = "snake_case")]
pub enum Gate {
    Go,
    Stop(String),
}

/// What the AI was shown: each screenshot's place on screen and its size, so the actions
/// can turn its pixel coordinates back into screen points (shared with the MCP server).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShotGeom {
    pub index: usize,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub width: u32,
    pub height: u32,
}

impl ShotGeom {
    pub fn of(s: &Shot) -> Self {
        Self { index: s.index, x: s.display.x, y: s.display.y, w: s.display.w, h: s.display.h, width: s.width, height: s.height }
    }
    fn display(&self) -> Rect {
        Rect { x: self.x, y: self.y, w: self.w, h: self.h }
    }
    pub fn to_screen(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.w / self.width.max(1) as f32, self.y + y * self.h / self.height.max(1) as f32)
    }
    fn shot(&self) -> Shot {
        Shot { index: self.index, display: self.display(), width: self.width, height: self.height, jpeg_base64: String::new(), has_cursor: false, cursor_px: None, caption: None }
    }
}

fn geom_path() -> PathBuf {
    paths::data_dir().join("control-shots.json")
}

/// Remember the screenshots the AI is looking at (full-screen ones only).
pub fn save_geometry(shots: &[Shot]) {
    let g: Vec<ShotGeom> = shots.iter().filter(|s| s.caption.is_none()).map(ShotGeom::of).collect();
    if !g.is_empty() {
        let _ = std::fs::create_dir_all(paths::data_dir());
        let _ = std::fs::write(geom_path(), serde_json::to_string(&g).unwrap_or_default());
    }
}

pub fn load_geometry() -> Vec<ShotGeom> {
    std::fs::read_to_string(geom_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| {
        macos::displays()
            .iter()
            .enumerate()
            .map(|(i, d)| ShotGeom { index: i, x: d.x, y: d.y, w: d.w, h: d.h, width: d.w as u32, height: d.h as u32 })
            .collect()
    })
}

/// Longest tool output handed back to the AI.
pub const MAX_OUTPUT: usize = 16_000;

pub struct ToolDef {
    pub name: &'static str,
    /// None = always available while computer control is on.
    pub capability: Option<Capability>,
    /// Asks first when approval is "Ask for risky actions".
    pub risky: bool,
    /// Take a fresh screenshot after this action so the AI sees its effect.
    pub looks: bool,
    pub description: &'static str,
    pub schema: Value,
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": props, "required": required})
}

fn xy() -> Value {
    json!({
        "x": {"type": "number", "description": "X in the screenshot's pixels"},
        "y": {"type": "number", "description": "Y in the screenshot's pixels"},
        "screen": {"type": "integer", "description": "Which screenshot the coordinates are on: 1 for Screen 1, 2 for Screen 2… Default 1."}
    })
}

fn merge(mut a: Value, b: Value) -> Value {
    if let (Some(a), Some(b)) = (a.as_object_mut(), b.as_object()) {
        for (k, v) in b {
            a.insert(k.clone(), v.clone());
        }
    }
    a
}

const MODS: &str = "Modifier keys held during the action: any of cmd, shift, option, control, fn (rcmd, rshift, roption, rctrl for the right-hand ones).";

const KEYS_HELP: &str = "Press any key or shortcut on the keyboard. Join modifiers with +: \"cmd+t\", \"cmd+shift+4\", \"ctrl+option+right\", \"rcmd+a\". Every key works: \
letters, digits and any symbol by its character (\"A\" and \"!\" add shift themselves); return, tab, space, delete, forward_delete, escape, \
up/down/left/right, home, end, page_up, page_down, help; f1 to f20; keypad num0-num9, num., num+, num-, num*, num/, num=, num_enter, clear; \
modifiers on their own (cmd, shift, option, ctrl, fn and rcmd, rshift, roption, rctrl), caps_lock; \
media and system keys: volume_up, volume_down, mute, brightness_up, brightness_down, play_pause, next_track, previous_track, fast_forward, rewind, \
eject, keyboard_light_up, keyboard_light_down, keyboard_light_toggle, power, mission_control, launchpad, spotlight, dictation, do_not_disturb; \
ISO section, JIS yen, ro, keypad_comma, eisu, kana; mouse buttons mouse_left, mouse_right, mouse_middle (pressed where the pointer is). Use `sequence` for several in a row and `hold_seconds` to keep a key down.";

pub fn all_tools() -> Vec<ToolDef> {
    use Capability::*;
    let mut tools = vec![
        ToolDef {
            name: "screenshot",
            capability: None,
            risky: false,
            looks: true,
            description: "Look at every screen again. Use it to check the result of what you did.",
            schema: obj(json!({}), &[]),
        },
        ToolDef {
            name: "wait",
            capability: None,
            risky: false,
            looks: true,
            description: "Wait for something to load or finish, then look again.",
            schema: obj(json!({"seconds": {"type": "number", "description": "0.2 to 30"}}), &["seconds"]),
        },
        ToolDef {
            name: "click",
            capability: Some(MouseKeyboard),
            risky: false,
            looks: true,
            description: "Click at a point on a screenshot. Aim at the centre of the thing to click. Leave out x and y to click where the pointer already is without moving it (e.g. when an app has captured the pointer and shows a crosshair).",
            schema: obj(
                merge(
                    xy(),
                    json!({
                        "button": {"type": "string", "enum": ["left", "right", "middle"]},
                        "count": {"type": "integer", "description": "1 single, 2 double, 3 triple click"},
                        "modifiers": {"type": "array", "items": {"type": "string"}, "description": MODS},
                        "label": {"type": "string", "description": "2-4 words naming what you click, shown to the person"}
                    }),
                ),
                &[],
            ),
        },
        ToolDef {
            name: "look",
            capability: Some(MouseKeyboard),
            risky: false,
            looks: true,
            description: "Move the mouse by an amount instead of to a point: turns the view in apps that capture the pointer (first-person games, 3D views), where move_mouse does nothing. dx > 0 turns right, dy > 0 looks down. While a mouse button is held (hold_keys mouse_left) it drags with it. In Minecraft about 600 turns 90 degrees at default sensitivity; check the screenshot and adjust.",
            schema: obj(
                json!({"dx": {"type": "integer", "description": "Horizontal mouse units"},
                    "dy": {"type": "integer", "description": "Vertical mouse units"},
                    "seconds": {"type": "number", "description": "How long the movement takes (default 0.25)"}}),
                &[],
            ),
        },
        ToolDef {
            name: "move_mouse",
            capability: Some(MouseKeyboard),
            risky: false,
            looks: true,
            description: "Move the pointer, for example to hover and reveal a menu or tooltip.",
            schema: obj(xy(), &["x", "y"]),
        },
        ToolDef {
            name: "drag",
            capability: Some(MouseKeyboard),
            risky: false,
            looks: true,
            description: "Press at one point, drag to another and release (move files, select text, resize, sliders).",
            schema: obj(
                json!({
                    "from_x": {"type": "number"}, "from_y": {"type": "number"},
                    "to_x": {"type": "number"}, "to_y": {"type": "number"},
                    "screen": {"type": "integer", "description": "Screenshot both points are on (default 1)"},
                    "modifiers": {"type": "array", "items": {"type": "string"}, "description": MODS}
                }),
                &["from_x", "from_y", "to_x", "to_y"],
            ),
        },
        ToolDef {
            name: "scroll",
            capability: Some(MouseKeyboard),
            risky: false,
            looks: true,
            description: "Scroll the thing under a point. dy > 0 scrolls down, dx > 0 scrolls right, in lines (about 3-15 per step).",
            schema: obj(merge(xy(), json!({"dx": {"type": "integer"}, "dy": {"type": "integer"}})), &["dy"]),
        },
        ToolDef {
            name: "type_text",
            capability: Some(MouseKeyboard),
            risky: false,
            looks: true,
            description: "Type text into whatever has keyboard focus (click the field first). Use \\n for new lines.",
            schema: obj(
                json!({"text": {"type": "string"},
                    "mode": {"type": "string", "enum": ["text", "keys"], "description": "text (default) inserts the characters; keys types them as real key presses, one key at a time"}}),
                &["text"],
            ),
        },
        ToolDef {
            name: "press_keys",
            capability: Some(MouseKeyboard),
            risky: false,
            looks: true,
            description: KEYS_HELP,
            schema: obj(
                json!({"keys": {"type": "string", "description": "One key or shortcut, e.g. \"return\", \"cmd+shift+4\", \"rcmd\", \"num5\", \"volume_up\""},
                    "sequence": {"type": "array", "items": {"type": "string"}, "description": "Several keys or shortcuts pressed one after another (after `keys`, if given)"},
                    "times": {"type": "integer", "description": "How many times to press it all (default 1)"},
                    "hold_seconds": {"type": "number", "description": "Keep each key down this long before letting go (default: a normal tap)"},
                    "delay_ms": {"type": "integer", "description": "Pause between presses (default 30)"}}),
                &[],
            ),
        },
        ToolDef {
            name: "hold_keys",
            capability: Some(MouseKeyboard),
            risky: false,
            looks: true,
            description: "Press keys or mouse buttons down and keep them down while you take other actions (look, click, drag, scroll, press_keys, wait…) and after you answer, until release_keys. Any key, shortcut or mouse button press_keys knows can be held, for as long as needed. Several can be down at once.",
            schema: obj(
                json!({"keys": {"type": "array", "items": {"type": "string"}, "description": "Keys or shortcuts to hold, e.g. [\"shift\"], [\"w\"], [\"cmd+option\"], [\"w\", \"space\"]"}}),
                &["keys"],
            ),
        },
        ToolDef {
            name: "release_keys",
            capability: Some(MouseKeyboard),
            risky: false,
            looks: true,
            description: "Let go of keys held with hold_keys. Leave out keys to let go of all of them.",
            schema: obj(json!({"keys": {"type": "array", "items": {"type": "string"}}}), &[]),
        },
        ToolDef {
            name: "list_apps_windows",
            capability: Some(AppsWindows),
            risky: false,
            looks: false,
            description: "List the open apps and their windows (titles, positions and sizes in screen points), which app is in front, and the screens' layout.",
            schema: obj(json!({}), &[]),
        },
        ToolDef {
            name: "open",
            capability: Some(AppsWindows),
            risky: false,
            looks: true,
            description: "Open an app by name, a website URL, or a file/folder path. Give `with_app` to open the target in a specific app.",
            schema: obj(json!({"target": {"type": "string"}, "with_app": {"type": "string"}}), &["target"]),
        },
        ToolDef {
            name: "focus_app",
            capability: Some(AppsWindows),
            risky: false,
            looks: true,
            description: "Bring an app to the front (switch to it).",
            schema: obj(json!({"app": {"type": "string"}}), &["app"]),
        },
        ToolDef {
            name: "focus_window",
            capability: Some(AppsWindows),
            risky: false,
            looks: true,
            description: "Switch to a specific window of an app whose title contains the given text (un-minimises it).",
            schema: obj(json!({"app": {"type": "string"}, "title": {"type": "string"}}), &["app", "title"]),
        },
        ToolDef {
            name: "set_window_frame",
            capability: Some(AppsWindows),
            risky: false,
            looks: true,
            description: "Move and/or resize a window, in screen points (as list_apps_windows reports). Omit title for the app's front window.",
            schema: obj(
                json!({"app": {"type": "string"}, "title": {"type": "string"},
                    "x": {"type": "number"}, "y": {"type": "number"}, "width": {"type": "number"}, "height": {"type": "number"}}),
                &["app"],
            ),
        },
        ToolDef {
            name: "minimize_window",
            capability: Some(AppsWindows),
            risky: false,
            looks: true,
            description: "Minimise a window to the Dock. Omit title for the app's front window.",
            schema: obj(json!({"app": {"type": "string"}, "title": {"type": "string"}}), &["app"]),
        },
        ToolDef {
            name: "quit_app",
            capability: Some(AppsWindows),
            risky: true,
            looks: true,
            description: "Quit an app (it may ask to save).",
            schema: obj(json!({"app": {"type": "string"}}), &["app"]),
        },
        ToolDef {
            name: "read_ui",
            capability: Some(ReadUi),
            risky: false,
            looks: false,
            description: "Read the full text and controls of the windows on screen (or every window of one app) through Accessibility. Things in view carry @screenN x,y wxh: their box on that screenshot (centre = x+w/2, y+h/2).",
            schema: obj(json!({"app": {"type": "string"}}), &[]),
        },
        ToolDef {
            name: "press_element",
            capability: Some(ReadUi),
            risky: false,
            looks: true,
            description: "Press a button, checkbox, menu item or other element by its name in an app's front window, without needing coordinates.",
            schema: obj(
                json!({"name": {"type": "string", "description": "Text of the element's title or description"},
                    "role": {"type": "string", "description": "Optional, e.g. AXButton, AXCheckBox, AXMenuItem"},
                    "app": {"type": "string", "description": "Defaults to the frontmost app"}}),
                &["name"],
            ),
        },
        ToolDef {
            name: "run_applescript",
            capability: Some(AppleScript),
            risky: true,
            looks: true,
            description: "Run AppleScript (or JavaScript for Automation with language \"javascript\") to control apps directly. Returns the result.",
            schema: obj(json!({"script": {"type": "string"}, "language": {"type": "string", "enum": ["applescript", "javascript"]}}), &["script"]),
        },
        ToolDef {
            name: "run_shell",
            capability: Some(Shell),
            risky: true,
            looks: false,
            description: "Run a zsh command as the person and get its output (stdout and stderr).",
            schema: obj(
                json!({"command": {"type": "string"}, "timeout_secs": {"type": "integer", "description": "Default 60, at most 600"}}),
                &["command"],
            ),
        },
        ToolDef {
            name: "find_files",
            capability: Some(Files),
            risky: false,
            looks: false,
            description: "Instant search of the person's Mac (Spotlight): file and folder names AND the text inside documents, PDFs, notes, emails and \
more, ranked, each with its folder, dates and a snippet of the matching text. Use it the moment they mention any file, document, form, booking, \
receipt, email, photo or folder, however vaguely, instead of guessing paths or listing folders. Pass 3-6 different phrasings in one call: \
synonyms, likely file names, and the details they gave (places, people, dates in several formats). Every word of a query must match; \
files found by more queries rank higher. Then check the snippets against what they said and read_file the best candidates.",
            schema: obj(
                json!({
                    "queries": {"type": "array", "items": {"type": "string"}, "description": "Several short searches, e.g. [\"itinerary Belfast\", \"flight confirmation\", \"travel dates December 19\", \"boarding pass\"]"},
                    "kind": {"type": "string", "enum": ["any", "document", "pdf", "image", "folder", "email", "presentation", "spreadsheet", "audio", "video", "app"], "description": "Only this kind of item (default any)"},
                    "folder": {"type": "string", "description": "Only inside this folder (a path, ~/…, or \"iCloud Drive/…\")"},
                    "days": {"type": "integer", "description": "Only things changed in the last N days"},
                    "limit": {"type": "integer", "description": "How many results (default 15, at most 40)"}
                }),
                &["queries"],
            ),
        },
        ToolDef {
            name: "read_file",
            capability: Some(Files),
            risky: false,
            looks: false,
            description: "Read a file's text: plain text, PDFs (scanned ones through OCR), Word, RTF, HTML pages, emails and pictures of text. ~ means the home folder.",
            schema: obj(
                json!({"path": {"type": "string"},
                    "pages": {"type": "integer", "description": "Most PDF pages to read (default 30)"},
                    "max_chars": {"type": "integer", "description": "Longest text to return (default 16000)"}}),
                &["path"],
            ),
        },
        ToolDef {
            name: "list_dir",
            capability: Some(Files),
            risky: false,
            looks: false,
            description: "List a folder's contents (names, sizes, dates).",
            schema: obj(json!({"path": {"type": "string"}}), &["path"]),
        },
        ToolDef {
            name: "write_file",
            capability: Some(Files),
            risky: true,
            looks: false,
            description: "Create or overwrite a text file (append: true adds to the end). Creates missing folders.",
            schema: obj(json!({"path": {"type": "string"}, "content": {"type": "string"}, "append": {"type": "boolean"}}), &["path", "content"]),
        },
        ToolDef {
            name: "clipboard_get",
            capability: Some(Clipboard),
            risky: false,
            looks: false,
            description: "Read the text on the clipboard.",
            schema: obj(json!({}), &[]),
        },
        ToolDef {
            name: "clipboard_set",
            capability: Some(Clipboard),
            risky: false,
            looks: false,
            description: "Put text on the clipboard.",
            schema: obj(json!({"text": {"type": "string"}}), &["text"]),
        },
        ToolDef {
            name: "ocr",
            capability: Some(Ocr),
            risky: false,
            looks: false,
            description: "Read text in a picture with on-device OCR (Apple Vision): part or all of a screen, or an image or PDF file (scanned pages too). \
Use it for small, blurry or dense text on screen, text inside images, videos or canvases, and documents you can't read otherwise. \
Lines come with their box (x,y wxh): in the screenshot's pixels when reading a screen, in the image's pixels for a file.",
            schema: obj(
                json!({
                    "path": {"type": "string", "description": "An image (png, jpg, heic, tiff, gif…) or PDF file; ~ means the home folder. Leave it out to read a screen."},
                    "screen": {"type": "integer", "description": "Which screenshot to read when there's no path: 1 for Screen 1… Default 1."},
                    "x": {"type": "number", "description": "Optional area on that screenshot, in its pixels (x, y, w, h together). Default: the whole screen."},
                    "y": {"type": "number"},
                    "w": {"type": "number"},
                    "h": {"type": "number"},
                    "pages": {"type": "integer", "description": "Most PDF pages to read (default 30)."}
                }),
                &[],
            ),
        },
        ToolDef {
            name: "memory_search",
            capability: None,
            risky: false,
            looks: false,
            description: "Search what you remember about the user (your memory notes) for a topic. Returns the best-matching notes in full.",
            schema: obj(json!({"query": {"type": "string", "description": "What to look for"}}), &["query"]),
        },
        ToolDef {
            name: "memory_read",
            capability: None,
            risky: false,
            looks: false,
            description: "Read one memory note in full by its name.",
            schema: obj(json!({"name": {"type": "string"}}), &["name"]),
        },
        ToolDef {
            name: "memory_save",
            capability: None,
            risky: false,
            looks: false,
            description: "Remember something about the user for future chats, or update a note (same name replaces it). \
Use it when they ask you to remember something or tell you a lasting fact or preference. Never store passwords or keys.",
            schema: obj(
                json!({
                    "name": {"type": "string", "description": "Short kebab-case name, e.g. favourite-editor"},
                    "description": {"type": "string", "description": "One line: what this note is about"},
                    "type": {"type": "string", "enum": crate::memory::KINDS},
                    "body": {"type": "string", "description": "The note itself, a few short lines"},
                    "scope": {"type": "string", "enum": ["global", "project"], "description": "project = only for this project (default global)"}
                }),
                &["name", "description", "body"],
            ),
        },
        ToolDef {
            name: "memory_forget",
            capability: None,
            risky: false,
            looks: false,
            description: "Forget a memory note (when the user asks, or it turned out wrong).",
            schema: obj(json!({"name": {"type": "string"}}), &["name"]),
        },
        ToolDef {
            name: "load_skill",
            capability: None,
            risky: false,
            looks: false,
            description: "Load one of the user's skills (their own instructions for a kind of task) by name, then follow it.",
            schema: obj(json!({"name": {"type": "string"}}), &["name"]),
        },
        ToolDef {
            name: "api_get",
            capability: None,
            risky: false,
            looks: false,
            description: "GET request to one of this project's APIs (keys are added for you). Encoded inventories in the answer are decoded into items. \
Big answers are cut: pass pick to take just the part you need.",
            schema: obj(
                json!({
                    "api": {"type": "string", "description": "The API's name in the project"},
                    "path": {"type": "string", "description": "Path after the base URL, e.g. skyblock/profile"},
                    "query": {"type": "object", "description": "Query parameters, e.g. {\"profile\": \"…\"}"},
                    "pick": {"type": "string", "description": "Part of the answer to keep: dot path with [selected], [0] and *, e.g. profile.members.<uuid>.inventory.inv_contents"},
                    "max_chars": {"type": "integer", "description": "Longest answer to return (default 16000, at most 60000)"}
                }),
                &["path"],
            ),
        },
    ];
    for t in &mut tools {
        if !is_app_tool(t.name) && !is_lookup(t.name) {
            if let Some(props) = t.schema.get_mut("properties").and_then(|p| p.as_object_mut()) {
                props.insert(
                    "say".into(),
                    json!({
                        "type": "string",
                        "description": "A few plain words telling the person what this step does, e.g. 'Finding your flight email'"
                    }),
                );
            }
        }
    }
    tools
}

/// What a run may reach besides the person's Settings: whether it may act on the Mac (Full
/// Access), and the chat's memory, project and skills. The app writes it to a file per run and
/// the MCP server reads it back (mcp.rs).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RunCtx {
    pub run: String,
    /// Full Access: the computer-control tools are offered.
    pub control: bool,
    pub memory: bool,
    pub project: Option<String>,
    /// There are skills to load.
    pub skills: bool,
    /// The project has APIs.
    pub apis: bool,
}

impl RunCtx {
    /// A file where tools note what they used this run (skills loaded), read back after the turn.
    pub fn used_file(&self) -> Option<PathBuf> {
        (!self.run.is_empty()).then(|| paths::data_dir().join("runs").join(format!("{}.used", self.run)))
    }
}

/// Tools that work inside Iris's own data or only look (OCR, memory, skills,
/// project APIs): no approval, no step count, no animation, no Accessibility needed.
pub fn is_app_tool(name: &str) -> bool {
    matches!(name, "ocr" | "load_skill" | "api_get") || name.starts_with("memory_")
}

/// Read-only look-ups in the person's files: offered in every chat (Assist too) while Files is
/// switched on, with no approval and no step count. They show up in the chat as they happen.
pub fn is_lookup(name: &str) -> bool {
    matches!(name, "find_files" | "read_file" | "list_dir")
}

/// Tools that only read and don't touch the screen, so several can run at once.
pub fn runs_in_parallel(name: &str) -> bool {
    is_lookup(name) || is_app_tool(name)
}

fn available(t: &ToolDef, s: &Settings, ctx: &RunCtx) -> bool {
    match t.name {
        "ocr" => s.cap_ocr,
        "load_skill" => ctx.skills,
        "api_get" => ctx.apis,
        n if n.starts_with("memory_") => ctx.memory,
        n if is_lookup(n) => s.cap_files,
        _ => ctx.control && t.capability.map_or(s.computer_control, |c| s.allows(c)),
    }
}

/// The tools a run may use: what the person allows, within what this chat reaches.
pub fn enabled_tools(s: &Settings, ctx: &RunCtx) -> Vec<ToolDef> {
    all_tools().into_iter().filter(|t| available(t, s, ctx)).collect()
}

/// True when Full Access can operate the Mac with what Settings allow.
pub fn controls_mac(s: &Settings) -> bool {
    let full = RunCtx { control: true, ..Default::default() };
    all_tools().iter().any(|t| !is_app_tool(t.name) && !is_lookup(t.name) && available(t, s, &full))
}

/// Where actions get permission: the core directly (in the app) or over the socket (MCP server).
pub trait Gatekeeper {
    fn begin(&self, tool: &str, desc: &str, caption: &str, risky: bool, at: Option<(f32, f32)>) -> Gate;
    fn end(&self);
    fn hide(&self);
    /// A look-up is happening (no permission needed); the chat shows it as a step.
    fn note(&self, _desc: &str) {}
}

/// For unattended work (background jobs): look-ups go ahead, actions on the Mac never do.
pub struct NoActions;

impl Gatekeeper for NoActions {
    fn begin(&self, _tool: &str, _desc: &str, _caption: &str, _risky: bool, _at: Option<(f32, f32)>) -> Gate {
        Gate::Stop("Background jobs can't use the computer.".into())
    }
    fn end(&self) {}
    fn hide(&self) {}
}

/// The result of one tool call, with fresh screenshots when the action changes the screen.
pub struct ToolRun {
    pub text: String,
    pub error: bool,
    pub shots: Vec<Shot>,
}

/// Ask, act, and look again. Blocking; call from a worker thread.
pub fn run_tool(gk: &dyn Gatekeeper, s: &Settings, ctx: &RunCtx, name: &str, input: &Value) -> ToolRun {
    let fail = |t: String| ToolRun { text: t, error: true, shots: Vec::new() };
    let tools = enabled_tools(s, ctx);
    let Some(def) = tools.iter().find(|t| t.name == name) else {
        return fail(if ctx.control || is_app_tool(name) || is_lookup(name) {
            format!("{name} isn't allowed right now: the person switched it off in Settings.")
        } else {
            format!("{name} isn't available: this chat is in Assist mode, so guide the user instead of acting. They can switch the chat to Full Access.")
        });
    };
    if is_app_tool(name) && name != "ocr" {
        let r = crate::library::run_tool(ctx, name, input);
        return ToolRun { error: r.is_err(), text: r.unwrap_or_else(|e| e), shots: Vec::new() };
    }
    if is_lookup(name) {
        gk.note(&describe(name, input));
        let out = execute(name, input, &[]);
        return ToolRun { text: out.text, error: out.error, shots: Vec::new() };
    }
    let geom = load_geometry();
    if is_app_tool(name) {
        if text(input, "path").is_empty() {
            // keep the companion out of the picture
            gk.hide();
            std::thread::sleep(Duration::from_millis(60));
        }
        let out = execute(name, input, &geom);
        return ToolRun { text: out.text, error: out.error, shots: Vec::new() };
    }
    let at = target_point(name, input, &geom);
    if let Gate::Stop(reason) = gk.begin(name, &describe(name, input), &caption(name, input), def.risky, at) {
        return fail(reason);
    }
    if s.show_actions && at.is_some() {
        // let the companion cursor get there first, so the person can follow along
        std::thread::sleep(Duration::from_millis(250));
    }
    let out = execute(name, input, &geom);
    gk.end();
    let mut shots = Vec::new();
    if def.looks {
        // a moment for the app to react, then look
        std::thread::sleep(Duration::from_millis(250));
        gk.hide();
        std::thread::sleep(Duration::from_millis(60));
        match crate::screen::capture_all() {
            Ok(v) => {
                save_geometry(&v);
                shots = v;
            }
            Err(e) => eprintln!("{e}"),
        }
    }
    ToolRun { text: out.text, error: out.error, shots }
}

/// What an action did.
#[derive(Default)]
pub struct Outcome {
    pub text: String,
    pub error: bool,
}

impl Outcome {
    fn ok(t: impl Into<String>) -> Self {
        Self { text: truncate(&t.into()), error: false }
    }
    fn err(t: impl Into<String>) -> Self {
        Self { text: truncate(&t.into()), error: true }
    }
}

fn truncate(s: &str) -> String {
    if s.len() <= MAX_OUTPUT {
        return s.to_string();
    }
    let mut end = MAX_OUTPUT;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n…[{} more bytes cut]", &s[..end], s.len() - end)
}

fn num(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("")
}

/// Which screenshot `screen` (1-based) refers to.
fn shot_for<'a>(v: &Value, shots: &'a [ShotGeom]) -> Option<&'a ShotGeom> {
    let n = v.get("screen").and_then(|x| x.as_u64()).unwrap_or(1).max(1) as usize;
    shots.iter().find(|s| s.index == n - 1).or(shots.first())
}

/// Screenshot pixels → global points.
fn global(v: &Value, shots: &[ShotGeom], kx: &str, ky: &str) -> Result<(f32, f32), String> {
    let (x, y) = (num(v, kx).ok_or(format!("missing {kx}"))? as f32, num(v, ky).ok_or(format!("missing {ky}"))? as f32);
    match shot_for(v, shots) {
        Some(s) => Ok(s.to_screen(x, y)),
        None => Ok((x, y)),
    }
}

/// Where on screen an action will happen, so the companion cursor can fly there first.
pub fn target_point(name: &str, input: &Value, shots: &[ShotGeom]) -> Option<(f32, f32)> {
    match name {
        "click" | "move_mouse" => global(input, shots, "x", "y").ok(),
        "drag" => global(input, shots, "from_x", "from_y").ok(),
        "scroll" if input.get("x").is_some() => global(input, shots, "x", "y").ok(),
        _ => None,
    }
}

fn clip_text(s: &str, n: usize) -> String {
    let one = s.replace(['\r', '\n'], " ");
    let one = one.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() > n {
        format!("{}…", one.chars().take(n).collect::<String>())
    } else {
        one
    }
}

/// A plain-English caption for subtitles and the cursor label. Uses the model's `say` field when
/// given, otherwise a clean fallback that never exposes raw commands, scripts, or typed text.
pub fn caption(name: &str, input: &Value) -> String {
    let say = text(input, "say").trim();
    if !say.is_empty() {
        return clip_text(say, 80);
    }
    match name {
        "screenshot" => "Looking at the screen".into(),
        "wait" => "Waiting".into(),
        "click" => describe("click", input),
        "move_mouse" => "Moving the pointer".into(),
        "look" => "Turning the view".into(),
        "drag" => "Dragging".into(),
        "scroll" => "Scrolling".into(),
        "type_text" => "Typing".into(),
        "press_keys" => "Pressing keys".into(),
        "hold_keys" => "Holding keys".into(),
        "release_keys" => "Letting go of the keys".into(),
        "list_apps_windows" => "Checking open windows".into(),
        "open" => {
            let t = text(input, "target").trim();
            if t.is_empty() || t.starts_with("http://") || t.starts_with("https://") {
                "Opening a link".into()
            } else {
                format!("Opening {}", clip_text(&file_name(t), 40))
            }
        }
        "focus_app" | "focus_window" => {
            let app = text(input, "app").trim();
            if app.is_empty() { "Switching windows".into() } else { format!("Switching to {}", clip_text(app, 40)) }
        }
        "set_window_frame" => {
            let app = text(input, "app").trim();
            if app.is_empty() { "Arranging a window".into() } else { format!("Arranging {}", clip_text(app, 40)) }
        }
        "minimize_window" => {
            let app = text(input, "app").trim();
            if app.is_empty() { "Minimising a window".into() } else { format!("Minimising {}", clip_text(app, 40)) }
        }
        "quit_app" => {
            let app = text(input, "app").trim();
            if app.is_empty() { "Quitting an app".into() } else { format!("Quitting {}", clip_text(app, 40)) }
        }
        "read_ui" => "Reading the window".into(),
        "press_element" => {
            let el = text(input, "name").trim();
            if el.is_empty() { "Pressing a control".into() } else { format!("Pressing {}", clip_text(el, 40)) }
        }
        "run_applescript" => "Running a script".into(),
        "run_shell" => "Running a command".into(),
        "find_files" => "Searching your Mac".into(),
        "read_file" => {
            let f = file_name(text(input, "path"));
            if f.is_empty() { "Reading a file".into() } else { format!("Reading {}", clip_text(&f, 40)) }
        }
        "list_dir" => {
            let f = file_name(text(input, "path"));
            if f.is_empty() { "Checking a folder".into() } else { format!("Looking in {}", clip_text(&f, 40)) }
        }
        "write_file" => {
            let f = file_name(text(input, "path"));
            if f.is_empty() { "Saving a file".into() } else { format!("Saving {}", clip_text(&f, 40)) }
        }
        "clipboard_get" => "Reading the clipboard".into(),
        "clipboard_set" => "Copying to the clipboard".into(),
        "ocr" => "Reading text on screen".into(),
        _ => "Working".into(),
    }
}

/// A short, human description of an action, for approval cards and chat step lists.
pub fn describe(name: &str, input: &Value) -> String {
    let clip = |s: &str, n: usize| -> String {
        let one = s.replace('\n', " ⏎ ");
        if one.chars().count() > n {
            format!("{}…", one.chars().take(n).collect::<String>())
        } else {
            one
        }
    };
    match name {
        "screenshot" => "Looking at the screen".into(),
        "wait" => format!("Waiting {}s", num(input, "seconds").unwrap_or(1.0)),
        "click" => {
            let l = text(input, "label");
            let what = if l.is_empty() { "here".to_string() } else { l.to_string() };
            match input.get("count").and_then(|c| c.as_u64()).unwrap_or(1) {
                2 => format!("Double-clicking {what}"),
                3 => format!("Triple-clicking {what}"),
                _ if text(input, "button") == "right" => format!("Right-clicking {what}"),
                _ => format!("Clicking {what}"),
            }
        }
        "move_mouse" => "Moving the pointer".into(),
        "look" => "Turning the view".into(),
        "drag" => "Dragging".into(),
        "scroll" => "Scrolling".into(),
        "type_text" => format!("Typing \"{}\"", clip(text(input, "text"), 40)),
        "press_keys" => format!("Pressing {}", key_list(input).join(", ")),
        "hold_keys" => format!("Holding {}", key_list(input).join(", ")),
        "release_keys" => match key_list(input) {
            k if k.is_empty() => "Letting go of the keys".into(),
            k => format!("Letting go of {}", k.join(", ")),
        },
        "list_apps_windows" => "Checking open windows".into(),
        "open" => format!("Opening {}", clip(text(input, "target"), 50)),
        "focus_app" => format!("Switching to {}", text(input, "app")),
        "focus_window" => format!("Switching to {} — {}", text(input, "app"), clip(text(input, "title"), 40)),
        "set_window_frame" => format!("Arranging {}", text(input, "app")),
        "minimize_window" => format!("Minimising {}", text(input, "app")),
        "quit_app" => format!("Quit {}", text(input, "app")),
        "read_ui" => "Reading the window".into(),
        "press_element" => format!("Pressing {}", text(input, "name")),
        "run_applescript" => format!("Run script: {}", clip(text(input, "script"), 160)),
        "run_shell" => format!("Run command: {}", clip(text(input, "command"), 160)),
        "find_files" => format!("Searched your Mac: {}", clip(&string_list(input, "queries").join(", "), 90)),
        "read_file" => format!("Read {}", file_name(text(input, "path"))),
        "list_dir" => format!("Looked in {}", file_name(text(input, "path"))),
        "write_file" => format!("Write {} ({} characters)", text(input, "path"), text(input, "content").chars().count()),
        "clipboard_get" => "Reading the clipboard".into(),
        "clipboard_set" => "Copying to the clipboard".into(),
        "ocr" => "Reading the text".into(),
        other => other.to_string(),
    }
}

/// Carry out one action. Blocking; call from a worker thread.
pub fn execute(name: &str, input: &Value, shots: &[ShotGeom]) -> Outcome {
    match run(name, input, shots) {
        // read_file cuts its own text to the max_chars asked for
        Ok(t) if name == "read_file" => Outcome { text: t, error: false },
        Ok(t) => Outcome::ok(t),
        Err(e) => Outcome::err(e),
    }
}

fn run(name: &str, v: &Value, shots: &[ShotGeom]) -> Result<String, String> {
    match name {
        "screenshot" => Ok("Here are the screens now.".into()),
        "ocr" => ocr(v, shots),
        "wait" => {
            let s = num(v, "seconds").unwrap_or(1.0).clamp(0.2, 30.0);
            std::thread::sleep(Duration::from_secs_f64(s));
            Ok(format!("Waited {s}s."))
        }
        "click" => {
            let button = match text(v, "button") {
                "right" => Button::Right,
                "middle" => Button::Middle,
                _ => Button::Left,
            };
            let count = v.get("count").and_then(|c| c.as_u64()).unwrap_or(1) as u32;
            let flags = modifiers(v)? | input::held_flags();
            if v.get("x").is_none() && v.get("y").is_none() {
                input::click_here(button, count, flags);
                return Ok("Clicked where the pointer is.".into());
            }
            let (x, y) = global(v, shots, "x", "y")?;
            input::click(x, y, button, count, flags);
            Ok(format!("Clicked at ({x:.0}, {y:.0}) points."))
        }
        "look" => {
            let dx = v.get("dx").and_then(|d| d.as_i64()).unwrap_or(0).clamp(-100_000, 100_000) as i32;
            let dy = v.get("dy").and_then(|d| d.as_i64()).unwrap_or(0).clamp(-100_000, 100_000) as i32;
            if dx == 0 && dy == 0 {
                return Err("Give dx and/or dy.".into());
            }
            input::look(dx, dy, num(v, "seconds").unwrap_or(0.25).clamp(0.0, 60.0));
            Ok(format!("Moved the mouse by ({dx}, {dy})."))
        }
        "move_mouse" => {
            let (x, y) = global(v, shots, "x", "y")?;
            input::mouse_move(x, y);
            Ok("Moved.".into())
        }
        "drag" => {
            let a = global(v, shots, "from_x", "from_y")?;
            let b = global(v, shots, "to_x", "to_y")?;
            input::drag(a, b, modifiers(v)? | input::held_flags());
            Ok("Dragged.".into())
        }
        "scroll" => {
            if v.get("x").is_some() {
                let (x, y) = global(v, shots, "x", "y")?;
                input::mouse_move(x, y);
                std::thread::sleep(Duration::from_millis(40));
            }
            let dx = v.get("dx").and_then(|d| d.as_i64()).unwrap_or(0).clamp(-200, 200) as i32;
            let dy = v.get("dy").and_then(|d| d.as_i64()).unwrap_or(0).clamp(-200, 200) as i32;
            // Several small notches scroll more naturally than one jump.
            let steps = dx.abs().max(dy.abs()).max(1);
            let flags = input::held_flags();
            for i in 0..steps {
                let sx = if i < dx.abs() { dx.signum() } else { 0 };
                let sy = if i < dy.abs() { dy.signum() } else { 0 };
                input::scroll(sx, sy, flags);
                std::thread::sleep(Duration::from_millis(8));
            }
            Ok("Scrolled.".into())
        }
        "type_text" => {
            let t = text(v, "text");
            if text(v, "mode") == "keys" {
                type_keys(t);
                return Ok(format!("Typed {} characters as key presses.", t.chars().count()));
            }
            // New lines become Return presses so chat boxes and editors behave as typed.
            for (i, line) in t.split('\n').enumerate() {
                if i > 0 {
                    input::key(36, 0);
                }
                input::type_text(line);
            }
            Ok(format!("Typed {} characters.", t.chars().count()))
        }
        "press_keys" => {
            let names = key_list(v);
            if names.is_empty() {
                return Err("No key given.".into());
            }
            let presses = names.iter().map(|k| parse_keys(k)).collect::<Result<Vec<_>, _>>()?;
            let times = v.get("times").and_then(|t| t.as_u64()).unwrap_or(1).max(1);
            let delay = Duration::from_millis(v.get("delay_ms").and_then(|d| d.as_u64()).unwrap_or(30));
            let hold = num(v, "hold_seconds").filter(|s| *s > 0.0).map(Duration::from_secs_f64);
            for _ in 0..times {
                for p in &presses {
                    match hold {
                        Some(d) => input::press_for(p.key, p.mods, p.extra, d),
                        None => input::tap(p.key, p.mods, p.extra),
                    }
                    std::thread::sleep(delay);
                }
            }
            Ok("Pressed.".into())
        }
        "hold_keys" => {
            let names = key_list(v);
            if names.is_empty() {
                return Err("No key given.".into());
            }
            let presses = names.iter().map(|k| parse_keys(k)).collect::<Result<Vec<_>, _>>()?;
            for p in &presses {
                input::hold(p.key, p.mods, p.extra);
            }
            Ok(format!("Holding {} down ({} key(s) held now). They stay down until release_keys.", names.join(", "), input::held_keys().len()))
        }
        "release_keys" => {
            let names = key_list(v);
            if names.is_empty() {
                input::release_all();
                return Ok("Let go of every held key.".into());
            }
            let mut missing = Vec::new();
            for n in &names {
                if !input::release(parse_keys(n)?.key) {
                    missing.push(n.as_str());
                }
            }
            let left = input::held_keys().len();
            Ok(match missing.is_empty() {
                true => format!("Let go of {} ({left} still held).", names.join(", ")),
                false => format!("Let go; {} wasn't held ({left} still held).", missing.join(", ")),
            })
        }
        "list_apps_windows" => {
            let out = jxa(LIST_WINDOWS_JS, 20)?;
            let screens: Vec<String> = macos::displays()
                .iter()
                .enumerate()
                .map(|(i, d)| format!("Screen {}: x {} y {} width {} height {} (points)", i + 1, d.x, d.y, d.w, d.h))
                .collect();
            Ok(format!("{out}\n\nScreens:\n{}", screens.join("\n")))
        }
        "open" => {
            let target = text(v, "target").trim();
            if target.is_empty() {
                return Err("Nothing to open.".into());
            }
            let with = text(v, "with_app").trim();
            let mut c = Command::new("/usr/bin/open");
            let is_url = target.contains("://") || target.starts_with("mailto:") || target.starts_with("tel:");
            let is_path = target.starts_with('/') || target.starts_with('~') || target.starts_with('.');
            let resolved = if is_url || is_path {
                target.to_string()
            } else if !target.ends_with(".app") && !target.contains(' ') && target.contains('.') && !expand(target).exists() {
                format!("https://{target}")
            } else {
                String::new()
            };
            if !with.is_empty() {
                c.arg("-a").arg(with);
                if !resolved.is_empty() {
                    c.arg(if is_path { expand(&resolved).into_os_string() } else { resolved.into() });
                } else {
                    c.arg(expand(target));
                }
            } else if resolved.is_empty() {
                c.arg("-a").arg(target);
            } else if is_path {
                c.arg(expand(&resolved));
            } else {
                c.arg(resolved);
            }
            let (code, out, err) = capture(c, 30)?;
            if code == Some(0) {
                Ok(format!("Opened {target}."))
            } else {
                Err(format!("open failed: {}{}", out.trim(), err.trim()))
            }
        }
        "focus_app" => {
            let app = js_str(text(v, "app"));
            jxa(&format!("Application({app}).activate(); 'Switched to ' + {app}"), 15)
        }
        "focus_window" => {
            let script = format!("{FIND_WINDOW_JS}\nconst w = findWindow({}, {});\ntry {{ w.attributes.byName('AXMinimized').value = false }} catch (e) {{}}\nw.actions.byName('AXRaise').perform();\n'Raised ' + w.name();", js_str(text(v, "app")), js_str(text(v, "title")));
            jxa(&script, 15)
        }
        "set_window_frame" => {
            let mut body = String::new();
            if let (Some(x), Some(y)) = (num(v, "x"), num(v, "y")) {
                body.push_str(&format!("w.position = [{}, {}];\n", x.round(), y.round()));
            }
            if let (Some(wd), Some(h)) = (num(v, "width"), num(v, "height")) {
                body.push_str(&format!("w.size = [{}, {}];\n", wd.round(), h.round()));
            }
            let script = format!("{FIND_WINDOW_JS}\nconst w = findWindow({}, {});\n{body}'Now at ' + JSON.stringify(w.position()) + ' size ' + JSON.stringify(w.size());", js_str(text(v, "app")), js_str(text(v, "title")));
            jxa(&script, 15)
        }
        "minimize_window" => {
            let script = format!("{FIND_WINDOW_JS}\nconst w = findWindow({}, {});\nw.attributes.byName('AXMinimized').value = true;\n'Minimised ' + w.name();", js_str(text(v, "app")), js_str(text(v, "title")));
            jxa(&script, 15)
        }
        "quit_app" => {
            let app = js_str(text(v, "app"));
            jxa(&format!("Application({app}).quit(); 'Asked ' + {app} + ' to quit'"), 20)
        }
        "read_ui" => {
            // The screen reader helper lists every element with its box on the screenshots.
            let full: Vec<Shot> = shots.iter().map(ShotGeom::shot).collect();
            let app = text(v, "app").trim();
            let r = if app.is_empty() { crate::look::context(&full) } else { crate::look::read_app(app, &full) };
            match r {
                Ok(t) if !t.text.trim().is_empty() => Ok(t.text),
                Ok(_) => Err("Nothing readable there.".into()),
                Err(e) => Err(e.note()),
            }
        }
        "press_element" => {
            let script = format!("const APP = {}; const NAME = {}; const ROLE = {};\n{PRESS_ELEMENT_JS}", js_str(text(v, "app")), js_str(text(v, "name")), js_str(text(v, "role")));
            jxa(&script, 30)
        }
        "run_applescript" => {
            let js = text(v, "language").eq_ignore_ascii_case("javascript");
            osascript(text(v, "script"), js, 120)
        }
        "run_shell" => {
            let secs = v.get("timeout_secs").and_then(|t| t.as_u64()).unwrap_or(60).clamp(1, 600);
            let mut c = Command::new("/bin/zsh");
            c.arg("-lc").arg(text(v, "command"));
            if let Some(home) = dirs::home_dir() {
                c.current_dir(home);
            }
            let (code, out, err) = capture(c, secs)?;
            let status = match code {
                Some(c) => format!("exit code {c}"),
                None => format!("stopped after {secs}s"),
            };
            Ok(format!("{status}\n--- stdout ---\n{out}\n--- stderr ---\n{err}"))
        }
        "find_files" => find_files(v),
        "read_file" => read_file(v),
        "list_dir" => {
            let p = expand(text(v, "path"));
            let mut rows: Vec<(bool, String)> = std::fs::read_dir(&p)
                .map_err(|e| format!("{}: {e}", p.display()))?
                .flatten()
                .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
                .map(|e| {
                    let meta = e.metadata().ok();
                    let dir = meta.as_ref().map_or(false, |m| m.is_dir());
                    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                    let when = meta
                        .and_then(|m| m.modified().ok())
                        .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d").to_string())
                        .unwrap_or_default();
                    let name = e.file_name().to_string_lossy().into_owned();
                    (dir, if dir { format!("{name}/  {when}") } else { format!("{name}  ({})  {when}", human_size(size)) })
                })
                .collect();
            rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));
            Ok(if rows.is_empty() { "(empty)".into() } else { format!("{}\n{}", p.display(), rows.into_iter().map(|r| r.1).collect::<Vec<_>>().join("\n")) })
        }
        "write_file" => {
            let p = expand(text(v, "path"));
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let content = text(v, "content");
            if v.get("append").and_then(|a| a.as_bool()).unwrap_or(false) {
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&p).map_err(|e| e.to_string())?;
                f.write_all(content.as_bytes()).map_err(|e| e.to_string())?;
            } else {
                std::fs::write(&p, content).map_err(|e| format!("{}: {e}", p.display()))?;
            }
            Ok(format!("Wrote {} characters to {}.", content.chars().count(), p.display()))
        }
        "clipboard_get" => arboard::Clipboard::new().and_then(|mut c| c.get_text()).map_err(|e| e.to_string()),
        "clipboard_set" => {
            arboard::Clipboard::new().and_then(|mut c| c.set_text(text(v, "text").to_string())).map_err(|e| e.to_string())?;
            Ok("Copied.".into())
        }
        other => Err(format!("Unknown action {other}.")),
    }
}

fn string_list(v: &Value, k: &str) -> Vec<String> {
    match v.get(k) {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_str()).map(str::to_string).filter(|s| !s.trim().is_empty()).collect(),
        Some(Value::String(s)) if !s.trim().is_empty() => vec![s.clone()],
        _ => Vec::new(),
    }
}

fn file_name(p: &str) -> String {
    let p = p.trim().trim_end_matches('/');
    p.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(p).to_string()
}

fn human_size(n: u64) -> String {
    match n {
        n if n >= 1 << 30 => format!("{:.1} GB", n as f64 / (1u64 << 30) as f64),
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1u64 << 20) as f64),
        n if n >= 1 << 10 => format!("{} KB", n >> 10),
        n => format!("{n} B"),
    }
}

/// Spotlight results as the model reads them: best first, each with where it is, when it was
/// last changed and opened, and the bit of text that matched.
pub fn format_found(v: &Value) -> String {
    let rows = v["results"].as_array().cloned().unwrap_or_default();
    if rows.is_empty() {
        return "Nothing matched. Try other words: synonyms, a likely file name, fewer words per query, or a kind.".into();
    }
    let found = v["found"].as_u64().unwrap_or(rows.len() as u64);
    let mut out = format!("{found} matches; the best {}:\n", rows.len());
    for (i, r) in rows.iter().enumerate() {
        let s = |k: &str| r[k].as_str().unwrap_or("");
        let mut meta = vec![s("kind").to_string()];
        if !s("modified").is_empty() {
            meta.push(format!("changed {}", s("modified")));
        }
        if !s("opened").is_empty() {
            meta.push(format!("opened {}", s("opened")));
        }
        if let Some(n) = r["size"].as_u64() {
            meta.push(human_size(n));
        }
        out.push_str(&format!("{}. {} — {}  ({})\n   {}\n", i + 1, s("name"), s("folder"), meta.join(", "), s("path")));
        if !s("snippet").is_empty() {
            out.push_str(&format!("   \"{}\"\n", s("snippet")));
        }
    }
    out
}

fn find_files(v: &Value) -> Result<String, String> {
    let mut queries = string_list(v, "queries");
    queries.extend(string_list(v, "query"));
    if queries.is_empty() {
        return Err("Give queries: a few short searches.".into());
    }
    let mut req = json!({"queries": queries});
    if text(v, "kind") == "folder" {
        req["prefer"] = json!("folder");
    }
    for k in ["kind", "folder"] {
        if !text(v, k).is_empty() {
            req[k] = json!(text(v, k));
        }
    }
    for k in ["days", "limit"] {
        if let Some(n) = v.get(k).and_then(|x| x.as_u64()) {
            req[k] = json!(n);
        }
    }
    Ok(format_found(&crate::look::find(&req)?))
}

/// The words of a question worth searching the Mac for, when it sounds like it's about the
/// person's files ("find my travel itinerary from Northeastern" → travel, itinerary, northeastern).
/// None when it doesn't, so ordinary questions aren't slowed or cluttered.
pub fn lookup_keywords(question: &str) -> Option<Vec<String>> {
    const ASK: &[&str] = &["find", "where", "open", "pull up", "show me", "look for", "look up", "locate", "search", "get me", "grab", "send me", "attach", "which file", "what file"];
    const THINGS: &[&str] = &[
        "file", "folder", "document", "pdf", "doc", "docx", "itinerary", "receipt", "invoice", "ticket", "booking", "confirmation", "boarding",
        "form", "letter", "contract", "resume", "cv", "essay", "notes", "note", "screenshot", "photo", "picture", "email", "statement", "transcript",
        "certificate", "passport", "visa", "offer", "syllabus", "slides", "spreadsheet", "presentation", "report", "assignment", "download",
    ];
    const SKIP: &[&str] = &[
        "the", "a", "an", "my", "me", "i", "im", "you", "your", "it", "its", "is", "are", "was", "were", "be", "been", "to", "of", "in", "on", "at",
        "for", "from", "with", "and", "or", "but", "this", "that", "these", "those", "there", "here", "what", "where", "which", "who", "how", "when",
        "why", "do", "does", "did", "can", "could", "would", "should", "will", "please", "find", "open", "show", "look", "search", "locate", "pull",
        "up", "get", "grab", "give", "send", "need", "want", "help", "one", "ones", "file", "files", "folder", "folders", "document", "documents",
        "thing", "things", "stuff", "somewhere", "idk", "know", "think", "dont", "don", "remember", "called", "named", "some", "any", "all", "just",
        "also", "again", "thanks", "hey", "mac", "computer", "laptop", "has", "have", "had", "about", "into", "out", "by", "so", "if", "not",
        "no", "yes", "then", "than", "them", "they", "their", "we", "our", "us", "him", "her", "his", "she", "he", "attach", "s", "t", "wrong",
        "right", "another", "other", "same", "last", "latest", "new", "old", "tell", "anything", "something", "everything", "see", "let",
        "make", "sure", "end", "ends", "like", "kind", "maybe", "probably", "think", "which", "whats", "got",
    ];
    let low = question.to_lowercase();
    let asks = ASK.iter().any(|a| low.contains(a));
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let things = words.iter().any(|w| THINGS.contains(w));
    if !asks && !things {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for w in words {
        let w = w.to_string();
        if w.chars().count() < 2 || SKIP.contains(&w.as_str()) || out.contains(&w) {
            continue;
        }
        out.push(w);
    }
    // the file-type words help the ranking but aren't the topic; keep them last
    out.sort_by_key(|w| THINGS.contains(&w.as_str()));
    out.truncate(6);
    (!out.is_empty()).then_some(out)
}

fn lookup_keywords_is_thing(w: &str) -> bool {
    matches!(
        w,
        "pdf" | "doc" | "docx" | "itinerary" | "receipt" | "invoice" | "ticket" | "booking" | "confirmation" | "boarding" | "form" | "letter"
            | "contract" | "resume" | "cv" | "essay" | "screenshot" | "photo" | "picture" | "email" | "statement" | "transcript" | "certificate"
            | "passport" | "visa" | "offer" | "syllabus" | "slides" | "spreadsheet" | "presentation" | "report"
    )
}

/// A quick search made before the model is asked (in parallel with the screenshot), so a
/// "find my …" question can often be answered in one round. Returns the block for the prompt.
pub fn prefetch(question: &str) -> Option<String> {
    let words = lookup_keywords(question)?;
    // the whole phrase (best when it hits), then each word: files matching more of them rank higher
    let mut queries = Vec::new();
    if words.len() > 1 {
        queries.push(words.join(" "));
    }
    // short words alone match half the disk; they only count as part of the phrase
    queries.extend(words.iter().filter(|w| w.len() >= 4 || w.chars().all(|c| c.is_ascii_digit())).cloned());
    let mut req = json!({"queries": queries, "limit": 8});
    // "open my AP Psychology folder": the folder itself is the thing wanted
    let low = question.to_lowercase();
    let other_things = words.iter().any(|w| !matches!(w.as_str(), "folder" | "folders" | "directory") && lookup_keywords_is_thing(w));
    if (low.contains("folder") || low.contains("directory")) && !other_things {
        req["prefer"] = json!("folder");
    }
    let v = crate::look::find(&req).ok()?;
    if v["results"].as_array().map_or(true, |a| a.is_empty()) {
        return None;
    }
    Some(format!("<files_maybe_relevant searched=\"{}\">\n{}</files_maybe_relevant>\n\n", words.join(" "), format_found(&v)))
}

/// Any readable file: text as is, documents through the helper, pictures and scans through OCR.
fn read_file(v: &Value) -> Result<String, String> {
    let p = expand(text(v, "path"));
    let meta = std::fs::metadata(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    if meta.is_dir() && !is_package(&p) {
        return Err(format!("{} is a folder; use list_dir.", p.display()));
    }
    let max = v.get("max_chars").and_then(|x| x.as_u64()).unwrap_or(MAX_OUTPUT as u64).clamp(1000, 60_000) as usize;
    let pages = v.get("pages").and_then(|x| x.as_u64()).unwrap_or(30).clamp(1, 500) as u32;
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let clip = |s: String| -> String {
        if s.chars().count() <= max {
            s
        } else {
            format!("{}\n…[cut at {max} characters; pass max_chars or pages for more]", s.chars().take(max).collect::<String>())
        }
    };
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "heic" | "heif" | "tif" | "tiff" | "gif" | "bmp" | "webp" => Ok(clip(ocr_text(&crate::look::ocr(&p, 1)?, None))),
        "pdf" | "doc" | "docx" | "rtf" | "rtfd" | "odt" | "html" | "htm" | "webarchive" | "eml" | "emlx" => {
            let d = crate::look::document_text(&p, pages, max)?;
            if d["scanned"].as_bool() == Some(true) || (ext == "pdf" && d["text"].as_str().unwrap_or("").trim().is_empty()) {
                return Ok(clip(ocr_text(&crate::look::ocr(&p, pages)?, None)));
            }
            let mut t = d["text"].as_str().unwrap_or("").to_string();
            if d["truncated"].as_bool() == Some(true) {
                t.push_str(&format!("\n…[{} pages in all; pass pages or max_chars for more]", d["page_count"].as_u64().unwrap_or(0)));
            }
            Ok(t)
        }
        "pages" | "numbers" | "key" => Err("iWork files can't be read as text here; open it, or use find_files snippets.".into()),
        _ => {
            let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            if bytes.iter().take(4096).any(|b| *b == 0) {
                return Err(format!("{} isn't a text file ({}).", p.display(), human_size(bytes.len() as u64)));
            }
            Ok(clip(String::from_utf8_lossy(&bytes).into_owned()))
        }
    }
}

/// A folder macOS shows as one file (an app, an iWork document, an rtfd).
fn is_package(p: &std::path::Path) -> bool {
    matches!(p.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref(), Some("app" | "pages" | "numbers" | "key" | "rtfd"))
}

/// Text in a file, or in a screen (or part of one) captured at full resolution.
fn ocr(v: &Value, shots: &[ShotGeom]) -> Result<String, String> {
    let pages = v.get("pages").and_then(|p| p.as_u64()).unwrap_or(30).clamp(1, 500) as u32;
    let path = text(v, "path");
    if !path.is_empty() {
        let p = expand(path);
        if !p.exists() {
            return Err(format!("{} doesn't exist.", p.display()));
        }
        return Ok(ocr_text(&crate::look::ocr(&p, pages)?, None));
    }
    let g = shot_for(v, shots).ok_or("There's no screen to read.")?;
    let (area, frame) = match (num(v, "x"), num(v, "y"), num(v, "w"), num(v, "h")) {
        (Some(x), Some(y), Some(w), Some(h)) if w > 1.0 && h > 1.0 => {
            let (x0, y0) = g.to_screen(x as f32, y as f32);
            let (x1, y1) = g.to_screen((x + w) as f32, (y + h) as f32);
            (Some(Rect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }), (x, y, w, h))
        }
        _ => (None, (0.0, 0.0, g.width as f64, g.height as f64)),
    };
    let file = crate::screen::snapshot_png(g.index, area)?;
    let out = crate::look::ocr(&file, 1);
    let _ = std::fs::remove_file(&file);
    Ok(ocr_text(&out?, Some(frame)))
}

/// The helper's lines as plain text, then each line with its box. `frame` is the screenshot area
/// (x, y, w, h in its pixels) the picture covers; without it boxes are in the image's own pixels.
fn ocr_text(v: &Value, frame: Option<(f64, f64, f64, f64)>) -> String {
    let pages = v["pages"].as_array().cloned().unwrap_or_default();
    let total = v["page_count"].as_u64().unwrap_or(pages.len() as u64) as usize;
    let many = total > 1;
    let mut plain = String::new();
    let mut boxes = String::new();
    for p in &pages {
        let n = p["page"].as_u64().unwrap_or(1);
        if many {
            plain.push_str(&format!("--- page {n} ---\n"));
        }
        if let Some(t) = p["text"].as_str() {
            plain.push_str(t);
            plain.push('\n');
            continue;
        }
        let (fx, fy, fw, fh) = frame.unwrap_or((0.0, 0.0, p["width"].as_f64().unwrap_or(1.0), p["height"].as_f64().unwrap_or(1.0)));
        for l in p["lines"].as_array().into_iter().flatten() {
            let t = l["t"].as_str().unwrap_or("");
            let f = |k: &str| l[k].as_f64().unwrap_or(0.0);
            plain.push_str(t);
            plain.push('\n');
            let page = if many { format!("p{n} ") } else { String::new() };
            boxes.push_str(&format!("{page}{:.0},{:.0} {:.0}x{:.0}  {t}\n", fx + f("x") * fw, fy + f("y") * fh, f("w") * fw, f("h") * fh));
        }
    }
    if plain.trim().is_empty() {
        return "No text found.".into();
    }
    let mut out = format!("Text:\n{plain}");
    if total > pages.len() {
        out.push_str(&format!("\n(Read {} of {total} pages; ask for more with `pages`.)\n", pages.len()));
    }
    if !boxes.is_empty() {
        let unit = if frame.is_some() { "the screenshot's pixels" } else { "the image's pixels" };
        out.push_str(&format!("\nLines with their boxes (x,y wxh in {unit}):\n{boxes}"));
    }
    out
}

fn expand(p: &str) -> PathBuf {
    let p = p.trim();
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(h) = dirs::home_dir() {
            return h.join(rest);
        }
    } else if p == "~" {
        if let Some(h) = dirs::home_dir() {
            return h;
        }
    }
    PathBuf::from(p)
}

fn modifiers(v: &Value) -> Result<u64, String> {
    let mut flags = 0;
    if let Some(a) = v.get("modifiers").and_then(|m| m.as_array()) {
        for m in a {
            flags |= modifier_flag(m.as_str().unwrap_or("")).ok_or_else(|| format!("Unknown modifier {m}"))?;
        }
    }
    Ok(flags)
}

/// A name made easy to match: lower case, no spaces or underscores.
fn squash(s: &str) -> String {
    s.trim().to_lowercase().chars().filter(|c| *c != ' ' && *c != '_').collect()
}

fn modifier_flag(m: &str) -> Option<u64> {
    use input::*;
    let n = squash(m);
    let n = if n.chars().count() > 1 { n.replace('-', "") } else { n };
    Some(match n.as_str() {
        "cmd" | "command" | "⌘" | "meta" | "super" | "win" | "windows" => FLAG_COMMAND,
        "lcmd" | "leftcmd" | "lcommand" | "leftcommand" => FLAG_COMMAND | FLAG_LCOMMAND,
        "rcmd" | "rightcmd" | "rcommand" | "rightcommand" => FLAG_COMMAND | FLAG_RCOMMAND,
        "shift" | "⇧" => FLAG_SHIFT,
        "lshift" | "leftshift" => FLAG_SHIFT | FLAG_LSHIFT,
        "rshift" | "rightshift" => FLAG_SHIFT | FLAG_RSHIFT,
        "alt" | "opt" | "option" | "⌥" => FLAG_OPTION,
        "lalt" | "lopt" | "loption" | "leftalt" | "leftopt" | "leftoption" => FLAG_OPTION | FLAG_LOPTION,
        "ralt" | "ropt" | "roption" | "rightalt" | "rightopt" | "rightoption" | "altgr" => FLAG_OPTION | FLAG_ROPTION,
        "ctrl" | "control" | "ctl" | "⌃" => FLAG_CONTROL,
        "lctrl" | "lcontrol" | "leftctrl" | "leftcontrol" => FLAG_CONTROL | FLAG_LCONTROL,
        "rctrl" | "rcontrol" | "rightctrl" | "rightcontrol" => FLAG_CONTROL | FLAG_RCONTROL,
        "fn" | "function" | "globe" | "🌐" => FLAG_FN,
        _ => return None,
    })
}

/// Keypad keys by what follows "num", "numpad", "keypad" or "kp".
fn keypad_code(rest: &str) -> Option<u16> {
    Some(match rest {
        "0" => 82, "1" => 83, "2" => 84, "3" => 85, "4" => 86, "5" => 87, "6" => 88, "7" => 89, "8" => 91, "9" => 92,
        "." | "decimal" | "dot" | "period" => 65,
        "*" | "multiply" | "times" | "star" | "asterisk" => 67,
        "+" | "plus" | "add" => 69,
        "clear" | "lock" => 71,
        "/" | "divide" | "slash" => 75,
        "enter" | "return" => 76,
        "-" | "minus" | "subtract" => 78,
        "=" | "equals" | "equal" => 81,
        "," | "comma" => 95,
        _ => return None,
    })
}

const F_KEYS: [u16; 20] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90];

fn named_key(n: &str) -> Option<(Key, u64, u64)> {
    use input::{FLAG_FN, FLAG_NUMPAD};
    let nav = FLAG_FN;
    let arrow = FLAG_FN | FLAG_NUMPAD;
    for prefix in ["numpad", "keypad", "num", "kp"] {
        if let Some(code) = n.strip_prefix(prefix).and_then(keypad_code) {
            return Some((Key::Code(code), 0, FLAG_NUMPAD));
        }
    }
    if let Some(i) = n.strip_prefix('f').and_then(|d| d.parse::<usize>().ok()).filter(|i| (1..=20).contains(i)) {
        return Some((Key::Code(F_KEYS[i - 1]), 0, nav));
    }
    let code = |c: u16, extra: u64| Some((Key::Code(c), 0, extra));
    let media = |c: u32| Some((Key::Media(c), 0, 0));
    let ch = |c: char| Some(input::char_key(c));
    match n {
        "return" | "enter" | "⏎" | "↩" | "newline" => code(36, 0),
        "tab" | "⇥" => code(48, 0),
        "space" | "spacebar" | "␣" => code(49, 0),
        "delete" | "backspace" | "bksp" | "⌫" => code(51, 0),
        "escape" | "esc" | "⎋" => code(53, 0),
        "forwarddelete" | "fwddelete" | "deleteforward" | "del" | "⌦" => code(117, nav),
        "home" | "↖" => code(115, nav),
        "end" | "↘" => code(119, nav),
        "pageup" | "pgup" | "⇞" => code(116, nav),
        "pagedown" | "pgdn" | "pgdown" | "⇟" => code(121, nav),
        "left" | "arrowleft" | "leftarrow" | "←" => code(123, arrow),
        "right" | "arrowright" | "rightarrow" | "→" => code(124, arrow),
        "down" | "arrowdown" | "downarrow" | "↓" => code(125, arrow),
        "up" | "arrowup" | "uparrow" | "↑" => code(126, arrow),
        "help" | "insert" | "ins" => code(114, nav),
        "clear" => code(71, FLAG_NUMPAD),
        "capslock" | "caps" | "⇪" => Some((Key::CapsLock, 0, 0)),
        "mouseleft" | "leftmouse" | "lmb" | "leftclick" | "mouse1" | "leftbutton" => Some((Key::Mouse(Button::Left), 0, 0)),
        "mouseright" | "rightmouse" | "rmb" | "rightclick" | "mouse2" | "rightbutton" => Some((Key::Mouse(Button::Right), 0, 0)),
        "mousemiddle" | "middlemouse" | "mmb" | "middleclick" | "mouse3" | "middlebutton" | "wheelclick" => Some((Key::Mouse(Button::Middle), 0, 0)),
        "section" | "isosection" => code(10, 0),
        "yen" | "jisyen" => code(93, 0),
        "ro" | "jisunderscore" => code(94, 0),
        "jiskeypadcomma" => code(95, FLAG_NUMPAD),
        "eisu" | "eisuu" | "jiseisu" => code(102, 0),
        "kana" | "jiskana" => code(104, 0),
        "missioncontrol" | "expose" => code(160, 0),
        "launchpad" => code(131, 0),
        "spotlight" => code(177, 0),
        "dictation" | "dictate" => code(176, 0),
        "donotdisturb" | "dnd" => code(178, 0),
        // media and system keys (NX_KEYTYPE_*)
        "volumeup" | "volup" | "soundup" => media(0),
        "volumedown" | "voldown" | "sounddown" => media(1),
        "brightnessup" | "brighter" => media(2),
        "brightnessdown" | "dimmer" => media(3),
        "power" | "powerbutton" => media(6),
        "mute" | "volumemute" | "soundmute" => media(7),
        "contrastup" => media(11),
        "contrastdown" => media(12),
        "eject" | "⏏" => media(14),
        "displaymirror" | "mirror" | "vidmirror" => media(15),
        "playpause" | "play/pause" | "play" | "pause" => media(16),
        "nexttrack" | "next" | "skipforward" => media(17),
        "previoustrack" | "prevtrack" | "previous" | "prev" | "skipback" => media(18),
        "fastforward" | "fast" | "ff" => media(19),
        "rewind" | "rew" => media(20),
        "keyboardlightup" | "kbdlightup" | "illuminationup" | "backlightup" => media(21),
        "keyboardlightdown" | "kbdlightdown" | "illuminationdown" | "backlightdown" => media(22),
        "keyboardlighttoggle" | "kbdlighttoggle" | "illuminationtoggle" | "backlighttoggle" => media(23),
        // punctuation by name
        "plus" => ch('+'),
        "minus" | "hyphen" | "dash" => ch('-'),
        "underscore" => ch('_'),
        "equals" | "equal" => ch('='),
        "comma" => ch(','),
        "period" | "dot" | "fullstop" => ch('.'),
        "slash" | "forwardslash" => ch('/'),
        "backslash" => ch('\\'),
        "semicolon" => ch(';'),
        "colon" => ch(':'),
        "quote" | "apostrophe" | "singlequote" => ch('\''),
        "doublequote" | "dquote" => ch('"'),
        "grave" | "backtick" | "backquote" => ch('`'),
        "tilde" => ch('~'),
        "leftbracket" | "bracketleft" | "lbracket" | "openbracket" => ch('['),
        "rightbracket" | "bracketright" | "rbracket" | "closebracket" => ch(']'),
        "leftbrace" | "braceleft" | "lbrace" | "openbrace" => ch('{'),
        "rightbrace" | "braceright" | "rbrace" | "closebrace" => ch('}'),
        "leftparen" | "parenleft" | "lparen" | "openparen" => ch('('),
        "rightparen" | "parenright" | "rparen" | "closeparen" => ch(')'),
        "lessthan" | "lt" => ch('<'),
        "greaterthan" | "gt" => ch('>'),
        "question" | "questionmark" => ch('?'),
        "exclamation" | "exclamationmark" | "bang" => ch('!'),
        "at" => ch('@'),
        "hash" | "numbersign" | "pound" => ch('#'),
        "dollar" => ch('$'),
        "percent" => ch('%'),
        "caret" => ch('^'),
        "ampersand" => ch('&'),
        "asterisk" | "star" => ch('*'),
        "pipe" | "verticalbar" => ch('|'),
        _ => None,
    }
}

/// A key by name or character: (key, modifiers it needs, flags it carries).
pub fn key_code(name: &str) -> Option<(Key, u64, u64)> {
    let raw = name.trim();
    let mut chars = raw.chars();
    let first = chars.next()?;
    if chars.next().is_none() {
        return Some(input::char_key(first));
    }
    if let Some(f) = modifier_flag(raw) {
        return Some((Key::Code(input::modifier_keys(f)[0]), 0, 0));
    }
    let n = squash(raw);
    named_key(&n).or_else(|| if n.contains('-') { named_key(&n.replace('-', "")) } else { None })
}

/// One key press: the key, the modifier keys to hold for it, and flags it carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPress {
    pub key: Key,
    pub mods: u64,
    pub extra: u64,
}

/// "cmd+shift+t" → the key and its modifiers.
pub fn parse_keys(combo: &str) -> Result<KeyPress, String> {
    let combo = combo.trim();
    // "+" ending the combo is part of the key: "cmd++", "num+", "+".
    let body = combo.trim_end_matches('+');
    let trailing = combo.len() - body.len();
    let mut parts: Vec<String> = body.split('+').map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    if trailing > 0 {
        match parts.last_mut() {
            Some(last) if key_code(&format!("{last}+")).is_some() => last.push('+'),
            _ => parts.push("+".into()),
        }
    }
    let key = parts.pop().ok_or("No key given.")?;
    let mut mods = 0;
    for m in &parts {
        mods |= modifier_flag(m).ok_or_else(|| format!("Unknown modifier \"{m}\". Use cmd, shift, option, control, fn (or rcmd, rshift, roption, rctrl)."))?;
    }
    let (key_, needs, extra) = key_code(&key).ok_or_else(|| format!("Unknown key \"{key}\". For text, use type_text."))?;
    Ok(KeyPress { key: key_, mods: mods | needs, extra })
}

/// Keys named in `keys` (a string or a list) and then `sequence`.
fn key_list(v: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for field in ["keys", "sequence"] {
        match v.get(field) {
            Some(Value::String(s)) if !s.trim().is_empty() => out.push(s.trim().to_string()),
            Some(Value::Array(a)) => out.extend(a.iter().filter_map(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())),
            _ => {}
        }
    }
    out
}

/// Types text with real key presses, one character at a time.
fn type_keys(t: &str) {
    for c in t.chars() {
        let (key, mods, extra) = input::char_key(c);
        input::tap(key, mods, extra);
        std::thread::sleep(Duration::from_millis(8));
    }
}

/// A JavaScript string literal (JSON is valid JS).
fn js_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// Run a command with a time limit, collecting its output. Exit code None = timed out.
pub fn capture(mut c: Command, secs: u64) -> Result<(Option<i32>, String, String), String> {
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();
    let out_t = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(p) = out_pipe.as_mut() {
            let _ = p.read_to_end(&mut s);
        }
        s
    });
    let err_t = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(p) = err_pipe.as_mut() {
            let _ = p.read_to_end(&mut s);
        }
        s
    });
    let deadline = Instant::now() + Duration::from_secs(secs);
    let code = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.code().or(Some(-1)),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let out = String::from_utf8_lossy(&out_t.join().unwrap_or_default()).into_owned();
    let err = String::from_utf8_lossy(&err_t.join().unwrap_or_default()).into_owned();
    Ok((code, out, err))
}

/// Run AppleScript or JXA, passing the script on stdin.
fn osascript(script: &str, js: bool, secs: u64) -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!("iris-scripts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let file = dir.join(format!("s{}.{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed), if js { "js" } else { "applescript" }));
    std::fs::write(&file, script).map_err(|e| e.to_string())?;
    let mut c = Command::new("/usr/bin/osascript");
    if js {
        c.arg("-l").arg("JavaScript");
    }
    c.arg(&file);
    let r = capture(c, secs);
    let _ = std::fs::remove_file(&file);
    let (code, out, err) = r?;
    match code {
        Some(0) => Ok(if out.trim().is_empty() { "Done.".into() } else { out.trim_end().to_string() }),
        Some(_) => Err(err.trim().to_string()),
        None => Err(format!("The script didn't finish within {secs}s.")),
    }
}

fn jxa(script: &str, secs: u64) -> Result<String, String> {
    osascript(script, true, secs)
}

const LIST_WINDOWS_JS: &str = r#"
const se = Application('System Events');
const procs = se.applicationProcesses.whose({backgroundOnly: false})();
const out = [];
for (const p of procs) {
  const app = {app: p.name(), frontmost: false, windows: []};
  try { app.frontmost = p.frontmost(); } catch (e) {}
  try {
    for (const w of p.windows()) {
      const win = {title: ''};
      try { win.title = w.name(); } catch (e) {}
      try { win.position = w.position(); win.size = w.size(); } catch (e) {}
      try { win.minimized = w.attributes.byName('AXMinimized').value(); } catch (e) {}
      try { win.fullscreen = w.attributes.byName('AXFullScreen').value(); } catch (e) {}
      app.windows.push(win);
    }
  } catch (e) {}
  out.push(app);
}
JSON.stringify(out);
"#;

const FIND_WINDOW_JS: &str = r#"
function findWindow(appName, title) {
  const se = Application('System Events');
  let p = null;
  try { const c = se.applicationProcesses.byName(appName); c.name(); p = c; } catch (e) {}
  if (!p) {
    const want = appName.toLowerCase();
    for (const q of se.applicationProcesses.whose({backgroundOnly: false})()) {
      if (q.name().toLowerCase().includes(want)) { p = q; break; }
    }
  }
  if (!p) throw new Error('No running app called ' + appName);
  try { Application(p.name()).activate(); } catch (e) { p.frontmost = true; }
  const ws = p.windows();
  if (!ws.length) throw new Error(p.name() + ' has no windows');
  if (!title) return ws[0];
  const t = title.toLowerCase();
  for (const w of ws) { try { if (w.name().toLowerCase().includes(t)) return w; } catch (e) {} }
  throw new Error('No window of ' + p.name() + ' matching "' + title + '". Windows: ' + ws.map(w => { try { return w.name() } catch (e) { return '?' } }).join(' | '));
}
"#;

const PRESS_ELEMENT_JS: &str = r#"
const se = Application('System Events');
let p = null;
if (APP) { try { const c = se.applicationProcesses.byName(APP); c.name(); p = c; } catch (e) {} }
if (!p) p = se.applicationProcesses.whose({frontmost: true})()[0];
const want = NAME.toLowerCase();
let found = null, seen = 0;
function label(e) {
  let t = '';
  try { t = e.title() || ''; } catch (x) {}
  try { if (!t) t = e.name() || ''; } catch (x) {}
  try { if (!t) t = e.description() || ''; } catch (x) {}
  return String(t);
}
function walk(e, depth) {
  if (found || seen > 2000 || depth > 14) return;
  seen++;
  let role = '';
  try { role = e.role(); } catch (x) {}
  const l = label(e).toLowerCase();
  if (l && l.includes(want) && (!ROLE || role === ROLE)) { found = e; return; }
  let kids = [];
  try { kids = e.uiElements(); } catch (x) {}
  for (const k of kids) walk(k, depth + 1);
}
for (const w of p.windows()) { walk(w, 0); if (found) break; }
if (!found) throw new Error('Nothing called "' + NAME + '" in ' + p.name() + "'s windows.");
let done = false;
for (const a of ['AXPress', 'AXPick', 'AXConfirm', 'AXShowMenu']) {
  try { found.actions.byName(a).perform(); done = true; break; } catch (x) {}
}
if (!done) throw new Error('Found "' + label(found) + '" but it cannot be pressed.');
'Pressed "' + label(found) + '"';
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_combos_parse() {
        use input::*;
        let p = |s: &str| parse_keys(s).unwrap();
        let kp = |key: Key, mods: u64, extra: u64| KeyPress { key, mods, extra };
        assert_eq!(p("cmd+t"), kp(Key::Code(17), FLAG_COMMAND, 0));
        assert_eq!(p("cmd+shift+4"), kp(Key::Code(21), FLAG_COMMAND | FLAG_SHIFT, 0));
        assert_eq!(p("Return"), kp(Key::Code(36), 0, 0));
        assert_eq!(p("ctrl+right"), kp(Key::Code(124), FLAG_CONTROL, FLAG_FN | FLAG_NUMPAD));
        assert_eq!(p("cmd++"), kp(Key::Code(24), FLAG_COMMAND | FLAG_SHIFT, 0));
        assert_eq!(p("+"), kp(Key::Code(24), FLAG_SHIFT, 0));
        assert!(parse_keys("cmd+hello").is_err());
        assert!(parse_keys("hyper+a").is_err());
        assert!(parse_keys("").is_err());
        // characters carry their own shift
        assert_eq!(p("A"), kp(Key::Code(0), FLAG_SHIFT, 0));
        assert_eq!(p("!"), kp(Key::Code(18), FLAG_SHIFT, 0));
        assert_eq!(p("cmd+?"), kp(Key::Code(44), FLAG_COMMAND | FLAG_SHIFT, 0));
        assert_eq!(p("é"), kp(Key::Char('é'), 0, 0));
        // F-keys, keypad, help
        assert_eq!(p("f15"), kp(Key::Code(113), 0, FLAG_FN));
        assert_eq!(p("F20"), kp(Key::Code(90), 0, FLAG_FN));
        assert!(parse_keys("f21").is_err());
        assert_eq!(p("num5"), kp(Key::Code(87), 0, FLAG_NUMPAD));
        assert_eq!(p("keypad_enter"), kp(Key::Code(76), 0, FLAG_NUMPAD));
        assert_eq!(p("num+"), kp(Key::Code(69), 0, FLAG_NUMPAD));
        assert_eq!(p("cmd+num-"), kp(Key::Code(78), FLAG_COMMAND, FLAG_NUMPAD));
        assert_eq!(p("cmd+num++"), kp(Key::Code(69), FLAG_COMMAND, FLAG_NUMPAD));
        assert_eq!(p("help"), kp(Key::Code(114), 0, FLAG_FN));
        // modifiers on their own, sides
        assert_eq!(p("rcmd"), kp(Key::Code(54), 0, 0));
        assert_eq!(p("right_shift"), kp(Key::Code(60), 0, 0));
        assert_eq!(p("fn"), kp(Key::Code(63), 0, 0));
        assert_eq!(p("cmd+shift"), kp(Key::Code(56), FLAG_COMMAND, 0));
        assert_eq!(p("rcmd+a"), kp(Key::Code(0), FLAG_COMMAND | FLAG_RCOMMAND, 0));
        assert_eq!(p("caps_lock"), kp(Key::CapsLock, 0, 0));
        // media, system, JIS/ISO, named punctuation
        assert_eq!(p("volume_up"), kp(Key::Media(0), 0, 0));
        assert_eq!(p("play-pause"), kp(Key::Media(16), 0, 0));
        assert_eq!(p("mission_control"), kp(Key::Code(160), 0, 0));
        assert_eq!(p("section"), kp(Key::Code(10), 0, 0));
        assert_eq!(p("kana"), kp(Key::Code(104), 0, 0));
        assert_eq!(p("page up"), kp(Key::Code(116), 0, FLAG_FN));
        assert_eq!(p("tilde"), kp(Key::Code(50), FLAG_SHIFT, 0));
        assert_eq!(p("cmd+comma"), kp(Key::Code(43), FLAG_COMMAND, 0));
        // mouse buttons
        assert_eq!(p("mouse_left"), kp(Key::Mouse(Button::Left), 0, 0));
        assert_eq!(p("RMB"), kp(Key::Mouse(Button::Right), 0, 0));
        assert_eq!(p("shift+mouse_left"), kp(Key::Mouse(Button::Left), FLAG_SHIFT, 0));
        // typing maps characters to their keys
        assert_eq!(char_key('w'), (Key::Code(13), 0, 0));
        assert_eq!(char_key('/'), (Key::Code(44), 0, 0));
        assert_eq!(char_key('T'), (Key::Code(17), FLAG_SHIFT, 0));
        assert_eq!(char_key('ü'), (Key::Char('ü'), 0, 0));
    }

    #[test]
    fn modifiers_press_in_order_with_sides() {
        use input::*;
        assert_eq!(modifier_keys(FLAG_COMMAND | FLAG_SHIFT | FLAG_CONTROL), vec![59, 56, 55]);
        assert_eq!(modifier_keys(FLAG_COMMAND | FLAG_RCOMMAND | FLAG_OPTION | FLAG_ROPTION), vec![61, 54]);
        assert_eq!(modifier_bits(54), Some(FLAG_COMMAND | FLAG_RCOMMAND));
        assert_eq!(modifier_bits(0), None);
    }

    #[test]
    fn key_lists_take_strings_and_arrays() {
        assert_eq!(key_list(&json!({"keys": "cmd+a", "sequence": ["delete", " "]})), ["cmd+a", "delete"]);
        assert_eq!(key_list(&json!({"keys": ["w", "space"]})), ["w", "space"]);
        assert!(key_list(&json!({})).is_empty());
    }

    #[test]
    fn file_questions_get_keywords() {
        let k = lookup_keywords("Open my Academic folder on my mac, and in my northeastern folder (one of them, idk where it is), find the travel itinerary").unwrap();
        assert_eq!(k, ["academic", "northeastern", "travel", "itinerary"]);
        let k = lookup_keywords("That's the wrong one. There's another where the departure is Dec. 19th").unwrap();
        assert_eq!(k, ["departure", "dec", "19th"]);
        assert_eq!(lookup_keywords("where's my boarding pass").unwrap(), ["pass", "boarding"]);
        // ordinary questions don't trigger a search
        assert!(lookup_keywords("What's the capital of France?").is_none());
        assert!(lookup_keywords("help me with what I'm doing right now").is_none());
        assert!(lookup_keywords("find it").is_none());
    }

    #[test]
    fn found_files_read_well() {
        let v = json!({"found": 12, "results": [{"name": "Flight Confirmation.pdf", "folder": "iCloud Drive/Academic", "kind": "PDF document",
            "modified": "2025-07-17", "size": 2048, "path": "/x/Flight Confirmation.pdf", "snippet": "Leaving: Fri 05 Sep"}]});
        let t = format_found(&v);
        assert!(t.starts_with("12 matches; the best 1:"));
        assert!(t.contains("1. Flight Confirmation.pdf — iCloud Drive/Academic  (PDF document, changed 2025-07-17, 2 KB)"));
        assert!(t.contains("\"Leaving: Fri 05 Sep\""));
        assert!(format_found(&json!({"results": []})).starts_with("Nothing matched"));
    }

    #[test]
    fn tools_follow_settings_and_the_chat() {
        let mut s = Settings::default();
        let full = RunCtx { control: true, memory: true, skills: true, apis: true, ..Default::default() };
        assert_eq!(enabled_tools(&s, &full).len(), all_tools().len());
        s.cap_shell = false;
        let names: Vec<_> = enabled_tools(&s, &full).iter().map(|t| t.name).collect();
        assert!(!names.contains(&"run_shell"));
        assert!(names.contains(&"click"));
        // Assist: the app's own tools and looking things up in files
        let assist = RunCtx { memory: true, ..Default::default() };
        let names: Vec<_> = enabled_tools(&s, &assist).iter().map(|t| t.name).collect();
        assert_eq!(names, ["find_files", "read_file", "list_dir", "ocr", "memory_search", "memory_read", "memory_save", "memory_forget"]);
        assert!(controls_mac(&s));
        s.computer_control = false;
        assert!(!controls_mac(&s));
        let names: Vec<_> = enabled_tools(&s, &full).iter().map(|t| t.name).collect();
        assert!(!names.contains(&"click"));
        // look-ups only need Files on
        assert!(names.contains(&"find_files"));
        s.cap_ocr = false;
        s.cap_files = false;
        assert!(enabled_tools(&s, &RunCtx::default()).is_empty());
    }

    #[test]
    fn approval_modes() {
        use crate::settings::Approval;
        assert!(!Approval::Never.needs_ask(true));
        assert!(Approval::Risky.needs_ask(true));
        assert!(!Approval::Risky.needs_ask(false));
        assert!(Approval::Every.needs_ask(false));
    }

    #[test]
    fn captions_prefer_say_and_never_leak_code() {
        assert_eq!(caption("run_shell", &json!({"command": "python3 -c 'import os'", "say": "Checking your calendar"})), "Checking your calendar");
        assert_eq!(caption("run_shell", &json!({"command": "python3 -c 'import os'", "say": "   "})), "Running a command");
        assert_eq!(caption("run_applescript", &json!({"script": "tell application \"Mail\" to get inbox"})), "Running a script");
        assert_eq!(caption("type_text", &json!({"text": "super secret password"})), "Typing");
        assert_eq!(caption("write_file", &json!({"path": "/tmp/notes.txt", "content": "hi"})), "Saving notes.txt");
        assert_eq!(caption("open", &json!({"target": "Safari"})), "Opening Safari");
        assert_eq!(caption("click", &json!({"label": "Submit"})), "Clicking Submit");
        let acting = all_tools().into_iter().find(|t| t.name == "run_shell").unwrap();
        assert!(acting.schema["properties"]["say"].is_object());
    }
}
