import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { ArrowDown, AudioLines, Check, CircleAlert, Copy, CornerDownLeft, Eye, HatGlasses, Image, ImageOff, RotateCw, ShieldAlert, X } from "lucide-react";
import { act, AppState, ASSIST_PROMPT, ChatItem, useAppState, useEvent } from "../lib/ipc";
import { Markdown } from "../lib/Markdown";
import { HistoryView } from "./HistoryView";
import { Modes } from "./Modes";
import { IconButton, Key, Mark, Shimmer, Tip, TipKey, ToolbarButton } from "./parts";

const BAR = 104;
const BAR_INVISIBLE = 120;

/** Empty space anywhere in the widget drags it (4-point threshold); double-click puts it back. */
function DragArea() {
  const down = useRef<{ x: number; y: number } | null>(null);
  const moved = useRef<number>(0);
  useEffect(() => {
    // the drag runs natively; tell the core where the widget ended up once it settles
    let timer: ReturnType<typeof setTimeout> | undefined;
    let off: (() => void) | undefined;
    getCurrentWindow()
      .onMoved(() => {
        if (Date.now() - moved.current > 10_000) return;
        clearTimeout(timer);
        timer = setTimeout(() => act({ type: "pill_moved" }), 250);
      })
      .then((u) => (off = u));
    return () => {
      clearTimeout(timer);
      off?.();
    };
  }, []);
  return (
    <button
      aria-label="Drag Iris"
      className="absolute inset-0 z-0 h-full w-full cursor-default bg-transparent"
      tabIndex={-1}
      type="button"
      onMouseDown={(e) => {
        if (e.button !== 0) return;
        e.preventDefault();
        down.current = { x: e.screenX, y: e.screenY };
      }}
      onMouseMove={(e) => {
        const d = down.current;
        if (!d) return;
        if (Math.hypot(e.screenX - d.x, e.screenY - d.y) >= 4) {
          down.current = null;
          moved.current = Date.now();
          getCurrentWindow().startDragging().catch(() => {});
        }
      }}
      onMouseUp={() => (down.current = null)}
      onDoubleClick={() => act({ type: "reset_position" })}
    />
  );
}

// ---------------------------------------------------------------- input

function InputRow({ s, text, setText, focused, setFocused, input }: {
  s: AppState; text: string; setText: (t: string) => void; focused: boolean; setFocused: (f: boolean) => void; input: React.RefObject<HTMLTextAreaElement | null>;
}) {
  const busy = s.phase === "thinking" || s.phase === "speaking" || !!s.control?.acting;
  const history = s.view === "history";
  const send = () => {
    const t = text.trim();
    if (history) return; // History's own Enter opens the chosen row
    if (!t) act({ type: "ask_screen", source: "widget" });
    else act({ type: "send", text: t });
    setText("");
  };
  let placeholder: React.ReactNode;
  // a spoken question shows its progress in the bar (the answer is spoken and drawn)
  const voiceState = s.purpose === "talk" ? "Listening…" : s.purpose === "dictate" ? "Dictating…" : s.phase === "thinking" ? "Thinking…" : s.phase === "speaking" ? "Speaking…" : null;
  if (history) placeholder = "Search or ask anything";
  else if (s.view === "bar" && voiceState) placeholder = <span className="shimmer shimmer-fg-90 shimmer-repeat-delay-0">{voiceState}</span>;
  else if (s.view === "chat" && !focused) placeholder = (
    <span className="inline-flex items-center gap-1.5">
      <Key tone="outline" className="h-5 min-w-7 px-1.5 text-[11px]">Tab</Key>
      <span className="shrink-0 text-white/46">to focus</span>
    </span>
  );
  else if (s.view === "chat" && s.chat.length) placeholder = "Ask follow-up";
  else placeholder = s.settings.use_screen ? "Ask anything about your screen" : "Ask or search anything";
  const stopping = busy && !text;
  return (
    <form className="relative z-10 shrink-0" onSubmit={(e) => { e.preventDefault(); send(); }}>
      <div className={`relative min-h-14 flex-1 overflow-hidden rounded-t-2xl transition-[background-color] duration-200 ${history ? "bg-white/[0.06]" : "bg-white/[0.18]"}`}>
        <div className="relative z-10 min-h-14">
          {!text && (
            <div className="pointer-events-none absolute inset-y-0 right-14 left-4 z-10 flex items-center font-medium text-[15px] text-white/50 leading-5">
              <button type="button" tabIndex={-1} onClick={() => input.current?.focus()} className="pointer-events-auto max-w-full cursor-text truncate bg-transparent p-0 text-left font-medium text-[15px] text-white/50 leading-5">
                {placeholder}
              </button>
            </div>
          )}
          <textarea
            ref={input}
            rows={1}
            wrap="off"
            value={text}
            onFocus={() => setFocused(true)}
            onBlur={() => setFocused(false)}
            onChange={(e) => setText(e.target.value.replace(/\n/g, " "))}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                send();
              }
            }}
            className={`scroll-thin pointer-events-auto block min-h-14 resize-none overflow-x-auto whitespace-pre bg-transparent py-[18px] pr-2 pl-4 font-medium text-[15px] text-fg leading-5 outline-none ${stopping ? "w-[calc(100%-7.5rem)]" : "w-[calc(100%-3.5rem)]"}`}
          />
        </div>
        {stopping ? (
          <button aria-label="Stop" title="Stop (Esc)" type="button" tabIndex={-1} onMouseDown={(e) => e.preventDefault()} onClick={() => act({ type: "stop" })}
            className="absolute top-1/2 right-3 z-20 inline-flex size-8 -translate-y-1/2 items-center justify-center rounded-full bg-white/[0.16] text-white transition-colors hover:bg-white/[0.22]">
            <span className="size-2.5 rounded-[2px] bg-current" />
          </button>
        ) : !history && (
          <button aria-label={text.trim() ? "Send" : "Assist"} type="submit" tabIndex={-1} onMouseDown={(e) => e.preventDefault()}
            className="absolute top-1/2 right-3 z-20 inline-flex size-8 -translate-y-1/2 items-center justify-center rounded-lg p-0 text-white/68 transition-colors hover:bg-white/10 hover:text-white">
            <Key tone="strong" className="size-8 px-0"><CornerDownLeft className="size-3.5 stroke-[2.25]" /></Key>
          </button>
        )}
      </div>
    </form>
  );
}

