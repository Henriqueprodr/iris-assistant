//! Saved preferences (in ~/Library/Application Support/Iris/settings.json).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shortcut {
    CtrlOption,
    CtrlOptionSpace,
    ShiftControl,
    ShiftControlSpace,
    ShiftFn,
}

impl Shortcut {
    pub const ALL: [Shortcut; 5] = [
        Shortcut::CtrlOption,
        Shortcut::CtrlOptionSpace,
        Shortcut::ShiftControl,
        Shortcut::ShiftControlSpace,
        Shortcut::ShiftFn,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Shortcut::CtrlOption => "⌃ control + ⌥ option",
            Shortcut::CtrlOptionSpace => "⌃ control + ⌥ option + space",
            Shortcut::ShiftControl => "⇧ shift + ⌃ control",
            Shortcut::ShiftControlSpace => "⇧ shift + ⌃ control + space",
            Shortcut::ShiftFn => "⇧ shift + fn",
        }
    }
    pub fn spoken(self) -> &'static str {
        match self {
            Shortcut::CtrlOption => "Control and Option",
            Shortcut::CtrlOptionSpace => "Control, Option and Space",
            Shortcut::ShiftControl => "Shift and Control",
            Shortcut::ShiftControlSpace => "Shift, Control and Space",
            Shortcut::ShiftFn => "Shift and fn",
        }
    }
    /// (control, option, shift, fn, space) the shortcut needs, exactly.
    pub fn needs(self) -> (bool, bool, bool, bool, bool) {
        match self {
            Shortcut::CtrlOption => (true, true, false, false, false),
            Shortcut::CtrlOptionSpace => (true, true, false, false, true),
            Shortcut::ShiftControl => (true, false, true, false, false),
            Shortcut::ShiftControlSpace => (true, false, true, false, true),
            Shortcut::ShiftFn => (false, false, true, true, false),
        }
    }
    pub fn uses_space(self) -> bool {
        self.needs().4
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum CursorColor {
    Blue,
    Green,
    Red,
    Yellow,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum AppIcon {
    K1,
    #[default]
    // K7 (a monogram) was dropped; a saved K7 falls back to the default
    #[serde(alias = "K7")]
    K2,
    K3,
    K4,
    K5,
    K6,
    K8,
    B1,
}

impl AppIcon {
    /// PNG bytes embedded for runtime macOS app icon switching (`NSApp.setApplicationIconImage`).
    pub fn png_bytes(self) -> &'static [u8] {
        match self {
            AppIcon::K1 => include_bytes!("../icons/variants/k1.png"),
            AppIcon::K2 => include_bytes!("../icons/variants/k2.png"),
            AppIcon::K3 => include_bytes!("../icons/variants/k3.png"),
            AppIcon::K4 => include_bytes!("../icons/variants/k4.png"),
            AppIcon::K5 => include_bytes!("../icons/variants/k5.png"),
            AppIcon::K6 => include_bytes!("../icons/variants/k6.png"),
            AppIcon::K8 => include_bytes!("../icons/variants/k8.png"),
            AppIcon::B1 => include_bytes!("../icons/variants/b1.png"),
        }
    }

    /// Single-chunk `ic09` (512x512 PNG) `.icns` bytes for updating `Contents/Resources/icon.icns`.
    pub fn icns_bytes(self) -> Vec<u8> {
        let png = self.png_bytes();
        let chunk_len = (8 + png.len()) as u32;
        let total_len = 8 + chunk_len;
        let mut out = Vec::with_capacity(total_len as usize);
        out.extend_from_slice(b"icns");
        out.extend_from_slice(&total_len.to_be_bytes());
        out.extend_from_slice(b"ic09");
        out.extend_from_slice(&chunk_len.to_be_bytes());
        out.extend_from_slice(png);
        out
    }
}

impl CursorColor {
    pub const ALL: [CursorColor; 4] = [CursorColor::Blue, CursorColor::Green, CursorColor::Red, CursorColor::Yellow];
    pub fn name(self) -> &'static str {
        match self {
            CursorColor::Blue => "Blue",
            CursorColor::Green => "Green",
            CursorColor::Red => "Red",
            CursorColor::Yellow => "Yellow",
        }
    }
    /// Bright, saturated inks that read well over any screen; blue is the default.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            CursorColor::Blue => [0x33, 0x80, 0xFF],
            CursorColor::Green => [0x33, 0xCC, 0x66],
            CursorColor::Red => [0xFF, 0x4D, 0x4D],
            CursorColor::Yellow => [0xFF, 0xCC, 0x33],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Brain {
    /// The person's Claude subscription, through the local Claude Code CLI.
    Claude,
    Anthropic,
    OpenAI,
}

/// When the assistant asks before acting on the computer.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Approval {
    /// Everything runs straight away (Esc still stops it).
    Never,
    /// Terminal commands, scripts, writing files and quitting apps ask first.
    Risky,
    /// Every action asks first.
    Every,
}

