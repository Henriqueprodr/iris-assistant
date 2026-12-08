import { ReactNode, useEffect, useRef, useState } from "react";
import {
  AudioLines, Brain, CheckCircle2, FolderKanban, Info, Keyboard, LogIn, MousePointerClick, Palette, RefreshCw, Shield, SlidersHorizontal, Briefcase, Sparkles, Volume2, XCircle, BookMarked,
} from "lucide-react";
import { Btn, Card, ModelPicker, Row, Segmented, Select, Text, Toggle } from "./kit";
import { MemoryPage, ProjectsPage, SkillsPage } from "./Library";
import { act, APP_ICONS, appIconTile, APPROVALS, AppState, CAPABILITIES, COLORS, CursorColor, EFFORTS, LANGUAGES, OPENAI_VOICES, SHORTCUTS, Settings as S, useAppState } from "../lib/ipc";

const PAGES = [
  { id: "general", label: "General", icon: SlidersHorizontal },
  { id: "brain", label: "Brain", icon: Brain },
  { id: "control", label: "Computer Control", icon: MousePointerClick },
  { id: "projects", label: "Projects", icon: FolderKanban },
  { id: "skills", label: "Skills", icon: Sparkles },
  { id: "memory", label: "Memory", icon: BookMarked },
  { id: "voice", label: "Voice & Hearing", icon: AudioLines },
  { id: "shortcuts", label: "Shortcuts", icon: Keyboard },
  { id: "appearance", label: "Appearance", icon: Palette },
  { id: "jobs", label: "Jobs", icon: Briefcase },
  { id: "permissions", label: "Permissions", icon: Shield },
  { id: "about", label: "About", icon: Info },
] as const;

function pageFromHash() {
  const q = window.location.hash.split("?")[1] || "";
  return new URLSearchParams(q).get("page") || "general";
}

// ---------------------------------------------------------------- pages

type Edit = <K extends keyof S>(k: K, v: S[K]) => void;

function General({ s, st, set }: { s: S; st: AppState; set: Edit }) {
  return (
    <>
      <Card title="Startup">
        <Row label="Launch at login" hint="Iris opens quietly in the menu bar when you log in.">
          <Toggle on={st.launchAtLogin} onChange={(on) => act({ type: "set_launch_at_login", on })} />
        </Row>
      </Card>
      <Card title="Privacy" note="When on, the pill, chat and drawings are left out of screen sharing, recordings and screenshots, including the ones I take to see your screen.">
        <Row label="Invisible to screen sharing">
          <Toggle on={s.invisible} onChange={(v) => set("invisible", v)} />
        </Row>
        <Row label="Most-visited sites in My Device" hint="When My Device refreshes, include the sites you visit most, from Safari, Chrome, Arc and other browsers' history (domains and visit counts only, kept on this Mac).">
          <Toggle on={s.read_browser_history} onChange={(v) => set("read_browser_history", v)} />
        </Row>
      </Card>
      <Card
        title="Seeing your screen"
        note={
          st.accessibility ? undefined : (
            <>Both need Accessibility. <button className="underline" onClick={() => act({ type: "open_permission", pane: "Privacy_Accessibility" })}>Turn it on</button></>
          )
        }
      >
        <Row label="Read whole windows" hint="Sends the full text of the windows on screen with each question, including what's scrolled out of view, so I can answer about all of a note, page or list.">
          <Toggle on={s.read_screen_text} onChange={(v) => set("read_screen_text", v)} />
        </Row>
        <Row label="Scroll to see more" hint="When the text isn't enough (pictures, long feeds), I scroll the view a page at a time, look, then scroll it back.">
          <Toggle on={s.scroll_to_see} onChange={(v) => set("scroll_to_see", v)} />
        </Row>
      </Card>
      <Card title="Looking things up">
        <Row label="Search the web and open links" hint="Search for current information and read web pages, including links on your screen. Bigger research still runs as a background job.">
          <Toggle on={s.web_access} onChange={(v) => set("web_access", v)} />
        </Row>
        <Row label="Read text in pictures (OCR)" hint="Reads small or dense text on screen, text inside images, and scanned PDFs on this Mac with Apple's text recognition.">
          <Toggle on={s.cap_ocr} onChange={(v) => set("cap_ocr", v)} />
        </Row>
      </Card>
      <Card title="Behaviour">
        <Row label="Sound effects" hint="Soft sounds when the chat opens, a message goes or arrives, and a job starts or finishes.">
          <Btn onClick={() => act({ type: "test_sound" })}><Volume2 className="size-3.5" /> Test</Btn>
          <Toggle on={s.sounds} onChange={(v) => set("sounds", v)} />
        </Row>
        <Row label="Subtitles" hint="Show the line being spoken at the bottom of the screen.">
          <Toggle on={s.subtitles} onChange={(v) => set("subtitles", v)} />
        </Row>
        <Row label="Say when a job is done">
          <Toggle on={s.speak_job_results} onChange={(v) => set("speak_job_results", v)} />
        </Row>
        <Row label="Answer in">
          <Select value={s.language} onChange={(v) => set("language", v)} options={LANGUAGES} />
        </Row>
      </Card>
    </>
  );
}