// ---------------------------------------------------------------- thread

function UserRow({ item }: { item: ChatItem }) {
  const assist = item.text === ASSIST_PROMPT;
  return (
    <div className="flex flex-col items-end gap-1 px-3 pt-1.5 pb-3">
      <div className="relative max-w-[78%] cursor-default select-text">
        <div
          className={`relative rounded-[17px] rounded-br-[6px] px-3.5 py-2.5 font-medium text-[13px] leading-5 backdrop-blur-md ${assist ? "text-white/95" : "text-white/92"}`}
          style={{
            backgroundColor: assist ? "rgba(255, 255, 255, 0.18)" : "rgba(255, 255, 255, 0.135)",
            boxShadow: "0 10px 24px rgba(0, 0, 0, 0.16), 0 0 0 0.5px rgba(255, 255, 255, 0.12), inset 0 1px 0 rgba(255, 255, 255, 0.16), inset 0 -1px 0 rgba(0, 0, 0, 0.18)",
          }}
        >
          <p className="selectable whitespace-pre-wrap break-words">{assist ? "Assist" : item.text}</p>
        </div>
      </div>
      {item.screen && (
        <span className="inline-flex min-h-6 items-center gap-1.5 rounded-sm px-1 text-muted text-xs">
          <Image className="size-3" /> Used your screen
        </span>
      )}
    </div>
  );
}

function Steps({ steps }: { steps: string[] }) {
  if (!steps.length) return null;
  return (
    <div className="mb-1 flex flex-col gap-0.5">
      {steps.map((n, i) => <p key={i} className="rise w-fit max-w-full truncate text-muted text-xs">{n}</p>)}
    </div>
  );
}

function CopyButton({ text }: { text: string }) {
  const [done, setDone] = useState(false);
  return (
    <Tip label={done ? "Copied" : "Copy response"} below align="start">
      <button
        type="button"
        tabIndex={-1}
        onMouseDown={(e) => e.preventDefault()}
        onClick={() => {
          act({ type: "copy_text", text });
          setDone(true);
          setTimeout(() => setDone(false), 2000);
        }}
        className="pop mt-1 -ml-0.5 inline-flex size-6 items-center justify-center rounded-md bg-transparent text-white/38 transition-[background-color,color] duration-150 hover:bg-white/[0.08] hover:text-white/74 active:scale-[0.96]"
      >
        {done ? <Check className="pop size-3.5" /> : <Copy className="pop size-3.5" />}
      </button>
    </Tip>
  );
}

