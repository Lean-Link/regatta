import { DAY, iso, ms } from "./format";
import { HEAD, ROW } from "./parts/Grid";

/** A shape or text box laid over the Gantt chart, fixed to the timescale (see core-model `drawing.rs`). */
export interface Drawing {
  kind: "arrow" | "arc" | "oval" | "polygon" | "line" | "rectangle" | "text";
  start: string; finish: string;
  /** Pixels from the top of the first row, and how far down it reaches (a line may go up). */
  top: number; height: number;
  text?: string; color?: string; fill?: string;
  /** An arrow that points to its start. */
  back?: boolean;
  /** How thick the line is, in pixels (1 to 6); none is the usual thin line. */
  width?: number;
  /** The corners of a polygon, each in thousandths of the drawing's width and height. */
  points?: [number, number][];
  /** Fixed to a task: its uid, where the bar's start (or end, with atEnd) was when the drawing was fixed, so the
   *  drawing moves as the bar does; `top` then counts from the top of the task's row. */
  task?: number; anchor?: string; atEnd?: boolean;
}
/** The line thicknesses on offer, in pixels. */
export const WIDTHS = [1, 2, 3, 4, 5, 6];
/** What the Drawing menu offers, in its order. */
export const DRAWING_KINDS: [Drawing["kind"], string][] = [
  ["arrow", "Arrow"], ["arc", "Arc"], ["oval", "Oval"], ["polygon", "Polygon"], ["rectangle", "Rectangle"], ["line", "Line"], ["text", "Text Box"],
];
/** The ways the Drawing menu changes which drawing lies over which; the last of the list is on top. */
export const ORDERS: [string, string][] = [["front", "Bring to Front"], ["back", "Send to Back"], ["forward", "Bring Forward"], ["backward", "Send Backward"]];
/** The list with one drawing put elsewhere in the pile, and where that drawing now is. */
export function ordered(list: Drawing[], index: number, how: string): { list: Drawing[]; index: number } {
  const to = how === "front" ? list.length - 1 : how === "back" ? 0 : Math.max(0, Math.min(list.length - 1, index + (how === "forward" ? 1 : -1)));
  const next = list.filter((_, i) => i !== index);
  next.splice(to, 0, list[index]);
  return { list: next, index: to };
}
/** Cycle Fill Color: the next fill of the few, and after the last one none again. */
export function cycled(d: Drawing, palette: string[]): Drawing {
  const at = d.fill ? palette.indexOf(d.fill) : -1;
  const { fill: _fill, ...open } = d;
  return at + 1 < palette.length ? { ...d, fill: palette[at + 1] } : open;
}
/** Whether it runs from one corner to the opposite one and has nothing to fill: a line, an arrow or an arc. */
export const isLine = (d: Pick<Drawing, "kind">) => d.kind === "line" || d.kind === "arrow" || d.kind === "arc";

/** Where a task's bar is: the moment of its start or end, and how far its row is below the first row, in pixels. */
export interface Spot { t: number; y: number }
export type Where = (uid: number, atEnd: boolean) => Spot | null;
/** Where the chart is: its first day, how far it is scrolled, and how wide a day is; and where the tasks are, for
 *  the drawings that are fixed to one. */
export interface Frame { from: number; left: number; top: number; z: { px: number }; where?: Where }
/** Finds the tasks among the rows that are shown. */
export function whereIn(rows: readonly import("./rows").Row[]): Where {
  const at = new Map<number, { start: string; finish: string; y: number }>();
  rows.forEach((r, i) => r.kind === "task" && at.set(r.task.uid, { start: r.task.calc.start, finish: r.task.calc.finish, y: i * ROW }));
  return (uid, atEnd) => {
    const t = at.get(uid);
    return t ? { t: ms(atEnd ? t.finish : t.start), y: t.y } : null;
  };
}
/** Fixes a drawing to a task, leaving it where it lies now. */
export function fixedTo(d: Drawing, uid: number, atEnd: boolean, spot: Spot): Drawing {
  return { ...d, task: uid, anchor: iso(spot.t), top: Math.round(d.top - spot.y), ...(atEnd ? { atEnd: true } : { atEnd: undefined }) };
}
/** Lets a drawing go from its task, leaving it where it lies now (or where it last lay, when the task is not shown). */
export function freed(d: Drawing, spot: Spot | null): Drawing {
  const { task: _task, anchor, atEnd: _atEnd, ...rest } = d;
  const shift = spot && anchor ? spot.t - ms(anchor) : 0;
  return { ...rest, start: iso(ms(d.start) + shift), finish: iso(ms(d.finish) + shift), top: Math.max(0, Math.round(d.top + (spot?.y ?? 0))) };
}
const x = (t: number, f: Frame) => ((t - f.from) / DAY) * f.z.px - f.left;
/** The moment under a chart x, to the minute. */
export const timeAt = (px: number, f: Frame) => Math.round((f.from + ((px + f.left) / f.z.px) * DAY) / 60_000) * 60_000;

