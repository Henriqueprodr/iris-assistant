//! Iris's core: turns shortcuts, clicks and typing into listening,
//! thinking, speaking, pointing and drawing. It runs on its own thread, owns all
//! state, and tells the windows what changed through Tauri events:
//!   "state"   a full snapshot for the pill, chat and settings windows
//!   "delta"   the answer so far while Claude is still writing it
//!   "overlay" drawing commands for the see-through layer
//!   "focus-input" put the caret in the chat box

use crate::ai::{self, Turn, TurnCtx};
pub use crate::chats::ChatItem;
use crate::chats::{self, Access, Chat, ChatSummary};
use crate::control::{self, ControlReq, Gate, Gatekeeper, RunCtx};
use crate::audio::Recorder;
use crate::claude;
use crate::hotkeys::{self, HotkeyEvent};
use crate::input;
use crate::jobs::{self, Job, JobStatus, Schedule};
use crate::look;
use crate::macos::{self, Rect};
use crate::marks::{self, Mark, MarkKind};
use crate::paths;
use crate::screen::{self, Shot};
use crate::settings::{Brain, Settings};
use crate::sounds::{self, Sfx};
use crate::speech::{SpeechEvent, Speaker};
use crate::stt;
use crate::tags::{self, Beat, Look, Visual};
use crate::{device, library, memory, projects, skills};
use crate::{shortcuts, tray, windows};
use chrono::{DateTime, Local};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tauri_plugin_autostart::ManagerExt;

const QUICK_TAP_SECS: f32 = 0.35;
/// Guided walkthrough click-to-advance rounds (estimated).
pub const GUIDED_MAX_ROUNDS: u32 = 6;
/// Marks stay this long after the voice finishes.
const LINGER_SECS: u64 = 8;
/// Longest the question waits for the file search made from its words (see control::prefetch).
const PREFETCH_BUDGET: Duration = Duration::from_millis(900);
/// Extra transparent window height added below the panel while a toolbar tooltip is open.
const TIP_ROOM: f64 = 44.0;

pub enum Msg {
    Heard { turn: u64, text: String },
    Partial { turn: u64, text: String },
    /// `looked`: what it did to see more first ("read Notes", "scrolled 3 pages").
    /// `used`: what the tools noted (skills loaded, memories saved), see library.rs.
    Answer { turn: u64, result: Result<String, String>, shots: Vec<Shot>, voice: bool, task: String, looked: Vec<String>, used: Vec<String> },
    Dictated(Result<String, String>),
    MicTest(Result<String, String>),
    JobDone { id: String, result: Result<jobs::JobResult, String> },
    /// A chat got its title.
    Titled { chat: String, title: String },
    /// Notes to add under an answer after it was given (memories saved, skills updated).
    Learned { chat: String, at: DateTime<Local>, notes: Vec<String> },
    /// The My Device project finished refreshing.
    DeviceDone(Result<(), String>),
}

/// Everything that can happen, funnelled into the core's one channel.
pub enum Ev {
    Msg(Msg),
    Hotkey(HotkeyEvent),
    Speech(SpeechEvent),
    Ui(UiAction),
    Claude(claude::Status),
    Voices(Vec<String>),
    Snapshot(Sender<Value>),
    /// Computer control asking whether it may act (control.rs, bridge.rs).
    Control(ControlReq),
}

/// What the windows and the menu-bar menu ask for.
#[derive(Deserialize, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiAction {
    Send { text: String },
    AskScreen {
        #[serde(default)]
        source: Option<String>,
    },
    ToggleListen,
    ToggleChat,
    ShowChat { show: bool },
    ToggleAll,
    Stop,
    NewChat {
        #[serde(default)]
        project: Option<String>,
    },
    OpenChat { id: String },
    DeleteChat { id: String },
    RenameChat { id: String, title: String },
    /// Change how the open chat works. `project`: "" takes it out of its project.
    SetChatOptions {
        #[serde(default)]
        access: Option<Access>,
        #[serde(default)]
        memory: Option<bool>,
        #[serde(default)]
        project: Option<String>,
        #[serde(default)]
        skills: Option<Vec<String>>,
        /// "" goes back to the model in Settings.
        #[serde(default)]
        model: Option<String>,
        /// "" goes back to the reasoning level in Settings.
        #[serde(default)]
        effort: Option<String>,
    },
    /// Rewind to the question at `index` and ask it again as `text`.
    EditMessage { index: usize, text: String },
    /// Ask the question behind the answer at `index` again.
    Regenerate { index: usize },
    SaveProject {
        project: Value,
        #[serde(default)]
        context: Option<String>,
    },
    DeleteProject { id: String },
    RefreshDevice,
    SaveSkill { skill: Value },
    DeleteSkill { slug: String },
    RevertSkill { slug: String, version: String },
    SaveMemory { note: Value },
    DeleteMemory { scope: String, name: String },
    ForgetAll { scope: String },
    SaveSettings { settings: Settings },
    RunJob { id: String },
    DeleteJob { id: String },
    ReadJob { id: String },
    CreateJob { title: String, brief: String, schedule: Schedule },
    SetInvisible { on: bool },
    SetLaunchAtLogin { on: bool },
    CheckClaude,
    ClaudeLogin,
    OpenSettings { page: Option<String> },
    OpenPermission { pane: String },
    OpenJobsFolder,
    OpenJob { id: String },
    OpenUrl { url: String },
    MicTest,
    TestSound,
    ResetPosition,
    PillMoved,
    ChatResize { height: f64 },
    ChatResetSize,
    /// The History view (with jobs) on or off.
    Expand { on: bool },
    /// "bar" (collapsed), "chat" or "history".
    SetView { view: String },
    /// The Modes menu opened or closed (the collapsed bar makes room for it).
    MenuOpen { open: bool },
    /// A toolbar tooltip opened or closed (the widget makes room for it below the panel).
    TipOpen { open: bool },
    /// ⌘ + an arrow key while the widget has the keyboard: move it this many points.
    Nudge { dx: f64, dy: f64 },
    /// The settings window closed.
    SettingsClosed,
    /// Send the screen with typed questions or not.
    SetUseScreen { on: bool },
    /// Ask the last question again (after an error).
    Retry,
    DismissError,
    CopyText { text: String },
    /// The person's answer to an approval card: "allow", "allow_all" or "deny".
    Approve { answer: String },
    HideMenu,
    MenuResize { height: f64 },
    Quit,
}

/// A request that may operate the computer.
struct ControlTurn {
    steps: Vec<String>,
    allow_all: bool,
    cancel: Arc<AtomicBool>,
    /// The chat was tucked away for the first action; bring it back with the answer.
    reopen_chat: bool,
}

/// An action waiting for the person's OK.
struct PendingApproval {
    desc: String,
    caption: String,
    risky: bool,
    at: Option<(f32, f32)>,
    reply: Sender<Gate>,
}

/// Clears actions with the core from inside the app (API-key brains, agent.rs).
struct CoreGate(Sender<Ev>);

impl Gatekeeper for CoreGate {
    fn begin(&self, tool: &str, desc: &str, caption: &str, risky: bool, at: Option<(f32, f32)>) -> Gate {
        let (tx, rx) = channel();
        let req = ControlReq::Begin { tool: tool.into(), desc: desc.into(), caption: caption.into(), risky, at, reply: tx };
        if self.0.send(Ev::Control(req)).is_err() {
            return Gate::Stop("Iris is closing.".into());
        }
        rx.recv().unwrap_or(Gate::Stop("The request was stopped.".into()))
    }
    fn end(&self) {
        let _ = self.0.send(Ev::Control(ControlReq::End));
    }
    fn hide(&self) {
        let (tx, rx) = channel();
        let _ = self.0.send(Ev::Control(ControlReq::Hide { reply: tx }));
        let _ = rx.recv_timeout(Duration::from_secs(2));
    }
    fn note(&self, desc: &str) {
        let _ = self.0.send(Ev::Control(ControlReq::Note { desc: desc.into() }));
    }
}

/// The chips under an answer: what it did, at most a handful.
fn step_notes(steps: &[String]) -> Vec<String> {
    const SHOWN: usize = 6;
    let mut v: Vec<String> = steps.iter().take(SHOWN).cloned().collect();
    if steps.len() > SHOWN {
        v.push(format!("+{} more actions", steps.len() - SHOWN));
    }
    v
}

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Phase {
    Idle,
    Listening,
    Thinking,
    Speaking,
}

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Purpose {
    None,
    Talk,
    Dictate,
    MicTest,
}

/// What the widget shows: the collapsed bar, the chat, or History (chats and jobs).
#[derive(PartialEq, Clone, Copy, Debug)]
pub enum View {
    Bar,
    Chat,
    History,
}

impl View {
    fn name(self) -> &'static str {
        match self {
            View::Bar => "bar",
            View::Chat => "chat",
            View::History => "history",
        }
    }
}

struct Current {
    beats: Vec<Beat>,
    marks: Vec<Option<Mark>>,
    point: Option<((f32, f32), String)>,
}

struct Guide {
    task: String,
    label: String,
    center: (f32, f32),
    r: f32,
    rounds: u32,
    history: Vec<String>,
    fire_at: Option<Instant>,
}

/// History for the thinking model: alternating turns, oldest first, ending with the new ask.
fn build_history(chat: &[ChatItem], new_user: &str) -> Vec<Turn> {
    let mut turns: Vec<Turn> = Vec::new();
    for c in chat.iter().rev().take(12).rev() {
        let mut text = c.text.clone();
        if !c.notes.is_empty() {
            text.push_str(&format!(" ({})", c.notes.join("; ")));
        }
        match turns.last_mut() {
            Some(last) if last.user == c.user => {
                last.text.push('\n');
                last.text.push_str(&text);
            }
            _ => turns.push(Turn { user: c.user, text }),
        }
    }
    while turns.first().map(|t| !t.user).unwrap_or(false) {
        turns.remove(0);
    }
    match turns.last_mut() {
        Some(last) if last.user => {
            last.text.push('\n');
            last.text.push_str(new_user);
        }
        _ => turns.push(Turn { user: true, text: new_user.to_string() }),
    }
    turns
}