impl Approval {
    pub fn needs_ask(self, risky: bool) -> bool {
        match self {
            Approval::Never => false,
            Approval::Risky => risky,
            Approval::Every => true,
        }
    }
}

/// The groups of things the assistant may do on the computer, each switchable in Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    MouseKeyboard,
    AppsWindows,
    ReadUi,
    AppleScript,
    Shell,
    Files,
    Clipboard,
    /// Reading text in pictures and PDFs. It only looks, so it works with computer control off.
    Ocr,
}

pub struct Language {
    pub code: &'static str,
    pub native: &'static str,
    pub english: &'static str,
    pub rtl: bool,
}

/// The languages Iris can answer in.
pub const LANGUAGES: [Language; 18] = [
    Language { code: "en", native: "English", english: "English", rtl: false },
    Language { code: "es", native: "Español", english: "Spanish", rtl: false },
    Language { code: "ar", native: "العربية", english: "Arabic", rtl: true },
    Language { code: "pt-BR", native: "Português (Brasil)", english: "Portuguese (Brazil)", rtl: false },
    Language { code: "hi", native: "हिन्दी", english: "Hindi", rtl: false },
    Language { code: "fr", native: "Français", english: "French", rtl: false },
    Language { code: "de", native: "Deutsch", english: "German", rtl: false },
    Language { code: "ru", native: "Русский", english: "Russian", rtl: false },
    Language { code: "ur", native: "اردو", english: "Urdu", rtl: true },
    Language { code: "it", native: "Italiano", english: "Italian", rtl: false },
    Language { code: "zh-Hans", native: "简体中文", english: "Chinese (Simplified)", rtl: false },
    Language { code: "nl", native: "Nederlands", english: "Dutch", rtl: false },
    Language { code: "tr", native: "Türkçe", english: "Turkish", rtl: false },
    Language { code: "id", native: "Bahasa Indonesia", english: "Indonesian", rtl: false },
    Language { code: "ko", native: "한국어", english: "Korean", rtl: false },
    Language { code: "ja", native: "日本語", english: "Japanese", rtl: false },
    Language { code: "pl", native: "Polski", english: "Polish", rtl: false },
    Language { code: "he", native: "עברית", english: "Hebrew", rtl: true },
];

pub fn language_english(code: &str) -> &'static str {
    LANGUAGES.iter().find(|l| l.code == code).map(|l| l.english).unwrap_or("English")
}

/// ISO-639-1 code for the transcription service.
pub fn iso639(code: &str) -> Option<&'static str> {
    let c = match code {
        "auto" | "" => return None,
        "pt-BR" => "pt",
        "zh-Hans" => "zh",
        other => return LANGUAGES.iter().find(|l| l.code == other).map(|l| l.code),
    };
    Some(c)
}