/** A drawing's two corners on the canvas: where it starts and where it ends. None while the task it is fixed to
 *  is not among the rows. */
export function corners(d: Drawing, f: Frame): [number, number, number, number] | null {
  let [shift, down] = [0, 0];
  if (d.task !== undefined) {
    const spot = f.where?.(d.task, !!d.atEnd);
    if (!spot || !d.anchor) return null;
    [shift, down] = [spot.t - ms(d.anchor), spot.y];
  }
  const y = HEAD + down + d.top - f.top;
  return [x(ms(d.start) + shift, f), y, x(ms(d.finish) + shift, f), y + d.height];
}

/** The polygon through the given points of the canvas. */
export function polygonOf(points: [number, number][], f: Frame): Drawing {
  const xs = points.map((p) => p[0]);
  const ys = points.map((p) => p[1]);
  const [x1, y1] = [Math.min(...xs), Math.min(...ys)];
  const [w, h] = [Math.max(8, Math.max(...xs) - x1), Math.max(8, Math.max(...ys) - y1)];
  return {
    kind: "polygon", start: iso(timeAt(x1, f)), finish: iso(timeAt(x1 + w, f)), top: Math.max(0, Math.round(y1 - HEAD + f.top)), height: Math.round(h),
    points: points.map(([px, py]) => [Math.round(((px - x1) / w) * 1000), Math.round(((py - y1) / h) * 1000)]),
  };
}
/** The points of a curve from one corner to the opposite one: a quarter of an oval. */
function arc(x1: number, y1: number, x2: number, y2: number): [number, number, number, number] {
  const k = 0.5523;
  return [x1 + k * (x2 - x1), y1, x2, y2 - k * (y2 - y1)];
}

/** The drawing made by dragging from one point of the canvas to another; a mere click gives a usual size. */
export function sketched(kind: Drawing["kind"], a: [number, number], b: [number, number], f: Frame): Drawing {
  if (Math.abs(b[0] - a[0]) < 4 && Math.abs(b[1] - a[1]) < 4) b = [a[0] + 120, a[1] + (isLine({ kind }) ? 0 : 40)];
  const line = isLine({ kind });
  const back = b[0] < a[0];
  const [p, q] = back ? [b, a] : [a, b];
  const y = line ? p[1] : Math.min(p[1], q[1]);
  const top = Math.max(0, Math.round(y - HEAD + f.top));
  return {
    kind, start: iso(timeAt(p[0], f)), finish: iso(timeAt(q[0], f)), top,
    height: line ? Math.round(q[1] - p[1]) : Math.max(8, Math.round(Math.abs(q[1] - p[1]))),
    ...(kind === "arrow" && back ? { back: true } : {}),
  };
}

/** The drawing moved by a drag, or with its end corner dragged to another place. */
export function dragged(d: Drawing, how: "move" | "size", dx: number, dy: number, f: Frame): Drawing {
  const shift = Math.round(((dx / f.z.px) * DAY) / 60_000) * 60_000;
  // Fixed to a task, it may lie above the task's row.
  if (how === "move") return { ...d, start: iso(ms(d.start) + shift), finish: iso(ms(d.finish) + shift), top: Math.max(d.task === undefined ? 0 : -10_000, Math.round(d.top + dy)) };
  const finish = Math.max(ms(d.start) + (isLine(d) ? 0 : 3_600_000), ms(d.finish) + shift);
  return { ...d, finish: iso(finish), height: isLine(d) ? Math.round(d.height + dy) : Math.max(8, Math.round(d.height + dy)) };
}

/** Which drawing is under a point, the one on top first; and whether the point is on its end corner. */
export function drawingAt(list: Drawing[], px: number, py: number, f: Frame): { index: number; corner: boolean } | null {
  for (let i = list.length - 1; i >= 0; i--) {
    const d = list[i];
    const at = corners(d, f);
    if (!at) continue;
    const [x1, y1, x2, y2] = at;
    if (Math.abs(px - x2) <= 6 && Math.abs(py - y2) <= 6) return { index: i, corner: true };
    if (d.kind === "arc") {
      // Near the curve: tried at steps along it.
      const [c1x, c1y, c2x, c2y] = arc(x1, y1, x2, y2);
      for (let s = 0; s <= 24; s++) {
        const [t, u] = [s / 24, 1 - s / 24];
        const cx = u * u * u * x1 + 3 * u * u * t * c1x + 3 * u * t * t * c2x + t * t * t * x2;
        const cy = u * u * u * y1 + 3 * u * u * t * c1y + 3 * u * t * t * c2y + t * t * t * y2;
        if (Math.hypot(px - cx, py - cy) <= 6) return { index: i, corner: false };
      }
      continue;
    }
    if (isLine(d)) {
      const len = Math.hypot(x2 - x1, y2 - y1) || 1;
      const along = Math.max(0, Math.min(1, ((px - x1) * (x2 - x1) + (py - y1) * (y2 - y1)) / (len * len)));
      if (Math.hypot(px - (x1 + along * (x2 - x1)), py - (y1 + along * (y2 - y1))) <= 5) return { index: i, corner: false };
      continue;
    }
    const inside = px >= x1 - 3 && px <= x2 + 3 && py >= y1 - 3 && py <= y2 + 3;
    // An open shape is held by its edge, so the bars inside it can still be reached.
    const deep = px > x1 + 5 && px < x2 - 5 && py > y1 + 5 && py < y2 - 5;
    if (inside && (d.fill || d.kind === "text" || !deep)) return { index: i, corner: false };
  }
  return null;
}