function BrainPage({ s, st, set }: { s: S; st: AppState; set: Edit }) {
  const c = st.claude;
  const efforts = EFFORTS.map(([v, l]): [string, string] => [v, v ? l : "Default (Claude Code's setting)"]);
  return (
    <>
      <Card title="Thinks with">
        {(
          [
            ["Claude", "Your Claude subscription", "Uses Claude Code on this Mac, signed in to your Claude Pro or Max plan. No API key."],
            ["Anthropic", "Anthropic API key", "Pay-as-you-go with your own key."],
            ["OpenAI", "OpenAI API key", "GPT models with your own key."],
          ] as const
        ).map(([id, label, hint]) => (
          <button key={id} onClick={() => set("brain", id)} className="flex w-full items-center gap-3 px-4 py-3 text-left">
            <span className={`flex size-[18px] items-center justify-center rounded-full ring-1 ${s.brain === id ? "bg-[#2f6fe0] ring-[#2f6fe0]" : "ring-white/25"}`}>
              {s.brain === id && <span className="size-1.5 rounded-full bg-white" />}
            </span>
            <span className="flex-1">
              <span className="block text-[13px] text-white/90">{label}{id === "Claude" && <span className="ml-2 rounded-full bg-[#2f6fe0]/25 px-1.5 py-0.5 text-[10px] font-semibold text-[#9cc0ff]">RECOMMENDED</span>}</span>
              <span className="block text-[11.5px] text-white/40">{hint}</span>
            </span>
          </button>
        ))}
      </Card>

      {s.brain === "Claude" && (
        <>
          <Card title="Claude subscription">
            <div className="flex items-center gap-3 px-4 py-3.5">
              {!st.claudeChecked ? (
                <RefreshCw className="size-5 animate-spin text-white/40" />
              ) : c.signed_in ? (
                <CheckCircle2 className="size-5 text-[#33cc66]" />
              ) : (
                <XCircle className="size-5 text-[#ff6b6b]" />
              )}
              <div className="flex-1">
                <div className="text-[13px] text-white/90">
                  {!st.claudeChecked ? "Checking…" : c.method === "custom endpoint" ? "Direct to your Claude endpoint" : c.signed_in ? "Signed in to Claude" : c.installed ? "Not signed in" : "Claude Code not found"}
                </div>
                <div className="text-[11.5px] text-white/40">{st.claudeChecked ? c.detail : "Asking Claude Code who's signed in."}</div>
              </div>
              <Btn onClick={() => act({ type: "check_claude" })}><RefreshCw className="size-3.5" /> Check</Btn>
              {c.installed && !c.signed_in && <Btn primary onClick={() => act({ type: "claude_login" })}><LogIn className="size-3.5" /> Sign in to Claude</Btn>}
              {!c.installed && st.claudeChecked && <Btn primary onClick={() => act({ type: "open_url", url: "https://claude.com/claude-code" })}>Install Claude Code</Btn>}
            </div>
            <Row label="Model" hint="For answers, Full Access and jobs. Each chat can pick its own in the Modes menu.">
              <ModelPicker value={s.claude_model} models={c.models} onChange={(v) => set("claude_model", v)} />
            </Row>
            <Row label="Reasoning" hint="How hard it thinks before answering. Low is the fastest; higher is slower and uses more of your plan.">
              <Select value={s.claude_effort} onChange={(v) => set("claude_effort", v)} options={efforts} />
            </Row>
            <Row label="Quick model" hint="For chat titles, memory notes and tidying dictation.">
              <ModelPicker value={s.claude_fast_model} models={c.models} onChange={(v) => set("claude_fast_model", v)} />
            </Row>
            <Row label="Quick reasoning">
              <Select value={s.claude_fast_effort} onChange={(v) => set("claude_fast_effort", v)} options={efforts} />
            </Row>
            <Row label="Claude Code location" hint={c.path ? `Found at ${c.path}` : "Leave empty to find it automatically."}>
              <Text value={s.claude_path} onChange={(v) => set("claude_path", v)} placeholder="~/.local/bin/claude" />
            </Row>
            <Row label="Use Claude Code's custom endpoint" hint="If Claude Code is set up with its own endpoint (ANTHROPIC_BASE_URL in ~/.claude/settings.json), read it from there and send questions to it directly. Off: Iris never opens that file.">
              <Toggle on={s.use_claude_code_endpoint} onChange={(v) => { set("use_claude_code_endpoint", v); setTimeout(() => act({ type: "check_claude" }), 300); }} />
            </Row>
          </Card>
          <p className="-mt-3 mb-5 px-1 text-[11.5px] leading-[17px] text-white/40">
            {c.method === "custom endpoint" ? (
              <>Claude Code is set up with its own endpoint, so Iris sends questions there directly, the same way Claude Code does: answers stream in at once and repeat context is cached.</>
            ) : (
              <>Iris runs <code className="rounded bg-white/10 px-1">claude -p</code> for each question, so it uses your plan's limits. Your login stays in Claude Code; this app never sees it.</>
            )}
          </p>
        </>
      )}
      {s.brain === "Anthropic" && (
        <Card title="Anthropic">
          <Row label="API key"><Text secret value={s.anthropic_key} onChange={(v) => set("anthropic_key", v)} placeholder="sk-ant-…" /></Row>
          <Row label="Model"><Text value={s.anthropic_model} onChange={(v) => set("anthropic_model", v)} /></Row>
          <Row label="Quick model"><Text value={s.anthropic_fast_model} onChange={(v) => set("anthropic_fast_model", v)} /></Row>
        </Card>
      )}
      {s.brain === "OpenAI" && (
        <Card title="OpenAI">
          <Row label="API key"><Text secret value={s.openai_key} onChange={(v) => set("openai_key", v)} placeholder="sk-…" /></Row>
          <Row label="Model"><Text value={s.openai_model} onChange={(v) => set("openai_model", v)} /></Row>
          <Row label="Quick model"><Text value={s.openai_fast_model} onChange={(v) => set("openai_fast_model", v)} /></Row>
        </Card>
      )}
    </>
  );
}