/// OpenAI speech voices, with a trait line in the spirit of the original picker.
pub const VOICES: [(&str, &str); 11] = [
    ("coral", "Bright · Casual"),
    ("alloy", "Even · Smooth"),
    ("ash", "Firm · Forward"),
    ("ballad", "Gentle · Breathy"),
    ("echo", "Easy-going · Even"),
    ("fable", "Excitable · Bright"),
    ("nova", "Breezy · Bright"),
    ("onyx", "Mature · Gravelly"),
    ("sage", "Gentle · Smooth"),
    ("shimmer", "Breathy · Gentle"),
    ("verse", "Forward · Casual"),
];

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub anthropic_key: String,
    pub openai_key: String,
    pub brain: Brain,
    pub anthropic_model: String,
    pub anthropic_fast_model: String,
    pub openai_model: String,
    pub openai_fast_model: String,
    pub transcribe_model: String,
    pub tts_model: String,
    pub voice: String,
    pub use_system_voice: bool,
    pub speech_speed: f32,
    pub language: String,
    pub dictation_language: String,
    pub custom_words: String,
    pub cursor_color: CursorColor,
    #[serde(default)]
    pub app_icon: AppIcon,
    pub hide_cursor: bool,
    pub subtitles: bool,
    pub sounds: bool,
    pub suggest_next_steps: bool,
    pub speak_job_results: bool,
    pub push_to_talk: Shortcut,
    pub dictation: Shortcut,
    pub jobs_folder: String,
    /// Path to the `claude` binary; empty = find it.
    pub claude_path: String,
    pub claude_model: String,
    pub claude_fast_model: String,
    /// Reasoning effort for `claude_model` (low, medium, high, xhigh, max; empty = Claude Code's own).
    pub claude_effort: String,
    /// Reasoning effort for `claude_fast_model`.
    pub claude_fast_effort: String,
    /// macOS voice for `say` (empty = the system default).
    pub system_voice: String,
    /// Use the Mac's speech recognition even when an OpenAI key is set.
    pub prefer_on_device: bool,
    /// Hide every window from screen sharing and screenshots.
    pub invisible: bool,
    pub did_set_login: bool,
    /// Use the endpoint Claude Code is set up with in ~/.claude/settings.json (its `env`
    /// block). Off unless chosen: Iris only reads another app's settings when asked to.
    pub use_claude_code_endpoint: bool,
    /// Let "My Device" include the most-visited sites from browser history (domains and
    /// visit counts only).
    pub read_browser_history: bool,
    /// ⌘↩ (ask about the screen) and ⌘\ (show/hide) work from any app.
    pub global_shortcuts: bool,
    /// Send the full text of the windows on screen with each question (Accessibility).
    pub read_screen_text: bool,
    /// Let the assistant scroll a view to see what's out of sight.
    pub scroll_to_see: bool,
    /// Let the assistant search the web and read web pages while answering.
    pub web_access: bool,
    /// Let the assistant read text in pictures, PDFs and parts of the screen (Apple Vision).
    pub cap_ocr: bool,

    /// Master switch: let the assistant operate the computer itself.
    pub computer_control: bool,
    pub cap_mouse_keyboard: bool,
    pub cap_apps_windows: bool,
    pub cap_read_ui: bool,
    pub cap_applescript: bool,
    pub cap_shell: bool,
    pub cap_files: bool,
    pub cap_clipboard: bool,
    pub approval: Approval,
    /// Most actions in one request.
    pub max_steps: u32,
    /// Fly the companion cursor to each action and caption it.
    pub show_actions: bool,

    /// How a new chat starts: Assist, or Full Access (computer use).
    pub default_access: crate::chats::Access,
    /// New chats start with memory on.
    pub default_memory: bool,
    /// After each answer in a chat with memory on, note down anything worth remembering.
    pub learn_from_chats: bool,
    /// Send a screenshot (and the screen's text) with each typed question. Off: faster, for
    /// questions that aren't about the screen.
    pub use_screen: bool,
    /// Which one-time updates to older settings have run (see `migrate`).
    #[serde(default)]
    pub settings_version: u32,
}

/// Settings written before this version get `migrate`d once.
const SETTINGS_VERSION: u32 = 3;

