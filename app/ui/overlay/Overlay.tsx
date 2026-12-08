// The see-through layer over the screen (a port of the egui overlay.rs):
// the companion cursor, its flights, hand-drawn marks, toasts and subtitles.
// The core sends commands on the "overlay" event; positions are global points.
import { useEffect, useRef } from "react";
import { listen } from "@tauri-apps/api/event";
import { cursor, snapshot } from "../lib/ipc";

type P = { x: number; y: number };
type MarkMsg =
  | { kind: "ring"; cx: number; cy: number; r: number; dashed: boolean; target: boolean; label: string; color: number[] }
  | { kind: "box"; x: number; y: number; w: number; h: number; label: string; color: number[] }
  | { kind: "path"; pts: [number, number][]; arrow: boolean; closed: boolean; smooth: boolean; label: string; color: number[] }
  | { kind: "paste"; x: number; y: number; label: string; color: number[] };
type Mark = MarkMsg & { born: number };

const INK = "#30333A";
const CREAM = [255, 243, 214];
const FOLLOW = { x: 14, y: 16 };
const DRAW_SECS = 0.7;

const st = {
  display: { x: 0, y: 0, w: window.innerWidth, h: window.innerHeight },
  pos: { x: 200, y: 200 } as P,
  mouse: { x: 200, y: 200 } as P,
  flight: null as null | { from: P; to: P; start: number; secs: number },
  parked: null as null | { at: P; label: string; since: number },
  marks: [] as Mark[],
  fadeFrom: null as number | null,
  subtitle: null as null | { text: string; since: number; secs: number },
  toast: null as null | { text: string; since: number },
  mode: "idle",
  level: 0,
  hiddenUntil: 0,
  color: [51, 128, 255],
  hideCursor: false,
  subtitles: true,
};

const now = () => performance.now() / 1000;
const rgba = (c: number[], a: number) => `rgba(${c[0]},${c[1]},${c[2]},${a})`;
const lerp = (a: P, b: P, t: number): P => ({ x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t });
const dist = (a: P, b: P) => Math.hypot(a.x - b.x, a.y - b.y);

function flightAt(f: NonNullable<typeof st.flight>, t0: number): [P, boolean] {
  const t = Math.min(1, Math.max(0, (t0 - f.start) / f.secs));
  const e = t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  const mid = lerp(f.from, f.to, 0.5);
  const d = { x: f.to.x - f.from.x, y: f.to.y - f.from.y };
  const len = Math.hypot(d.x, d.y) || 1;
  const lift = Math.min(len * 0.22, 140);
  const ctrl = { x: mid.x + (-d.y / len) * lift * 0.2, y: mid.y - lift + (d.x / len) * lift * 0.2 };
  const a = lerp(f.from, ctrl, e);
  const b = lerp(ctrl, f.to, e);
  return [lerp(a, b, e), t >= 1];
}

function busy() {
  return !!st.flight || st.marks.length > 0 || !!st.subtitle || !!st.toast || st.mode !== "idle";
}

function handle(m: any) {
  const t = now();
  switch (m.t) {
    case "display":
      st.display = { x: m.x, y: m.y, w: m.w, h: m.h };
      break;
    case "style":
      st.color = m.color;
      st.hideCursor = m.hideCursor;
      st.subtitles = m.subtitles;
      break;
    case "clear":
      st.marks = [];
      st.fadeFrom = null;
      st.parked = null;
      st.flight = null;
      break;
    case "mark":
      st.marks.push({ ...m.mark, born: t + (m.delay || 0) / 1000 });
      st.fadeFrom = null;
      break;
    case "fly": {
      const to = { x: m.x, y: m.y };
      st.flight = { from: { ...st.pos }, to, start: t, secs: Math.min(1.2, Math.max(0.5, 0.45 + dist(st.pos, to) / 1800)) };
      st.parked = { at: to, label: m.label || "", since: t };
      break;
    }
    case "fade":
      st.fadeFrom = t;
      break;
    case "release":
      st.parked = null;
      st.flight = null;
      break;
    case "toast":
      st.toast = { text: m.text, since: t };
      break;
    case "subtitle":
      st.subtitle = m.text ? { text: m.text, since: t, secs: m.secs || 2 } : null;
      break;
    case "mode":
      st.mode = m.mode;
      break;
    case "level":
      st.level = m.v;
      break;
    case "hide":
      st.hiddenUntil = t + m.ms / 1000;
      break;
  }
}