function AssistantRow({ item }: { item: ChatItem }) {
  return (
    <div className="px-3 pt-0 pb-3.5" style={{ contentVisibility: "auto" }}>
      <Steps steps={item.notes} />
      <div className="selectable cursor-default break-words text-[14px] text-fg leading-6">
        <Markdown text={item.text} />
      </div>
      <CopyButton text={item.text} />
    </div>
  );
}

/** The reply while it streams in: each new word fades in from a blur. */
function StreamText({ text }: { text: string }) {
  const parts = text.split(/(\s+)/);
  return (
    <p className="whitespace-pre-wrap break-words text-[14px] text-fg leading-6">
      {parts.map((p, i) => (/^\s+$/.test(p) || !p ? p : <span key={i} className="sd-in">{p}</span>))}
    </p>
  );
}

/** "May I…?" while computer control waits for the person's OK. */
export function ApprovalCard({ s, compact }: { s: AppState; compact?: boolean }) {
  const a = s.control?.approval;
  if (!a) return null;
  const btn = "inline-flex items-center gap-1.5 rounded-full px-2.5 py-1.5 font-medium text-[11px] transition-[background-color,scale] duration-150 hover:scale-[1.03] active:scale-[0.96]";
  return (
    <div className={`${compact ? "" : "mx-3 mb-3"} rise rounded-2xl bg-white/[0.07] p-3`}>
      <div className="flex items-center gap-1.5 font-semibold text-[12px] text-fg">
        <ShieldAlert className="size-3.5 text-[#ffd866]" /> {a.risky ? "Okay to do this?" : "Next step, okay?"}
      </div>
      <div className="selectable scroll-thin mt-1.5 max-h-[84px] overflow-y-auto whitespace-pre-wrap break-words font-mono text-[11.5px] text-white/80 leading-[17px]">{a.desc}</div>
      <div className="mt-2.5 flex flex-wrap gap-1.5">
        <button onClick={() => act({ type: "approve", answer: "allow" })} className={`${btn} bg-white text-[rgba(9,14,15,0.9)] hover:bg-white/90`}>Allow</button>
        <button onClick={() => act({ type: "approve", answer: "allow_all" })} className={`${btn} border border-white/15 bg-white/[0.08] text-white hover:bg-white/[0.14]`}>Allow for this request</button>
        <button onClick={() => act({ type: "approve", answer: "deny" })} className={`${btn} text-white/70 hover:bg-white/10`}>Don't</button>
      </div>
    </div>
  );
}

function Working({ s }: { s: AppState }) {
  const [early, setEarly] = useState(true);
  useEffect(() => {
    const t = setTimeout(() => setEarly(false), 1200);
    return () => clearTimeout(t);
  }, []);
  const steps = s.control?.steps ?? [];
  const lastUser = [...s.chat].reverse().find((c) => c.user);
  const label = s.control?.acting ? "Working on your Mac…" : early && lastUser?.screen ? "Reading your screen…" : "Thinking…";
  return (
    <div className="px-3 pt-0 pb-3.5">
      <Steps steps={steps} />
      <Shimmer>{label}</Shimmer>
    </div>
  );
}