impl Default for Settings {
    fn default() -> Self {
        let jobs = crate::paths::default_jobs_folder();
        Self {
            anthropic_key: String::new(),
            openai_key: String::new(),
            brain: Brain::Claude,
            anthropic_model: "claude-sonnet-5-5".into(),
            anthropic_fast_model: "claude-haiku-5-5".into(),
            openai_model: "gpt-5.1".into(),
            openai_fast_model: "gpt-5.1-mini".into(),
            transcribe_model: "gpt-4o-transcribe".into(),
            tts_model: "gpt-4o-mini-tts".into(),
            voice: "coral".into(),
            use_system_voice: true,
            speech_speed: 1.0,
            language: "en".into(),
            dictation_language: "auto".into(),
            custom_words: String::new(),
            cursor_color: CursorColor::Blue,
            app_icon: AppIcon::K2,
            hide_cursor: false,
            subtitles: true,
            sounds: true,
            suggest_next_steps: false,
            speak_job_results: true,
            push_to_talk: Shortcut::CtrlOption,
            dictation: Shortcut::ShiftControl,
            jobs_folder: jobs.to_string_lossy().into_owned(),
            claude_path: String::new(),
            claude_model: "opus".into(),
            claude_fast_model: "haiku".into(),
            claude_effort: "low".into(),
            claude_fast_effort: String::new(),
            system_voice: String::new(),
            prefer_on_device: false,
            invisible: true,
            did_set_login: false,
            use_claude_code_endpoint: false,
            read_browser_history: false,
            global_shortcuts: true,
            read_screen_text: true,
            scroll_to_see: true,
            web_access: true,
            cap_ocr: true,
            computer_control: true,
            cap_mouse_keyboard: true,
            cap_apps_windows: true,
            cap_read_ui: true,
            cap_applescript: true,
            cap_shell: true,
            cap_files: true,
            cap_clipboard: true,
            approval: Approval::Risky,
            max_steps: 40,
            show_actions: true,
            default_access: crate::chats::Access::Assist,
            default_memory: true,
            learn_from_chats: true,
            use_screen: true,
            settings_version: SETTINGS_VERSION,
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        crate::paths::data_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let mut s: Settings = std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        if s.migrate() {
            s.save();
        }
        if s.anthropic_key.is_empty() {
            if let Ok(k) = std::env::var("ANTHROPIC_API_KEY") {
                s.anthropic_key = k;
            }
        }
        if s.openai_key.is_empty() {
            if let Ok(k) = std::env::var("OPENAI_API_KEY") {
                s.openai_key = k;
            }
        }
        s
    }

    /// One-time updates for settings saved by older builds. True when anything changed.
    fn migrate(&mut self) -> bool {
        if self.settings_version >= SETTINGS_VERSION {
            return false;
        }
        if self.settings_version < 2 {
            // version 2: Opus at low effort, chats that act, no suggestion chips
            if self.claude_model.trim().is_empty() {
                self.claude_model = "opus".into();
            }
            if self.claude_effort.trim().is_empty() {
                self.claude_effort = "low".into();
            }
            self.default_access = crate::chats::Access::FullAccess;
            self.suggest_next_steps = false;
        }
        if self.settings_version < 3 {
            // installs from before these were switches already worked this way
            self.use_claude_code_endpoint = true;
            self.read_browser_history = true;
        }
        self.settings_version = SETTINGS_VERSION;
        true
    }

    pub fn save(&self) {
        let p = Self::path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(&p, t);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
            }
        }
    }

    pub fn allows(&self, c: Capability) -> bool {
        if c == Capability::Ocr {
            return self.cap_ocr;
        }
        self.computer_control
            && match c {
                Capability::MouseKeyboard => self.cap_mouse_keyboard,
                Capability::AppsWindows => self.cap_apps_windows,
                Capability::ReadUi => self.cap_read_ui,
                Capability::AppleScript => self.cap_applescript,
                Capability::Shell => self.cap_shell,
                Capability::Files => self.cap_files,
                Capability::Clipboard => self.cap_clipboard,
                Capability::Ocr => self.cap_ocr,
            }
    }

    pub fn brain_ready(&self) -> bool {
        match self.brain {
            Brain::Claude => true,
            Brain::Anthropic => !self.anthropic_key.trim().is_empty(),
            Brain::OpenAI => !self.openai_key.trim().is_empty(),
        }
    }

    /// Hearing works on-device, or through OpenAI when a key is set.
    pub fn ears_ready(&self) -> bool {
        crate::stt::ready(self)
    }

    pub fn use_openai_ears(&self) -> bool {
        !self.prefer_on_device && !self.openai_key.trim().is_empty()
    }

    /// Spoken replies use OpenAI's voices only when a key is set and the Mac voice isn't chosen.
    pub fn use_openai_voice(&self) -> bool {
        !self.use_system_voice && !self.openai_key.trim().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_move_to_fast_defaults_once() {
        let mut s: Settings = serde_json::from_str(r#"{"claude_model": "opus", "claude_effort": "", "default_access": "Assist", "suggest_next_steps": true}"#).unwrap();
        assert_eq!(s.settings_version, 0);
        assert!(s.migrate());
        assert_eq!((s.claude_model.as_str(), s.claude_effort.as_str()), ("opus", "low"));
        assert_eq!(s.default_access, crate::chats::Access::FullAccess);
        assert!(!s.suggest_next_steps && s.use_screen);
        assert_eq!(s.app_icon, AppIcon::K2);
        // a choice made afterwards sticks
        s.claude_effort = "high".into();
        assert!(!s.migrate());
        assert_eq!(s.claude_effort, "high");
        assert!(!Settings::default().clone().migrate());
    }

    #[test]
    fn app_icon_icns_wraps_512px_png() {
        let png = AppIcon::K4.png_bytes();
        let icns = AppIcon::K4.icns_bytes();
        assert_eq!(&icns[0..4], b"icns");
        assert_eq!(u32::from_be_bytes(icns[4..8].try_into().unwrap()) as usize, icns.len());
        assert_eq!(&icns[8..12], b"ic09");
        assert_eq!(u32::from_be_bytes(icns[12..16].try_into().unwrap()) as usize, 8 + png.len());
        assert_eq!(&icns[16..], png);
    }
}