function ControlPage({ s, st, set }: { s: S; st: AppState; set: Edit }) {
  const on = s.computer_control;
  return (
    <>
      <Card note="Pick Full Access from the chips under the chat box to let a chat operate your Mac: it then does what you ask (open, switch, click, type, send, arrange…) instead of telling you how. Press Esc any time to stop it.">
        <Row label="Allow Full Access (Computer Use)" hint="Lets chats switched to Full Access click, type, switch windows and run things for you.">
          <Toggle on={on} onChange={(v) => set("computer_control", v)} />
        </Row>
        <Row label="New chats start in" hint="You can switch any chat with its Access chip.">
          <Segmented value={s.default_access} options={[["Assist", "Assist"], ["FullAccess", "Full Access"]]} onChange={(v) => set("default_access", v)} />
        </Row>
      </Card>
      <div className={on ? "" : "pointer-events-none opacity-40"}>
        <Card title="What it may do">
          {CAPABILITIES.map(([key, label, hint]) => (
            <Row key={key} label={label} hint={hint}>
              <Toggle on={!!s[key]} onChange={(v) => set(key, v as never)} />
            </Row>
          ))}
        </Card>
        <Card title="Asking first (Full Access)" note={APPROVALS.find(([a]) => a === s.approval)?.[2]}>
          <Row label="Ask before acting">
            <Segmented value={s.approval} options={APPROVALS.map(([a, l]): [S["approval"], string] => [a, l])} onChange={(v) => set("approval", v)} />
          </Row>
        </Card>
        <Card title="While it works">
          <Row label={`Most actions per request · ${s.max_steps}`} hint="It stops and tells you where it got to when it reaches this.">
            <input type="range" min={5} max={150} step={5} value={s.max_steps} onChange={(e) => set("max_steps", parseInt(e.target.value, 10))} className="w-[220px] accent-[#2f6fe0]" />
          </Row>
          <Row label="Show what it's doing" hint="The companion cursor flies to each click and captions every action.">
            <Toggle on={s.show_actions} onChange={(v) => set("show_actions", v)} />
          </Row>
        </Card>
        <Card title="Permissions" note="macOS also asks once for each app it scripts (System Events, Finder, Safari…). Click Allow.">
          <Row label={<span className="flex items-center gap-2">Accessibility{st.accessibility ? <CheckCircle2 className="size-3.5 text-[#33cc66]" /> : <XCircle className="size-3.5 text-[#ff6b6b]" />}</span>} hint="Needed to click, type and press controls.">
            <Btn onClick={() => act({ type: "open_permission", pane: "Privacy_Accessibility" })}>Open</Btn>
          </Row>
          <Row label="Automation" hint="Lets it script other apps and switch their windows.">
            <Btn onClick={() => act({ type: "open_permission", pane: "Privacy_Automation" })}>Open</Btn>
          </Row>
        </Card>
      </div>
    </>
  );
}

