import { ReactNode, useEffect, useMemo, useState } from "react";
import { MessageSquarePlus, Plus, RefreshCw, RotateCcw, Trash2 } from "lucide-react";
import { act, Api, AppState, MemoryNote, Project, Settings as S, Skill, useLibrary } from "../lib/ipc";
import { Btn, Card, Row, Select, Text, Toggle } from "./kit";

const AREA =
  "w-full resize-y rounded-xl bg-white/[.06] px-3 py-2 text-[12.5px] leading-[19px] text-white outline-none ring-1 ring-white/10 placeholder:text-white/25 focus:ring-white/25";
const MONO = `${AREA} font-mono text-[12px]`;

function Field({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="px-4 py-3">
      <div className="mb-1.5 text-[12.5px] text-white/85">{label}</div>
      {children}
      {hint && <div className="mt-1 text-[11px] leading-4 text-white/40">{hint}</div>}
    </div>
  );
}

function Tabs<T extends string>({ items, value, onChange, onAdd, addLabel }: { items: [T, string][]; value: T | null; onChange: (v: T) => void; onAdd?: () => void; addLabel?: string }) {
  return (
    <div className="mb-4 flex flex-wrap gap-1.5">
      {items.map(([v, l]) => (
        <button key={v} onClick={() => onChange(v)}
          className={`rounded-full px-3 py-1 text-[12.5px] ring-1 transition ${value === v ? "bg-[#2f6fe0] text-white ring-[#2f6fe0]" : "text-white/70 ring-white/10 hover:bg-white/[.06]"}`}>
          {l}
        </button>
      ))}
      {onAdd && (
        <button onClick={onAdd} className="flex items-center gap-1 rounded-full px-3 py-1 text-[12.5px] text-white/55 ring-1 ring-dashed ring-white/15 hover:text-white">
          <Plus className="size-3.5" /> {addLabel}
        </button>
      )}
    </div>
  );
}

function Confirm({ label, onYes }: { label: string; onYes: () => void }) {
  const [sure, setSure] = useState(false);
  return sure ? (
    <span className="flex items-center gap-1.5">
      <Btn onClick={() => { onYes(); setSure(false); }}><Trash2 className="size-3.5 text-[#ff8080]" /> Yes, {label.toLowerCase()}</Btn>
      <Btn onClick={() => setSure(false)}>Cancel</Btn>
    </span>
  ) : (
    <Btn onClick={() => setSure(true)}><Trash2 className="size-3.5" /> {label}</Btn>
  );
}

// ---------------------------------------------------------------- projects

const NEW_PROJECT: Project = { id: "", name: "", description: "", instructions: "", apis: [], skills: [], memory_default: true, context: "" };

function ApiEditor({ api, onChange, onRemove }: { api: Api; onChange: (a: Api) => void; onRemove: () => void }) {
  const headers = Object.entries(api.headers);
  const setHeader = (i: number, k: string, v: string) => {
    const h = [...headers];
    h[i] = [k, v];
    onChange({ ...api, headers: Object.fromEntries(h.filter(([k]) => k.trim())) });
  };
  return (
    <div className="flex flex-col gap-2 rounded-xl bg-white/[.04] p-3 ring-1 ring-white/[.06]">
      <div className="flex gap-2">
        <Text value={api.name} onChange={(v) => onChange({ ...api, name: v })} placeholder="name (e.g. weather)" width={150} />
        <Text value={api.base_url} onChange={(v) => onChange({ ...api, base_url: v })} placeholder="https://api.example.com/v2" width={300} />
        <button onClick={onRemove} title="Remove" className="ml-auto text-white/40 hover:text-[#ff8080]"><Trash2 className="size-3.5" /></button>
      </div>
      {[...headers, ["", ""]].map(([k, v], i) => (
        <div key={i} className="flex gap-2">
          <Text value={k} onChange={(nk) => setHeader(i, nk, v)} placeholder="Header (e.g. API-Key)" width={150} />
          <Text secret value={v} onChange={(nv) => setHeader(i, k, nv)} placeholder="Value (kept on this Mac, never shown to the AI)" width={300} />
        </div>
      ))}
      <Text value={api.notes} onChange={(v) => onChange({ ...api, notes: v })} placeholder="Notes for the AI (optional)" width={458} />
    </div>
  );
}

