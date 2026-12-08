import { ReactNode, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { act, AppIcon } from "../lib/ipc";

/** A keycap: soft in buttons, strong for the send key, outline for hints. */
export function Key({ children, tone = "soft", className = "" }: { children: ReactNode; tone?: "soft" | "strong" | "outline"; className?: string }) {
  const tones = {
    soft: "bg-white/[0.15] text-white/78 group-hover/toolbar-button:bg-white/[0.21]",
    strong: "bg-white/[0.24] text-white/88 group-hover/toolbar-button:bg-white/[0.3]",
    outline: "border border-white/[0.2] bg-transparent text-white/72 group-hover/toolbar-button:border-white/[0.32] group-hover/toolbar-button:text-white/88",
  };
  return (
    <span className={`inline-flex h-7 min-w-7 shrink-0 items-center justify-center rounded-md px-1.5 font-semibold text-[12px] leading-none transition-[background-color,color] duration-150 group-hover/toolbar-button:text-white ${tones[tone]} ${className}`}>
      {children}
    </span>
  );
}

/** The small keycap in footers (`DF`). */
export function SmallKey({ children }: { children: ReactNode }) {
  return <span className="inline-flex h-5 min-w-5 items-center justify-center rounded-md bg-white/[0.13] px-1.5 font-semibold text-[10px] text-white/66 leading-none">{children}</span>;
}

/** The keycap inside tooltips (`VI`). */
export function TipKey({ children }: { children: ReactNode }) {
  return <span className="inline-flex h-5 min-w-5 items-center justify-center rounded-[4px] bg-white/10 px-1 font-semibold text-[11px] text-white/80 leading-none">{children}</span>;
}

let tipCloseTimer: number | undefined;
let activeTipOwner: symbol | null = null;

function claimTipRoom(owner: symbol, growWindow: boolean) {
  activeTipOwner = owner;
  if (tipCloseTimer !== undefined) {
    window.clearTimeout(tipCloseTimer);
    tipCloseTimer = undefined;
  }
  if (growWindow) {
    act({ type: "tip_open", open: true });
  }
}

function releaseTipRoom(owner: symbol) {
  if (activeTipOwner !== owner) return;
  activeTipOwner = null;
  if (tipCloseTimer !== undefined) {
    window.clearTimeout(tipCloseTimer);
  }
  tipCloseTimer = window.setTimeout(() => {
    tipCloseTimer = undefined;
    if (activeTipOwner === null) {
      act({ type: "tip_open", open: false });
    }
  }, 150);
}

/** A near-black tooltip, portalled to `document.body` so the panel never clips it. */
export function Tip({ label, children, below, align = "center" }: { label: ReactNode; children: ReactNode; below?: boolean; align?: "center" | "start" | "end" }) {
  const [on, setOn] = useState(false);
  const [pos, setPos] = useState<{ left: number; top?: number; bottom?: number } | null>(null);
  const anchor = useRef<HTMLSpanElement>(null);
  const tipRef = useRef<HTMLSpanElement>(null);
  const owner = useRef(Symbol("tip"));

  const show = () => {
    setOn(true);
    claimTipRoom(owner.current, !!below);
  };
  const hide = () => {
    setOn(false);
    setPos(null);
    releaseTipRoom(owner.current);
  };

  useEffect(() => () => releaseTipRoom(owner.current), []);

  useLayoutEffect(() => {
    if (!on || !anchor.current || !tipRef.current) return;
    const r = anchor.current.getBoundingClientRect();
    const w = tipRef.current.getBoundingClientRect().width;
    const rawLeft = align === "center" ? r.left + r.width / 2 - w / 2 : align === "start" ? r.left : r.right - w;
    const left = Math.max(8, Math.min(rawLeft, Math.max(8, window.innerWidth - w - 8)));
    setPos(below ? { left, top: r.bottom + 6 } : { left, bottom: window.innerHeight - r.top + 6 });
  }, [on, below, align, label]);

  return (
    <span ref={anchor} className="relative inline-flex" onMouseEnter={show} onMouseLeave={hide} onMouseDown={hide}>
      {children}
      {on && createPortal(
        <span
          ref={tipRef}
          style={pos ? { ...pos } : { left: -9999, top: -9999, visibility: "hidden" }}
          className="pop pointer-events-none fixed z-50 inline-flex w-max max-w-xs items-center gap-1.5 rounded-md bg-tip px-3 py-1.5 text-xs text-white shadow-lg ring-1 ring-white/[0.06]"
        >
          {label}
        </span>,
        document.body,
      )}
    </span>
  );
}

/** A round icon button. */
export function IconButton({ label, tip, below, active, dot, onClick, children, className = "", disabled }: {
  label: string; tip?: ReactNode; below?: boolean; active?: boolean; dot?: boolean; onClick: () => void; children: ReactNode; className?: string; disabled?: boolean;
}) {
  const btn = (
    <button
      aria-label={label}
      tabIndex={-1}
      type="button"
      disabled={disabled}
      onMouseDown={(e) => e.preventDefault()}
      onClick={onClick}
      className={`pointer-events-auto relative inline-flex size-10 items-center justify-center rounded-xl transition-[background-color,color] duration-150 hover:bg-white/10 hover:text-white/80 disabled:pointer-events-none disabled:opacity-45 ${active ? "bg-white/[0.12] text-white" : "bg-transparent text-white/55"} ${className}`}
    >
      {children}
      {dot && <span aria-hidden className="absolute top-1.5 right-1.5 size-1.5 rounded-full bg-[#3380ff] shadow-[0_0_6px_#3380ff]" />}
    </button>
  );
  return tip ? <Tip label={tip} below={below}>{btn}</Tip> : btn;
}

/** A text button in the toolbar ("History ↓", "New Chat ⌘R"). */
export function ToolbarButton({ label, onClick, children }: { label: string; onClick: () => void; children: ReactNode }) {
  return (
    <button
      aria-label={label}
      tabIndex={-1}
      type="button"
      onMouseDown={(e) => e.preventDefault()}
      onClick={onClick}
      className="group/toolbar-button pointer-events-auto inline-flex h-10 shrink-0 items-center gap-2 whitespace-nowrap rounded-xl bg-transparent py-1 pr-1.5 pl-3 font-semibold text-[12px] text-white/72 leading-none transition-[background-color,color,scale] duration-150 hover:bg-white/[0.145] hover:text-white active:scale-[0.96]"
    >
      {children}
    </button>
  );
}

const MARK_SHAPES: Record<AppIcon, ReactNode> = {
  K1: (
    <>
      <circle cx="9.6" cy="4.0" r="1.5" />
      <path fillRule="evenodd" d="M10.2 5.4h3.6A5.6 5.6 0 0 1 19.4 11V22.5H4.6V11A5.6 5.6 0 0 1 10.2 5.4Z M8.8 10.4h6.4a2.6 2.6 0 0 1 0 5.2H8.8a2.6 2.6 0 0 1 0-5.2Z" />
      <ellipse cx="9.7" cy="13.0" rx="1.1" ry="1.5" />
      <ellipse cx="14.3" cy="13.0" rx="1.1" ry="1.5" />
    </>
  ),
  K2: (
    <>
      <circle cx="9.3" cy="4.2" r="1.5" />
      <path fillRule="evenodd" d="M9.5 4.7h5.0A5.4 5.4 0 0 1 19.9 10.1v4.3A5.4 5.4 0 0 1 14.5 19.8H9.5A5.4 5.4 0 0 1 4.1 14.4v-4.3A5.4 5.4 0 0 1 9.5 4.7Z M8.76 8.86h6.48a2.7 2.7 0 0 1 0 5.4H8.76a2.7 2.7 0 0 1 0-5.4Z M10.92 15.7h2.16a0.42 0.42 0 0 1 0 0.84h-2.16a0.42 0.42 0 0 1 0-0.84Z" />
      <path d="M6.9 18.8 L7.9 21.8 L8.9 18.8 Z M15.1 18.8 L16.1 21.8 L17.1 18.8 Z" />
      <ellipse cx="9.5" cy="11.56" rx="0.95" ry="1.38" />
      <ellipse cx="14.5" cy="11.56" rx="0.95" ry="1.38" />
    </>
  ),
  K3: (
    <>
      <circle cx="7.5" cy="6.8" r="2.1" />
      <path fillRule="evenodd" d="M6.75 9.9h10.5a4.25 4.25 0 0 1 0 8.5H6.75a4.25 4.25 0 0 1 0-8.5Z M8.43 12.25 A1.36 1.9 0 1 0 8.43 16.05 A1.36 1.9 0 1 0 8.43 12.25 Z M15.57 12.25 A1.36 1.9 0 1 0 15.57 16.05 A1.36 1.9 0 1 0 15.57 12.25 Z" />
    </>
  ),
  K4: (
    <path d="M5.2 4.2 L20.6 10.9 Q21.3 11.2 20.6 11.6 L14.1 13.8 Q13.7 14.0 13.5 14.4 L11.3 21.3 Q11.0 22.0 10.6 21.3 Z" stroke="currentColor" strokeWidth="1.3" strokeLinejoin="round" />
  ),
  K5: (
    <>
      <path fillRule="evenodd" d="M6.6 7.4h10.8a4.6 4.6 0 0 1 0 9.2H6.6a4.6 4.6 0 0 1 0-9.2Z M6.6 9.1h10.8a2.9 2.9 0 0 1 0 5.8H6.6a2.9 2.9 0 0 1 0-5.8Z" />
      <ellipse cx="8.3" cy="12" rx="1.35" ry="1.85" />
      <ellipse cx="15.7" cy="12" rx="1.35" ry="1.85" />
    </>
  ),
  K6: (
    <>
      <circle cx="9.2" cy="8.7" r="1.4" />
      <path d="M18.3 3.4 Q18.5 5.2 20.3 5.4 Q18.5 5.6 18.3 7.4 Q18.1 5.6 16.3 5.4 Q18.1 5.2 18.3 3.4 Z" />
      <circle cx="5.2" cy="5.8" r="0.9" />
      <path fillRule="evenodd" d="M10.2 9.4h3.6A6.2 6.2 0 0 1 20.0 15.6V22.5H4.0V15.6A6.2 6.2 0 0 1 10.2 9.4Z M8.6 13.6h6.8a2.7 2.7 0 0 1 0 5.4H8.6a2.7 2.7 0 0 1 0-5.4Z" />
      <ellipse cx="9.5" cy="16.3" rx="1.0" ry="1.4" />
      <ellipse cx="14.5" cy="16.3" rx="1.0" ry="1.4" />
    </>
  ),
  K7: (
    <path fill="none" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round" strokeLinejoin="round" d="M4.2 18.0 L6.4 6.0 H10.1 A3.1 3.1 0 0 1 9.5 12.2 H5.6 M12.8 18.0 L16.4 6.0 L19.8 18.0 M14.6 13.8 H18.4" />
  ),
  K8: (
    <>
      <circle cx="9.1" cy="4.4" r="1.5" />
      <path fillRule="evenodd" d="M7.9 6.2h8.2a5.0 5.0 0 0 1 5.0 5.0v6.6a2.0 2.0 0 0 1-2.0 2.0H4.9a2.0 2.0 0 0 1-2.0-2.0v-6.6a5.0 5.0 0 0 1 5.0-5.0Z M7.0 10.8h10.0a2.7 2.7 0 0 1 0 5.4H7.0a2.7 2.7 0 0 1 0-5.4Z" />
      <ellipse cx="9.3" cy="13.5" rx="1.0" ry="1.4" />
      <ellipse cx="14.7" cy="13.5" rx="1.0" ry="1.4" />
    </>
  ),
  B1: (
    <>
      <circle cx="9.2" cy="3.6" r="1.8" />
      <path fillRule="evenodd" d="M7.4 5.2h8.4a6 6 0 0 1 6 6V22.5H1.4V11.2a6 6 0 0 1 6-6Z M5.5 10.4h11.4a3.1 3.1 0 0 1 0 6.2H5.5a3.1 3.1 0 0 1 0-6.2Z" />
      <ellipse cx="8.1" cy="13.5" rx="1.1" ry="1.4" />
      <ellipse cx="14.1" cy="13.5" rx="1.1" ry="1.4" />
    </>
  ),
};

/** Iris's monochrome mark, rendered inline so currentColor always works without CSS mask URL issues. */
export function Mark({ icon = "K2", className = "size-[18px]" }: { icon?: AppIcon; className?: string }) {
  return (
    <svg aria-hidden viewBox="0 0 24 24" fill="currentColor" className={className}>
      {MARK_SHAPES[icon] ?? MARK_SHAPES.K2}
    </svg>
  );
}

/** The "Modes" glyph: four rounded squares. */
export function ModesIcon({ className = "size-4" }: { className?: string }) {
  return (
    <svg aria-hidden className={className} viewBox="0 0 24 24" fill="currentColor">
      <rect x="2" y="2" width="9" height="9" rx="3" /><rect x="13" y="2" width="9" height="9" rx="3" />
      <rect x="2" y="13" width="9" height="9" rx="3" /><rect x="13" y="13" width="9" height="9" rx="3" />
    </svg>
  );
}

/** Text that shimmers while something is working. */
export function Shimmer({ children }: { children: ReactNode }) {
  return (
    <output aria-live="polite" className="mt-2 block text-[13px] text-fg/55 leading-5">
      <span className="shimmer shimmer-fg-90 shimmer-repeat-delay-0">{children}</span>
    </output>
  );
}