function VoicePage({ s, st, set }: { s: S; st: AppState; set: Edit }) {
  const hasKey = !!s.openai_key.trim();
  const listening = st.purpose === "mictest";
  return (
    <>
      <Card title="Hearing" note={st.earsOnDevice ? "Your voice is turned into text on this Mac with Apple's speech recognition." : "Your voice is sent to OpenAI to be turned into text."}>
        <Row label="Recognise speech with" hint={!st.sttReady ? "The on-device helper is missing; rebuild the app." : undefined}>
          <Select
            value={hasKey && !s.prefer_on_device ? "openai" : "mac"}
            onChange={(v) => set("prefer_on_device", v === "mac")}
            options={hasKey ? [["mac", "This Mac (private, free)"], ["openai", "OpenAI (more accurate)"]] : [["mac", "This Mac (private, free)"]]}
          />
        </Row>
        <Row label="Dictation language">
          <Select value={s.dictation_language} onChange={(v) => set("dictation_language", v)} options={[["auto", "Same as answers"], ...LANGUAGES]} />
        </Row>
        <Row label="Words to spell right" hint="Names and jargon, comma separated.">
          <Text value={s.custom_words} onChange={(v) => set("custom_words", v)} placeholder="Names, places, product names" />
        </Row>
        <Row label="Microphone test" hint="Talk for three seconds; I'll show what I heard.">
          <Btn onClick={() => act({ type: "mic_test" })}>{listening ? "Listening…" : "Test microphone"}</Btn>
        </Row>
      </Card>
      <Card title="Speaking">
        <Row label="Voice">
          <Select
            value={hasKey && !s.use_system_voice ? "openai" : "mac"}
            onChange={(v) => set("use_system_voice", v === "mac")}
            options={hasKey ? [["mac", "Mac voice"], ["openai", "OpenAI voice"]] : [["mac", "Mac voice"]]}
          />
        </Row>
        {hasKey && !s.use_system_voice ? (
          <Row label="OpenAI voice"><Select value={s.voice} onChange={(v) => set("voice", v)} options={OPENAI_VOICES.map((v) => [v, v[0].toUpperCase() + v.slice(1)])} /></Row>
        ) : (
          <Row label="Mac voice" hint="Download more voices in System Settings → Accessibility → Spoken Content.">
            <Select value={s.system_voice} onChange={(v) => set("system_voice", v)} options={[["", "System default"], ...st.voices.map((v): [string, string] => [v, v])]} />
          </Row>
        )}
        <Row label={`Speed · ${s.speech_speed.toFixed(2)}×`}>
          <input type="range" min={0.7} max={1.6} step={0.05} value={s.speech_speed} onChange={(e) => set("speech_speed", parseFloat(e.target.value))} className="w-[220px] accent-[#2f6fe0]" />
        </Row>
      </Card>
      <Card title="OpenAI (optional)" note="Add a key only if you want OpenAI's transcription and voices. Thinking still uses your Brain setting.">
        <Row label="OpenAI API key"><Text secret value={s.openai_key} onChange={(v) => set("openai_key", v)} placeholder="sk-…" /></Row>
      </Card>
    </>
  );
}