function Thread({ s }: { s: AppState }) {
  const [streaming, setStreaming] = useState<string | null>(s.streaming);
  const [atBottom, setAtBottom] = useState(true);
  const scroller = useRef<HTMLDivElement>(null);
  useEvent<{ text: string | null }>("delta", (p) => setStreaming(p.text));
  useEffect(() => setStreaming(s.streaming), [s.streaming]);
  const follow = useRef(true);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && follow.current) el.scrollTop = el.scrollHeight;
  }, [s.chat.length, streaming, s.phase, s.control?.steps.length, s.control?.approval]);
  useEffect(() => {
    // ⌘⇧↑ / ⌘⇧↓
    const on = (e: Event) => scroller.current?.scrollBy({ top: (e as CustomEvent<number>).detail, behavior: "smooth" });
    window.addEventListener("pa-scroll", on);
    return () => window.removeEventListener("pa-scroll", on);
  }, []);
  const busy = s.phase === "thinking" || !!s.control?.acting;
  const lastIsUser = s.chat.length > 0 && s.chat[s.chat.length - 1].user;
  const steps = s.control?.steps ?? [];
  return (
    <div className="pointer-events-auto relative z-10 min-h-0 flex-1 pt-3">
      <div
        ref={scroller}
        onScroll={(e) => {
          const el = e.currentTarget;
          const bottom = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
          follow.current = bottom;
          setAtBottom(bottom);
        }}
        className={`scroll-thin relative h-full overflow-x-hidden overflow-y-auto px-1.5 ${streaming ? "" : "scroll-smooth"}`}
        style={{
          scrollbarGutter: "stable",
          WebkitMaskImage: atBottom ? undefined : "linear-gradient(to bottom, black 0%, black calc(100% - 60px), transparent 100%)",
        }}
      >
        {s.chat.length === 0 && !busy && (
          <div className="flex h-full min-h-[160px] items-center justify-center px-8">
            <p className="text-center text-[14px] text-white/45">Ask anything. I can see your screen, find your files and use your Mac.</p>
          </div>
        )}
        {s.chat.map((c, i) => (c.user ? <UserRow key={`${s.chatMeta?.id}-${i}`} item={c} /> : <AssistantRow key={`${s.chatMeta?.id}-${i}`} item={c} />))}
        {streaming ? (
          <div className="px-3 pt-0 pb-3.5">
            <Steps steps={steps} />
            <StreamText text={streaming} />
          </div>
        ) : (busy || (s.phase === "speaking" && lastIsUser)) && lastIsUser ? (
          <Working s={s} />
        ) : null}
        <ApprovalCard s={s} />
      </div>
      {!atBottom && (
        <div className="pointer-events-none absolute right-0 bottom-0 z-20 flex justify-end pr-3.5 pb-3">
          <Tip label={<>⌘ ⇧ ↑ or ↓ to scroll</>}>
            <button
              type="button"
              tabIndex={-1}
              onClick={() => {
                follow.current = true;
                scroller.current?.scrollTo({ top: scroller.current.scrollHeight, behavior: "smooth" });
              }}
              className="rise pointer-events-auto inline-flex size-7 items-center justify-center rounded-full bg-[linear-gradient(#2e3039,#272a31)] text-fg shadow-[0_85px_34px_#00000005,0_48px_29px_#00000014,0_21px_21px_#00000021,0_5px_12px_#00000029,inset_0_-1px_#16171a,inset_0_0.5px_#afb3c4] transition hover:scale-105 hover:brightness-125"
            >
              <ArrowDown className="size-4" />
            </button>
          </Tip>
        </div>
      )}
    </div>
  );
}

// ---------------------------------------------------------------- toolbar

function Listen({ s }: { s: AppState }) {
  const [level, setLevel] = useState(0);
  useEvent<number>("level", (v) => setLevel(v));
  const listening = s.purpose === "talk";
  if (!listening) {
    return (
      <IconButton label="Listen" below tip={<>Talk <TipKey>⌃</TipKey><TipKey>⌥</TipKey></>} onClick={() => act({ type: "toggle_listen" })}>
        <AudioLines className="size-5" />
      </IconButton>
    );
  }
  return (
    <div className="flex h-10 items-center justify-center">
      <Tip label="Send" below>
        <button aria-label="Stop listening" type="button" tabIndex={-1} onMouseDown={(e) => e.preventDefault()} onClick={() => act({ type: "toggle_listen" })}
          className="pointer-events-auto inline-flex size-[26px] items-center justify-center rounded-full bg-white text-[rgba(9,14,15,0.9)] transition-colors hover:bg-white/90">
          <span className="size-2.5 rounded-[2px] bg-current" />
        </button>
      </Tip>
      <span className="pointer-events-none absolute top-1/2 left-full ml-1.5 flex h-4 -translate-y-1/2 items-center gap-[2px]">
        {[0.6, 1, 0.75, 0.9, 0.55].map((k, i) => (
          <span key={i} className="w-[2px] rounded-full bg-white/80 transition-[height] duration-75" style={{ height: 3 + 13 * Math.min(1, level * k * 1.6) }} />
        ))}
      </span>
    </div>
  );
}

