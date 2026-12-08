import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import iconK1 from "../assets/icons/k1.png";
import iconK2 from "../assets/icons/k2.png";
import iconK3 from "../assets/icons/k3.png";
import iconK4 from "../assets/icons/k4.png";
import iconK5 from "../assets/icons/k5.png";
import iconK6 from "../assets/icons/k6.png";
import iconK7 from "../assets/icons/k7.png";
import iconK8 from "../assets/icons/k8.png";
import iconB1 from "../assets/icons/b1.png";

export type Shortcut = "CtrlOption" | "CtrlOptionSpace" | "ShiftControl" | "ShiftControlSpace" | "ShiftFn";
export type Brain = "Claude" | "Anthropic" | "OpenAI";
export type CursorColor = "Blue" | "Green" | "Red" | "Yellow";
export type AppIcon = "K1" | "K2" | "K3" | "K4" | "K5" | "K6" | "K7" | "K8" | "B1";
export type Approval = "Never" | "Risky" | "Every";
export type Access = "Assist" | "FullAccess";
export type Schedule = "Once" | { EveryHours: number } | { DailyAt: [number, number] } | { WeekdaysAt: [number, number] } | { WeekendsAt: [number, number] };

export const APP_ICONS: { id: AppIcon; name: string; note: string; tile: string }[] = [
  { id: "K1", name: "K1 · Ink robot", note: "Glossy black silhouette on periwinkle", tile: iconK1 },
  { id: "K2", name: "K2 · Pearl robot", note: "Frosted white robot on blue gradient", tile: iconK2 },
  { id: "K3", name: "K3 · Glass visor", note: "Frosted visor & antenna on graphite", tile: iconK3 },
  { id: "K4", name: "K4 · Companion cursor", note: "Frosted flying cursor on blue aurora", tile: iconK4 },
  { id: "K5", name: "K5 · Mini bar", note: "Dark tile with glowing eyes pill", tile: iconK5 },
  { id: "K6", name: "K6 · Night robot", note: "Pearl robot under a navy starfield", tile: iconK6 },
  { id: "K7", name: "K7 · Monogram", note: "Iridescent glass letters on black", tile: iconK7 },
  { id: "K8", name: "K8 · White tile", note: "Blue robot glyph on white", tile: iconK8 },
  { id: "B1", name: "B1 · Classic", note: "Original mint & blue visor robot", tile: iconB1 },
];

export const appIconMeta = (id?: AppIcon) => APP_ICONS.find((x) => x.id === id) ?? APP_ICONS[1];
export const appIconTile = (id?: AppIcon) => appIconMeta(id).tile;

export interface Settings {
  anthropic_key: string; openai_key: string; brain: Brain;
  anthropic_model: string; anthropic_fast_model: string; openai_model: string; openai_fast_model: string;
  transcribe_model: string; tts_model: string; voice: string; use_system_voice: boolean; speech_speed: number;
  language: string; dictation_language: string; custom_words: string; cursor_color: CursorColor; app_icon: AppIcon;
  hide_cursor: boolean; subtitles: boolean; sounds: boolean; suggest_next_steps: boolean; speak_job_results: boolean;
  push_to_talk: Shortcut; dictation: Shortcut; jobs_folder: string;
  claude_path: string; claude_model: string; claude_fast_model: string; claude_effort: string; claude_fast_effort: string; system_voice: string;
  prefer_on_device: boolean; invisible: boolean; did_set_login: boolean; global_shortcuts: boolean;
  use_claude_code_endpoint: boolean; read_browser_history: boolean;
  read_screen_text: boolean; scroll_to_see: boolean; web_access: boolean; cap_ocr: boolean;
  computer_control: boolean; cap_mouse_keyboard: boolean; cap_apps_windows: boolean; cap_read_ui: boolean;
  cap_applescript: boolean; cap_shell: boolean; cap_files: boolean; cap_clipboard: boolean;
  approval: Approval; max_steps: number; show_actions: boolean;
  default_access: Access; default_memory: boolean; learn_from_chats: boolean;
  use_screen: boolean; settings_version: number;
}

export interface ControlState { acting: boolean; steps: string[]; approval: { desc: string; risky: boolean } | null }