/** Draws the plan's drawings over the bars; the chosen one gets its outline and corner marks. */
export function paint(
  g: CanvasRenderingContext2D, list: Drawing[], f: Frame, c: { ink: string; accent: string; panel: string }, font: string, chosen: number | null,
) {
  list.forEach((d, i) => {
    const at = corners(d, f);
    if (!at) return;
    const [x1, y1, x2, y2] = at;
    g.save();
    g.strokeStyle = d.color ?? c.ink;
    g.lineWidth = d.width ?? 1.5;
    if (isLine(d)) {
      g.beginPath();
      g.moveTo(x1, y1);
      if (d.kind === "arc") g.bezierCurveTo(...arc(x1, y1, x2, y2), x2, y2);
      else g.lineTo(x2, y2);
      g.stroke();
      if (d.kind === "arrow") {
        const [hx, hy, tx, ty] = d.back ? [x1, y1, x2, y2] : [x2, y2, x1, y1];
        const len = Math.hypot(hx - tx, hy - ty) || 1;
        const [ux, uy] = [(hx - tx) / len, (hy - ty) / len];
        g.fillStyle = d.color ?? c.ink;
        g.beginPath();
        g.moveTo(hx, hy);
        g.lineTo(hx - ux * 9 - uy * 4.5, hy - uy * 9 + ux * 4.5);
        g.lineTo(hx - ux * 9 + uy * 4.5, hy - uy * 9 - ux * 4.5);
        g.fill();
      }
    } else {
      g.beginPath();
      if (d.kind === "oval") g.ellipse((x1 + x2) / 2, (y1 + y2) / 2, Math.abs(x2 - x1) / 2, Math.abs(y2 - y1) / 2, 0, 0, Math.PI * 2);
      else if (d.kind === "polygon" && d.points?.length) {
        d.points.forEach(([px, py], n) => {
          const [cx, cy] = [x1 + (px / 1000) * (x2 - x1), y1 + (py / 1000) * (y2 - y1)];
          if (n) g.lineTo(cx, cy);
          else g.moveTo(cx, cy);
        });
        g.closePath();
      } else g.rect(x1, y1, x2 - x1, y2 - y1);
      if (d.fill) {
        g.fillStyle = d.fill;
        g.fill();
      }
      g.stroke();
      if (d.kind === "text" && d.text) {
        g.beginPath();
        g.rect(x1, y1, x2 - x1, y2 - y1);
        g.clip();
        g.fillStyle = d.fill ? "#1b1f24" : c.ink;
        g.font = `12px ${font}`;
        g.textBaseline = "top";
        let y = y1 + 4;
        for (const line of wrapped(g, d.text, x2 - x1 - 10)) {
          g.fillText(line, x1 + 5, y);
          y += 15;
        }
      }
    }
    g.restore();
    if (i === chosen) {
      g.save();
      g.strokeStyle = c.accent;
      g.setLineDash([4, 3]);
      g.strokeRect(Math.min(x1, x2) - 3, Math.min(y1, y2) - 3, Math.abs(x2 - x1) + 6, Math.abs(y2 - y1) + 6);
      g.setLineDash([]);
      g.fillStyle = c.accent;
      g.fillRect(x2 - 3, y2 - 3, 6, 6);
      g.restore();
    }
  });
}

/** A text broken into the lines that fit a width; a line break in it is kept. */
function wrapped(g: CanvasRenderingContext2D, text: string, width: number): string[] {
  const out: string[] = [];
  for (const part of text.split("\n")) {
    let line = "";
    for (const word of part.split(" ")) {
      const next = line ? `${line} ${word}` : word;
      if (line && g.measureText(next).width > width) {
        out.push(line);
        line = word;
      } else line = next;
    }
    out.push(line);
  }
  return out;
}
