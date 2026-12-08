import { Fragment, ReactNode } from "react";
import { act } from "./ipc";

/** Inline: **bold**, `code`, [text](url). */
function inline(text: string, key = 0): ReactNode[] {
  const out: ReactNode[] = [];
  const re = /(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\([^)]+\))/g;
  let last = 0;
  let m: RegExpExecArray | null;
  let i = key;
  while ((m = re.exec(text))) {
    if (m.index > last) out.push(text.slice(last, m.index));
    const t = m[0];
    if (t.startsWith("**")) out.push(<strong key={i++} className="font-semibold text-white">{t.slice(2, -2)}</strong>);
    else if (t.startsWith("`")) out.push(<code key={i++} className="rounded bg-white/10 px-1 py-0.5 font-mono text-[12px]">{t.slice(1, -1)}</code>);
    else {
      const mm = /\[([^\]]+)\]\(([^)]+)\)/.exec(t)!;
      out.push(
        <a key={i++} className="cursor-pointer text-[#8ab4ff] underline decoration-white/20 underline-offset-2 hover:decoration-[#8ab4ff]"
          onClick={() => act({ type: "open_url", url: mm[2] })}>{mm[1]}</a>,
      );
    }
    last = m.index + t.length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

/** A small markdown renderer for replies and job notes. */
export function Markdown({ text }: { text: string }) {
  const lines = text.split("\n");
  const blocks: ReactNode[] = [];
  let table: string[][] = [];
  const flushTable = () => {
    if (!table.length) return;
    const rows = table.filter((r) => !r.every((c) => /^:?-+:?$/.test(c.trim())));
    blocks.push(
      <div key={blocks.length} className="my-2 overflow-x-auto rounded-lg ring-1 ring-white/10">
        <table className="w-full text-left text-[12.5px]">
          <tbody>
            {rows.map((r, ri) => (
              <tr key={ri} className={ri === 0 ? "bg-white/[.06] font-semibold" : "border-t border-white/[.06]"}>
                {r.map((c, ci) => <td key={ci} className="px-2.5 py-1.5">{inline(c.trim())}</td>)}
              </tr>
            ))}
          </tbody>
        </table>
      </div>,
    );
    table = [];
  };
  lines.forEach((raw, idx) => {
    const l = raw.trimEnd();
    if (l.trim().startsWith("|")) {
      table.push(l.trim().replace(/^\||\|$/g, "").split("|"));
      return;
    }
    flushTable();
    const k = idx;
    if (!l.trim()) return blocks.push(<div key={k} className="h-2" />);
    const h = /^(#{1,4})\s+(.*)$/.exec(l);
    if (h) {
      const size = h[1].length === 1 ? "text-[16px]" : h[1].length === 2 ? "text-[14.5px]" : "text-[13.5px]";
      return blocks.push(<div key={k} className={`${size} mt-2 mb-1 font-semibold text-white`}>{inline(h[2])}</div>);
    }
    const cb = /^\s*[-*]\s+\[( |x)\]\s+(.*)$/i.exec(l);
    if (cb)
      return blocks.push(
        <div key={k} className="flex gap-2 py-0.5">
          <span className={`mt-[3px] size-3.5 shrink-0 rounded-[4px] ring-1 ${cb[1].trim() ? "bg-[#3380ff] ring-[#3380ff]" : "ring-white/30"}`} />
          <span>{inline(cb[2])}</span>
        </div>,
      );
    const li = /^(\s*)([-*]|\d+\.)\s+(.*)$/.exec(l);
    if (li)
      return blocks.push(
        <div key={k} className="flex gap-2 py-0.5" style={{ paddingLeft: li[1].length * 6 }}>
          <span className="shrink-0 text-white/40">{/\d/.test(li[2]) ? li[2] : "•"}</span>
          <span>{inline(li[3])}</span>
        </div>,
      );
    blocks.push(<p key={k} className="py-0.5">{inline(l)}</p>);
  });
  flushTable();
  return <Fragment>{blocks}</Fragment>;
}