function roundRect(g: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  g.beginPath();
  g.roundRect(x, y, w, h, r);
}

function wrap(g: CanvasRenderingContext2D, text: string, max: number): string[] {
  const words = text.split(/\s+/);
  const lines: string[] = [];
  let cur = "";
  for (const w of words) {
    const t = cur ? cur + " " + w : w;
    if (g.measureText(t).width > max && cur) {
      lines.push(cur);
      cur = w;
    } else cur = t;
  }
  if (cur) lines.push(cur);
  return lines;
}

/** A label in a soft rounded chip. align: "center-bottom" | "left-center" | "left-top". */
function chip(g: CanvasRenderingContext2D, p: P, align: string, text: string, size: number, fg: string, bg: string) {
  g.font = `600 ${size}px -apple-system, BlinkMacSystemFont, sans-serif`;
  const w = g.measureText(text).width + 18;
  const h = size + 10;
  let x = p.x;
  let y = p.y;
  if (align === "center-bottom") { x -= w / 2; y -= h; }
  else if (align === "left-center") y -= h / 2;
  g.fillStyle = "rgba(0,0,0,0.16)";
  roundRect(g, x, y + 2, w, h, 9); g.fill();
  g.fillStyle = bg;
  roundRect(g, x, y, w, h, 9); g.fill();
  g.fillStyle = fg;
  g.textBaseline = "middle";
  g.fillText(text, x + 9, y + h / 2 + 0.5);
}

function strokePoly(g: CanvasRenderingContext2D, pts: P[]) {
  if (pts.length < 2) return;
  g.beginPath();
  g.moveTo(pts[0].x, pts[0].y);
  for (const q of pts.slice(1)) g.lineTo(q.x, q.y);
  g.stroke();
}

function partial(pts: P[], frac: number): P[] {
  let total = 0;
  for (let i = 1; i < pts.length; i++) total += dist(pts[i - 1], pts[i]);
  const want = total * frac;
  const out = [pts[0]];
  let acc = 0;
  for (let i = 1; i < pts.length; i++) {
    const l = dist(pts[i - 1], pts[i]);
    if (acc + l >= want) {
      out.push(lerp(pts[i - 1], pts[i], l > 0 ? (want - acc) / l : 0));
      return out;
    }
    acc += l;
    out.push(pts[i]);
  }
  return out;
}

function smooth(pts: P[]): P[] {
  if (pts.length < 3) return pts;
  const out: P[] = [];
  for (let i = 0; i < pts.length - 1; i++) {
    const p0 = pts[Math.max(0, i - 1)], p1 = pts[i], p2 = pts[i + 1], p3 = pts[Math.min(pts.length - 1, i + 2)];
    for (let s = 0; s < 12; s++) {
      const t = s / 12, t2 = t * t, t3 = t2 * t;
      const f = (a: number, b: number, c: number, d: number) =>
        0.5 * (2 * b + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t2 + (3 * b - a - 3 * c + d) * t3);
      out.push({ x: f(p0.x, p1.x, p2.x, p3.x), y: f(p0.y, p1.y, p2.y, p3.y) });
    }
  }
  out.push(pts[pts.length - 1]);
  return out;
}

function wobbleRing(g: CanvasRenderingContext2D, c: P, r: number, frac: number, seed: number, dashed: boolean) {
  const n = 72;
  const upto = Math.floor(n * frac);
  const pts: P[] = [];
  for (let i = 0; i <= upto; i++) {
    const a = -2.2 + (i / n) * Math.PI * 2 * 1.06;
    const rr = r * (1 + 0.035 * Math.sin(3 * a + seed) + 0.02 * Math.cos(5 * a + seed * 2));
    pts.push({ x: c.x + Math.cos(a) * rr, y: c.y + Math.sin(a) * rr });
  }
  if (dashed) {
    for (let i = 0; i < pts.length; i += 8) strokePoly(g, pts.slice(i, i + 5));
  } else strokePoly(g, pts);
}