function ShortcutsPage({ s, set }: { s: S; set: Edit }) {
  const opts = SHORTCUTS.map(([k, l]): [string, string] => [k, l]);
  return (
    <>
      <Card title="Hold to use">
        <Row label="Talk about your screen" hint="Hold, speak, let go."><Select value={s.push_to_talk} onChange={(v) => set("push_to_talk", v as S["push_to_talk"])} options={opts} width={250} /></Row>
        <Row label="Dictate into any app" hint="Hold, speak, let go. Tap space while holding for hands-free."><Select value={s.dictation} onChange={(v) => set("dictation", v as S["dictation"])} options={opts} width={250} /></Row>
      </Card>
      <Card title="Everywhere">
        <Row label="⌘ ↩  Ask about my screen · ⌘ \  Show or hide" hint="Work from any app. Turn off if they clash with another app.">
          <Toggle on={s.global_shortcuts} onChange={(v) => set("global_shortcuts", v)} />
        </Row>
        <Row label="Open the chat to type"><kbd className="k">⌃</kbd><kbd className="k">⌃</kbd><span className="text-[11.5px] text-white/40">double-tap control</span></Row>
        <Row label="Move the bar or chat" hint="80-pt steps while Iris has keyboard focus."><kbd className="k">⌘</kbd><kbd className="k">↑</kbd><kbd className="k">↓</kbd><kbd className="k">←</kbd><kbd className="k">→</kbd></Row>
        <Row label="Stop talking, drawing, listening or working on your Mac"><kbd className="k">Esc</kbd></Row>
      </Card>
    </>
  );
}

function AppearancePage({ s, set }: { s: S; set: Edit }) {
  return (
    <>
      <Card title="App icon" note="Updates Iris.app's icon in Finder / Spotlight, the toolbar button, menu bar popover, and About. Relaunch Finder or your Dock if macOS keeps an older icon cached.">
        <div className="grid grid-cols-3 gap-2.5 p-3.5">
          {APP_ICONS.map(({ id, name, note, tile }) => {
            const on = (s.app_icon ?? "K4") === id;
            return (
              <button
                key={id}
                type="button"
                title={note}
                onClick={() => set("app_icon", id)}
                className={`flex items-center gap-2.5 rounded-xl border p-2 text-left transition ${
                  on
                    ? "border-[#3380ff] bg-[#2f6fe0]/18 ring-1 ring-[#3380ff]/60"
                    : "border-white/[0.08] bg-white/[0.03] hover:border-white/20 hover:bg-white/[0.07]"
                }`}
              >
                <img src={tile} alt={name} className="size-10 shrink-0" />
                <div className="min-w-0 flex-1">
                  <div className="truncate text-[12.5px] font-medium text-white/95">{name}</div>
                  <div className="truncate text-[10.5px] text-white/45">{note}</div>
                </div>
              </button>
            );
          })}
        </div>
      </Card>
      <Card title="Companion cursor">
        <Row label="Colour" hint="The little cursor and its drawings.">
          <div className="flex gap-2">
            {(Object.keys(COLORS) as CursorColor[]).map((c) => (
              <button key={c} title={c} onClick={() => set("cursor_color", c)}
                className={`size-7 rounded-full ring-2 transition ${s.cursor_color === c ? "ring-white" : "ring-transparent hover:ring-white/30"}`}
                style={{ background: COLORS[c] }} />
            ))}
          </div>
        </Row>
        <Row label="Hide it when idle" hint="It still shows up while listening, thinking and pointing.">
          <Toggle on={s.hide_cursor} onChange={(v) => set("hide_cursor", v)} />
        </Row>
      </Card>
    </>
  );
}

function JobsPage({ s, set }: { s: S; set: Edit }) {
  return (
    <Card title="Background jobs" note="Each job is a folder with job.json and a note.md you can read anywhere. Repeating jobs run while this Mac is awake.">
      <Row label="Jobs folder"><Text value={s.jobs_folder} onChange={(v) => set("jobs_folder", v)} width={320} /></Row>
      <Row label="Show in Finder"><Btn onClick={() => act({ type: "open_jobs_folder" })}>Open</Btn></Row>
    </Card>
  );
}