export function ProjectsPage({ st }: { st: AppState }) {
  const lib = useLibrary();
  const [sel, setSel] = useState<string | null>(null);
  const [draft, setDraft] = useState<Project | null>(null);
  const [dirty, setDirty] = useState(false);
  const projects = lib?.projects ?? [];
  useEffect(() => {
    if (!lib || dirty) return;
    if (sel === "") return; // a new one being written
    const p = projects.find((x) => x.id === sel) ?? projects[0] ?? null;
    setSel(p?.id ?? null);
    setDraft(p ? structuredClone(p) : null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lib, sel]);
  if (!lib) return null;
  const edit = (p: Partial<Project>) => { setDraft({ ...draft!, ...p }); setDirty(true); };
  const save = () => {
    if (!draft || !draft.name.trim()) return;
    const { context, ...project } = draft;
    act({ type: "save_project", project, context });
    setDirty(false);
    if (!draft.id) setSel(null);
  };
  const device = draft?.id === "my-device";
  return (
    <>
      <p className="-mt-2 mb-4 text-[12.5px] leading-5 text-white/50">
        A project gives its chats standing instructions, background knowledge, skills, its own memory, and APIs it may call. Pick one for a chat from the Project chip under the chat box.
      </p>
      <Tabs items={projects.map((p): [string, string] => [p.id, p.name])} value={sel}
        onChange={(v) => { setDirty(false); setSel(v); }}
        onAdd={() => { setSel(""); setDraft(structuredClone(NEW_PROJECT)); setDirty(true); }} addLabel="New project" />
      {draft && (
        <>
          <Card>
            <Row label="Name"><Text value={draft.name} onChange={(v) => edit({ name: v })} placeholder="e.g. Hypixel Skyblock" width={320} /></Row>
            <Row label="Description" hint="One line; shown in the project picker."><Text value={draft.description} onChange={(v) => edit({ description: v })} width={320} /></Row>
            <Row label="Memory on in new chats"><Toggle on={draft.memory_default} onChange={(v) => edit({ memory_default: v })} /></Row>
          </Card>
          <Card title="Instructions">
            <Field label="How the assistant should work in this project" hint="Rules it always follows here.">
              <textarea className={AREA} rows={7} value={draft.instructions} onChange={(e) => edit({ instructions: e.target.value })} />
            </Field>
          </Card>
          <Card title="Context">
            <Field label="What it should know" hint={device ? "Written from a scan of this Mac. Add your own preferences at the end; a refresh keeps them." : "Markdown. Sent with every chat in this project (about the first 20,000 characters)."}>
              <textarea className={MONO} rows={16} value={draft.context} onChange={(e) => edit({ context: e.target.value })} />
            </Field>
            {device && (
              <Row label="Refresh from this Mac" hint="Looks at your apps, default browser, folders, developer tools, preferences and most-visited sites again.">
                <Btn onClick={() => act({ type: "refresh_device" })}><RefreshCw className={`size-3.5 ${st.refreshingDevice ? "animate-spin" : ""}`} /> {st.refreshingDevice ? "Refreshing…" : "Refresh"}</Btn>
              </Row>
            )}
          </Card>
          <Card title="APIs" note="The assistant can GET from these with its api_get tool. Header values (keys) stay on this Mac and are added to each request.">
            <div className="flex flex-col gap-2 p-3">
              {draft.apis.map((a, i) => (
                <ApiEditor key={i} api={a} onChange={(na) => edit({ apis: draft.apis.map((x, j) => (j === i ? na : x)) })} onRemove={() => edit({ apis: draft.apis.filter((_, j) => j !== i) })} />
              ))}
              <div><Btn onClick={() => edit({ apis: [...draft.apis, { name: "", base_url: "", headers: {}, notes: "" }] })}><Plus className="size-3.5" /> Add an API</Btn></div>
            </div>
          </Card>
          <Card title="Skills" note="These skills are attached to every chat in the project.">
            {lib.skills.length === 0 && <Row label="No skills yet" hint="Make one in Settings → Skills." />}
            {lib.skills.map((k) => (
              <Row key={k.slug} label={k.name} hint={k.description}>
                <Toggle on={draft.skills.includes(k.slug)} onChange={(on) => edit({ skills: on ? [...draft.skills, k.slug] : draft.skills.filter((x) => x !== k.slug) })} />
              </Row>
            ))}
          </Card>
          <div className="mb-8 flex items-center gap-2">
            <Btn primary onClick={save}>{draft.id ? (dirty ? "Save changes" : "Saved") : "Create project"}</Btn>
            {draft.id && <Btn onClick={() => { act({ type: "new_chat", project: draft.id }); act({ type: "show_chat", show: true }); }}><MessageSquarePlus className="size-3.5" /> New chat in this project</Btn>}
            <div className="flex-1" />
            {draft.id && <Confirm label="Delete project" onYes={() => { act({ type: "delete_project", id: draft.id }); setSel(null); setDirty(false); }} />}
          </div>
        </>
      )}
    </>
  );
}

// ---------------------------------------------------------------- skills

/** Lines removed (-) and added (+) between two texts (longest common subsequence). */
function diff(a: string, b: string): [string, string][] {
  const x = a.split("\n");
  const y = b.split("\n");
  const n = x.length, m = y.length;
  const dp: number[][] = Array.from({ length: n + 1 }, () => new Array(m + 1).fill(0));
  for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) dp[i][j] = x[i] === y[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
  const out: [string, string][] = [];
  let i = 0, j = 0;
  while (i < n && j < m) {
    if (x[i] === y[j]) { out.push([" ", x[i]]); i++; j++; }
    else if (dp[i + 1][j] >= dp[i][j + 1]) out.push(["-", x[i++]]);
    else out.push(["+", y[j++]]);
  }
  while (i < n) out.push(["-", x[i++]]);
  while (j < m) out.push(["+", y[j++]]);
  return out;
}

function Diff({ from, to }: { from: string; to: string }) {
  const d = useMemo(() => diff(from, to), [from, to]);
  return (
    <pre className="scroll-thin max-h-[260px] overflow-auto rounded-xl bg-black/30 p-2.5 font-mono text-[11px] leading-[17px]">
      {d.filter(([k]) => k !== " ").length === 0 && <span className="text-white/40">No changes.</span>}
      {d.map(([k, l], i) => k !== " " && (
        <div key={i} className={k === "+" ? "text-[#7ee2a0]" : "text-[#ff9a9a]"}>{k} {l}</div>
      ))}
    </pre>
  );
}

const NEW_SKILL: Skill = { slug: "", name: "", description: "", auto_update: true, updated: "", body: "", history: [] };

export function SkillsPage() {
  const lib = useLibrary();
  const [sel, setSel] = useState<string | null>(null);
  const [draft, setDraft] = useState<Skill | null>(null);
  const [dirty, setDirty] = useState(false);
  const [open, setOpen] = useState<string | null>(null);
  const skills = lib?.skills ?? [];
  useEffect(() => {
    if (!lib || dirty || sel === "") return;
    const k = skills.find((x) => x.slug === sel) ?? skills[0] ?? null;
    setSel(k?.slug ?? null);
    setDraft(k ? structuredClone(k) : null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [lib, sel]);
  if (!lib) return null;
  const edit = (p: Partial<Skill>) => { setDraft({ ...draft!, ...p }); setDirty(true); };
  const save = () => {
    if (!draft || !draft.name.trim()) return;
    const { history: _h, updated: _u, ...skill } = draft;
    act({ type: "save_skill", skill });
    setDirty(false);
    if (!draft.slug) setSel(null);
  };
  return (
    <>
      <p className="-mt-2 mb-4 text-[12.5px] leading-5 text-white/50">
        Skills are your own instructions for kinds of tasks. Attach one to a chat from the Skills chip, or to every chat in a project; the rest are offered to the assistant by name, and it loads one when the task matches.
      </p>
      <Tabs items={skills.map((k): [string, string] => [k.slug, k.name])} value={sel}
        onChange={(v) => { setDirty(false); setSel(v); setOpen(null); }}
        onAdd={() => { setSel(""); setDraft(structuredClone(NEW_SKILL)); setDirty(true); }} addLabel="New skill" />
      {draft && (
        <>
          <Card>
            <Row label="Name"><Text value={draft.name} onChange={(v) => edit({ name: v })} placeholder="e.g. Writing emails" width={320} /></Row>
            <Row label="When to use it" hint="One line; the assistant decides from this when to load it."><Text value={draft.description} onChange={(v) => edit({ description: v })} width={320} /></Row>
            <Row label="Auto-update" hint="After a chat that used it, the assistant rewrites it when you corrected it or something changed. Every version is kept below.">
              <Toggle on={draft.auto_update} onChange={(v) => edit({ auto_update: v })} />
            </Row>
          </Card>
          <Card title="Instructions">
            <Field label="The skill (Markdown)">
              <textarea className={MONO} rows={18} value={draft.body} onChange={(e) => edit({ body: e.target.value })} />
            </Field>
          </Card>
          <div className="mb-6 flex items-center gap-2">
            <Btn primary onClick={save}>{draft.slug ? (dirty ? "Save changes" : "Saved") : "Create skill"}</Btn>
            <div className="flex-1" />
            {draft.slug && <Confirm label="Delete skill" onYes={() => { act({ type: "delete_skill", slug: draft.slug }); setSel(null); setDirty(false); }} />}
          </div>
          {draft.history.length > 0 && (
            <Card title={`Earlier versions · ${draft.history.length}`} note="Each line shows what changed from that version to the current one.">
              {draft.history.map((v) => (
                <div key={v.id}>
                  <Row label={new Date(v.at).toLocaleString()}>
                    <Btn onClick={() => setOpen(open === v.id ? null : v.id)}>{open === v.id ? "Hide changes" : "Show changes"}</Btn>
                    <Btn onClick={() => act({ type: "revert_skill", slug: draft.slug, version: v.id })}><RotateCcw className="size-3.5" /> Revert</Btn>
                  </Row>
                  {open === v.id && <div className="px-4 pb-3"><Diff from={v.body} to={draft.body} /></div>}
                </div>
              ))}
            </Card>
          )}
        </>
      )}
    </>
  );
}

// ---------------------------------------------------------------- memory

const KINDS: [string, string][] = [["user", "About you"], ["preference", "Preference"], ["fact", "Fact"], ["project", "Project"], ["feedback", "How to behave"]];

function NoteRow({ n }: { n: MemoryNote }) {
  const [open, setOpen] = useState(false);
  const [d, setD] = useState(n);
  useEffect(() => setD(n), [n]);
  return (
    <div>
      <button onClick={() => setOpen(!open)} className="flex w-full items-center gap-3 px-4 py-2.5 text-left hover:bg-white/[.03]">
        <div className="min-w-0 flex-1">
          <div className="truncate text-[13px] text-white/90">{n.description || n.name}</div>
          <div className="mt-0.5 truncate text-[11.5px] text-white/40">{n.name} · {KINDS.find(([k]) => k === n.type)?.[1] ?? n.type} · used {n.uses}×</div>
        </div>
      </button>
      {open && (
        <div className="flex flex-col gap-2 px-4 pb-3">
          <div className="flex gap-2">
            <Text value={d.description} onChange={(v) => setD({ ...d, description: v })} width={340} />
            <Select value={d.type} onChange={(v) => setD({ ...d, type: v })} options={KINDS} width={150} />
          </div>
          <textarea className={AREA} rows={4} value={d.body} onChange={(e) => setD({ ...d, body: e.target.value })} />
          <div className="flex gap-2">
            <Btn primary onClick={() => act({ type: "save_memory", note: d })}>Save</Btn>
            <Btn onClick={() => act({ type: "delete_memory", scope: n.scope, name: n.name })}><Trash2 className="size-3.5" /> Forget</Btn>
          </div>
        </div>
      )}
    </div>
  );
}

function AddNote({ scopes }: { scopes: [string, string][] }) {
  const [d, setD] = useState({ name: "", description: "", type: "fact", body: "", scope: "" });
  const save = () => {
    if (!d.body.trim()) return;
    act({ type: "save_memory", note: { ...d, name: d.name || d.description || d.body.slice(0, 40) } });
    setD({ ...d, name: "", description: "", body: "" });
  };
  return (
    <div className="flex flex-col gap-2 p-4">
      <div className="flex gap-2">
        <Text value={d.description} onChange={(v) => setD({ ...d, description: v })} placeholder="What it's about (e.g. My favourite editor)" width={300} />
        <Select value={d.type} onChange={(v) => setD({ ...d, type: v })} options={KINDS} width={140} />
        <Select value={d.scope} onChange={(v) => setD({ ...d, scope: v })} options={scopes} width={150} />
      </div>
      <textarea className={AREA} rows={3} value={d.body} onChange={(e) => setD({ ...d, body: e.target.value })} placeholder="The note (e.g. I write code in Zed)" />
      <div><Btn primary onClick={save}><Plus className="size-3.5" /> Remember this</Btn></div>
    </div>
  );
}

export function MemoryPage({ s, set }: { s: S; st: AppState; set: <K extends keyof S>(k: K, v: S[K]) => void }) {
  const lib = useLibrary();
  if (!lib) return null;
  const scopes: [string, string][] = [["", "Everywhere"], ...lib.projects.map((p): [string, string] => [p.id, p.name])];
  return (
    <>
      <Card note="How memory works: notes about you live as small Markdown files on this Mac. A chat with memory on sees the list and the notes that match your question, can look up, save and forget notes, and afterwards writes down anything new worth keeping.">
        <Row label="Memory on in new chats" hint="Switch any chat with its Memory chip.">
          <Toggle on={s.default_memory} onChange={(v) => set("default_memory", v)} />
        </Row>
        <Row label="Learn from chats" hint="After each answer in a chat with memory on, a quick pass notes lasting facts and preferences.">
          <Toggle on={s.learn_from_chats} onChange={(v) => set("learn_from_chats", v)} />
        </Row>
      </Card>
      <Card title="Add a memory"><AddNote scopes={scopes} /></Card>
      {scopes.map(([scope, label]) => {
        const notes = lib.memories.filter((n) => n.scope === scope);
        if (scope && notes.length === 0) return null;
        return (
          <section key={scope || "global"} className="mb-5">
            <div className="mb-2 flex items-center px-1">
              <h3 className="flex-1 text-[12px] font-semibold uppercase tracking-wide text-white/40">{scope ? `Project · ${label}` : "Everywhere"} · {notes.length}</h3>
              {notes.length > 0 && <Confirm label="Forget all" onYes={() => act({ type: "forget_all", scope })} />}
            </div>
            <div className="divide-y divide-white/[.06] rounded-2xl bg-white/[.05] ring-1 ring-white/[.08]">
              {notes.length === 0 && <div className="px-4 py-3 text-[12px] text-white/40">Nothing remembered yet.</div>}
              {notes.map((n) => <NoteRow key={`${n.scope}/${n.name}`} n={n} />)}
            </div>
          </section>
        );
      })}
    </>
  );
}