/// One line per answered question in turns.log (in the data folder): where the time went.
struct TurnLog<'a> {
    chat: &'a str,
    turn: u64,
    model: &'a str,
    effort: &'a str,
    engine: &'a str,
    capture_ms: u128,
    prefetch_ms: Option<u128>,
    stats: &'a crate::agent::Stats,
    total_ms: u128,
    ok: bool,
}

fn log_turn(l: &TurnLog) {
    use std::io::Write;
    let line = format!(
        "{} chat={} turn={} engine={} model={} effort={} capture={}ms prefetch={} first_token={} rounds={} tools={}ms cached={} total={}ms {}\n",
        Local::now().format("%Y-%m-%d %H:%M:%S"),
        l.chat,
        l.turn,
        l.engine,
        if l.model.is_empty() { "default" } else { l.model },
        if l.effort.is_empty() { "default" } else { l.effort },
        l.capture_ms,
        l.prefetch_ms.map_or("-".into(), |m| format!("{m}ms")),
        l.stats.first_token_ms.map_or("-".into(), |m| format!("{m}ms")),
        l.stats.rounds,
        l.stats.tool_ms,
        l.stats.cached_tokens,
        l.total_ms,
        if l.ok { "ok" } else { "failed" },
    );
    let path = paths::data_dir().join("turns.log");
    // keep it from growing without end
    if std::fs::metadata(&path).map_or(false, |m| m.len() > 2_000_000) {
        let _ = std::fs::rename(&path, paths::data_dir().join("turns.old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = f.write_all(line.as_bytes());
    }
}

pub fn copy_text(text: &str) {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        let _ = cb.set_text(text.to_string());
    }
}

/// Hides reply tags while an answer is still streaming in.
fn strip_tags(raw: &str) -> String {
    let mut out = String::new();
    let mut in_type = false;
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("<<<") {
            in_type = true;
        }
        if in_type {
            if t.ends_with(">>>") {
                in_type = false;
            }
            continue;
        }
        if t.starts_with("NEXT:") || t.starts_with("[JOB:") || t.starts_with("[POINT:") {
            continue;
        }
        let mut l = t.to_string();
        if l.starts_with('[') {
            match l.find(']') {
                Some(i) => l = l[i + 1..].trim().to_string(),
                None => continue, // a tag still arriving
            }
        }
        if !l.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&l);
        }
    }
    out
}

pub struct Core {
    app: AppHandle,
    pub settings: Settings,
    tx: Sender<Ev>,
    hk_cfg: Arc<Mutex<hotkeys::Config>>,
    sp_tx: Sender<SpeechEvent>,
    speaker: Speaker,
    speech_gen: u64,
    recorder: Recorder,
    purpose: Purpose,
    phase: Phase,
    turn: u64,
    chat: Chat,
    chats: Vec<ChatSummary>,
    /// Projects and skills for the chat's pickers (refreshed when the library changes).
    projects: Vec<Value>,
    skills: Vec<Value>,
    refreshing_device: bool,
    current: Option<Current>,
    guide: Option<Guide>,
    release_at: Option<Instant>,
    fade_at: Option<Instant>,
    mic_test_until: Option<Instant>,
    /// Mirror of where the overlay's companion is parked (for picking the display).
    parked: Option<(f32, f32)>,
    any_marks: bool,
    overlay_display: Rect,
    jobs: Vec<Job>,
    running_jobs: Vec<String>,
    view: View,
    /// The Modes menu is open (the bar is taller while it is).
    menu_open: bool,
    /// A toolbar tooltip is showing (the window grows so it can sit under the panel).
    tip_open: bool,
    /// Settings tucked the widget away; it comes back when Settings closes.
    restore_after_settings: bool,
    /// The widget is hidden (⌘\, or tucked away while acting on the Mac).
    hidden_all: bool,
    chat_height: f64,
    /// Why the last question failed, shown in the error banner until dismissed or retried.
    turn_error: Option<String>,
    claude: claude::Status,
    claude_checked: bool,
    voices: Vec<String>,
    launch_at_login: bool,
    last_error: Option<String>,
    streaming: Option<String>,
    dirty: bool,
    last_tick: Instant,
    last_display_check: Instant,
    last_tray: String,
    last_mode: &'static str,
    control: Option<ControlTurn>,
    /// What the current request has done so far (searches, files read, actions), shown live.
    steps: Vec<String>,
    /// Stops the request that's running (Esc, a new question).
    cancel: Arc<AtomicBool>,
    approval: Option<PendingApproval>,
    /// The last app in front that wasn't this one, to hand the keyboard back to.
    last_external_app: Option<i32>,
    last_space: u64,
}