function PermissionsPage({ st }: { st: AppState }) {
  const rows: [string, string, string, boolean | null][] = [
    ["Microphone", "To hear you while you hold the talk keys.", "Privacy_Microphone", null],
    ["Speech Recognition", "To turn your voice into text on this Mac.", "Privacy_SpeechRecognition", null],
    ["Screen Recording", "To see your screen when you ask.", "Privacy_ScreenCapture", null],
    ["Accessibility", "To read whole windows, scroll for a closer look, paste dictation, and click and type for you.", "Privacy_Accessibility", st.accessibility],
    ["Automation", "To script other apps and switch their windows when you ask it to do things.", "Privacy_Automation", null],
  ];
  return (
    <Card title="macOS permissions" note="After a rename or rebuild macOS may ask again. If a switch is already on but something doesn't work, turn it off and on.">
      {rows.map(([label, hint, pane, ok]) => (
        <Row key={pane} label={<span className="flex items-center gap-2">{label}{ok === true && <CheckCircle2 className="size-3.5 text-[#33cc66]" />}{ok === false && <XCircle className="size-3.5 text-[#ff6b6b]" />}</span>} hint={hint}>
          <Btn onClick={() => act({ type: "open_permission", pane })}>Open</Btn>
        </Row>
      ))}
    </Card>
  );
}

function AboutPage({ s, st }: { s: S; st: AppState }) {
  return (
    <>
      <div className="mb-6 flex items-center gap-4 px-1">
        <img src={appIconTile(s.app_icon)} className="size-16 shrink-0" alt="" />
        <div>
          <div className="text-[18px] font-semibold">Iris</div>
          <div className="text-[12px] text-white/45">Version {st.version}</div>
        </div>
      </div>
      <Card title="How it works" note="Iris is an unofficial, independent open-source project inspired by HeyClicky and Cluely. It is not affiliated with or endorsed by either, and contains none of their code, sounds or artwork.">
        <Row label="Thinking" hint="Your Claude subscription via Claude Code, or your own API keys." />
        <Row label="Hearing and speaking" hint="Apple's on-device speech and voices, or OpenAI if you add a key." />
      </Card>
      <Card>
        <Row label="Quit Iris"><Btn onClick={() => act({ type: "quit" })}>Quit</Btn></Row>
      </Card>
    </>
  );
}

// ---------------------------------------------------------------- window

export default function SettingsWindow() {
  const st = useAppState();
  const [page, setPage] = useState(pageFromHash());
  const [draft, setDraft] = useState<S | null>(null);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => {
    const on = () => setPage(pageFromHash());
    window.addEventListener("hashchange", on);
    const key = (e: KeyboardEvent) => e.metaKey && e.key === "w" && window.close();
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("hashchange", on);
      window.removeEventListener("keydown", key);
    };
  }, []);
  // take the core's settings unless we're mid-edit
  useEffect(() => {
    if (st && timer.current === undefined) setDraft(st.settings);
  }, [st]);
  if (!st || !draft) return <div className="h-screen bg-[#242424]/60" />;
  const set: Edit = (k, v) => {
    const next = { ...draft, [k]: v };
    setDraft(next);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      act({ type: "save_settings", settings: next });
      timer.current = undefined;
    }, 350);
  };
  const props = { s: draft, st, set };
  return (
    <div className="flex h-screen w-screen text-white">
      <aside className="flex w-[210px] shrink-0 flex-col gap-0.5 px-3 pt-14 pb-4" data-tauri-drag-region>
        {PAGES.map(({ id, label, icon: Icon }) => (
          <button key={id} onClick={() => setPage(id)}
            className={`flex items-center gap-2.5 rounded-lg px-2.5 py-[7px] text-left text-[13px] transition ${page === id ? "bg-white/[.12] text-white" : "text-white/70 hover:bg-white/[.06]"}`}>
            <Icon className="size-4 opacity-80" /> {label}
          </button>
        ))}
      </aside>
      <main className="scroll-thin flex-1 overflow-y-auto bg-[#1c1c1e]/85 px-8 pt-12 pb-10">
        <div className="absolute inset-x-0 top-0 h-10" data-tauri-drag-region />
        <h1 className="mb-5 text-[22px] font-semibold">{PAGES.find((p) => p.id === page)?.label}</h1>
        {page === "general" && <General {...props} />}
        {page === "brain" && <BrainPage {...props} />}
        {page === "control" && <ControlPage {...props} />}
        {page === "projects" && <ProjectsPage st={st} />}
        {page === "skills" && <SkillsPage />}
        {page === "memory" && <MemoryPage {...props} />}
        {page === "voice" && <VoicePage {...props} />}
        {page === "shortcuts" && <ShortcutsPage {...props} />}
        {page === "appearance" && <AppearancePage {...props} />}
        {page === "jobs" && <JobsPage {...props} />}
        {page === "permissions" && <PermissionsPage st={st} />}
        {page === "about" && <AboutPage {...props} />}
      </main>
    </div>
  );
}
