import { ReactNode, useEffect, useLayoutEffect, useRef } from "react";
import {
  Briefcase, Eye, EyeOff, LocateFixed, Mic, MonitorUp, MousePointerClick, Power, Settings, Square, Volume2,
} from "lucide-react";
import { act, appIconTile, APPROVALS, AppState, Settings as S, useAppState, useEvent } from "../lib/ipc";
import { ApprovalCard } from "../widget/Widget";

const close = () => act({ type: "hide_menu" });

function status(s: AppState): [string, string] {
  if (s.control?.approval) return ["Waiting for your OK", "bg-[#ffcc33]"];
  if (s.control?.acting) return ["Working on your Mac…", "bg-[#a897f5] animate-pulse"];
  if (s.purpose === "talk") return ["Listening…", "bg-[#ff4d4d] animate-pulse"];
  if (s.purpose === "dictate") return ["Dictating…", "bg-[#ff4d4d] animate-pulse"];
  if (s.phase === "thinking") return ["Thinking…", "bg-[#ffcc33] animate-pulse"];
  if (s.phase === "speaking") return ["Speaking…", "bg-[#33cc66]"];
  if (s.runningJobs.length) return [`${s.runningJobs.length} job${s.runningJobs.length === 1 ? "" : "s"} running`, "bg-[#3380ff] animate-pulse"];
  return ["Ready", "bg-white/35"];
}

function Item({ icon, label, hint, badge, onClick }: { icon: ReactNode; label: string; hint?: ReactNode; badge?: number; onClick: () => void }) {
  return (
    <button
      onClick={() => {
        onClick();
        close();
      }}
      className="group flex h-[34px] w-full items-center gap-2.5 rounded-[9px] px-2.5 text-left text-[13px] text-white/90 transition hover:bg-white/[.09]"
    >
      <span className="flex size-4 items-center justify-center text-white/55 group-hover:text-white/85">{icon}</span>
      <span className="flex-1 truncate">{label}</span>
      {!!badge && <span className="rounded-full bg-[#3380ff] px-1.5 text-[10.5px] font-semibold leading-4 text-white">{badge}</span>}
      {hint && <span className="flex items-center gap-0.5 text-[11px] text-white/35">{hint}</span>}
    </button>
  );
}

function Switch({ label, icon, on, onChange }: { label: string; icon: ReactNode; on: boolean; onChange: (v: boolean) => void }) {
  return (
    <button onClick={() => onChange(!on)} className="flex h-[34px] w-full items-center gap-2.5 rounded-[9px] px-2.5 text-left text-[13px] text-white/90 transition hover:bg-white/[.06]">
      <span className="flex size-4 items-center justify-center text-white/55">{icon}</span>
      <span className="flex-1 truncate">{label}</span>
      <span className={`relative h-[18px] w-[31px] shrink-0 rounded-full transition-colors ${on ? "bg-[#2f6fe0]" : "bg-white/15"}`}>
        <span className={`absolute top-[2px] size-[14px] rounded-full bg-white shadow transition-all ${on ? "left-[15px]" : "left-[2px]"}`} />
      </span>
    </button>
  );
}

const Divider = () => <div className="mx-2.5 my-1.5 h-px bg-white/[.08]" />;

