import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { floor, next, tickLabel, type Zoom } from "../scale";
import { useUi } from "../store";
import { HEAD } from "./Grid";

const NAMES = ["panel", "raised", "ink", "soft", "line", "accent", "sel", "mark", "bar", "bar-done", "manual",
  "crit", "crit-done", "summary", "base", "off", "link", "today", "bad", "s1", "s2", "s3"] as const;
export type Colors = Record<(typeof NAMES)[number], string>;

/** The theme's colours, for drawing. */
export function useColors(): Colors {
  const { theme } = useUi();
  const [colors, set] = useState<Colors>(read);
  useLayoutEffect(() => set(read()), [theme]);
  return colors;
}
function read(): Colors {
  const css = getComputedStyle(document.documentElement);
  return Object.fromEntries(NAMES.map((n) => [n, css.getPropertyValue(`--${n}`).trim()])) as Colors;
}

export const FONT = '"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif';

/** A canvas that fills its box and redraws, at the screen's real resolution, after each render. */
export function useCanvas(draw: (g: CanvasRenderingContext2D, w: number, h: number) => void) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [size, setSize] = useState({ w: 0, h: 0 });
  useEffect(() => {
    const box = ref.current!.parentElement!;
    const seen = new ResizeObserver(() => setSize({ w: box.clientWidth, h: box.clientHeight }));
    seen.observe(box);
    return () => seen.disconnect();
  }, []);
  useLayoutEffect(() => {
    const c = ref.current!;
    const k = window.devicePixelRatio || 1;
    const [w, h] = [Math.round(size.w * k), Math.round(size.h * k)];
    if (c.width !== w) c.width = w;
    if (c.height !== h) c.height = h;
    c.style.width = `${size.w}px`;
    c.style.height = `${size.h}px`;
    const g = c.getContext("2d")!;
    g.setTransform(k, 0, 0, k, 0, 0);
    g.clearRect(0, 0, size.w, size.h);
    draw(g, size.w, size.h);
  });
  return { ref, ...size };
}

export function clip(g: CanvasRenderingContext2D, text: string, room: number): string {
  if (g.measureText(text).width <= room) return text;
  let [lo, hi] = [0, text.length];
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (g.measureText(`${text.slice(0, mid)}…`).width <= room) lo = mid;
    else hi = mid - 1;
  }
  return lo ? `${text.slice(0, lo)}…` : "";
}

/** The two-row time heading. `at` turns a time into x. */
export function timescale(
  g: CanvasRenderingContext2D, c: Colors, z: Zoom, w: number, from: number, to: number, at: (t: number) => number,
) {
  g.fillStyle = c.raised;
  g.fillRect(0, 0, w, HEAD);
  g.font = `11px ${FONT}`;
  g.textBaseline = "middle";
  g.textAlign = "left";
  const half = HEAD / 2;
  for (const [unit, y, step] of [[z.top, 0, 1], [z.bottom, half, z.step]] as const) {
    for (let t = floor(from, unit, step); t < to; t = next(t, unit, step)) {
      const x = at(t);
      const px = at(next(t, unit, step)) - x;
      g.fillStyle = c.line;
      g.fillRect(Math.round(x), y, 1, half);
      const text = tickLabel(t, unit, px);
      const width = g.measureText(text).width;
      if (width + 3 > px) continue;
      g.fillStyle = y ? c.soft : c.ink;
      // The top label stays readable while its period scrolls out on the left.
      const tx = y ? x + (px - width) / 2 : Math.min(Math.max(x, 0) + 5, x + px - width - 4);
      g.fillText(text, tx, y + half / 2 + 1);
    }
  }
  g.fillStyle = c.line;
  g.fillRect(0, half, w, 1);
  g.fillRect(0, HEAD - 1, w, 1);
}
