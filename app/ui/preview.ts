// Dev-only: run the windows in a plain browser with a fake core, for screenshots.
// Open http://localhost:1420/?preview#/chat (only loaded by `npm run dev`).
import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { AppState } from "./lib/ipc";

const now = new Date().toISOString();
const state: AppState = {
  phase: "idle",
  purpose: "none",
  showChat: true,
  expanded: false,
  view: "chat",
  menuOpen: false,
  panelHeight: 500,
  turnError: null,
  chat: [
    { user: true, text: "What's this error in my terminal?", notes: [], next: [], at: now, screen: true },
    {
      user: false,
      text: "That's Rust telling you `cargo` isn't on your PATH. Run `source ~/.cargo/env`, or add `$HOME/.cargo/bin` to your shell profile, then try the build again.",
      notes: ["Searched your Mac: cargo, rust toolchain", "Read .zshrc"],
      next: ["Add it to my .zshrc", "Why does this happen?"],
      at: now,
      screen: false,
    },
  ],
  streaming: null,
  jobs: [],
  runningJobs: [],
  settings: {
    anthropic_key: "", openai_key: "", brain: "Claude", anthropic_model: "claude-sonnet-5-5", anthropic_fast_model: "claude-haiku-5-5",
    openai_model: "gpt-5.1", openai_fast_model: "gpt-5.1-mini", transcribe_model: "gpt-4o-transcribe", tts_model: "gpt-4o-mini-tts",
    voice: "coral", use_system_voice: true, speech_speed: 1, language: "en", dictation_language: "auto", custom_words: "",
    cursor_color: "Blue", app_icon: "K2", hide_cursor: false, subtitles: true, sounds: true, suggest_next_steps: true, speak_job_results: true,
    push_to_talk: "CtrlOption", dictation: "ShiftControl", jobs_folder: "~/Documents/Iris Jobs", claude_path: "",
    claude_model: "sonnet", claude_fast_model: "haiku", claude_effort: "", claude_fast_effort: "", system_voice: "", prefer_on_device: false, invisible: true,
    did_set_login: true, use_claude_code_endpoint: false, read_browser_history: false, global_shortcuts: true, read_screen_text: true, scroll_to_see: true, web_access: true, cap_ocr: true,
    computer_control: true, cap_mouse_keyboard: true, cap_apps_windows: true, cap_read_ui: true,
    cap_applescript: true, cap_shell: true, cap_files: true, cap_clipboard: true,
    approval: "Risky", max_steps: 40, show_actions: true,
    default_access: "FullAccess", default_memory: true, learn_from_chats: true, use_screen: true, settings_version: 2,
  },
  claude: { installed: true, signed_in: true, method: "oauth_token", path: "~/.local/bin/claude", detail: "Signed in with your Claude subscription.",
    models: [
      { id: "opus", label: "Opus (newest)", group: "Newest" }, { id: "sonnet", label: "Sonnet (newest)", group: "Newest" },
      { id: "claude-opus-5-5", label: "Opus 5.5", group: "Claude 5" }, { id: "claude-sonnet-5-5", label: "Sonnet 5.5", group: "Claude 5" },
      { id: "claude-haiku-5-5", label: "Haiku 5.5", group: "Claude 5" }, { id: "claude-opus-4-7", label: "Opus 4.7", group: "Claude 4" },
    ] },
  claudeChecked: true,
  voices: ["Samantha", "Daniel", "Karen"],
  launchAtLogin: true,
  lastError: null,
  earsOnDevice: true,
  sttReady: true,
  accessibility: true,
  version: "0.1.0",
  overlayDisplay: { x: 0, y: 0, w: 1440, h: 900 },
  control: { acting: false, steps: [], approval: null },
  chatMeta: { id: "preview", title: "Cargo not on PATH", project: null, access: "Assist", memory: true, skills: [], model: "", effort: "" },
  chats: [{ id: "preview", title: "Cargo not on PATH", updated: now, project: null, count: 2 }],
  projects: [{ id: "weekend-trip", name: "Weekend trip", description: "Plans, bookings and budget for a city break", skills: [], memory_default: true, apis: 1 }],
  skills: [{ slug: "my-device", name: "My device", description: "About this Mac", auto_update: true }],
  fullAccessReady: true,
  refreshingDevice: false,
};

const q = new URLSearchParams(location.search);
if (q.has("empty")) state.chat = [];
if (q.has("hidden")) state.showChat = false;
if (q.has("working")) state.phase = "thinking";
if (q.has("pending")) state.chat = state.chat.slice(0, 1);
if (q.has("listening")) state.purpose = "talk";
if (q.has("bar")) {
  state.view = "bar";
  state.panelHeight = q.has("visible") ? 104 : 120;
}
if (q.has("history")) {
  state.view = "history";
  state.panelHeight = 760;
}
if (q.has("error")) state.turnError = "Claude is rate-limiting right now. Give it a moment and ask again.";
if (q.has("steps")) state.control = { acting: false, steps: ["Searched your Mac: itinerary, flight confirmation, December 19", "Read Northern Ireland Group Registration Letter.pdf"], approval: null };
if (q.has("visible")) {
  state.settings.invisible = false;
  if (state.view === "bar") state.panelHeight = 104;
}
if (q.has("no-screen")) state.settings.use_screen = false;
const icon = q.get("icon");
if (icon && ["K1", "K2", "K3", "K4", "K5", "K6", "K7", "K8", "B1"].includes(icon)) {
  state.settings.app_icon = icon as typeof state.settings.app_icon;
}
if (q.has("jobs")) state.jobs = [{ id: "j1", title: "Cheaper 27-inch monitors", brief: "Find cheaper 27-inch monitors", created: now, status: "Done", schedule: "Once", next_run: null, last_run: now, runs: 1, answer: "The Dell S2725DS at £179 is the best deal", numbers: [], note: "", next_steps: [], error: null, unread: true }];

mockWindows(location.hash.replace(/^#\//, "").split("?")[0] || "control");
mockIPC((cmd) => {
  if (cmd === "snapshot") return state;
  if (cmd === "cursor") return [700, 400];
  if (cmd === "library") return { projects: [], skills: [], memories: [] };
  return null;
});
if (q.has("bg")) document.documentElement.style.background = `#${q.get("bg")}`;