export interface ChatItem { user: boolean; text: string; notes: string[]; next: string[]; at: string; screen: boolean }
export interface Num { value: string; label: string }
export interface Job {
  id: string; title: string; brief: string; created: string; status: "Waiting" | "Running" | "Done" | "Failed";
  schedule: Schedule; next_run: string | null; last_run: string | null; runs: number; answer: string;
  numbers: Num[]; note: string; next_steps: string[]; error: string | null; unread: boolean;
}
export interface ModelChoice { id: string; label: string; group: string }
export interface ClaudeStatus { installed: boolean; signed_in: boolean; method: string; path: string; detail: string; models: ModelChoice[] }
export interface ChatMeta { id: string; title: string; project: string | null; access: Access; memory: boolean; skills: string[]; model: string; effort: string }
export interface ChatSummary { id: string; title: string; updated: string; project: string | null; count: number }
export interface ProjectSummary { id: string; name: string; description: string; skills: string[]; memory_default: boolean; apis: number }
export interface SkillSummary { slug: string; name: string; description: string; auto_update: boolean }

/** The library in full (Settings → Projects, Skills, Memory). Header values come masked. */
export interface Api { name: string; base_url: string; headers: Record<string, string>; notes: string }
export interface Project { id: string; name: string; description: string; instructions: string; apis: Api[]; skills: string[]; memory_default: boolean; context: string }
export interface SkillVersion { id: string; at: string; body: string }
export interface Skill { slug: string; name: string; description: string; auto_update: boolean; updated: string; body: string; history: SkillVersion[] }
export interface MemoryNote { name: string; description: string; type: string; updated: string; uses: number; body: string; scope: string }
export interface Library { projects: Project[]; skills: Skill[]; memories: MemoryNote[] }
export type View = "bar" | "chat" | "history";
export interface AppState {
  phase: "idle" | "listening" | "thinking" | "speaking";
  purpose: "none" | "talk" | "dictate" | "mictest";
  /** showChat: the widget is on screen; expanded: History is open. */
  showChat: boolean; expanded: boolean; view: View; menuOpen: boolean; panelHeight: number; turnError: string | null;
  chat: ChatItem[]; streaming: string | null;
  jobs: Job[]; runningJobs: string[]; settings: Settings; claude: ClaudeStatus; claudeChecked: boolean;
  voices: string[]; launchAtLogin: boolean; lastError: string | null; earsOnDevice: boolean; sttReady: boolean;
  accessibility: boolean; version: string; overlayDisplay: { x: number; y: number; w: number; h: number };
  control: ControlState;
  chatMeta: ChatMeta; chats: ChatSummary[]; projects: ProjectSummary[]; skills: SkillSummary[];
  fullAccessReady: boolean; refreshingDevice: boolean;
}

/** What the assistant may do on the computer: setting key, title, explanation. */
export const CAPABILITIES: [keyof Settings, string, string][] = [
  ["cap_mouse_keyboard", "Mouse and keyboard", "Move, click, drag, scroll, type and press shortcuts."],
  ["cap_apps_windows", "Apps and windows", "Open, switch, move, resize, minimise and quit apps and windows; open links and files."],
  ["cap_read_ui", "Read and press on-screen controls", "Read windows through Accessibility and press buttons by name."],
  ["cap_applescript", "AppleScript and automation", "Script almost any Mac app directly (Finder, Mail, Music, Safari…)."],
  ["cap_shell", "Terminal commands", "Run commands in zsh with your permissions."],
  ["cap_files", "Read and write files", "Read, create and overwrite files, and list folders."],
  ["cap_clipboard", "Clipboard", "Read and set what you've copied."],
];

export const APPROVALS: [Approval, string, string][] = [
  ["Never", "Never ask", "Everything runs straight away. Esc stops it any time."],
  ["Risky", "Risky only", "Terminal commands, scripts, writing files and quitting apps wait for your OK."],
  ["Every", "Every step", "Every click and keystroke waits for your OK."],
];

/** What "Assist" (an empty ⌘↩) asks; the chat shows it as "Assist". */
export const ASSIST_PROMPT = "Look at my screen and help me with what I'm doing right now.";

/** Reasoning levels for `claude --effort`; "" leaves it to Claude Code. */
export const EFFORTS: [string, string][] = [["", "Default"], ["low", "Low"], ["medium", "Medium"], ["high", "High"], ["xhigh", "Extra high"], ["max", "Max"]];