function drawCompanion(g: CanvasRenderingContext2D, tip: P, color: number[], t: number) {
  const bob = st.mode === "idle" ? Math.sin(t * 2.2) * 1.2 : 0;
  tip = { x: tip.x, y: tip.y + bob };
  const tri = [tip, { x: tip.x + 4, y: tip.y + 17 }, { x: tip.x + 14.5, y: tip.y + 9.5 }];
  g.fillStyle = "rgba(0,0,0,0.24)";
  g.beginPath(); tri.forEach((q, i) => (i ? g.lineTo(q.x + 1, q.y + 2.5) : g.moveTo(q.x + 1, q.y + 2.5))); g.closePath(); g.fill();
  g.fillStyle = rgba(color, 1);
  g.strokeStyle = "#fff";
  g.lineWidth = 2;
  g.lineJoin = "round";
  g.beginPath(); tri.forEach((q, i) => (i ? g.lineTo(q.x, q.y) : g.moveTo(q.x, q.y))); g.closePath(); g.fill(); g.stroke();

  const side = { x: tip.x + 22, y: tip.y + 14 };
  if (st.mode === "listening" || st.mode === "dictating") {
    const w = st.mode === "dictating" ? 92 : 46;
    g.fillStyle = "rgba(14,15,18,0.92)";
    roundRect(g, side.x, side.y, w, 24, 12); g.fill();
    g.strokeStyle = rgba(color, 1); g.lineWidth = 3; g.lineCap = "round";
    for (let i = 0; i < 5; i++) {
      const ph = Math.sin(t * 9 + i * 1.3) * 0.5 + 0.5;
      const h = 4 + 14 * Math.min(1, st.level * (0.55 + 0.45 * ph));
      const x = side.x + 10 + i * 6;
      g.beginPath(); g.moveTo(x, side.y + 12 - h / 2); g.lineTo(x, side.y + 12 + h / 2); g.stroke();
    }
    if (st.mode === "dictating") {
      g.fillStyle = "#fff"; g.font = "500 12px -apple-system, sans-serif"; g.textBaseline = "middle";
      g.fillText("typing", side.x + 44, side.y + 12.5);
    }
  } else if (st.mode === "thinking") {
    g.fillStyle = "rgba(14,15,18,0.92)";
    roundRect(g, side.x, side.y, 40, 22, 11); g.fill();
    for (let i = 0; i < 3; i++) {
      const a = (Math.sin(t * 5 - i * 0.7) * 0.5 + 0.5) * 0.8 + 0.2;
      g.fillStyle = rgba(color, a);
      g.beginPath(); g.arc(side.x + 11 + i * 9, side.y + 11, 3, 0, Math.PI * 2); g.fill();
    }
  } else if (st.mode === "speaking") {
    for (let i = 0; i < 2; i++) {
      const ph = (t * 3 + i * 0.5) % 1;
      g.strokeStyle = rgba(color, 1 - ph); g.lineWidth = 2;
      g.beginPath(); g.arc(side.x + 4, side.y + 4, 4 + ph * 10, 0, Math.PI * 2); g.stroke();
    }
  }
}