export default function MenuPopover() {
  const s = useAppState();
  const root = useRef<HTMLDivElement>(null);

  // the window follows the card's height
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    const send = () => act({ type: "menu_resize", height: Math.ceil(el.getBoundingClientRect().height) });
    const ro = new ResizeObserver(send);
    ro.observe(el);
    send();
    return () => ro.disconnect();
  }, [!!s]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);
  useEvent("menu-open", () => root.current?.scrollTo(0, 0));
  if (!s) return null;

  const st = s.settings;
  const save = (patch: Partial<S>) => act({ type: "save_settings", settings: { ...st, ...patch } });
  const [label, dot] = status(s);
  const listening = s.purpose === "talk";
  const unread = s.jobs.filter((j) => j.unread).length;
  const recent = s.jobs.slice(0, 3);

  return (
    <div ref={root} className="w-screen overflow-hidden rounded-[14px] bg-[hsla(252,10%,10%,0.72)] p-1.5 shadow-[inset_0_0_0_1px_rgba(207,226,255,0.16),inset_0_0.5px_0_rgba(255,255,255,0.35)]">
      <div className="flex items-center gap-2.5 px-2.5 pt-1.5 pb-2">
        <img src={appIconTile(st.app_icon)} alt="" className="size-9 shrink-0" />
        <div className="min-w-0 flex-1">
          <div className="truncate text-[13.5px] font-semibold text-white">Iris</div>
          <div className="flex items-center gap-1.5 text-[11.5px] text-white/50">
            <span className={`size-1.5 rounded-full ${dot}`} /> {label}
          </div>
        </div>
        {(s.phase !== "idle" || s.control?.acting) && (
          <button onClick={() => act({ type: "stop" })} title="Stop (Esc)" className="flex size-7 items-center justify-center rounded-full bg-white/10 text-white hover:bg-white/20">
            <Square className="size-3 fill-current" />
          </button>
        )}
      </div>

      {s.control?.approval && (
        <div className="px-1 pb-1.5">
          <ApprovalCard s={s} compact />
        </div>
      )}

      <Item icon={s.showChat ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />} label={s.showChat ? "Hide Iris" : "Show Iris"} hint={<><kbd className="k">⌘</kbd><kbd className="k">\</kbd></>} onClick={() => act({ type: "toggle_chat" })} />
      <Item icon={<MonitorUp className="size-3.5" />} label="Ask about my screen" hint={<><kbd className="k">⌘</kbd><kbd className="k">↩</kbd></>} onClick={() => act({ type: "ask_screen", source: "menu" })} />
      <Item icon={listening ? <Square className="size-3 fill-current" /> : <Mic className="size-3.5" />} label={listening ? "Stop listening" : "Start listening"} onClick={() => act({ type: "toggle_listen" })} />
      <Item icon={<Briefcase className="size-3.5" />} label="Jobs" badge={unread} onClick={() => { act({ type: "show_chat", show: true }); act({ type: "expand", on: true }); }} />

      <Divider />
      <Switch label="Use my Mac for me" icon={<MousePointerClick className="size-3.5" />} on={st.computer_control} onChange={(v) => save({ computer_control: v })} />
      {st.computer_control && (
        <div className="flex items-center gap-2 px-2.5 pt-0.5 pb-1.5">
          <span className="shrink-0 whitespace-nowrap text-[11.5px] text-white/45">Ask first</span>
          <div className="flex min-w-0 flex-1 gap-0.5 rounded-[9px] bg-white/[.07] p-0.5 ring-1 ring-white/10">
            {APPROVALS.map(([a, l, hint]) => (
              <button key={a} title={hint} onClick={() => save({ approval: a })}
                className={`flex-1 whitespace-nowrap rounded-[7px] px-1 py-[3px] text-[11px] font-medium transition ${st.approval === a ? "bg-[#2f6fe0] text-white" : "text-white/55 hover:text-white"}`}>
                {l}
              </button>
            ))}
          </div>
        </div>
      )}
      <Switch label="Invisible to screen sharing" icon={st.invisible ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />} on={st.invisible} onChange={(on) => act({ type: "set_invisible", on })} />
      <Switch label="Sound effects" icon={<Volume2 className="size-3.5" />} on={st.sounds} onChange={(v) => save({ sounds: v })} />
      <Switch label="Launch at login" icon={<Power className="size-3.5" />} on={s.launchAtLogin} onChange={(on) => act({ type: "set_launch_at_login", on })} />

      {recent.length > 0 && (
        <>
          <Divider />
          <div className="px-2.5 pb-1 text-[10.5px] font-semibold uppercase tracking-wide text-white/35">Recent jobs</div>
          {recent.map((j) => {
            const running = s.runningJobs.includes(j.id);
            const c = running ? "bg-[#3380ff] animate-pulse" : j.status === "Failed" ? "bg-[#ff4d4d]" : j.status === "Done" ? "bg-[#33cc66]" : "bg-white/40";
            return (
              <button key={j.id} onClick={() => { act({ type: "show_chat", show: true }); act({ type: "expand", on: true }); close(); }}
                className="flex w-full items-center gap-2.5 rounded-[9px] px-2.5 py-1.5 text-left transition hover:bg-white/[.09]">
                <span className={`size-1.5 shrink-0 rounded-full ${c}`} />
                <span className="min-w-0 flex-1">
                  <span className={`block truncate text-[12.5px] ${j.unread ? "font-semibold text-white" : "text-white/85"}`}>{j.title}</span>
                  <span className="block truncate text-[11px] text-white/40">{running ? "Working on it…" : j.answer || j.error || "Not run yet"}</span>
                </span>
              </button>
            );
          })}
        </>
      )}

      <Divider />
      <Item icon={<Settings className="size-3.5" />} label="Settings…" hint={<><kbd className="k">⌘</kbd><kbd className="k">,</kbd></>} onClick={() => act({ type: "open_settings", page: null })} />
      <Item icon={<LocateFixed className="size-3.5" />} label="Reset pill position" onClick={() => act({ type: "reset_position" })} />
      <Item icon={<Power className="size-3.5" />} label="Quit Iris" onClick={() => act({ type: "quit" })} />
      <div className="px-2.5 pt-1 pb-0.5 text-[10.5px] text-white/25">Version {s.version}</div>
    </div>
  );
}