function Toolbar({ s }: { s: AppState }) {
  const chat = s.view === "chat";
  const unread = s.jobs.filter((j) => j.unread).length;
  return (
    <div className="relative z-10 flex w-full shrink-0 flex-col">
      <div className="grid h-12 grid-cols-[1fr_auto_1fr] items-center bg-black/[0.13] text-fg/70">
        <div className="flex min-w-0 items-center justify-start gap-2 pl-3">
          <IconButton label="Open Settings" below tip={<>Open Settings <TipKey>⌘</TipKey><TipKey>,</TipKey></>} onClick={() => act({ type: "open_settings", page: null })}>
            <Mark icon={s.settings.app_icon} />
          </IconButton>
          {s.runningJobs.length > 0 && <span className="shimmer text-[12px] font-medium text-white/60">{s.runningJobs.length === 1 ? "1 job running" : `${s.runningJobs.length} jobs running`}</span>}
        </div>
        <div className="flex min-w-0 items-center justify-center gap-0.5">
          <IconButton label="Use screen" below tip={s.settings.use_screen ? "Using your screen" : "Not using your screen"} active={s.settings.use_screen} dot={s.settings.use_screen}
            onClick={() => act({ type: "set_use_screen", on: !s.settings.use_screen })}>
            {s.settings.use_screen ? <Image className="size-5" /> : <ImageOff className="size-5 opacity-60" />}
          </IconButton>
          <IconButton label={s.settings.invisible ? "Undetectable" : "Detectable"} below tip={s.settings.invisible ? "Undetectable: hidden from screen shares" : "Detectable: shows in screen shares"} active={s.settings.invisible}
            onClick={() => act({ type: "set_invisible", on: !s.settings.invisible })}>
            {s.settings.invisible ? <HatGlasses className="size-5" /> : <Eye className="size-5" />}
          </IconButton>
          <Modes s={s} up={s.view !== "bar"} />
          <div className="h-5 w-px bg-white/[0.08]" />
          <div className="relative h-10 w-10 shrink-0"><Listen s={s} /></div>
        </div>
        <div className="flex min-w-0 items-center justify-end gap-2 pr-3">
          {chat ? (
            <ToolbarButton label="New Chat" onClick={() => act({ type: "new_chat", project: s.chatMeta?.project ?? null })}>
              <span className="whitespace-nowrap">New Chat</span>
              <span className="inline-flex shrink-0 items-center gap-0.5"><Key>⌘</Key><Key>R</Key></span>
            </ToolbarButton>
          ) : (
            <ToolbarButton label="History" onClick={() => act({ type: "set_view", view: "history" })}>
              <span className="relative">
                History
                {unread > 0 && <span className="absolute -top-0.5 -right-2 size-1.5 rounded-full bg-primary" />}
              </span>
              <Key className="px-0"><ArrowDown className="size-3 stroke-[2.25]" /></Key>
            </ToolbarButton>
          )}
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------- errors and resizing

function ErrorBanner({ s }: { s: AppState }) {
  if (!s.turnError) return null;
  const btn = "inline-flex items-center gap-1.5 rounded-full px-2.5 py-1.5 font-medium text-[11px] transition-[background-color,scale] duration-150 hover:scale-[1.03] active:scale-[0.96] border border-red-100/20";
  return (
    <div className="rise pointer-events-none absolute inset-x-0 bottom-0 z-30 bg-red-950/85 p-2.5">
      <div className="pointer-events-auto flex items-center gap-2 px-1 py-1 text-red-50">
        <CircleAlert className="size-4 shrink-0 text-red-50/90" />
        <p className="selectable min-w-0 flex-1 truncate font-medium text-[13px] text-red-50/95 leading-5" title={s.turnError}>{s.turnError}</p>
        <div className="flex shrink-0 items-center gap-1.5">
          {s.chat.some((c) => c.user) && (
            <button type="button" onClick={() => act({ type: "retry" })} className={`${btn} bg-red-50/12 text-red-50 hover:bg-red-50/18`}><RotateCw className="size-3" /> Retry</button>
          )}
          <button type="button" onClick={() => act({ type: "dismiss_error" })} className={`${btn} bg-red-50/8 text-red-50/95 hover:bg-red-50/14`}><X className="size-3.5" /> Dismiss</button>
        </div>
      </div>
    </div>
  );
}

function ResizeHandle({ baseHeight }: { baseHeight: number }) {
  const start = useRef<{ y: number; h: number } | null>(null);
  useEffect(() => {
    const move = (e: MouseEvent) => {
      const s = start.current;
      if (s) act({ type: "chat_resize", height: Math.round(s.h + e.screenY - s.y) });
    };
    const up = () => (start.current = null);
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
    return () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
  }, []);
  return (
    <div
      className="absolute inset-x-0 bottom-0 z-40 h-2 cursor-ns-resize"
      role="presentation"
      onMouseDown={(e) => e.button === 0 && (start.current = { y: e.screenY, h: baseHeight })}
      onDoubleClick={() => act({ type: "chat_reset_size" })}
    />
  );
}

// ---------------------------------------------------------------- the widget

export default function Widget() {
  const s = useAppState();
  const [text, setText] = useState("");
  const [focused, setFocused] = useState(false);
  const input = useRef<HTMLTextAreaElement>(null);
  useEvent("focus-input", () => setTimeout(() => input.current?.focus(), 30));
  const view = s?.view ?? "bar";
  const busy = !!s && (s.phase === "thinking" || s.phase === "speaking" || !!s.control?.acting);
  // the search box empties when History opens or closes
  useEffect(() => setText(""), [view === "history"]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const inField = document.activeElement === input.current;
      if (e.metaKey && e.key === ",") {
        e.preventDefault();
        act({ type: "open_settings", page: null });
      } else if (e.metaKey && (e.key === "r" || e.key === "R")) {
        e.preventDefault();
        act({ type: "new_chat", project: s?.chatMeta?.project ?? null });
      } else if (e.metaKey && e.shiftKey && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
        e.preventDefault();
        window.dispatchEvent(new CustomEvent("pa-scroll", { detail: e.key === "ArrowUp" ? -240 : 240 }));
      } else if (e.metaKey && !e.shiftKey && !e.altKey && !e.ctrlKey && (e.key === "ArrowLeft" || e.key === "ArrowRight" || e.key === "ArrowUp" || e.key === "ArrowDown")) {
        e.preventDefault();
        const step = 80;
        const dx = e.key === "ArrowLeft" ? -step : e.key === "ArrowRight" ? step : 0;
        const dy = e.key === "ArrowUp" ? -step : e.key === "ArrowDown" ? step : 0;
        act({ type: "nudge", dx, dy });
      } else if (e.key === "Tab" && !inField && view !== "history") {
        e.preventDefault();
        input.current?.focus();
      } else if (e.key === "ArrowDown" && !e.metaKey && !e.altKey && !e.ctrlKey && !e.shiftKey && view === "bar" && !text) {
        e.preventDefault();
        act({ type: "set_view", view: "history" });
      } else if (e.key === "Escape" && !e.defaultPrevented) {
        if (busy) act({ type: "stop" });
        else if (view === "history") act({ type: "set_view", view: s?.chat.length ? "chat" : "bar" });
        else if (view === "chat" && inField) input.current?.blur();
        else if (view === "chat") act({ type: "set_view", view: "bar" });
        else act({ type: "show_chat", show: false });
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [view, busy, text, s?.chat.length, s?.chatMeta?.project]);
  if (!s) return null;
  const invisible = s.settings.invisible;
  const history = view === "history";
  const panelHeight = s.panelHeight ?? (view === "bar" ? (invisible ? BAR_INVISIBLE : BAR) : window.innerHeight);
  return (
    <div className="relative h-screen w-screen bg-transparent">
      <div className="relative bg-transparent" style={{ height: `${panelHeight}px` }}>
        <div className={`pointer-events-none absolute inset-0 rounded-[22px] border-[4px] border-dotted border-[rgba(16,18,27,0.62)] transition-opacity ${invisible ? "opacity-100" : "opacity-0"}`} />
        <main id="chat-window" className={`absolute overflow-hidden bg-transparent text-fg ${invisible ? "inset-[8px] rounded-[18px]" : "inset-0 rounded-2xl"}`}>
          <div className={`pointer-events-none absolute inset-0 ${invisible ? "rounded-[18px]" : "rounded-2xl"}`} style={{ backgroundColor: history ? "rgb(0, 0, 0)" : "rgba(9, 14, 15, 0.68)" }} />
          <section className="group/chat-window relative z-10 flex h-full min-h-0 flex-col">
            <DragArea />
            <InputRow s={s} text={text} setText={setText} focused={focused} setFocused={setFocused} input={input} />
            {view === "chat" && <Thread s={s} />}
            {history && <HistoryView s={s} query={text} />}
            {!history && <Toolbar s={s} />}
            <ErrorBanner s={s} />
          </section>
          {view === "chat" && <ResizeHandle baseHeight={panelHeight} />}
        </main>
      </div>
    </div>
  );
}
