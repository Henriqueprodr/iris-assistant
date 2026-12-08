import { ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { ArrowLeft, Briefcase, FolderOpen, MessageCircle, Pencil, Play, Plus, Search, Trash2 } from "lucide-react";
import { act, AppState, ChatSummary, Job, Schedule, scheduleLabel, timeAgo } from "../lib/ipc";
import { Markdown } from "../lib/Markdown";
import { IconButton, Mark, SmallKey } from "./parts";

function group(iso: string): string {
  const d = new Date(iso);
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const day = 86_400_000;
  if (d.getTime() >= today.getTime()) return "Today";
  if (d.getTime() >= today.getTime() - day) return "Yesterday";
  if (d.getTime() >= today.getTime() - 7 * day) return "This week";
  return "Earlier";
}

const JOB_PILL: Record<Job["status"], string> = { Waiting: "Scheduled", Running: "Running", Done: "Done", Failed: "Failed" };

type Row =
  | { kind: "ask"; key: string; text: string }
  | { kind: "job"; key: string; job: Job }
  | { kind: "new-job"; key: string }
  | { kind: "chat"; key: string; chat: ChatSummary };

function Header({ children }: { children: ReactNode }) {
  return (
    <div className="flex h-7 items-center px-1">
      <h2 className="font-semibold text-[11px] text-white/38 uppercase tracking-[0.14em]">{children}</h2>
    </div>
  );
}

function Tile({ children }: { children: ReactNode }) {
  return <span className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-white/[0.07] text-white">{children}</span>;
}

function Pill({ children, tone }: { children: ReactNode; tone?: "blue" | "red" }) {
  const c = tone === "blue" ? "bg-primary/25 text-[#9cc0ff]" : tone === "red" ? "bg-red-500/20 text-red-200" : "bg-white/[0.07] text-white/48";
  return <span className={`shrink-0 rounded-full px-2 py-1 font-medium text-[12px] tabular-nums ${c}`}>{children}</span>;
}

/** History: earlier chats, and the background jobs, searchable from the input. */
export function HistoryView({ s, query }: { s: AppState; query: string }) {
  const [sel, setSel] = useState(0);
  const [detail, setDetail] = useState<{ kind: "job"; id: string } | { kind: "new-job" } | null>(null);
  const needle = query.trim().toLowerCase();
  const rows = useMemo(() => {
    const out: Row[] = [];
    if (needle) out.push({ kind: "ask", key: "ask", text: query.trim() });
    const match = (t: string) => !needle || t.toLowerCase().includes(needle);
    for (const j of s.jobs.filter((j) => match(`${j.title} ${j.answer}`))) out.push({ kind: "job", key: `j-${j.id}`, job: j });
    if (!needle) out.push({ kind: "new-job", key: "new-job" });
    for (const c of s.chats.filter((c) => match(`${c.title} ${s.projects.find((p) => p.id === c.project)?.name ?? ""}`))) out.push({ kind: "chat", key: `c-${c.id}`, chat: c });
    return out;
  }, [s.jobs, s.chats, s.projects, needle, query]);
  useEffect(() => setSel(0), [needle]);
  const open = (r: Row | undefined) => {
    if (!r) return;
    if (r.kind === "ask") {
      act({ type: "new_chat", project: null });
      act({ type: "send", text: r.text });
    } else if (r.kind === "chat") act({ type: "open_chat", id: r.chat.id });
    else if (r.kind === "job") setDetail({ kind: "job", id: r.job.id });
    else setDetail({ kind: "new-job" });
  };
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (detail) {
        if (e.key === "Escape") {
          e.preventDefault();
          setDetail(null);
        }
        return;
      }
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        setSel((i) => Math.max(0, Math.min(rows.length - 1, i + (e.key === "ArrowDown" ? 1 : -1))));
      } else if (e.key === "Enter" && !e.isComposing) {
        e.preventDefault();
        open(rows[sel]);
      }
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rows, sel, detail]);
  useEffect(() => {
    list.current?.querySelector(`[data-row="${sel}"]`)?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  const job = detail?.kind === "job" ? s.jobs.find((j) => j.id === detail.id) : undefined;
  let index = -1;
  const rowEl = (r: Row) => {
    index += 1;
    const i = index;
    const active = i === sel;
    const base = `group flex min-h-14 w-full items-center gap-3 rounded-xl px-3 py-2 text-left transition-[background-color] duration-150 ${active ? "bg-white/[0.15]" : ""}`;
    const hover = () => setSel(i);
    if (r.kind === "ask") {
      return (
        <button key={r.key} data-row={i} onMouseEnter={hover} onClick={() => open(r)} className={base}>
          <Tile><Search className="size-5" /></Tile>
          <span className="min-w-0 flex-1 truncate font-medium text-[14px] text-white">Ask “{r.text}”</span>
          <SmallKey>↵</SmallKey>
        </button>
      );
    }
    if (r.kind === "new-job") {
      return (
        <button key={r.key} data-row={i} onMouseEnter={hover} onClick={() => open(r)} className={base}>
          <Tile><Plus className="size-5" /></Tile>
          <span className="min-w-0 flex-1 truncate font-medium text-[14px] text-white/70">New job</span>
        </button>
      );
    }
    if (r.kind === "job") {
      const j = r.job;
      const running = s.runningJobs.includes(j.id);
      return (
        <button key={r.key} data-row={i} onMouseEnter={hover} onClick={() => open(r)} className={base}>
          <Tile><Briefcase className="size-5" /></Tile>
          <span className="min-w-0 flex-1">
            <span className={`block truncate text-[14px] ${j.unread ? "font-semibold text-white" : "font-medium text-white"}`}>{j.title}</span>
            {j.answer && <span className="block truncate text-[12px] text-white/42">{j.answer}</span>}
          </span>
          {j.unread && <span className="size-1.5 shrink-0 rounded-full bg-primary" />}
          <Pill tone={running ? "blue" : j.status === "Failed" ? "red" : undefined}>{running ? "Running" : JOB_PILL[j.status]}</Pill>
          <span className="shrink-0 whitespace-nowrap font-medium text-[12px] text-white/42 tabular-nums">{j.last_run ? timeAgo(j.last_run) : scheduleLabel(j.schedule)}</span>
        </button>
      );
    }
    return <ChatRow key={r.key} i={i} c={r.chat} s={s} active={active} onHover={hover} onOpen={() => open(r)} base={base} />;
  };

  const jobs = rows.filter((r) => r.kind === "job" || r.kind === "new-job" || r.kind === "ask");
  const chats = rows.filter((r): r is Extract<Row, { kind: "chat" }> => r.kind === "chat");
  const groups: [string, Row[]][] = [];
  for (const r of chats) {
    const g = group(r.chat.updated);
    const last = groups[groups.length - 1];
    if (last && last[0] === g) last[1].push(r);
    else groups.push([g, [r]]);
  }
  return (
    <div className="pointer-events-auto relative z-10 flex min-h-0 flex-1 flex-col overflow-hidden bg-black shadow-[inset_0_0_0_0.753px_#cfe2ff2e]">
      {detail ? (
        <div className="scroll-thin min-h-0 flex-1 overflow-y-auto">
          {detail.kind === "new-job" ? <NewJob onDone={() => setDetail(null)} /> : job ? <JobDetail job={job} running={s.runningJobs.includes(job.id)} /> : null}
        </div>
      ) : (
        <div ref={list} className="scroll-thin min-h-0 flex-1 overflow-y-auto px-3 py-3">
          <div className="space-y-4">
            {(jobs.length > 0) && (
              <div className="space-y-1.5">
                {!needle && <Header>Jobs</Header>}
                {jobs.map(rowEl)}
              </div>
            )}
            {groups.map(([g, rs]) => (
              <div key={g} className="space-y-1.5 border-white/[0.065] border-t pt-3">
                <Header>{g}</Header>
                {rs.map(rowEl)}
              </div>
            ))}
            {rows.length === 0 && <p className="py-8 text-center text-[13px] text-white/45">Nothing matches “{query.trim()}”.</p>}
            {!needle && s.chats.length === 0 && <p className="py-6 text-center text-[13px] text-white/45">Your chats will show up here.</p>}
          </div>
        </div>
      )}
      <div className="flex h-12 shrink-0 items-center justify-between border-white/[0.055] border-t bg-white/[0.035] px-3">
        {detail ? (
          <button onClick={() => setDetail(null)} className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-transparent px-2.5 font-semibold text-[12px] text-white/52 leading-none transition-[background-color,color,scale] duration-150 hover:bg-white/[0.08] hover:text-white/76 active:scale-[0.97]">
            <ArrowLeft className="size-4" /> Back
          </button>
        ) : (
          <IconButton label="Open Settings" className="size-8 rounded-lg" onClick={() => act({ type: "open_settings", page: null })}><Mark icon={s.settings.app_icon} /></IconButton>
        )}
        <div className="flex items-center gap-1">
          <span className="inline-flex h-8 items-center gap-1.5 rounded-lg px-2.5 font-semibold text-[12px] text-white/88 leading-none">Open <SmallKey>↵</SmallKey></span>
          <div className="h-5 w-px bg-white/[0.08]" />
          <button onClick={() => act({ type: "new_chat", project: null })} className="inline-flex h-8 items-center gap-1.5 rounded-lg px-2.5 font-semibold text-[12px] text-white/42 leading-none hover:text-white/70">
            New chat <SmallKey>⌘</SmallKey><SmallKey>R</SmallKey>
          </button>
        </div>
      </div>
    </div>
  );
}

function ChatRow({ i, c, s, active, onHover, onOpen, base }: { i: number; c: ChatSummary; s: AppState; active: boolean; onHover: () => void; onOpen: () => void; base: string }) {
  const [renaming, setRenaming] = useState<string | null>(null);
  const [confirm, setConfirm] = useState(false);
  const project = s.projects.find((p) => p.id === c.project);
  const questions = Math.ceil(c.count / 2);
  if (renaming !== null) {
    const done = () => {
      if (renaming.trim()) act({ type: "rename_chat", id: c.id, title: renaming });
      setRenaming(null);
    };
    return (
      <div data-row={i} className={`${base} bg-white/[0.1]`}>
        <Tile><MessageCircle className="size-5" /></Tile>
        <input autoFocus value={renaming} onChange={(e) => setRenaming(e.target.value)} onBlur={done}
          onKeyDown={(e) => { e.stopPropagation(); if (e.key === "Enter") done(); if (e.key === "Escape") setRenaming(null); }}
          className="min-w-0 flex-1 bg-transparent font-medium text-[14px] text-white outline-none" />
      </div>
    );
  }
  return (
    <div data-row={i} role="button" tabIndex={-1} onMouseEnter={onHover} onClick={onOpen} className={`${base} cursor-default ${c.id === s.chatMeta?.id && !active ? "bg-white/[0.06]" : ""}`}>
      <Tile><MessageCircle className="size-5" /></Tile>
      <span className="min-w-0 flex-1 truncate font-medium text-[14px] text-white">{c.title}</span>
      {project && <Pill tone="blue">{project.name}</Pill>}
      <div className={`flex shrink-0 items-center gap-0.5 ${confirm ? "" : "hidden group-hover:flex"}`} onClick={(e) => e.stopPropagation()}>
        <button title="Rename" onClick={() => setRenaming(c.title)} className="flex size-7 items-center justify-center rounded-md text-white/50 hover:bg-white/10 hover:text-white"><Pencil className="size-3.5" /></button>
        {confirm ? (
          <button onClick={() => act({ type: "delete_chat", id: c.id })} onMouseLeave={() => setConfirm(false)} className="rounded-md bg-red-500/80 px-2 py-1 font-medium text-[11px] text-white">Delete</button>
        ) : (
          <button title="Delete" onClick={() => setConfirm(true)} className="flex size-7 items-center justify-center rounded-md text-white/50 hover:bg-white/10 hover:text-red-300"><Trash2 className="size-3.5" /></button>
        )}
      </div>
      <span className={`shrink-0 ${confirm ? "hidden" : "group-hover:hidden"}`}><Pill>{questions} {questions === 1 ? "question" : "questions"}</Pill></span>
      <span className="shrink-0 whitespace-nowrap font-medium text-[12px] text-white/42 tabular-nums">{timeAgo(c.updated)}</span>
    </div>
  );
}

function JobDetail({ job, running }: { job: Job; running: boolean }) {
  useEffect(() => {
    if (job.unread) act({ type: "read_job", id: job.id });
  }, [job.id, job.unread]);
  return (
    <div className="p-5">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="font-semibold text-[16px] text-white">{job.title}</div>
          <div className="mt-0.5 text-[12px] text-white/42">
            {scheduleLabel(job.schedule)} · {running ? "running now" : job.last_run ? `last run ${timeAgo(job.last_run)}` : "not run yet"} · {job.runs} run{job.runs === 1 ? "" : "s"}
          </div>
        </div>
        <div className="flex shrink-0 gap-0.5">
          <IconButton label="Run now" tip="Run now" className="size-8 rounded-lg" onClick={() => act({ type: "run_job", id: job.id })}><Play className="size-4" /></IconButton>
          <IconButton label="Open folder" tip="Open folder" className="size-8 rounded-lg" onClick={() => act({ type: "open_job", id: job.id })}><FolderOpen className="size-4" /></IconButton>
          <IconButton label="Delete" tip="Delete" className="size-8 rounded-lg" onClick={() => act({ type: "delete_job", id: job.id })}><Trash2 className="size-4" /></IconButton>
        </div>
      </div>
      {job.error && <div className="mt-3 rounded-xl bg-red-950/70 px-3 py-2 text-[13px] text-red-100">{job.error}</div>}
      {running && !job.answer && <div className="mt-4 text-[13px] text-white/50"><span className="shimmer">Working on it…</span></div>}
      {job.answer && <div className="mt-4 font-medium text-[15px] text-white">{job.answer}</div>}
      {job.numbers.length > 0 && (
        <div className="mt-3 flex gap-2">
          {job.numbers.map((n, i) => (
            <div key={i} className="min-w-[90px] rounded-xl bg-white/[0.07] px-3 py-2">
              <div className="font-semibold text-[18px] tabular-nums">{n.value}</div>
              <div className="text-[11px] text-white/45">{n.label}</div>
            </div>
          ))}
        </div>
      )}
      {job.note && <div className="selectable mt-4 text-[14px] text-white/80 leading-6"><Markdown text={job.note} /></div>}
      {job.next_steps.length > 0 && (
        <div className="mt-4 flex flex-wrap gap-1.5">
          {job.next_steps.map((n, i) => (
            <button key={i} onClick={() => { act({ type: "new_chat", project: null }); act({ type: "send", text: n }); }}
              className="rounded-full bg-white/[0.07] px-3 py-1 text-[12px] text-white/80 hover:bg-white/[0.13]">{n}</button>
          ))}
        </div>
      )}
      {!job.answer && !running && !job.error && <div className="mt-4 whitespace-pre-wrap text-[13px] text-white/45">{job.brief}</div>}
    </div>
  );
}

const KINDS = ["Once", "Every few hours", "Every day", "Weekdays", "Weekends"] as const;

function NewJob({ onDone }: { onDone: () => void }) {
  const [title, setTitle] = useState("");
  const [brief, setBrief] = useState("");
  const [kind, setKind] = useState(0);
  const [hours, setHours] = useState(4);
  const [time, setTime] = useState("09:00");
  const create = () => {
    const [h, m] = time.split(":").map((x) => parseInt(x, 10) || 0);
    const schedule: Schedule =
      kind === 0 ? "Once" : kind === 1 ? { EveryHours: hours } : kind === 2 ? { DailyAt: [h, m] } : kind === 3 ? { WeekdaysAt: [h, m] } : { WeekendsAt: [h, m] };
    act({ type: "create_job", title, brief, schedule });
    onDone();
  };
  const field = "w-full rounded-xl bg-white/[0.07] px-3 py-2 text-[14px] text-white outline-none placeholder:text-white/30 focus:bg-white/[0.1]";
  return (
    <div className="flex flex-col gap-3 p-5" onKeyDown={(e) => e.stopPropagation()}>
      <div className="font-semibold text-[16px]">New job</div>
      <input className={field} placeholder="Title (e.g. Find a quiet café near me)" value={title} onChange={(e) => setTitle(e.target.value)} />
      <textarea className={`${field} h-32 resize-none`} placeholder="What should it do? Include what you'd want in the note." value={brief} onChange={(e) => setBrief(e.target.value)} />
      <div className="flex flex-wrap gap-1.5">
        {KINDS.map((k, i) => (
          <button key={k} onClick={() => setKind(i)} className={`rounded-full px-3 py-1 text-[12px] transition ${kind === i ? "bg-white/[0.18] text-white" : "bg-white/[0.06] text-white/60 hover:bg-white/[0.1]"}`}>{k}</button>
        ))}
      </div>
      {kind === 1 && (
        <label className="flex items-center gap-2 text-[13px] text-white/70">
          Every <input type="number" min={1} max={24} value={hours} onChange={(e) => setHours(parseInt(e.target.value) || 1)} className="w-14 rounded-lg bg-white/[0.07] px-2 py-1 text-white" /> hours
        </label>
      )}
      {kind >= 2 && (
        <label className="flex items-center gap-2 text-[13px] text-white/70">
          At <input type="time" value={time} onChange={(e) => setTime(e.target.value)} className="rounded-lg bg-white/[0.07] px-2 py-1 text-white [color-scheme:dark]" />
        </label>
      )}
      <div className="flex justify-end gap-2">
        <button onClick={onDone} className="rounded-full px-4 py-1.5 text-[13px] text-white/70 hover:bg-white/10">Cancel</button>
        <button onClick={create} disabled={!title.trim() && !brief.trim()} className="rounded-full bg-white px-4 py-1.5 font-semibold text-[13px] text-[rgba(9,14,15,0.9)] disabled:opacity-40">Start job</button>
      </div>
    </div>
  );
}
