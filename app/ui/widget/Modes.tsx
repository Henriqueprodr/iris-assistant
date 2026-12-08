import { ReactNode, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Check, ChevronRight, LayoutGrid } from "lucide-react";
import { act, AppState, EFFORTS, modelName } from "../lib/ipc";
import { IconButton, ModesIcon } from "./parts";

function Item({ on, children, hint, onClick, disabled, sub }: { on?: boolean; children: ReactNode; hint?: ReactNode; onClick: () => void; disabled?: boolean; sub?: boolean }) {
  return (
    <button
      type="button"
      tabIndex={-1}
      disabled={disabled}
      onMouseDown={(e) => e.preventDefault()}
      onClick={onClick}
      className="relative flex w-full min-w-0 items-center gap-2 rounded-sm py-1.5 pr-8 pl-2 text-left text-[13px] text-fg outline-none transition-colors hover:bg-white/[0.08] disabled:pointer-events-none disabled:opacity-45"
    >
      <span className="min-w-0 flex-1 truncate">{children}</span>
      {hint && <span className="shrink-0 text-[11px] text-muted">{hint}</span>}
      <span className="pointer-events-none absolute right-2 flex size-3.5 items-center justify-center">
        {sub ? <ChevronRight className="size-3.5 text-muted" /> : on ? <Check className="size-3.5" /> : null}
      </span>
    </button>
  );
}

const Sep = () => <div className="-mx-1 my-1 h-px bg-white/10" />;
const Label = ({ children }: { children: ReactNode }) => <div className="px-2 pt-1.5 pb-0.5 text-[11px] font-medium text-muted">{children}</div>;

type Page = "main" | "model" | "skills";

/** The Modes menu: the chat's project ("General" or one of yours), what it may do, and its model. */
export function Modes({ s, up }: { s: AppState; up: boolean }) {
  const [open, setOpen] = useState(false);
  const [page, setPage] = useState<Page>("main");
  const box = useRef<HTMLDivElement>(null);
  const pop = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<DOMRect | null>(null);
  const m = s.chatMeta;
  const toggle = (v: boolean) => {
    setAt(v ? box.current?.getBoundingClientRect() ?? null : null);
    setOpen(v);
    setPage("main");
    act({ type: "menu_open", open: v });
  };
  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => !box.current?.contains(e.target as Node) && !pop.current?.contains(e.target as Node) && toggle(false);
    const esc = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        toggle(false);
      }
    };
    window.addEventListener("pointerdown", away, true);
    window.addEventListener("keydown", esc, true);
    return () => {
      window.removeEventListener("pointerdown", away, true);
      window.removeEventListener("keydown", esc, true);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);
  if (!m) return null;
  const set = (o: Record<string, unknown>) => act({ type: "set_chat_options", ...o });
  const project = s.projects.find((p) => p.id === m.project) ?? null;
  const fromProject = project?.skills ?? [];
  const full = m.access === "FullAccess";
  const models = s.claude.models ?? [];
  const model = m.model || s.settings.claude_model;
  const effort = m.effort || s.settings.claude_effort;
  const effortName = (e: string) => EFFORTS.find(([v]) => v === e)?.[1] ?? e;
  const attached = [...new Set([...m.skills, ...fromProject])].filter((k) => s.skills.some((x) => x.slug === k));
  const active = !!project || full || attached.length > 0;
  return (
    <div ref={box} className="relative">
      <IconButton label="Modes" below tip={open ? undefined : "Modes"} active={active || open} onClick={() => toggle(!open)}>
        <ModesIcon />
      </IconButton>
      {open && at && createPortal(
        <div
          ref={pop}
          className="scroll-thin fixed z-50 max-h-[380px] w-56 -translate-x-1/2 overflow-y-auto rounded-md bg-popover p-1 text-fg shadow-md ring-1 ring-white/10"
          style={up ? { left: at.left + at.width / 2, bottom: window.innerHeight - at.top + 6 } : { left: at.left + at.width / 2, top: at.bottom + 6 }}
        >
          {page === "main" && (
            <>
              <Item on={!project} onClick={() => set({ project: "" })}>General</Item>
              {s.projects.slice(0, 6).map((p) => (
                <Item key={p.id} on={p.id === m.project} onClick={() => set({ project: p.id })}>{p.name}</Item>
              ))}
              <Sep />
              <Item on={full} disabled={!full && !s.fullAccessReady} hint={full ? undefined : "acts for you"} onClick={() => set({ access: full ? "Assist" : "FullAccess" })}>Full Access</Item>
              <Item on={m.memory} onClick={() => set({ memory: !m.memory })}>Memory</Item>
              {s.settings.brain === "Claude" && (
                <Item sub hint={`${modelName(models, model)}${effort ? ` · ${effortName(effort)}` : ""}`} onClick={() => setPage("model")}>Model</Item>
              )}
              <Item sub hint={attached.length ? String(attached.length) : undefined} onClick={() => setPage("skills")}>Skills</Item>
              <Sep />
              <button
                type="button"
                tabIndex={-1}
                onMouseDown={(e) => e.preventDefault()}
                onClick={() => { toggle(false); act({ type: "open_settings", page: "projects" }); }}
                className="flex w-full items-center gap-2 rounded-sm py-1.5 pl-2 text-left text-[13px] text-fg hover:bg-white/[0.08]"
              >
                <LayoutGrid className="size-4 text-muted" /> Manage
              </button>
            </>
          )}
          {page === "model" && (
            <>
              <Item onClick={() => setPage("main")}>‹ Back</Item>
              <Sep />
              <Item on={!m.model} hint={modelName(models, s.settings.claude_model)} onClick={() => set({ model: "" })}>Same as Settings</Item>
              {models.filter((x) => x.group !== "Claude 4").map((x) => (
                <Item key={x.id} on={m.model === x.id} onClick={() => set({ model: x.id })}>{x.label}</Item>
              ))}
              <Sep />
              <Label>Reasoning</Label>
              {EFFORTS.filter(([v]) => v).map(([v, l]) => (
                <Item key={v} on={effort === v} onClick={() => set({ effort: v })}>{l}</Item>
              ))}
            </>
          )}
          {page === "skills" && (
            <>
              <Item onClick={() => setPage("main")}>‹ Back</Item>
              <Sep />
              {s.skills.length === 0 && <div className="px-2 py-1.5 text-[12px] text-muted">No skills yet.</div>}
              {s.skills.map((k) => {
                const locked = fromProject.includes(k.slug);
                const on = locked || m.skills.includes(k.slug);
                return (
                  <Item key={k.slug} on={on} disabled={locked} onClick={() => set({ skills: on ? m.skills.filter((x) => x !== k.slug) : [...m.skills, k.slug] })}>{k.name}</Item>
                );
              })}
            </>
          )}
        </div>,
        document.body,
      )}
    </div>
  );
}