function paint(g: CanvasRenderingContext2D, dt: number) {
  const t = now();
  const W = st.display.w, H = st.display.h;
  g.clearRect(0, 0, W, H);
  if (t < st.hiddenUntil) return;
  const L = (p: P): P => ({ x: p.x - st.display.x, y: p.y - st.display.y });

  // marks fade out together once a reply has finished
  const alpha = st.fadeFrom === null ? 1 : Math.max(0, 1 - (t - st.fadeFrom) / 0.8);
  if (alpha <= 0) {
    st.marks = [];
    st.fadeFrom = null;
  }
  g.lineCap = "round";
  g.lineJoin = "round";
  st.marks.forEach((m, i) => {
    if (m.born > t) return;
    const frac = Math.min(1, (t - m.born) / DRAW_SECS);
    const col = m.color;
    const seed = i * 1.7;
    let labelAt: P;
    g.strokeStyle = rgba(col, alpha);
    g.lineWidth = 4;
    if (m.kind === "ring") {
      const c = L({ x: m.cx, y: m.cy });
      if (m.target) {
        const pulse = Math.sin(t * 3) * 0.5 + 0.5;
        g.fillStyle = rgba(col, alpha * (0.12 + 0.08 * pulse));
        g.beginPath(); g.arc(c.x, c.y, m.r, 0, Math.PI * 2); g.fill();
        g.save(); g.strokeStyle = rgba(col, alpha * 0.5 * (1 - pulse)); g.lineWidth = 2;
        g.beginPath(); g.arc(c.x, c.y, m.r + 6 + pulse * 6, 0, Math.PI * 2); g.stroke(); g.restore();
      }
      wobbleRing(g, c, m.r, frac, seed, m.dashed);
      labelAt = { x: c.x, y: c.y - m.r - 16 };
    } else if (m.kind === "box") {
      const a = L({ x: m.x, y: m.y });
      g.fillStyle = rgba(col, alpha * 0.16 * frac);
      roundRect(g, a.x - 4, a.y - 4, m.w + 8, m.h + 8, 10); g.fill();
      const pts = [a, { x: a.x + m.w, y: a.y }, { x: a.x + m.w, y: a.y + m.h }, { x: a.x, y: a.y + m.h }, a].map((q) => ({
        x: q.x + Math.sin(q.y * 0.05 + seed) * 1.5,
        y: q.y + Math.cos(q.x * 0.05) * 1.5,
      }));
      g.lineWidth = 3;
      strokePoly(g, partial(pts, frac));
      labelAt = { x: a.x + m.w / 2, y: a.y - 16 };
    } else if (m.kind === "path") {
      let lp = m.pts.map(([x, y]) => L({ x, y }));
      if (m.closed) lp.push(lp[0]);
      if (m.smooth) lp = smooth(lp);
      strokePoly(g, partial(lp, frac));
      if (m.arrow && frac >= 1 && lp.length >= 2) {
        const end = lp[lp.length - 1];
        const prev = lp[Math.max(0, lp.length - 4)];
        const len = dist(end, prev) || 1;
        const d = { x: (end.x - prev.x) / len, y: (end.y - prev.y) / len };
        const n = { x: -d.y, y: d.x };
        strokePoly(g, [{ x: end.x - d.x * 16 + n.x * 9, y: end.y - d.y * 16 + n.y * 9 }, end, { x: end.x - d.x * 16 - n.x * 9, y: end.y - d.y * 16 - n.y * 9 }]);
      }
      labelAt = { x: lp[0].x, y: lp[0].y - 16 };
    } else {
      const a = L({ x: m.x, y: m.y });
      g.fillStyle = rgba(col, alpha);
      g.beginPath(); g.arc(a.x, a.y, 6, 0, Math.PI * 2); g.fill();
      chip(g, { x: a.x + 12, y: a.y }, "left-center", "Copied: press ⌘V to paste here", 13, INK, rgba(CREAM, alpha));
      labelAt = { x: a.x, y: a.y - 22 };
    }
    if (m.label && frac > 0.6) {
      const light = col[0] * 3 + col[1] * 6 + col[2] > 1700;
      chip(g, labelAt, "center-bottom", m.label, 13, light ? INK : "#fff", rgba(col, alpha * 0.95));
    }
  });

  // the companion: flies to a point, rests there, or follows the mouse
  const follow = { x: st.mouse.x + FOLLOW.x, y: st.mouse.y + FOLLOW.y };
  if (st.flight) {
    const [q, done] = flightAt(st.flight, t);
    st.pos = q;
    if (done) st.flight = null;
  } else if (st.parked) st.pos = { ...st.parked.at };
  else {
    const k = Math.min(1, dt * 14);
    st.pos = lerp(st.pos, follow, k);
  }
  if (!st.hideCursor || busy()) {
    drawCompanion(g, L(st.pos), st.color, t);
    if (st.parked && !st.flight && st.parked.label && t - st.parked.since > 0.3) {
      const p = L(st.pos);
      chip(g, { x: p.x + 20, y: p.y + 26 }, "left-top", st.parked.label, 13, "#fff", INK);
    }
  }

  if (st.toast) {
    if (t - st.toast.since > 5) st.toast = null;
    else {
      g.font = "500 13px -apple-system, sans-serif";
      const lines = wrap(g, st.toast.text, 320);
      const w = Math.max(...lines.map((l) => g.measureText(l).width)) + 20;
      const h = lines.length * 18 + 14;
      const p = L(st.pos);
      const x = Math.min(p.x + 22, W - w - 8), y = Math.min(p.y + 44, H - h - 8);
      g.fillStyle = "rgba(20,21,25,0.94)";
      roundRect(g, x, y, w, h, 10); g.fill();
      g.fillStyle = "#fff"; g.textBaseline = "top";
      lines.forEach((l, i) => g.fillText(l, x + 10, y + 8 + i * 18));
    }
  }

  // subtitles: the current line, word by word
  if (st.subtitles && st.subtitle) {
    const words = st.subtitle.text.split(/\s+/);
    const frac = Math.min(1, Math.max(0, (t - st.subtitle.since) / Math.max(0.3, st.subtitle.secs)));
    const shown = Math.max(1, Math.min(words.length, Math.ceil(words.length * frac)));
    g.font = "500 20px -apple-system, sans-serif";
    const lines = wrap(g, words.slice(0, shown).join(" "), Math.min(W * 0.6, 760));
    const w = Math.max(...lines.map((l) => g.measureText(l).width));
    const h = lines.length * 26;
    const x = W / 2 - w / 2, y = H - 110 - h;
    g.fillStyle = "rgba(10,10,12,0.84)";
    roundRect(g, x - 16, y - 10, w + 32, h + 20, 14); g.fill();
    g.fillStyle = "#fff"; g.textBaseline = "top";
    lines.forEach((l, i) => g.fillText(l, x, y + i * 26 + 2));
  }
}