impl Core {
    pub fn new(app: AppHandle, tx: Sender<Ev>) -> Self {
        let mut settings = Settings::load();
        let hk_cfg = Arc::new(Mutex::new(hotkeys::Config { talk: settings.push_to_talk, dictate: settings.dictation }));
        chats::migrate_legacy();
        projects::seed_defaults();
        library::clean_runs();
        let all = chats::load_all();
        let chats: Vec<ChatSummary> = all.iter().map(Chat::summary).collect();
        let chat = all.into_iter().next().unwrap_or_else(|| Chat::new(settings.default_access, settings.default_memory, None, Vec::new()));
        let jobs = jobs::load_all(&settings.jobs_folder);
        // start at login, once, the first time; after that it's a toggle. The first run also
        // opens Settings on Permissions, since little works until macOS allows it.
        let autolaunch = app.autolaunch();
        if !settings.did_set_login {
            let _ = autolaunch.enable();
            settings.did_set_login = true;
            settings.save();
            // once the windows are up
            let ftx = tx.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(1500));
                let _ = ftx.send(Ev::Ui(UiAction::OpenSettings { page: Some("permissions".into()) }));
            });
        }
        let launch_at_login = autolaunch.is_enabled().unwrap_or(false);
        if launch_at_login {
            // rewrite the login item so it points at this copy if the app was moved
            let _ = autolaunch.enable();
        }
        let (sp_tx, sp_rx) = channel::<SpeechEvent>();
        let fwd = tx.clone();
        std::thread::spawn(move || {
            for e in sp_rx {
                if fwd.send(Ev::Speech(e)).is_err() {
                    break;
                }
            }
        });
        let (mx, my) = macos::cursor();
        Self {
            app,
            settings,
            tx,
            hk_cfg,
            sp_tx,
            speaker: Speaker::default(),
            speech_gen: u64::MAX,
            recorder: Recorder::default(),
            purpose: Purpose::None,
            phase: Phase::Idle,
            turn: 0,
            chat,
            chats,
            projects: Vec::new(),
            skills: Vec::new(),
            refreshing_device: false,
            current: None,
            guide: None,
            release_at: None,
            fade_at: None,
            mic_test_until: None,
            parked: None,
            any_marks: false,
            overlay_display: macos::display_at(mx, my).1,
            jobs,
            running_jobs: Vec::new(),
            view: View::Bar,
            menu_open: false,
            tip_open: false,
            restore_after_settings: false,
            hidden_all: false,
            chat_height: 500.0,
            turn_error: None,
            claude: claude::Status { models: claude::model_catalogue(&[]), ..Default::default() },
            claude_checked: false,
            voices: Vec::new(),
            launch_at_login,
            last_error: None,
            streaming: None,
            dirty: true,
            last_tick: Instant::now(),
            last_display_check: Instant::now(),
            last_tray: String::new(),
            last_mode: "",
            control: None,
            steps: Vec::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            approval: None,
            last_external_app: None,
            last_space: macos::active_space(),
        }
    }

    /// Starts the background helpers, then runs the event loop forever.
    pub fn run(mut self, rx: Receiver<Ev>) {
        let (htx, hrx) = channel();
        // keys the assistant held before a restart are still down
        macos::set_holding_keys(!input::held_keys().is_empty());
        hotkeys::spawn(self.hk_cfg.clone(), htx);
        let fwd = self.tx.clone();
        std::thread::spawn(move || {
            for e in hrx {
                if fwd.send(Ev::Hotkey(e)).is_err() {
                    break;
                }
            }
        });
        self.check_claude();
        let fwd = self.tx.clone();
        std::thread::spawn(move || {
            let out = std::process::Command::new("say").args(["-v", "?"]).output();
            let voices: Vec<String> = out
                .map(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .filter(|l| l.contains("en_") || l.contains("en-"))
                        .filter_map(|l| l.split("  ").next().map(|n| n.trim().to_string()))
                        .filter(|n| !n.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let _ = fwd.send(Ev::Voices(voices));
        });
        windows::setup(&self.app, self.settings.invisible);
        windows::set_app_icon(&self.app, self.settings.app_icon, self.settings.app_icon != crate::settings::AppIcon::default());
        // the collapsed bar is always there (⌘\ hides it)
        self.show_widget(false);
        self.refresh_library();
        // the My Device project fills itself in the first time
        if projects::context(projects::MY_DEVICE).contains("Not scanned yet") && self.settings.brain_ready() {
            self.refresh_device(false);
        }
        if (self.settings.read_screen_text || self.settings.scroll_to_see) && !macos::accessibility_trusted() {
            // reading whole windows needs Accessibility: let macOS ask for it
            std::thread::spawn(look::ask_permission);
        }
        self.send_overlay_style();
        self.ov(json!({"t": "display", "x": self.overlay_display.x, "y": self.overlay_display.y, "w": self.overlay_display.w, "h": self.overlay_display.h}));
        windows::move_overlay(&self.app, self.overlay_display);
        self.cue(Sfx::Boot);

        loop {
            let busy = self.phase != Phase::Idle || self.purpose != Purpose::None;
            let wait = if busy { Duration::from_millis(40) } else { Duration::from_millis(120) };
            match rx.recv_timeout(wait) {
                Ok(ev) => {
                    self.handle(ev);
                    while let Ok(ev) = rx.try_recv() {
                        self.handle(ev);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            self.tick();
            if self.dirty {
                self.dirty = false;
                self.emit_state();
            }
        }
    }

    // ------------------------------------------------------------------ plumbing

    fn ov(&self, v: Value) {
        let _ = self.app.emit_to("overlay", "overlay", v);
    }

    fn cue(&self, s: Sfx) {
        if self.settings.sounds {
            sounds::play(s);
        }
    }

    fn toast(&mut self, text: impl Into<String>) {
        let t = text.into();
        self.last_error = Some(t.clone());
        self.ov(json!({"t": "toast", "text": t}));
        let _ = self.app.emit("toast", &t);
        self.dirty = true;
    }

    fn color(&self) -> [u8; 3] {
        self.settings.cursor_color.rgb()
    }

    fn send_overlay_style(&self) {
        self.ov(json!({
            "t": "style",
            "color": self.color(),
            "hideCursor": self.settings.hide_cursor,
            "subtitles": self.settings.subtitles,
        }));
    }

    fn phase_name(&self) -> &'static str {
        match self.phase {
            Phase::Idle => "idle",
            Phase::Listening => "listening",
            Phase::Thinking => "thinking",
            Phase::Speaking => "speaking",
        }
    }

    fn snapshot(&self) -> Value {
        json!({
            "phase": self.phase_name(),
            "purpose": format!("{:?}", self.purpose).to_lowercase(),
            "showChat": !self.hidden_all,
            "expanded": self.view == View::History,
            "view": self.view.name(),
            "menuOpen": self.menu_open,
            "panelHeight": self.panel_height(),
            "turnError": self.turn_error,
            "chat": self.chat.items,
            "chatMeta": {
                "id": self.chat.id, "title": self.chat.display_title(), "project": self.chat.project,
                "access": self.chat.access, "memory": self.chat.memory, "skills": self.chat.skills,
                "model": self.chat.model, "effort": self.chat.effort,
            },
            "chats": self.chats,
            "projects": self.projects,
            "skills": self.skills,
            "fullAccessReady": control::controls_mac(&self.settings),
            "refreshingDevice": self.refreshing_device,
            "streaming": self.streaming,
            "jobs": self.jobs,
            "runningJobs": self.running_jobs,
            "settings": self.settings,
            "claude": self.claude,
            "claudeChecked": self.claude_checked,
            "voices": self.voices,
            "launchAtLogin": self.launch_at_login,
            "lastError": self.last_error,
            "earsOnDevice": !self.settings.use_openai_ears(),
            "sttReady": stt::ready(&self.settings),
            "accessibility": macos::accessibility_trusted(),
            "version": format!("{} ({})", env!("CARGO_PKG_VERSION"), crate::bridge::built_label()),
            "overlayDisplay": {"x": self.overlay_display.x, "y": self.overlay_display.y, "w": self.overlay_display.w, "h": self.overlay_display.h},
            "control": {
                "acting": self.control.as_ref().map_or(false, |c| !c.steps.is_empty()),
                "steps": self.steps,
                "approval": self.approval.as_ref().map(|a| json!({"desc": a.desc, "risky": a.risky})),
            },
        })
    }

    fn emit_state(&mut self) {
        let _ = self.app.emit("state", self.snapshot());
        let key = format!("{}{}{}{}", self.phase_name(), self.settings.invisible, self.launch_at_login, self.hidden_all);
        if key != self.last_tray {
            self.last_tray = key;
            tray::update(
                &self.app,
                tray::TrayState {
                    busy: self.phase != Phase::Idle,
                    listening: self.purpose == Purpose::Talk,
                    show_chat: !self.hidden_all,
                    invisible: self.settings.invisible,
                    launch_at_login: self.launch_at_login,
                },
            );
        }
    }

    /// Saves the open chat and puts it at the top of the history.
    fn save_chat(&mut self) {
        self.chat.save();
        self.chats.retain(|c| c.id != self.chat.id);
        if !self.chat.items.is_empty() {
            self.chats.insert(0, self.chat.summary());
        }
        self.dirty = true;
    }

    fn push_chat(&mut self, user: bool, text: String, notes: Vec<String>, next: Vec<String>, screen: bool) {
        self.chat.items.push(ChatItem { user, text, notes, next, at: Local::now(), screen });
        self.chat.updated = Local::now();
        self.save_chat();
    }

    /// Projects and skills for the pickers, re-read after the library changed.
    fn refresh_library(&mut self) {
        self.projects = projects::load_all()
            .iter()
            .map(|p| json!({"id": p.id, "name": p.name, "description": p.description, "skills": p.skills, "memory_default": p.memory_default, "apis": p.apis.len()}))
            .collect();
        self.skills = skills::load_all()
            .iter()
            .map(|s| json!({"slug": s.slug, "name": s.name, "description": s.description, "auto_update": s.auto_update}))
            .collect();
        let _ = self.app.emit("library", ());
        self.dirty = true;
    }

    fn new_chat(&mut self, project: Option<String>) {
        self.stop_everything();
        let project = project.filter(|p| projects::load(p).is_some());
        let memory = project.as_deref().and_then(projects::load).map_or(self.settings.default_memory, |p| p.memory_default);
        self.chat = Chat::new(self.settings.default_access, memory, project, Vec::new());
        self.dirty = true;
    }

    fn open_chat(&mut self, id: &str) {
        if id == self.chat.id {
            return;
        }
        if let Some(c) = chats::load(id) {
            self.stop_everything();
            self.chat = c;
            self.dirty = true;
        }
    }

    /// Changes a saved chat that may or may not be the open one.
    fn edit_chat(&mut self, id: &str, f: impl FnOnce(&mut Chat)) {
        if id == self.chat.id {
            f(&mut self.chat);
            self.save_chat();
        } else if let Some(mut c) = chats::load(id) {
            f(&mut c);
            c.save();
            if let Some(sum) = self.chats.iter_mut().find(|s| s.id == id) {
                *sum = c.summary();
            }
            self.dirty = true;
        }
    }

    /// After an answer: name the chat, note what's worth remembering, and let auto-updating
    /// skills learn from it. All in the background; results come back as `Msg::Learned`.
    fn after_answer(&mut self, question: String, answer: String, loaded_skills: Vec<String>, saved_memory: bool) {
        if question.trim().is_empty() || answer.trim().is_empty() || !self.settings.brain_ready() {
            return;
        }
        let chat = self.chat.id.clone();
        let at = self.chat.items.last().map(|i| i.at).unwrap_or_else(Local::now);
        let project = self.chat.project.clone();
        if !self.chat.titled {
            let (s, tx, chat, q, a) = (self.settings.clone(), self.tx.clone(), chat.clone(), question.clone(), answer.clone());
            std::thread::spawn(move || {
                let text = format!("User: {}\nAssistant: {}", q.chars().take(1500).collect::<String>(), a.chars().take(1500).collect::<String>());
                if let Ok(raw) = ai::think(&s, true, chats::TITLE_PROMPT, &[Turn { user: true, text }], &[], 60) {
                    let title = chats::clean_title(&raw);
                    if !title.is_empty() {
                        let _ = tx.send(Ev::Msg(Msg::Titled { chat, title }));
                    }
                }
            });
        }
        // (when the model already saved a memory itself this turn, the extra pass would only echo it)
        if self.chat.memory && self.settings.learn_from_chats && !saved_memory {
            let (s, tx, chat, q, a, project) = (self.settings.clone(), self.tx.clone(), chat.clone(), question.clone(), answer.clone(), project.clone());
            std::thread::spawn(move || {
                let input = memory::learn_input(project.as_deref(), &q, &a);
                let Ok(raw) = ai::think(&s, true, memory::LEARN_PROMPT, &[Turn { user: true, text: input }], &[], 1500) else { return };
                let notes = memory::json_in(&raw).map(|v| memory::apply_ops(&v, project.as_deref())).unwrap_or_default();
                if !notes.is_empty() {
                    let _ = tx.send(Ev::Msg(Msg::Learned { chat, at, notes }));
                }
            });
        }
        // auto-updating skills that were attached or loaded this turn
        let mut slugs: Vec<String> = self.chat.skills.clone();
        if let Some(p) = project.as_deref().and_then(projects::load) {
            slugs.extend(p.skills);
        }
        slugs.extend(loaded_skills);
        slugs.sort();
        slugs.dedup();
        for slug in slugs {
            let Some(sk) = skills::load(&slug).filter(|k| k.auto_update) else { continue };
            let (s, tx, chat, q, a) = (self.settings.clone(), self.tx.clone(), chat.clone(), question.clone(), answer.clone());
            std::thread::spawn(move || {
                let input = skills::update_input(&sk, &q, &a);
                let Ok(raw) = ai::think(&s, false, skills::UPDATE_PROMPT, &[Turn { user: true, text: input }], &[], 8000) else { return };
                if let Some(reason) = skills::apply_update(&sk.slug, &raw) {
                    let _ = tx.send(Ev::Msg(Msg::Learned { chat, at, notes: vec![format!("updated skill {}: {reason}", sk.name)] }));
                }
            });
        }
    }

    fn refresh_device(&mut self, tell: bool) {
        if self.refreshing_device {
            return;
        }
        self.refreshing_device = true;
        self.dirty = true;
        if tell {
            self.ov(json!({"t": "toast", "text": "Looking over this Mac for the My Device project…"}));
        }
        let (s, tx) = (self.settings.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Ev::Msg(Msg::DeviceDone(device::refresh(&s))));
        });
    }

    fn check_claude(&self) {
        let s = self.settings.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Ev::Claude(claude::status(&s)));
        });
    }

    /// The widget's height for what it shows (it grows downward from the bar).
    /// The panel itself, without the room made for a menu or a tooltip.
    fn panel_height(&self) -> f64 {
        match self.view {
            View::History => 760.0,
            View::Chat => self.chat_height,
            View::Bar if self.settings.invisible => 120.0,
            View::Bar => 104.0,
        }
    }

    /// The window: the panel, plus room below it for the Modes menu or a toolbar tooltip.
    fn widget_height(&self) -> f64 {
        let panel = self.panel_height();
        let h = if self.view == View::Bar && self.menu_open { panel.max(500.0) } else { panel };
        if self.tip_open { h + TIP_ROOM } else { h }
    }

    /// Puts the widget on screen. `focus` gives it the keyboard (and the input the caret).
    fn show_widget(&mut self, focus: bool) {
        self.hidden_all = false;
        self.restore_after_settings = false;
        windows::show_widget(&self.app, self.widget_height(), focus);
        if focus {
            let _ = self.app.emit_to("chat", "focus-input", ());
        }
        self.dirty = true;
    }

    fn hide_widget(&mut self) {
        self.hidden_all = true;
        self.menu_open = false;
        self.tip_open = false;
        windows::set_all_hidden(&self.app, true);
        self.cue(Sfx::Close);
        self.dirty = true;
    }

    fn set_view(&mut self, v: View) {
        self.menu_open = false;
        self.view = v;
        if !self.hidden_all {
            windows::set_widget_height(&self.app, self.widget_height());
        }
        self.dirty = true;
    }

    // ------------------------------------------------------------------ events

    fn handle(&mut self, ev: Ev) {
        match ev {
            Ev::Msg(m) => self.on_msg(m),
            Ev::Hotkey(h) => self.handle_hotkey(h),
            Ev::Speech(e) => match e {
                SpeechEvent::LineStart { gen, index, secs } if gen == self.speech_gen => self.on_line_start(index, secs),
                SpeechEvent::Finished { gen } if gen == self.speech_gen => self.on_speech_finished(),
                SpeechEvent::Error(e) => {
                    self.last_error = Some(format!("Voice: {e} (used the Mac's voice instead)"));
                    self.dirty = true;
                }
                _ => {}
            },
            Ev::Ui(a) => self.on_ui(a),
            Ev::Claude(st) => {
                self.claude = st;
                self.claude_checked = true;
                self.dirty = true;
            }
            Ev::Voices(v) => {
                self.voices = v;
                self.dirty = true;
            }
            Ev::Snapshot(reply) => {
                let _ = reply.send(self.snapshot());
            }
            Ev::Control(r) => self.on_control(r),
        }
    }

    fn on_msg(&mut self, m: Msg) {
        match m {
            Msg::Heard { turn, text } => {
                if turn == self.turn {
                    self.push_chat(true, text, vec![], vec![], true);
                }
            }
            Msg::Partial { turn, text } => {
                if turn == self.turn {
                    let shown = strip_tags(&text);
                    self.streaming = Some(shown.clone());
                    let _ = self.app.emit("delta", json!({"text": shown}));
                }
            }
            Msg::Answer { turn, result, shots, voice, task, mut looked, used } => {
                if turn == self.turn {
                    self.streaming = None;
                    let _ = self.app.emit("delta", json!({"text": null}));
                    let ctl = self.control.take();
                    self.deny_pending("The request finished.");
                    looked.extend(step_notes(&std::mem::take(&mut self.steps)));
                    self.handle_answer(result, shots, voice, task, looked, used);
                    if ctl.map_or(false, |c| c.reopen_chat) {
                        // the app it worked in keeps the keyboard (and any keys still held)
                        self.show_widget(false);
                    }
                    self.dirty = true;
                }
            }
            Msg::Dictated(r) => {
                self.phase = Phase::Idle;
                self.dirty = true;
                match r {
                    Ok(t) => self.insert_dictation(t),
                    Err(e) => {
                        self.cue(Sfx::Nope);
                        self.toast(format!("Dictation failed. {e}"));
                    }
                }
            }
            Msg::MicTest(r) => {
                self.phase = Phase::Idle;
                self.dirty = true;
                match r {
                    Ok(t) if t.trim().is_empty() => self.toast("The mic works, but I didn't catch any words."),
                    Ok(t) => self.toast(format!("I heard: \"{t}\"")),
                    Err(e) => self.toast(e),
                }
            }
            Msg::JobDone { id, result } => self.job_done(id, result),
            Msg::Titled { chat, title } => self.edit_chat(&chat, |c| {
                c.title = title;
                c.titled = true;
            }),
            Msg::Learned { chat, at, notes } => {
                self.edit_chat(&chat, |c| {
                    if let Some(i) = c.items.iter_mut().find(|i| !i.user && i.at == at) {
                        i.notes.extend(notes);
                    }
                });
            }
            Msg::DeviceDone(r) => {
                self.refreshing_device = false;
                self.refresh_library();
                match r {
                    Ok(()) => self.ov(json!({"t": "toast", "text": "My Device is up to date."})),
                    Err(e) => self.toast(format!("Couldn't refresh My Device: {e}")),
                }
            }
        }
    }

    fn on_ui(&mut self, a: UiAction) {
        match a {
            UiAction::Send { text } => {
                if !text.trim().is_empty() {
                    self.send_typed(text.trim().to_string());
                }
            }
            UiAction::AskScreen { source } => {
                shortcuts::log_line(&format!("ask_screen source={}", source.as_deref().unwrap_or("unknown")));
                if self.hidden_all {
                    self.show_widget(false);
                }
                self.send_typed("Look at my screen and help me with what I'm doing right now.".into());
            }
            UiAction::ToggleListen => {
                if self.purpose == Purpose::Talk {
                    self.finish_listening(Purpose::Talk);
                } else if self.purpose == Purpose::None {
                    self.start_listening(Purpose::Talk);
                }
            }
            UiAction::ToggleChat | UiAction::ToggleAll => {
                if self.hidden_all {
                    self.cue(Sfx::Open);
                    self.show_widget(true);
                } else {
                    self.hide_widget();
                }
            }
            UiAction::ShowChat { show } => {
                if show {
                    self.show_widget(true);
                } else {
                    self.hide_widget();
                }
            }
            UiAction::Stop => self.stop_everything(),
            UiAction::NewChat { project } => {
                self.new_chat(project);
                // like ⌘R: back to the bar
                self.turn_error = None;
                self.set_view(View::Bar);
            }
            UiAction::OpenChat { id } => {
                self.open_chat(&id);
                self.set_view(View::Chat);
            }
            UiAction::DeleteChat { id } => {
                chats::delete(&id);
                self.chats.retain(|c| c.id != id);
                if id == self.chat.id {
                    let project = self.chat.project.clone();
                    self.new_chat(project);
                }
                self.dirty = true;
            }
            UiAction::RenameChat { id, title } => {
                let title = chats::clean_title(&title);
                if !title.is_empty() {
                    self.edit_chat(&id, |c| {
                        c.title = title;
                        c.titled = true;
                    });
                }
            }
            UiAction::SetChatOptions { access, memory, project, skills, model, effort } => {
                if let Some(m) = model {
                    self.chat.model = m.trim().to_string();
                }
                if let Some(e) = effort {
                    let e = e.trim().to_lowercase();
                    self.chat.effort = if claude::EFFORTS.contains(&e.as_str()) { e } else { String::new() };
                }
                if let Some(a) = access {
                    self.chat.access = a;
                }
                if let Some(m) = memory {
                    self.chat.memory = m;
                }
                if let Some(p) = project {
                    self.chat.project = Some(p).filter(|p| !p.is_empty() && projects::load(p).is_some());
                }
                if let Some(k) = skills {
                    self.chat.skills = k;
                }
                self.save_chat();
            }
            UiAction::EditMessage { index, text } => {
                if self.chat.items.get(index).is_some_and(|i| i.user) && !text.trim().is_empty() {
                    self.stop_everything();
                    self.chat.rewind(index);
                    self.save_chat();
                    self.send_typed(text.trim().to_string());
                }
            }
            UiAction::Regenerate { index } => {
                if let Some((q, text)) = self.chat.question_before(index) {
                    self.stop_everything();
                    self.chat.rewind(q);
                    self.save_chat();
                    self.send_typed(text);
                }
            }
            UiAction::SaveProject { project, context } => {
                match serde_json::from_value::<projects::Project>(project).map_err(|e| e.to_string()).and_then(|p| projects::save(p, context.as_deref())) {
                    Ok(_) => self.refresh_library(),
                    Err(e) => self.toast(format!("Couldn't save the project: {e}")),
                }
            }
            UiAction::DeleteProject { id } => {
                projects::delete(&id);
                if self.chat.project.as_deref() == Some(id.as_str()) {
                    self.chat.project = None;
                    self.save_chat();
                }
                self.refresh_library();
            }
            UiAction::RefreshDevice => self.refresh_device(true),
            UiAction::SaveSkill { skill } => {
                let get = |k: &str| skill[k].as_str().unwrap_or("").trim().to_string();
                let sk = skills::Skill {
                    slug: get("slug"),
                    name: get("name"),
                    description: get("description"),
                    auto_update: skill["auto_update"].as_bool().unwrap_or(false),
                    updated: Local::now(),
                    body: skill["body"].as_str().unwrap_or("").to_string(),
                };
                match skills::save(sk) {
                    Ok(_) => self.refresh_library(),
                    Err(e) => self.toast(format!("Couldn't save the skill: {e}")),
                }
            }
            UiAction::DeleteSkill { slug } => {
                skills::delete(&slug);
                self.chat.skills.retain(|k| *k != slug);
                self.refresh_library();
            }
            UiAction::RevertSkill { slug, version } => match skills::revert(&slug, &version) {
                Ok(()) => self.refresh_library(),
                Err(e) => self.toast(e),
            },
            UiAction::SaveMemory { note } => {
                let get = |k: &str| note[k].as_str().unwrap_or("").trim().to_string();
                let scope = get("scope");
                let old = memory::load(&scope).into_iter().find(|n| n.name == memory::slug(&get("name")));
                let n = memory::Note {
                    name: get("name"),
                    description: get("description"),
                    kind: Some(get("type")).filter(|k| memory::KINDS.contains(&k.as_str())).unwrap_or_else(|| "fact".into()),
                    updated: Local::now(),
                    uses: old.map_or(0, |o| o.uses),
                    body: get("body"),
                    scope,
                };
                if let Err(e) = memory::save(&n) {
                    self.toast(e);
                }
                self.refresh_library();
            }
            UiAction::DeleteMemory { scope, name } => {
                memory::forget(&scope, &name);
                self.refresh_library();
            }
            UiAction::ForgetAll { scope } => {
                memory::forget_all(&scope);
                self.refresh_library();
            }
            UiAction::SaveSettings { settings } => self.save_settings(settings),
            UiAction::RunJob { id } => self.run_job(&id),
            UiAction::DeleteJob { id } => self.delete_job(&id),
            UiAction::ReadJob { id } => {
                let folder = self.settings.jobs_folder.clone();
                if let Some(j) = self.jobs.iter_mut().find(|j| j.id == id) {
                    if j.unread {
                        j.unread = false;
                        j.save(&folder);
                        self.dirty = true;
                    }
                }
            }
            UiAction::CreateJob { title, brief, schedule } => {
                if !title.trim().is_empty() || !brief.trim().is_empty() {
                    let title = if title.trim().is_empty() { brief.chars().take(40).collect::<String>() } else { title };
                    let job = Job::new(&title, &brief, schedule);
                    job.save(&self.settings.jobs_folder);
                    let id = job.id.clone();
                    self.jobs.insert(0, job);
                    self.run_job(&id);
                    self.dirty = true;
                }
            }
            UiAction::SetInvisible { on } => {
                self.settings.invisible = on;
                self.settings.save();
                windows::set_invisible(&self.app, on);
                if !self.hidden_all {
                    windows::set_widget_height(&self.app, self.widget_height());
                }
                self.dirty = true;
            }
            UiAction::SetLaunchAtLogin { on } => {
                let al = self.app.autolaunch();
                let _ = if on { al.enable() } else { al.disable() };
                self.launch_at_login = al.is_enabled().unwrap_or(on);
                self.dirty = true;
            }
            UiAction::CheckClaude => {
                self.claude_checked = false;
                self.dirty = true;
                self.check_claude();
            }
            UiAction::ClaudeLogin => match claude::open_login(&self.settings) {
                Ok(()) => {
                    // look again every few seconds until the sign-in lands
                    let s = self.settings.clone();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        for _ in 0..60 {
                            std::thread::sleep(Duration::from_secs(4));
                            let st = claude::status(&s);
                            let done = st.signed_in;
                            let _ = tx.send(Ev::Claude(st));
                            if done {
                                break;
                            }
                        }
                    });
                }
                Err(e) => self.toast(e),
            },
            UiAction::OpenSettings { page } => {
                // Settings and the widget never sit on top of each other; it comes back on close
                if !self.hidden_all {
                    self.hidden_all = true;
                    self.menu_open = false;
                    self.tip_open = false;
                    windows::set_all_hidden(&self.app, true);
                    self.restore_after_settings = true;
                    self.dirty = true;
                }
                windows::open_settings(&self.app, page);
            }
            UiAction::SettingsClosed => {
                if self.restore_after_settings && self.hidden_all {
                    self.show_widget(false);
                }
                self.restore_after_settings = false;
            }
            UiAction::TipOpen { open } => {
                if self.tip_open != open {
                    self.tip_open = open;
                    if !self.hidden_all {
                        windows::set_widget_height(&self.app, self.widget_height());
                    }
                }
            }
            UiAction::Nudge { dx, dy } => windows::nudge(&self.app, dx, dy),
            UiAction::OpenPermission { pane } => macos::open_settings_pane(&pane),
            UiAction::OpenJobsFolder => {
                let _ = std::fs::create_dir_all(&self.settings.jobs_folder);
                macos::open_path(&self.settings.jobs_folder);
            }
            UiAction::OpenJob { id } => {
                if let Some(j) = self.jobs.iter().find(|j| j.id == id) {
                    macos::open_path(&j.folder(&self.settings.jobs_folder).to_string_lossy());
                }
            }
            UiAction::OpenUrl { url } => {
                if url.starts_with("https://") || url.starts_with("http://") {
                    macos::open_path(&url);
                }
            }
            UiAction::MicTest => {
                if self.purpose == Purpose::None {
                    self.start_listening(Purpose::MicTest);
                    self.mic_test_until = Some(Instant::now() + Duration::from_secs(3));
                }
            }
            UiAction::TestSound => sounds::play(Sfx::Test),
            UiAction::ResetPosition => windows::reset_pill(&self.app),
            UiAction::PillMoved => windows::widget_moved(&self.app),
            UiAction::ChatResize { height } => {
                self.chat_height = height.clamp(350.0, 1200.0);
                if self.view == View::Chat {
                    windows::set_widget_height(&self.app, self.chat_height);
                }
            }
            UiAction::ChatResetSize => {
                self.chat_height = 500.0;
                if self.view == View::Chat {
                    windows::set_widget_height(&self.app, self.chat_height);
                }
                self.dirty = true;
            }
            UiAction::Expand { on } => {
                if self.hidden_all {
                    self.show_widget(false);
                }
                let back = if self.chat.items.is_empty() { View::Bar } else { View::Chat };
                self.set_view(if on { View::History } else { back });
            }
            UiAction::SetView { view } => {
                let v = match view.as_str() {
                    "history" => View::History,
                    "chat" => View::Chat,
                    _ => View::Bar,
                };
                self.set_view(v);
            }
            UiAction::MenuOpen { open } => {
                self.menu_open = open;
                self.tip_open = false;
                if !self.hidden_all {
                    windows::set_widget_height(&self.app, self.widget_height());
                }
                self.dirty = true;
            }
            UiAction::SetUseScreen { on } => {
                self.settings.use_screen = on;
                self.settings.save();
                self.dirty = true;
            }
            UiAction::Retry => {
                self.turn_error = None;
                if let Some((q, text)) = self.chat.question_before(self.chat.items.len()) {
                    self.stop_everything();
                    self.chat.rewind(q);
                    self.save_chat();
                    self.send_typed(text);
                }
                self.dirty = true;
            }
            UiAction::DismissError => {
                self.turn_error = None;
                self.dirty = true;
            }
            UiAction::CopyText { text } => {
                copy_text(&text);
                self.cue(Sfx::Copy);
            }
            UiAction::Approve { answer } => self.answer_approval(&answer),
            UiAction::HideMenu => windows::hide_menu(&self.app),
            UiAction::MenuResize { height } => windows::set_menu_height(&self.app, height),
            UiAction::Quit => {
                self.speaker.stop();
                claude::stop_current();
                self.app.exit(0);
            }
        }
    }

    fn save_settings(&mut self, mut s: Settings) {
        // things only the core changes stay as they are
        s.did_set_login = self.settings.did_set_login;
        let shortcuts_changed = s.global_shortcuts != self.settings.global_shortcuts;
        let invisible_changed = s.invisible != self.settings.invisible;
        let claude_changed = s.claude_path != self.settings.claude_path;
        let icon_changed = s.app_icon != self.settings.app_icon;
        self.settings = s;
        self.settings.save();
        *self.hk_cfg.lock().unwrap() = hotkeys::Config { talk: self.settings.push_to_talk, dictate: self.settings.dictation };
        if icon_changed {
            windows::set_app_icon(&self.app, self.settings.app_icon, true);
        }
        if shortcuts_changed {
            shortcuts::apply(&self.app, self.settings.global_shortcuts);
        }
        if invisible_changed {
            windows::set_invisible(&self.app, self.settings.invisible);
            if !self.hidden_all {
                windows::set_widget_height(&self.app, self.widget_height());
            }
        }
        if claude_changed {
            self.check_claude();
        }
        self.jobs = jobs::load_all(&self.settings.jobs_folder);
        self.send_overlay_style();
        self.dirty = true;
    }

    // ------------------------------------------------------------------ turns

    fn clear_marks(&mut self) {
        self.ov(json!({"t": "clear"}));
        self.any_marks = false;
        self.parked = None;
        self.fade_at = None;
    }

    fn fly_to(&mut self, p: (f32, f32), label: String) {
        self.parked = Some(p);
        self.ov(json!({"t": "fly", "x": p.0, "y": p.1, "label": label}));
    }

    fn add_mark(&mut self, m: &Mark, delay_ms: u64) {
        self.any_marks = true;
        self.ov(json!({"t": "mark", "mark": m, "delay": delay_ms}));
        let s = match &m.kind {
            MarkKind::Ring { target: true, .. } => Sfx::Ping,
            MarkKind::Box { .. } => Sfx::Highlight,
            MarkKind::Paste { .. } => Sfx::Copy,
            _ => Sfx::Pen,
        };
        if delay_ms == 0 {
            self.cue(s);
        } else if self.settings.sounds {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(delay_ms));
                sounds::play(s);
            });
        }
    }

    fn set_mode(&mut self) {
        let mode = match (self.phase, self.purpose) {
            (Phase::Listening, Purpose::Dictate) => "dictating",
            (Phase::Listening, _) => "listening",
            (Phase::Thinking, _) => "thinking",
            (Phase::Speaking, _) => "speaking",
            _ => "idle",
        };
        if mode != self.last_mode {
            self.last_mode = mode;
            self.ov(json!({"t": "mode", "mode": mode}));
        }
    }

    /// Let go of every key the assistant is holding down.
    fn let_go_of_keys(&mut self) {
        macos::set_injecting_for(500);
        input::release_all();
        macos::set_holding_keys(false);
    }

    fn stop_everything(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some(c) = self.control.take() {
            c.cancel.store(true, Ordering::Relaxed);
        }
        if macos::holding_keys() {
            self.let_go_of_keys();
        }
        self.deny_pending("The person stopped it (Esc).");
        self.turn += 1;
        self.speaker.stop();
        claude::stop_current();
        self.recorder.cancel();
        if self.phase == Phase::Listening && self.purpose != Purpose::MicTest {
            self.cue(Sfx::VoiceCancel);
        }
        self.purpose = Purpose::None;
        self.phase = Phase::Idle;
        self.current = None;
        self.guide = None;
        self.streaming = None;
        self.steps.clear();
        let _ = self.app.emit("delta", json!({"text": null}));
        self.clear_marks();
        self.ov(json!({"t": "subtitle", "text": null}));
        self.ov(json!({"t": "release"}));
        self.dirty = true;
    }

    fn start_listening(&mut self, purpose: Purpose) {
        if purpose == Purpose::Talk {
            self.stop_everything();
        }
        if !self.settings.ears_ready() {
            self.cue(Sfx::Nope);
            self.toast("I can't hear yet: the speech helper is missing. Rebuild the app, or add an OpenAI key in Settings. Double-tap Control to type.");
            return;
        }
        if purpose == Purpose::Talk && !self.settings.brain_ready() {
            self.cue(Sfx::Nope);
            self.toast("Add a key for the thinking model in Settings first.");
            return;
        }
        match self.recorder.start() {
            Ok(()) => {
                self.purpose = purpose;
                self.phase = Phase::Listening;
                if purpose != Purpose::MicTest {
                    self.cue(Sfx::VoiceStart);
                }
                self.dirty = true;
            }
            Err(e) => {
                self.cue(Sfx::Nope);
                self.toast(e);
            }
        }
    }

    fn finish_listening(&mut self, purpose: Purpose) {
        if self.purpose != purpose {
            return;
        }
        self.purpose = Purpose::None;
        self.dirty = true;
        let Some((wav, secs)) = self.recorder.stop() else {
            self.phase = Phase::Idle;
            return;
        };
        if secs < QUICK_TAP_SECS {
            // a quick tap with no speech: ignored quietly
            self.phase = Phase::Idle;
            return;
        }
        match purpose {
            Purpose::Talk => {
                self.cue(Sfx::VoiceSend);
                self.phase = Phase::Thinking;
                self.spawn_turn(Some(wav), None, None);
            }
            Purpose::Dictate => {
                self.cue(Sfx::VoiceSend);
                self.phase = Phase::Thinking;
                let s = self.settings.clone();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let result = stt::transcribe(&s, &wav, &s.dictation_language).map(|raw| {
                        if raw.trim().is_empty() || !s.brain_ready() {
                            return raw;
                        }
                        let cleaned = ai::think(&s, true, &ai::dictation_cleanup_prompt(&s), &[Turn { user: true, text: raw.clone() }], &[], 2000)
                            .unwrap_or_else(|_| raw.clone());
                        if cleaned.trim().is_empty() { raw } else { cleaned.trim().to_string() }
                    });
                    let _ = tx.send(Ev::Msg(Msg::Dictated(result)));
                });
            }
            Purpose::MicTest => {
                self.phase = Phase::Thinking;
                let s = self.settings.clone();
                let tx = self.tx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(Ev::Msg(Msg::MicTest(stt::transcribe(&s, &wav, "auto"))));
                });
            }
            Purpose::None => self.phase = Phase::Idle,
        }
    }

    /// One question to the companion: spoken (wav), typed, or a guided follow-up.
    fn spawn_turn(&mut self, wav: Option<Vec<u8>>, typed: Option<String>, guided: Option<String>) {
        self.turn += 1;
        let turn = self.turn;
        let mut s = self.settings.clone();
        // the chat's own model and reasoning level, when it has them
        if !self.chat.model.is_empty() {
            s.claude_model = self.chat.model.clone();
        }
        if !self.chat.effort.is_empty() {
            s.claude_effort = self.chat.effort.clone();
        }
        let tx = self.tx.clone();
        let app = self.app.clone();
        let voice = typed.is_none();
        let chat = self.chat.items.clone();
        let chat_id = self.chat.id.clone();
        let (access, memory_on) = (self.chat.access, self.chat.memory);
        let project = self.chat.project.as_deref().and_then(projects::load);
        // skills attached to the chat, then the project's
        let mut attached = self.chat.skills.clone();
        for k in project.iter().flat_map(|p| p.skills.iter()) {
            if !attached.contains(k) {
                attached.push(k.clone());
            }
        }
        attached.retain(|k| skills::load(k).is_some());
        // Full Access (and Settings allow it): the computer-control tools come along
        let control_on = access == Access::FullAccess && control::controls_mac(&s);
        let ctx = RunCtx {
            run: format!("{}-{turn}", self.chat.id),
            control: control_on,
            memory: memory_on,
            project: project.as_ref().map(|p| p.id.clone()),
            skills: !skills::load_all().is_empty(),
            apis: project.as_ref().is_some_and(|p| !p.apis.is_empty()),
        };
        let reach = if control_on {
            ai::Reach::Control
        } else if ai::can_look_up(&s, &ctx) {
            ai::Reach::LookUp
        } else {
            ai::Reach::Plain
        };
        // with an endpoint the app runs the tool loop itself (agent.rs); otherwise the CLI runs it
        let direct = ai::endpoint(&s).is_some();
        let own_loop = match s.brain {
            Brain::Claude | Brain::Anthropic => direct && reach != ai::Reach::Plain,
            Brain::OpenAI => control_on,
        };
        let tools = own_loop || (s.brain == Brain::Claude && reach != ai::Reach::Plain);
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = cancel.clone();
        self.deny_pending("A new request started.");
        self.steps.clear();
        self.turn_error = None;
        self.control = control_on.then(|| ControlTurn { steps: Vec::new(), allow_all: false, cancel: cancel.clone(), reopen_chat: false });
        let use_screen = s.use_screen || guided.is_some();
        if use_screen && !s.invisible {
            // keep the companion out of the screenshot (invisibility already does this)
            self.ov(json!({"t": "hide", "ms": 450}));
        }
        self.dirty = true;
        std::thread::spawn(move || {
            let started = Instant::now();
            let send = |m: Msg| {
                let _ = tx.send(Ev::Msg(m));
            };
            let fail = |result: Result<String, String>| Msg::Answer { turn, result, shots: vec![], voice, task: String::new(), looked: vec![], used: vec![] };
            if use_screen && !s.invisible {
                std::thread::sleep(Duration::from_millis(160));
            }
            // the screenshots, then the full text of the windows, while the words are made out
            let read_text = s.read_screen_text;
            let see = std::thread::spawn(move || {
                if !use_screen {
                    return (Ok(Vec::new()), None, 0);
                }
                let t0 = Instant::now();
                let shots = screen::capture_all();
                let text = read_text.then(|| look::context(shots.as_deref().unwrap_or(&[])));
                (shots, text, t0.elapsed().as_millis())
            });
            let text = match (&typed, &wav) {
                (Some(t), _) => t.clone(),
                (None, Some(w)) => match stt::transcribe(&s, w, "auto") {
                    Ok(t) => t,
                    Err(e) => {
                        send(fail(Err(e)));
                        return;
                    }
                },
                _ => String::new(),
            };
            if text.trim().is_empty() && guided.is_none() {
                send(fail(Err(String::new())));
                return;
            }
            if guided.is_none() && wav.is_some() {
                send(Msg::Heard { turn, text: text.clone() });
            }
            // a "find my …" question: search the Mac while the screen is read
            let pre_started = Instant::now();
            let pre = (guided.is_none() && s.cap_files).then(|| {
                let q = text.clone();
                let (ptx, prx) = channel();
                std::thread::spawn(move || {
                    let _ = ptx.send(control::prefetch(&q));
                });
                prx
            });
            let (shots, screen_text, capture_ms) = see.join().unwrap_or_else(|_| (Err("capture crashed".into()), None, 0));
            // the search gets a short head start, never a long wait: without it the model searches itself
            let (files_block, prefetch_ms) = match pre {
                Some(rx) => match rx.recv_timeout(PREFETCH_BUDGET.saturating_sub(pre_started.elapsed())) {
                    Ok(b) => (b.unwrap_or_default(), Some(pre_started.elapsed().as_millis())),
                    Err(_) => (String::new(), None),
                },
                None => (String::new(), None),
            };
            let memory_block = if memory_on && guided.is_none() { memory::relevant_block(project.as_ref().map(|p| p.id.as_str()), &text) } else { String::new() };
            let (shots, screen_note) = match shots {
                Ok(s) => (s, String::new()),
                Err(e) => (vec![], format!("\n\n(Screen capture failed: {e} Answer without the screen, or ask the user to grant Screen Recording.)")),
            };
            let screen_block = match screen_text {
                Some(Ok(t)) if !t.text.trim().is_empty() => {
                    let _ = std::fs::write(paths::data_dir().join("last-screen-text.txt"), &t.text);
                    format!("<screen_text>\n{}</screen_text>\n\n", t.text)
                }
                Some(Err(e)) => format!("{}\n\n", e.note()),
                _ => String::new(),
            };
            let ask = match &guided {
                Some(g) => g.clone(),
                None => format!("{text}{screen_note}"),
            };
            let question = guided.clone().unwrap_or_else(|| text.clone());
            let tctx = TurnCtx { access, project: project.as_ref(), skills: &attached, memory: memory_on, question: &question, tools };
            let system = ai::companion_prompt(&s, voice, &tctx);
            if reach != ai::Reach::Plain {
                // tools (clicks, OCR of an area) take coordinates on these screenshots
                control::save_geometry(&shots);
            }
            let mut pictures = shots.clone();
            let mut extra = String::new();
            let mut looked: Vec<String> = Vec::new();
            let mut rounds = 0;
            let mut stats = crate::agent::Stats::default();
            let result = loop {
                let full = if extra.is_empty() {
                    format!("{screen_block}{memory_block}{files_block}{ask}")
                } else {
                    format!("{screen_block}{memory_block}{files_block}{extra}You asked for a closer look and it's above. Now answer.\n\n{ask}")
                };
                let history = build_history(&chat, &full);
                let ptx = tx.clone();
                let mut last = Instant::now() - Duration::from_secs(1);
                let asked = Instant::now();
                let mut first: Option<u128> = None;
                let mut on_text = |so_far: &str| {
                    first.get_or_insert_with(|| asked.elapsed().as_millis());
                    if last.elapsed() > Duration::from_millis(40) {
                        last = Instant::now();
                        let _ = ptx.send(Ev::Msg(Msg::Partial { turn, text: so_far.to_string() }));
                    }
                };
                let thought = if own_loop {
                    crate::agent::run(&s, &system, &history, &pictures, &ctx, &CoreGate(tx.clone()), &cancel, &mut on_text, &mut stats)
                } else {
                    stats.rounds += 1;
                    ai::think_streaming(&s, false, &system, &history, &pictures, 1500, reach, &ctx, &mut on_text)
                };
                if stats.first_token_ms.is_none() {
                    stats.first_token_ms = first;
                }
                let raw = match thought {
                    Ok(r) => r,
                    Err(e) => break Err(e),
                };
                let looks = tags::parse_looks(&raw);
                if looks.is_empty() || rounds >= 2 {
                    break Ok(raw);
                }
                rounds += 1;
                for l in looks.into_iter().take(2) {
                    match &l {
                        Look::Read(name) => {
                            send(Msg::Partial { turn, text: format!("Reading {name}…") });
                            match look::read_app(name, &shots) {
                                Ok(t) => extra.push_str(&format!("<screen_text app=\"{name}\">\n{}</screen_text>\n\n", t.text)),
                                Err(e) => extra.push_str(&format!("(Couldn't read {name}. {})\n\n", e.note())),
                            }
                        }
                        Look::Scroll { screen, x, y, pages } => {
                            if !s.scroll_to_see {
                                extra.push_str("(Scrolling is turned off in Settings; answer from what you have.)\n\n");
                                continue;
                            }
                            send(Msg::Partial { turn, text: "Scrolling for a closer look…".into() });
                            let _ = app.emit_to("overlay", "overlay", json!({"t": "hide", "ms": 800 + 700 * *pages as u64}));
                            match look::scroll_capture(&shots, *screen, *x, *y, *pages) {
                                Ok(p) => {
                                    extra.push_str(&format!("(Scrolled down {} page(s) at {x},{y}; a picture of each page comes after the screenshots. The view is back where it was.)\n\n", p.len()));
                                    pictures.extend(p);
                                }
                                Err(e) => extra.push_str(&format!("(Couldn't scroll there: {e})\n\n")),
                            }
                        }
                    }
                    looked.push(l.describe());
                }
            };
            log_turn(&TurnLog {
                chat: &chat_id,
                turn,
                model: &s.claude_model,
                effort: &s.claude_effort,
                engine: if own_loop || (direct && reach == ai::Reach::Plain) { "direct" } else { "cli" },
                capture_ms,
                prefetch_ms,
                stats: &stats,
                total_ms: started.elapsed().as_millis(),
                ok: result.is_ok(),
            });
            let task = if guided.is_some() { String::new() } else { text };
            let used = library::take_used(&ctx.run);
            send(Msg::Answer { turn, result, shots, voice, task, looked, used });
        });
    }

    fn handle_answer(&mut self, result: Result<String, String>, shots: Vec<Shot>, voice: bool, task: String, looked: Vec<String>, used: Vec<String>) {
        let raw = match result {
            Ok(r) => r,
            Err(e) if e.is_empty() => {
                self.phase = Phase::Idle;
                return;
            }
            Err(e) => {
                self.phase = Phase::Idle;
                self.cue(Sfx::Nope);
                // an error banner with Retry; a toast too when the widget isn't showing
                self.turn_error = Some(e.clone());
                if self.hidden_all {
                    self.ov(json!({"t": "toast", "text": e}));
                }
                self.dirty = true;
                return;
            }
        };
        self.cue(if voice { Sfx::VoiceReply } else { Sfx::Receive });
        let reply = tags::parse_reply(&raw);
        let mut beats = reply.beats.clone();
        if beats.iter().all(|b| b.text.is_empty()) && reply.jobs.is_empty() {
            beats.push(Beat { text: "Sorry, I couldn't get an answer just now. Try asking me again.".into(), visual: None });
        }
        // background jobs it asked for
        let mut notes: Vec<String> = looked;
        let mut loaded_skills = Vec::new();
        for u in &used {
            match u.split_once(':') {
                Some(("skill", slug)) => {
                    loaded_skills.push(slug.to_string());
                    notes.push(format!("used skill {}", skills::load(slug).map_or(slug.to_string(), |k| k.name)));
                }
                Some(("memory", d)) => notes.push(format!("remembered: {d}")),
                Some(("forgot", n)) => notes.push(format!("forgot: {n}")),
                _ => {}
            }
        }
        let mut new_jobs = Vec::new();
        for (title, brief) in &reply.jobs {
            let mut job = Job::new(title, brief, Schedule::Once);
            job.project = self.chat.project.clone();
            notes.push(format!("started a job: {}", job.title));
            job.save(&self.settings.jobs_folder);
            new_jobs.push(job.id.clone());
            self.jobs.insert(0, job);
        }
        notes.extend(reply.visuals().map(|v| v.describe()));
        let spoken: String = beats.iter().map(|b| b.text.as_str()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
        self.push_chat(false, spoken.clone(), notes, reply.next.clone(), false);
        let saved_memory = used.iter().any(|u| u.starts_with("memory:") || u.starts_with("forgot:"));
        self.after_answer(task.clone(), spoken, loaded_skills, saved_memory);

        let ink = self.color();
        let marks: Vec<Option<Mark>> = beats.iter().map(|b| b.visual.as_ref().and_then(|v| marks::mark_for(v, &shots, ink))).collect();
        let point = reply.point.as_ref().and_then(|v| marks::point_for(v, &shots));

        // a click target starts (or continues) a guided walkthrough
        let target = beats.iter().find_map(|b| match &b.visual {
            Some(v @ Visual::Target { .. }) => Some((v.clone(), b.text.clone())),
            _ => None,
        });
        let was_guiding = self.guide.is_some();
        match target {
            Some((v, line)) => {
                if let Some(Mark { kind: MarkKind::Ring { cx, cy, r, .. }, .. }) = marks::mark_for(&v, &shots, ink) {
                    let (task0, rounds, mut history) = match self.guide.take() {
                        Some(g) => (g.task, g.rounds, g.history),
                        None => (task.clone(), 0, Vec::new()),
                    };
                    history.push(format!("Pointed at \"{}\" and said: {}", v.label(), line));
                    self.guide = Some(Guide { task: task0, label: v.label().to_string(), center: (cx, cy), r, rounds, history, fire_at: None });
                }
            }
            None => {
                if was_guiding {
                    self.cue(Sfx::Tada);
                }
                self.guide = None;
            }
        }

        self.clear_marks();
        if let Some(job) = reply.jobs.first() {
            self.ov(json!({"t": "toast", "text": format!("On it: {}", job.0)}));
        }
        for id in new_jobs {
            self.run_job(&id);
        }
        if voice {
            let lines: Vec<String> = beats.iter().map(|b| b.text.clone()).collect();
            self.current = Some(Current { beats, marks, point });
            self.phase = Phase::Speaking;
            self.speech_gen = self.speaker.speak(self.settings.clone(), lines, self.sp_tx.clone());
        } else {
            // typed: everything appears in order, nothing is spoken
            let mut first: Option<((f32, f32), String)> = None;
            for (i, m) in marks.into_iter().enumerate() {
                if let Some(m) = m {
                    if first.is_none() {
                        first = Some((m.anchor(), m.label.clone()));
                    }
                    self.add_mark(&m, 900 * i as u64);
                }
            }
            for b in &beats {
                if let Some(Visual::Type { text, .. }) = &b.visual {
                    copy_text(text);
                }
            }
            if let Some((p, l)) = point.or(first) {
                if !self.any_marks {
                    self.cue(Sfx::Whoosh);
                }
                self.fly_to(p, l);
            }
            let linger = beats.len() as u64 + LINGER_SECS + 4;
            if self.guide.is_none() {
                self.fade_at = Some(Instant::now() + Duration::from_secs(linger));
                self.release_at = Some(Instant::now() + Duration::from_secs(linger));
            }
            self.phase = Phase::Idle;
            self.current = None;
        }
    }

    fn on_line_start(&mut self, index: usize, secs: f32) {
        let Some(cur) = self.current.as_ref() else { return };
        let Some(beat) = cur.beats.get(index).cloned() else { return };
        let mark = cur.marks.get(index).cloned().flatten();
        let last = index + 1 == cur.beats.len();
        let any_marks = cur.marks.iter().any(|m| m.is_some());
        let point = cur.point.clone();
        if beat.text.is_empty() {
            self.ov(json!({"t": "subtitle", "text": null}));
        } else {
            self.ov(json!({"t": "subtitle", "text": beat.text, "secs": secs}));
        }
        let mut flew = false;
        if let Some(m) = mark {
            self.add_mark(&m, 0);
            self.fly_to(m.anchor(), m.label.clone());
            flew = true;
        }
        if let Some((p, l)) = point {
            if (last && !flew) || (index == 0 && !any_marks) {
                self.cue(Sfx::Whoosh);
                self.fly_to(p, l);
            }
        }
        if let Some(Visual::Type { text, .. }) = &beat.visual {
            copy_text(text);
        }
    }

    fn on_speech_finished(&mut self) {
        self.phase = Phase::Idle;
        self.ov(json!({"t": "subtitle", "text": null}));
        self.current = None;
        if self.guide.is_none() {
            self.fade_at = Some(Instant::now() + Duration::from_secs(LINGER_SECS));
            self.release_at = Some(Instant::now() + Duration::from_secs(LINGER_SECS));
        }
        self.dirty = true;
    }

    fn insert_dictation(&mut self, text: String) {
        if text.trim().is_empty() {
            return;
        }
        let mut cb = match arboard::Clipboard::new() {
            Ok(c) => c,
            Err(_) => {
                self.toast("The clipboard copy didn't go through, so try again.");
                return;
            }
        };
        let old = cb.get_text().ok();
        let _ = cb.set_text(text.clone());
        self.cue(Sfx::Delivered);
        if macos::accessibility_trusted() && macos::press_command_v() {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(800));
                if let (Some(old), Ok(mut cb)) = (old, arboard::Clipboard::new()) {
                    let _ = cb.set_text(old);
                }
            });
            self.push_chat(false, text, vec!["typed into your app".into()], vec![], false);
        } else {
            self.toast("Copied to your clipboard. Press ⌘V to paste. (Turn on Accessibility for Iris to type it in for you.)");
            self.push_chat(false, text, vec!["copied to your clipboard".into()], vec![], false);
        }
    }

    fn handle_hotkey(&mut self, e: HotkeyEvent) {
        match e {
            HotkeyEvent::TalkDown => {
                if self.purpose == Purpose::None {
                    self.start_listening(Purpose::Talk)
                }
            }
            HotkeyEvent::TalkUp => self.finish_listening(Purpose::Talk),
            HotkeyEvent::DictateDown => {
                if self.purpose == Purpose::None {
                    self.start_listening(Purpose::Dictate)
                }
            }
            HotkeyEvent::DictateLock => {
                if self.purpose == Purpose::Dictate {
                    self.ov(json!({"t": "toast", "text": "Dictating (hands-free). Press the keys again to finish."}));
                }
            }
            HotkeyEvent::DictateUp => self.finish_listening(Purpose::Dictate),
            HotkeyEvent::DoubleTapControl => {
                if self.purpose == Purpose::None {
                    self.cue(Sfx::Open);
                    self.show_widget(true);
                }
            }
            HotkeyEvent::Escape => {
                if self.phase != Phase::Idle || self.purpose != Purpose::None || self.any_marks || self.guide.is_some() || self.control.is_some() {
                    self.stop_everything();
                } else if macos::holding_keys() {
                    self.let_go_of_keys();
                }
            }
            HotkeyEvent::MouseDown(x, y) => {
                let busy = self.phase == Phase::Thinking || self.phase == Phase::Listening;
                let mut ended = false;
                if let Some(g) = self.guide.as_mut() {
                    if g.fire_at.is_some() || busy {
                        return;
                    }
                    let d = ((x - g.center.0).powi(2) + (y - g.center.1).powi(2)).sqrt();
                    if d <= g.r + 14.0 {
                        g.rounds += 1;
                        g.history.push(format!("The user clicked \"{}\".", g.label));
                        if g.rounds >= GUIDED_MAX_ROUNDS {
                            ended = true;
                        } else {
                            g.fire_at = Some(Instant::now() + Duration::from_millis(700));
                        }
                    } else {
                        // clicked elsewhere: the guide ends quietly
                        self.guide = None;
                        self.fade_at = Some(Instant::now());
                        self.release_at = Some(Instant::now() + Duration::from_secs(1));
                    }
                }
                if ended {
                    self.guide = None;
                    self.cue(Sfx::Tada);
                    self.clear_marks();
                }
            }
        }
    }

    // ------------------------------------------------------------------ computer control

    fn on_control(&mut self, r: ControlReq) {
        match r {
            ControlReq::Begin { tool: _, desc, caption, risky, at, reply } => {
                let Some(ctl) = self.control.as_ref() else {
                    let _ = reply.send(Gate::Stop("This request was stopped. Don't act any more.".into()));
                    return;
                };
                let max = self.settings.max_steps.max(1) as usize;
                if ctl.steps.len() >= max {
                    let _ = reply.send(Gate::Stop(format!("You've used all {max} steps allowed for one request. Stop now and tell them where you got to.")));
                    return;
                }
                if self.settings.approval.needs_ask(risky) && !ctl.allow_all {
                    self.deny_pending("Another action came first.");
                    self.approval = Some(PendingApproval { desc, caption, risky, at, reply });
                    self.cue(Sfx::Question);
                    self.ov(json!({"t": "toast", "text": "Waiting for your OK in the chat"}));
                    if let Some(c) = self.control.as_mut() {
                        c.reopen_chat = false;
                    }
                    self.view = View::Chat;
                    self.show_widget(true);
                    self.dirty = true;
                    return;
                }
                self.begin_step(desc, caption, at, reply, false);
            }
            ControlReq::End => {
                macos::set_injecting_for(300);
                macos::set_holding_keys(!input::held_keys().is_empty());
            }
            ControlReq::Hide { reply } => {
                self.ov(json!({"t": "hide", "ms": 700}));
                let _ = reply.send(());
            }
            ControlReq::Note { desc } => {
                self.steps.push(desc);
                self.dirty = true;
            }
        }
    }

    /// Let one action go ahead: tuck the chat away if it's in the way, give the keyboard back
    /// to the person's app, and show where it's acting.
    fn begin_step(&mut self, desc: String, caption: String, at: Option<(f32, f32)>, reply: Sender<Gate>, refocus: bool) {
        let chat_in_way = !self.hidden_all;
        let first = self.control.as_ref().map_or(true, |c| c.steps.is_empty());
        if chat_in_way && (first || refocus) {
            // out of the way of clicks; it comes back with the answer
            self.hidden_all = true;
            windows::set_all_hidden(&self.app, true);
            if let Some(c) = self.control.as_mut() {
                c.reopen_chat = true;
            }
        }
        if chat_in_way || refocus || first {
            if let Some(pid) = macos::frontmost_other_app().or(self.last_external_app) {
                macos::activate_app(pid);
            }
        }
        if let Some(c) = self.control.as_mut() {
            c.steps.push(desc.clone());
        }
        self.steps.push(desc);
        macos::set_injecting_for(30_000);
        if self.settings.show_actions {
            match at {
                Some(p) => self.fly_to(p, caption),
                None => self.ov(json!({"t": "subtitle", "text": caption, "secs": 2.5})),
            }
        }
        let _ = reply.send(Gate::Go);
        self.dirty = true;
    }

    fn answer_approval(&mut self, answer: &str) {
        let Some(p) = self.approval.take() else { return };
        self.dirty = true;
        match answer {
            "allow" | "allow_all" => {
                if answer == "allow_all" {
                    if let Some(c) = self.control.as_mut() {
                        c.allow_all = true;
                    }
                }
                self.begin_step(p.desc, p.caption, p.at, p.reply, true);
            }
            _ => {
                let _ = p.reply.send(Gate::Stop("The person declined this action. Don't retry it; say what you would have done.".into()));
            }
        }
    }

    fn deny_pending(&mut self, why: &str) {
        if let Some(p) = self.approval.take() {
            let _ = p.reply.send(Gate::Stop(why.into()));
            self.dirty = true;
        }
    }

    // ------------------------------------------------------------------ jobs

    fn tick_jobs(&mut self) {
        if self.last_tick.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_tick = Instant::now();
        if !self.settings.brain_ready() {
            return;
        }
        let now = Local::now();
        let due: Vec<String> = self.jobs.iter().filter(|j| j.due(now) && !self.running_jobs.contains(&j.id)).map(|j| j.id.clone()).collect();
        for id in due {
            self.run_job(&id);
        }
    }

    fn run_job(&mut self, id: &str) {
        if self.running_jobs.iter().any(|r| r == id) {
            return;
        }
        let folder = self.settings.jobs_folder.clone();
        let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) else { return };
        job.status = JobStatus::Running;
        job.error = None;
        job.save(&folder);
        let snapshot = job.clone();
        self.running_jobs.push(id.to_string());
        self.cue(Sfx::JobStart);
        self.dirty = true;
        let s = self.settings.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = jobs::run(&s, &snapshot);
            let _ = tx.send(Ev::Msg(Msg::JobDone { id: snapshot.id.clone(), result }));
        });
    }

    fn job_done(&mut self, id: String, result: Result<jobs::JobResult, String>) {
        self.running_jobs.retain(|r| *r != id);
        self.dirty = true;
        let folder = self.settings.jobs_folder.clone();
        let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) else { return };
        let now = Local::now();
        job.last_run = Some(now);
        job.next_run = job.schedule.next_after(now);
        let mut say = None;
        match result {
            Ok(r) => {
                job.runs += 1;
                job.status = if job.next_run.is_some() { JobStatus::Waiting } else { JobStatus::Done };
                job.answer = r.answer;
                job.numbers = r.numbers;
                job.note = r.note;
                job.next_steps = r.next;
                job.unread = true;
                say = Some(format!("Your job {} is done. {}", job.title, job.answer));
            }
            Err(e) => {
                job.status = JobStatus::Failed;
                job.error = Some(e);
            }
        }
        job.save(&folder);
        let title = job.title.clone();
        match say {
            None => {
                self.cue(Sfx::JobFail);
                self.ov(json!({"t": "toast", "text": format!("{title} didn't finish. Open Jobs to see why.")}));
            }
            Some(line) => {
                self.cue(Sfx::JobDone);
                self.ov(json!({"t": "toast", "text": line}));
                if self.settings.speak_job_results && self.phase == Phase::Idle {
                    self.speaker.speak(self.settings.clone(), vec![line], self.sp_tx.clone());
                }
            }
        }
    }

    fn delete_job(&mut self, id: &str) {
        if let Some(j) = self.jobs.iter().find(|j| j.id == id) {
            let _ = std::fs::remove_dir_all(j.folder(&self.settings.jobs_folder));
        }
        self.jobs.retain(|j| j.id != id);
        self.cue(Sfx::JobClose);
        self.dirty = true;
    }

    fn send_typed(&mut self, text: String) {
        if !self.settings.brain_ready() {
            self.toast("Add a key for the thinking model in Settings first.");
            windows::open_settings(&self.app, Some("brain".into()));
            return;
        }
        self.stop_everything();
        self.cue(Sfx::Send);
        self.phase = Phase::Thinking;
        self.turn_error = None;
        // the chat opens at once, before any words arrive
        if self.view != View::Chat {
            self.set_view(View::Chat);
        }
        let screen = self.settings.use_screen;
        self.spawn_turn(None, Some(text.clone()), None);
        self.push_chat(true, text, vec![], vec![], screen);
    }

    // ------------------------------------------------------------------ timers

    fn tick(&mut self) {
        let now = Instant::now();
        // guided walkthrough: the user clicked the target, look again
        let fire = self.guide.as_ref().and_then(|g| g.fire_at).map(|t| now >= t).unwrap_or(false);
        if fire && (self.phase == Phase::Idle || self.phase == Phase::Speaking) {
            if let Some(g) = self.guide.as_mut() {
                g.fire_at = None;
                let prompt = ai::guided_followup(&g.label, g.rounds + 1, GUIDED_MAX_ROUNDS.saturating_sub(g.rounds + 1), &g.task, &g.history);
                self.speaker.stop();
                self.clear_marks();
                self.phase = Phase::Thinking;
                self.spawn_turn(None, None, Some(prompt));
            }
        }
        if self.fade_at.map(|t| now >= t).unwrap_or(false) {
            self.fade_at = None;
            self.any_marks = false;
            self.ov(json!({"t": "fade"}));
        }
        if self.release_at.map(|t| now >= t).unwrap_or(false) {
            self.release_at = None;
            if self.guide.is_none() {
                self.parked = None;
                self.ov(json!({"t": "release"}));
            }
        }
        if self.mic_test_until.map(|t| now >= t).unwrap_or(false) {
            self.mic_test_until = None;
            self.finish_listening(Purpose::MicTest);
        }
        self.tick_jobs();

        // the companion's mood, and the mic level while listening
        self.set_mode();
        if self.phase == Phase::Listening {
            let level = self.recorder.level();
            self.ov(json!({"t": "level", "v": level}));
            let _ = self.app.emit("level", level);
        }

        // keep the see-through layer on the display that matters right now
        if self.last_display_check.elapsed() > Duration::from_millis(150) {
            self.last_display_check = Instant::now();
            if let Some(pid) = macos::frontmost_other_app() {
                self.last_external_app = Some(pid);
            }
            // a new Space (often a full-screen app): bring the pill and friends back on top
            let space = macos::active_space();
            if space != self.last_space {
                self.last_space = space;
                windows::reassert(&self.app, self.hidden_all);
            }
            let (x, y) = self.parked.unwrap_or_else(macos::cursor);
            let d = macos::display_at(x, y).1;
            if d != self.overlay_display {
                self.overlay_display = d;
                windows::move_overlay(&self.app, d);
                self.ov(json!({"t": "display", "x": d.x, "y": d.y, "w": d.w, "h": d.h}));
            }
        }
    }
}
