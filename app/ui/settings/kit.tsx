import { ReactNode, useState } from "react";
import type { ModelChoice } from "../lib/ipc";

export const BLUE =
  "bg-[linear-gradient(#0544a9,#022c70)] shadow-[0_0_0_0.5px_#0c44a1,0_5px_12px_#00000029,inset_0_-1px_#022c70,inset_0_0.5px_#81b6ff]";

// ---------------------------------------------------------------- controls

export function Card({ title, children, note }: { title?: string; children: ReactNode; note?: ReactNode }) {
  return (
    <section className="mb-5">
      {title && <h3 className="mb-2 px-1 text-[12px] font-semibold uppercase tracking-wide text-white/40">{title}</h3>}
      <div className="divide-y divide-white/[.06] rounded-2xl bg-white/[.05] ring-1 ring-white/[.08]">{children}</div>
      {note && <p className="mt-1.5 px-1 text-[11.5px] leading-[17px] text-white/40">{note}</p>}
    </section>
  );
}

export function Row({ label, hint, children }: { label: ReactNode; hint?: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex min-h-[48px] items-center gap-4 px-4 py-2.5">
      <div className="min-w-0 flex-1">
        <div className="text-[13px] text-white/90">{label}</div>
        {hint && <div className="mt-0.5 text-[11.5px] leading-4 text-white/40">{hint}</div>}
      </div>
      {children}
    </div>
  );
}

export function Toggle({ on, onChange }: { on: boolean; onChange: (v: boolean) => void }) {
  return (
    <button
      role="switch"
      aria-checked={on}
      onClick={() => onChange(!on)}
      className={`relative h-[22px] w-[38px] shrink-0 rounded-full transition-colors ${on ? "bg-[#2f6fe0]" : "bg-white/15"}`}
    >
      <span className={`absolute top-[2px] size-[18px] rounded-full bg-white shadow transition-all ${on ? "left-[18px]" : "left-[2px]"}`} />
    </button>
  );
}

const SELECT = "shrink-0 rounded-lg bg-white/[.08] px-2.5 py-1.5 text-[12.5px] text-white outline-none ring-1 ring-white/10 [color-scheme:dark] focus:ring-white/25";

export function Select({ value, onChange, options, width = 220 }: { value: string; onChange: (v: string) => void; options: [string, string][]; width?: number }) {
  return (
    <select value={value} onChange={(e) => onChange(e.target.value)} style={{ width }} className={SELECT}>
      {options.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
    </select>
  );
}

const CUSTOM = "__custom__";

/** Any model: the list, grouped, or a model id typed in. */
export function ModelPicker({ value, models, onChange, width = 220 }: { value: string; models: ModelChoice[]; onChange: (v: string) => void; width?: number }) {
  const [typing, setTyping] = useState(false);
  const custom = typing || (models.length > 0 && !models.some((m) => m.id === value));
  const groups = [...new Set(models.map((m) => m.group))];
  return (
    <div className="flex shrink-0 flex-col items-end gap-1.5">
      <select
        value={custom ? CUSTOM : value}
        onChange={(e) => {
          const v = e.target.value;
          setTyping(v === CUSTOM);
          if (v !== CUSTOM) onChange(v);
        }}
        style={{ width }}
        className={SELECT}
      >
        {groups.map((g) => (
          <optgroup key={g} label={g}>
            {models.filter((m) => m.group === g).map((m) => <option key={m.id} value={m.id}>{m.label}</option>)}
          </optgroup>
        ))}
        <option value={CUSTOM}>Custom model ID…</option>
      </select>
      {custom && <Text value={value} onChange={onChange} placeholder="e.g. claude-opus-5-5" width={width} />}
    </div>
  );
}

export function Text({ value, onChange, placeholder, secret, width = 260 }: { value: string; onChange: (v: string) => void; placeholder?: string; secret?: boolean; width?: number }) {
  return (
    <input
      type={secret ? "password" : "text"}
      value={value}
      placeholder={placeholder}
      spellCheck={false}
      onChange={(e) => onChange(e.target.value)}
      style={{ width }}
      className="shrink-0 rounded-lg bg-white/[.08] px-2.5 py-1.5 text-[12.5px] text-white outline-none ring-1 ring-white/10 placeholder:text-white/25 focus:ring-white/25"
    />
  );
}

export function Btn({ children, onClick, primary }: { children: ReactNode; onClick: () => void; primary?: boolean }) {
  return (
    <button
      onClick={onClick}
      className={`flex shrink-0 items-center gap-1.5 rounded-lg px-3 py-1.5 text-[12.5px] font-medium text-white transition hover:brightness-125 ${primary ? BLUE : "bg-white/[.09] ring-1 ring-white/10"}`}
    >
      {children}
    </button>
  );
}

/** A row of choices that look like one pill, the selected one filled in. */
export function Segmented<T extends string>({ value, options, onChange }: { value: T; options: [T, string][]; onChange: (v: T) => void }) {
  return (
    <div className="flex shrink-0 gap-0.5 rounded-[10px] bg-white/[.07] p-0.5 ring-1 ring-white/10">
      {options.map(([v, l]) => (
        <button key={v} onClick={() => onChange(v)}
          className={`rounded-[8px] px-3 py-1 text-[12px] font-medium transition ${value === v ? "bg-[#2f6fe0] text-white shadow" : "text-white/60 hover:text-white"}`}>
          {l}
        </button>
      ))}
    </div>
  );
}