export default function Overlay() {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    document.body.style.background = "transparent";
    let off: (() => void) | undefined;
    listen<any>("overlay", (e) => handle(e.payload)).then((u) => (off = u));
    snapshot().then((s) => {
      if (!s) return;
      st.display = s.overlayDisplay;
      const inks: Record<string, number[]> = { Blue: [51, 128, 255], Green: [51, 204, 102], Red: [255, 77, 77], Yellow: [255, 204, 51] };
      st.color = inks[s.settings.cursor_color] ?? inks.Blue;
      st.hideCursor = s.settings.hide_cursor;
      st.subtitles = s.settings.subtitles;
    });
    let raf = 0;
    let last = now();
    let polling = false;
    const frame = () => {
      raf = requestAnimationFrame(frame);
      const c = canvas.current;
      if (!c) return;
      const dpr = window.devicePixelRatio || 1;
      const W = window.innerWidth, H = window.innerHeight;
      if (c.width !== Math.round(W * dpr) || c.height !== Math.round(H * dpr)) {
        c.width = Math.round(W * dpr);
        c.height = Math.round(H * dpr);
        c.style.width = W + "px";
        c.style.height = H + "px";
      }
      if (!polling) {
        polling = true;
        cursor().then(([x, y]) => { st.mouse = { x, y }; }).finally(() => (polling = false));
      }
      const g = c.getContext("2d")!;
      g.setTransform(dpr, 0, 0, dpr, 0, 0);
      const t = now();
      paint(g, Math.min(0.1, t - last));
      last = t;
    };
    raf = requestAnimationFrame(frame);
    return () => {
      cancelAnimationFrame(raf);
      off?.();
    };
  }, []);
  return <canvas ref={canvas} className="pointer-events-none fixed inset-0" />;
}