/** A model's name for display: its label in the list, or the id as typed. */
export const modelName = (models: ModelChoice[], id: string) => models.find((m) => m.id === id)?.label.replace(" (newest)", "") ?? id;

export type Action = { type: string; [k: string]: unknown };
export const act = (action: Action) => invoke("act", { action }).catch((e) => console.error(e));
export const snapshot = () => invoke<AppState | null>("snapshot");
export const cursor = () => invoke<[number, number]>("cursor");
export const library = () => invoke<Library>("library");

/** Projects, skills and memory notes, re-read whenever the core says they changed. */
export function useLibrary(): Library | null {
  const [lib, set] = useState<Library | null>(null);
  useEffect(() => {
    let off: (() => void) | undefined;
    const load = () => library().then(set).catch(() => {});
    listen("library", load).then((u) => (off = u));
    load();
    return () => off?.();
  }, []);
  return lib;
}

/** The app's state, kept current from the core's "state" events. */
export function useAppState(): AppState | null {
  const [s, set] = useState<AppState | null>(null);
  useEffect(() => {
    let off: (() => void) | undefined;
    listen<AppState>("state", (e) => set(e.payload)).then((u) => (off = u));
    snapshot().then((v) => v && set(v));
    return () => off?.();
  }, []);
  return s;
}

export function useEvent<T>(name: string, fn: (p: T) => void) {
  useEffect(() => {
    let off: (() => void) | undefined;
    listen<T>(name, (e) => fn(e.payload)).then((u) => (off = u));
    return () => off?.();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [name]);
}

export const SHORTCUTS: [Shortcut, string][] = [
  ["CtrlOption", "⌃ control + ⌥ option"],
  ["CtrlOptionSpace", "⌃ control + ⌥ option + space"],
  ["ShiftControl", "⇧ shift + ⌃ control"],
  ["ShiftControlSpace", "⇧ shift + ⌃ control + space"],
  ["ShiftFn", "⇧ shift + fn"],
];
export const shortcutLabel = (s: Shortcut) => SHORTCUTS.find((x) => x[0] === s)?.[1] ?? s;

export const LANGUAGES: [string, string][] = [
  ["en", "English"], ["es", "Español"], ["ar", "العربية"], ["pt-BR", "Português (Brasil)"], ["hi", "हिन्दी"],
  ["fr", "Français"], ["de", "Deutsch"], ["ru", "Русский"], ["ur", "اردو"], ["it", "Italiano"], ["zh-Hans", "简体中文"],
  ["nl", "Nederlands"], ["tr", "Türkçe"], ["id", "Bahasa Indonesia"], ["ko", "한국어"], ["ja", "日本語"], ["pl", "Polski"], ["he", "עברית"],
];

export const OPENAI_VOICES = ["coral", "alloy", "ash", "ballad", "echo", "fable", "nova", "onyx", "sage", "shimmer", "verse"];

export const COLORS: Record<CursorColor, string> = { Blue: "#3380FF", Green: "#33CC66", Red: "#FF4D4D", Yellow: "#FFCC33" };

const two = (n: number) => String(n).padStart(2, "0");
export function scheduleLabel(s: Schedule): string {
  if (s === "Once") return "Once";
  if ("EveryHours" in s) return s.EveryHours === 1 ? "Every hour" : `Every ${s.EveryHours} hours`;
  if ("DailyAt" in s) return `Every day at ${two(s.DailyAt[0])}:${two(s.DailyAt[1])}`;
  if ("WeekdaysAt" in s) return `Weekdays at ${two(s.WeekdaysAt[0])}:${two(s.WeekdaysAt[1])}`;
  return `Weekends at ${two(s.WeekendsAt[0])}:${two(s.WeekendsAt[1])}`;
}

export function timeAgo(iso: string | null): string {
  if (!iso) return "";
  const d = (Date.now() - new Date(iso).getTime()) / 1000;
  if (d < 60) return "just now";
  if (d < 3600) return `${Math.floor(d / 60)}m ago`;
  if (d < 86400) return `${Math.floor(d / 3600)}h ago`;
  return new Date(iso).toLocaleDateString(undefined, { month: "short", day: "numeric" });
}
