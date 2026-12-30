import { offDays } from "../calendar";
import { DAY, ms } from "../format";
import { clip, FONT, timescale, type Colors } from "../parts/canvas";
import { HEAD, ROW } from "../parts/Grid";
import { isLate, type Row } from "../rows";
import { floor, next, type Zoom } from "../scale";
import { day } from "../format";
import { paint } from "../drawings";
import { barBox, barDate, barOf, barText, intervalOf, lineOf, type TextStyle } from "../styles";
import type { Ui } from "../store";
import type { Doc, LinkType, OutsideTask, Task, Uid } from "../types";

export interface Drag {
  kind: "move" | "resize" | "link" | "part"; row: number; x0: number; x: number; y: number;
  /** For "part": which part of a split task is dragged (the second part is 1). */
  part?: number;
}
export interface Scene {
  doc: Doc; ui: Ui; rows: Row[]; z: Zoom; from: number; left: number; top: number;
  colors: Colors; drag: Drag | null;
  /** Task Path: the bar colour of each task on the path of the selected one. */
  path?: Map<number, string>;
  /** The drawings to show (with the one being dragged as it will be) and the chosen one. */
  drawings?: import("../drawings").Drawing[];
  chosen?: number | null;
  /** Where the tasks are, for the drawings fixed to one. */
  where?: import("../drawings").Where;
}

/** Chart x of a time. While days are narrow, the project's working hours stretch over the whole
 *  day, so a one-day task fills its day; with hours on show, every hour has its own place. */
export function place(t: number, s: Pick<Scene, "from" | "left" | "z" | "doc">): number {
  const x = (time: number) => ((time - s.from) / DAY) * s.z.px - s.left;
  if (s.z.px >= 100) return x(t);
  const [a, b] = hoursOf(s.doc);
  const midnight = Math.floor(t / DAY) * DAY;
  const part = ((t - midnight) / 60_000 - a) / (b - a);
  return x(midnight + Math.max(0, Math.min(1, part)) * DAY);
}
let known: { doc: Doc; hours: [number, number] } | null = null;
function hoursOf(doc: Doc): [number, number] {
  if (known?.doc !== doc) {
    const week = doc.calendars.find((c) => c.uid === doc.properties.calendarUid)?.week ?? [];
    const shifts = week.find((d) => d?.length) ?? [{ start: 480, end: 1020 }];
    known = { doc, hours: [shifts[0].start, shifts[shifts.length - 1].end] };
  }
  return known.hours;
}

/** Where a task's bar starts and ends, in chart pixels. */
export function span(t: Task, s: Pick<Scene, "from" | "left" | "z" | "doc">): [number, number] {
  if (t.calc.milestone) return [place(ms(t.calc.start), s), place(ms(t.calc.finish), s)];
  return [edge(ms(t.calc.start), s, false), edge(ms(t.calc.finish), s, true)];
}

/** Where a bar begins or ends. With "Round bars to whole days" a bar fills every day it touches while days are narrow. */
function edge(t: number, s: Pick<Scene, "from" | "left" | "z" | "doc">, end: boolean): number {
  if (s.doc.properties.styles?.layout?.round === false || s.z.px >= 100) return place(t, s);
  const [a, b] = hoursOf(s.doc);
  const midnight = Math.floor(t / DAY) * DAY;
  const minutes = (t - midnight) / 60_000;
  const whole = end ? (minutes <= a ? midnight : midnight + DAY) : minutes >= b ? midnight + DAY : midnight;
  return ((whole - s.from) / DAY) * s.z.px - s.left;
}

/** Where each part of a task's bar starts and ends: one stretch, or several for a split task. */
export function pieces(t: Task, s: Pick<Scene, "from" | "left" | "z" | "doc">): [number, number][] {
  const parts = t.calc.parts;
  const apart = s.doc.properties.styles?.layout?.splits !== false;
  if (!apart || !parts || parts.length < 2 || t.calc.summary || t.calc.milestone) return [span(t, s)];
  return parts.map((p) => [edge(ms(p.start), s, false), edge(ms(p.finish), s, true)]);
}

export function draw(g: CanvasRenderingContext2D, w: number, h: number, s: Scene) {
  const { doc, ui, rows, z, colors: c } = s;
  const at = (t: number) => ((t - s.from) / DAY) * z.px - s.left;
  const from = s.from + (s.left / z.px) * DAY;
  const to = from + (w / z.px) * DAY;
  g.fillStyle = c.panel;
  g.fillRect(0, 0, w, h);

  const first = Math.max(0, Math.floor(s.top / ROW));
  const last = Math.min(rows.length, Math.ceil((s.top + h - HEAD) / ROW) + 1);
  const y = (row: number) => HEAD + row * ROW - s.top;

  if (z.px >= 4) {
    const off = offDays(doc.calendars, doc.properties.calendarUid);
    g.fillStyle = c.off;
    for (let t = floor(from, "day"); t < to; t += DAY) if (off(t)) g.fillRect(at(t), HEAD, z.px, h);
  }
  const chosen = new Set(ui.sel);
  const styles = doc.properties.styles;
  // A gridline: a hairline where it is solid, a dashed or dotted stroke otherwise.
  const rule = (id: string, x0: number, y0: number, x1: number, y1: number, own?: { color?: string; dash: number[] } | null) => {
    const look = own === undefined ? lineOf(styles, id) : own;
    if (!look) return;
    // A line in the theme's own colour is drawn faintly; one given a colour, as given.
    g.globalAlpha = look.color ? 1 : 0.6;
    if (!look.dash.length) {
      g.fillStyle = look.color ?? c.line;
      return g.fillRect(x0, y0, Math.max(1, x1 - x0), Math.max(1, y1 - y0));
    }
    g.strokeStyle = look.color ?? c.line;
    g.lineWidth = 1;
    g.setLineDash(look.dash);
    g.beginPath();
    g.moveTo(x0 + 0.5, y0 + 0.5);
    g.lineTo(x1 === x0 ? x0 + 0.5 : x1, y1 === y0 ? y0 + 0.5 : y1);
    g.stroke();
    g.setLineDash([]);
  };
  // Minor columns only while they are wide enough to tell apart.
  const minor = floor(from, z.bottom, z.step);
  if (at(next(minor, z.bottom, z.step)) - at(minor) >= 4) {
    for (let t = minor; t < to; t = next(t, z.bottom, z.step)) rule("minorColumns", Math.round(at(t)), HEAD, Math.round(at(t)), h);
  }
  for (let t = floor(from, z.top); t < to; t = next(t, z.top)) rule("majorColumns", Math.round(at(t)), HEAD, Math.round(at(t)), h);
  // At interval: every so many rows the line is drawn its own way.
  const every = intervalOf(styles, "ganttRows");
  for (let r = first; r < last; r++) rule("ganttRows", 0, y(r + 1) - 1, w, y(r + 1) - 1, every && (r + 1) % every.every === 0 ? every.look : undefined);
  g.globalAlpha = 1;
  for (let r = first; r < last; r++) {
    const row = rows[r];
    if (row.kind === "outside") continue;
    if (row.kind === "group" || chosen.has(row.task.uid)) {
      g.globalAlpha = row.kind === "group" ? 1 : 0.55;
      g.fillStyle = row.kind === "group" ? c.raised : c.sel;
      g.fillRect(0, y(r), w, ROW - 1);
      g.globalAlpha = 1;
    }
  }

  const line = (t: number, id: string, usual: string) => {
    const x = Math.round(place(t, s)) + 0.5;
    const look = lineOf(styles, id);
    if (x < 0 || x > w || !look) return;
    g.strokeStyle = look.color ?? usual;
    g.lineWidth = 1.5;
    g.setLineDash(look.dash);
    g.beginPath();
    g.moveTo(x, HEAD);
    g.lineTo(x, h);
    g.stroke();
    g.setLineDash([]);
  };
  const now = new Date();
  line(ms(doc.start), "projectStart", c.soft);
  line(ms(doc.finish), "projectFinish", c.soft);
  line(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate(), now.getHours(), now.getMinutes()), "currentDate", c.today);
  if (doc.properties.statusDate) line(ms(doc.properties.statusDate), "statusDate", c.bad);

  if (ui.links && ui.group === "none" && styles?.layout?.links !== "none") links(g, s, first, last, w, y);
  for (let r = first; r < last; r++) {
    const row = rows[r];
    if (row.kind === "task") bar(g, s, row.task, y(r), w, r, (t) => place(t, s));
    else if (row.kind === "outside") outsideBar(g, s, row.task, y(r));
  }

  if (s.drag?.kind === "link") {
    g.strokeStyle = c.accent;
    g.lineWidth = 2;
    g.beginPath();
    g.moveTo(s.drag.x0, y(s.drag.row) + ROW / 2);
    g.lineTo(s.drag.x, s.drag.y);
    g.stroke();
  }
  if (s.drawings?.length) paint(g, s.drawings, s, c, FONT, s.chosen ?? null);
  timescale(g, c, z, w, from, to, at);
}

function bar(
  g: CanvasRenderingContext2D, s: Scene, t: Task, y: number, w: number, r: number, at: (t: number) => number,
) {
  const { doc, ui, colors: c } = s;
  const segs = pieces(t, s);
  if (s.drag?.row === r) {
    const d = s.drag.x - s.drag.x0;
    const n = segs.length - 1;
    if (s.drag.kind === "move") for (const p of segs) [p[0], p[1]] = [p[0] + d, p[1] + d];
    if (s.drag.kind === "resize") segs[n][1] = Math.max(segs[n][0] + 2, segs[n][1] + d);
    const k = s.drag.part ?? 0;
    if (s.drag.kind === "part" && k > 0 && k <= n) {
      // The part and those after it follow the pointer, not further back than the part before.
      const by = Math.max(d, segs[k - 1][1] - segs[k][0]);
      for (let i = k; i <= n; i++) segs[i] = [segs[i][0] + by, segs[i][1] + by];
    }
  }
  const [a, b] = [segs[0][0], segs[segs.length - 1][1]];
  const mid = y + ROW / 2;
  const base = ui.baseline ? t.baselines.find((x) => x.number === 0) : undefined;
  if (base) {
    const [x0, x1] = [at(ms(base.start)), at(ms(base.finish))];
    g.fillStyle = c.base;
    if (t.calc.milestone) diamond(g, x0, y + ROW - 7, 4);
    else g.fillRect(x0, y + ROW - 7, Math.max(2, x1 - x0), 4);
  }
  const lift = base ? -2 : 0;
  // Slippage: a line from where the task began in the baseline to where it begins now.
  // It runs along the foot of the bar. Summary tasks and milestones have none.
  const then = ui.slippage === null || t.calc.summary || t.calc.milestone ? undefined : t.baselines.find((x) => x.number === ui.slippage);
  if (then && ms(then.start) < ms(t.calc.start)) {
    const x0 = at(ms(then.start));
    g.fillStyle = c.ink;
    g.fillRect(x0, mid + lift + 3, Math.max(0, a - x0), 2);
    g.fillRect(x0, mid + lift - 3, 1, 8);
  }
  let slackEnd = -Infinity;
  if (ui.slack && !t.calc.summary && t.calc.totalSlack > 0 && t.active) {
    const end = (slackEnd = at(ms(t.calc.lateFinish)));
    g.fillStyle = c.soft;
    g.fillRect(b, mid + lift, Math.max(0, end - b), 1);
    g.fillRect(end, mid + lift - 4, 1, 9);
  }

  let end = b;
  let label = doc.names.get(t.uid) ?? "";
  const look = barOf(t, doc, ui.critical);
  // Task Path: a task on the path of the selected one takes the path's colour, whatever its kind, unless inactive.
  const onPath = t.active ? s.path?.get(t.uid) : undefined;
  if (t.calc.summary) {
    g.fillStyle = onPath ?? (ui.critical && t.calc.critical ? c["crit-done"] : look.color ?? c.summary);
    const top = y + 7;
    const width = Math.max(b - a, 3);
    g.fillRect(a, top, width, 5);
    const tip = Math.min(5, width / 2);
    for (const [x, d] of [[a, tip], [a + width, -tip]]) {
      g.beginPath();
      g.moveTo(x, top);
      g.lineTo(x + d, top + 5);
      g.lineTo(x, top + 11);
      g.fill();
    }
    if (t.calc.percentComplete > 0) {
      g.fillStyle = c.panel;
      g.globalAlpha = 0.65;
      g.fillRect(a + 1, top + 2, Math.max(0, (width - 2) * t.calc.percentComplete) / 100, 1);
      g.globalAlpha = 1;
    }
    label = "";
  } else if (t.calc.milestone) {
    g.fillStyle = onPath ?? (ui.critical && t.calc.critical ? c.crit : look.color ?? c.summary);
    if (!t.active) g.globalAlpha = 0.35;
    mark(g, look.shape, a, mid + lift, 6.5);
    g.globalAlpha = 1;
    end = a + 7;
    label = barDate(day(t.calc.finish), doc.properties.styles?.layout?.dateFormat ?? "dm", t.calc.finish);
  } else {
    // A full bar is 13 high unless the layout says otherwise; a baseline under it takes 3 of that.
    const whole = Math.min(doc.properties.styles?.layout?.barHeight ?? 13, ROW - 4);
    const full = base ? Math.max(4, whole - 3) : whole;
    const [height, down] = barBox(look.shape, full);
    const top = y + Math.floor((ROW - whole) / 2) - (base ? 1 : 0) + down;
    const width = Math.max(b - a, 2);
    const critical = ui.critical && t.calc.critical;
    const late = ui.late && isLate(t, doc);
    const manual = t.mode === "manual";
    if (!t.active) {
      g.strokeStyle = c.base;
      g.lineWidth = 1;
      g.strokeRect(a + 0.5, top + 0.5, width - 1, height - 1);
    } else {
      const fill = onPath
        ?? (critical ? look.color ?? c.crit : late ? c.today : t.barColor ?? look.color ?? (manual ? c.manual : c.bar));
      const widths = segs.map(([p, q]) => (segs.length > 1 ? Math.max(q - p, 2) : width));
      g.fillStyle = fill;
      segs.forEach(([p], i) => {
        g.beginPath();
        g.roundRect(p, top, widths[i], height, Math.min(2, widths[i] / 2));
        g.fill();
      });
      // A dotted line joins the parts of a split task over its breaks.
      g.strokeStyle = fill;
      g.lineWidth = 1.5;
      g.setLineDash([2, 3]);
      for (let i = 1; i < segs.length; i++) {
        g.beginPath();
        g.moveTo(segs[i - 1][0] + widths[i - 1], Math.round(top + height / 2) + 0.5);
        g.lineTo(segs[i][0], Math.round(top + height / 2) + 0.5);
        g.stroke();
      }
      g.setLineDash([]);
      if (t.calc.percentComplete > 0) {
        // Progress fills the parts one after another.
        const set = doc.properties.styles?.bars;
        g.fillStyle = (manual ? set?.manualProgress?.color : undefined) ?? set?.progress?.color ?? (critical ? c["crit-done"] : c["bar-done"]);
        let done = (widths.reduce((x, y) => x + y, 0) * t.calc.percentComplete) / 100;
        // On a bar thinner than the progress line, progress stands out above and below it.
        const line = height < 7 ? height + 4 : 4;
        segs.forEach(([p], i) => {
          g.fillRect(p, top + height / 2 - line / 2, Math.min(done, widths[i]), line);
          done = Math.max(0, done - widths[i]);
        });
      }
      if (manual) {
        g.fillStyle = c.summary;
        g.fillRect(a, top - 1, 2, height + 2);
        g.fillRect(a + width - 2, top - 1, 2, height + 2);
      }
    }
  }
  if (t.deadline) {
    const x = at(ms(t.deadline));
    g.strokeStyle = t.calc.deadlineMissed ? c.bad : c.soft;
    g.lineWidth = 1.8;
    g.beginPath();
    g.moveTo(x, y + 5);
    g.lineTo(x, y + 17);
    g.moveTo(x - 4, y + 13);
    g.lineTo(x, y + 18);
    g.lineTo(x + 4, y + 13);
    g.stroke();
  }
  end = Math.max(end, slackEnd);
  const fonts = doc.properties.styles?.text;
  const write = (text: string, x: number, align: CanvasTextAlign, room: number, font: TextStyle | undefined, side = 0) => {
    // A size in points is a third larger in pixels; text beside a bar stays within its row. Text above or below
    // a bar is small, and stands in the part of the row the bar leaves free.
    const most = side ? Math.max(9, Math.floor((ROW - 13) / 2) - 1) : ROW - 4;
    const px = Math.min(font?.size ? Math.round((font.size * 4) / 3) : side ? 9 : 11, most);
    g.font = `${font?.italic ? "italic " : ""}${font?.bold ? "700 " : ""}${px}px ${font?.font ? `"${font.font}", ` : ""}${FONT}`;
    if (text && room > 8) words(g, c, font, clip(g, text, room), x, mid + lift + side * Math.round(ROW / 2 - px / 2 - 1), align);
  };
  if (end < w && end > -400) write(barText(t, doc, look.right, label), end + 7, "left", 260, fonts?.barRight);
  if (a > 0 && a < w + 400) write(barText(t, doc, look.left), a - (t.calc.milestone ? 14 : 7), "right", 260, fonts?.barLeft);
  if (!t.calc.milestone) write(barText(t, doc, look.inside), (a + b) / 2, "center", b - a - 6, fonts?.barInside);
  if (look.top) write(barText(t, doc, look.top), (a + b) / 2, "center", 260, fonts?.barTop, -1);
  if (look.bottom) write(barText(t, doc, look.bottom), (a + b) / 2, "center", 260, fonts?.barBottom, 1);
}

/** Text beside or on a bar. An outline in the background colour keeps it readable where link
 *  lines cross it, or where it lies on the bar. */
function words(
  g: CanvasRenderingContext2D, c: Colors, font: TextStyle | undefined, text: string, x: number, y: number, align: CanvasTextAlign,
) {
  g.textBaseline = "middle";
  g.textAlign = align;
  g.strokeStyle = c.panel;
  g.lineWidth = 4;
  g.lineJoin = "round";
  g.strokeText(text, x, y);
  g.fillStyle = font?.color ?? (align === "center" ? c.ink : c.soft);
  g.fillText(text, x, y);
  if (font?.underline || font?.strike) {
    const width = g.measureText(text).width;
    const from = align === "left" ? x : align === "right" ? x - width : x - width / 2;
    if (font.underline) g.fillRect(from, y + 6, width, 1);
    if (font.strike) g.fillRect(from, y, width, 1);
  }
  g.textAlign = "left";
}

/** A milestone in the shape its bar style names. */
function mark(g: CanvasRenderingContext2D, shape: string | undefined, x: number, y: number, r: number) {
  if (shape === "circle") {
    g.beginPath();
    g.arc(x, y, r - 1, 0, Math.PI * 2);
    g.fill();
  } else if (shape === "square") g.fillRect(x - r + 1.5, y - r + 1.5, 2 * r - 3, 2 * r - 3);
  else if (shape === "triangleDown" || shape === "triangleUp") {
    const up = shape === "triangleUp" ? -1 : 1;
    g.beginPath();
    g.moveTo(x - r, y - up * (r - 1.5));
    g.lineTo(x + r, y - up * (r - 1.5));
    g.lineTo(x, y + up * r);
    g.fill();
  } else if (shape === "star") {
    g.beginPath();
    for (let i = 0; i < 10; i++) {
      const turn = (Math.PI * i) / 5 - Math.PI / 2;
      const far = i % 2 ? r * 0.45 : r + 1;
      g.lineTo(x + Math.cos(turn) * far, y + Math.sin(turn) * far);
    }
    g.fill();
  } else diamond(g, x, y, r);
}

/** The bar of another plan's task under a subproject: plain and pale, as it cannot be changed here. */
function outsideBar(g: CanvasRenderingContext2D, s: Scene, o: OutsideTask, top: number) {
  const [a, b] = [place(ms(o.start), s), place(ms(o.finish), s)];
  const mid = top + ROW / 2;
  g.save();
  g.globalAlpha = 0.55;
  g.fillStyle = o.summary ? s.colors.summary : s.colors.soft;
  if (o.milestone) diamond(g, a, mid, 6);
  else if (o.summary) g.fillRect(a, mid - 3, Math.max(2, b - a), 5);
  else {
    g.fillRect(a, mid - 6, Math.max(2, b - a), 12);
    // What is done of it.
    g.globalAlpha = 0.9;
    if (o.percentComplete > 0) g.fillRect(a, mid - 2, Math.max(2, b - a) * Math.min(1, o.percentComplete / 100), 4);
  }
  g.restore();
}

function diamond(g: CanvasRenderingContext2D, x: number, y: number, r: number) {
  g.beginPath();
  g.moveTo(x, y - r);
  g.lineTo(x + r, y);
  g.lineTo(x, y + r);
  g.lineTo(x - r, y);
  g.fill();
}

function links(
  g: CanvasRenderingContext2D, s: Scene, first: number, last: number, w: number, y: (row: number) => number,
) {
  const row = new Map<Uid, number>();
  s.rows.forEach((r, i) => r.kind === "task" && row.set(r.task.uid, i));
  g.lineWidth = 1;
  for (let i = 0; i < s.rows.length; i++) {
    const r = s.rows[i];
    if (r.kind !== "task") continue;
    for (const d of r.task.predecessors) {
      const j = row.get(d.predecessor);
      const p = s.doc.byUid.get(d.predecessor);
      if (j === undefined || !p || Math.max(i, j) < first || Math.min(i, j) >= last) continue;
      const hot = s.ui.critical && p.calc.critical && r.task.calc.critical;
      g.strokeStyle = g.fillStyle = hot ? s.colors.crit : s.colors.link;
      const [from, to] = [span(p, s), span(r.task, s)];
      if (s.doc.properties.styles?.layout?.links === "straight") straight(g, from, to, d.kind, y(j) + ROW / 2, y(i) + ROW / 2, w);
      else arrow(g, from, to, d.kind, y(j) + ROW / 2, y(i) + ROW / 2, r.task.calc.milestone, w);
    }
  }
}

/** Right-angled arrows that leave and enter bars at the ends the link type means. */
function arrow(
  g: CanvasRenderingContext2D, a: [number, number], b: [number, number], kind: LinkType, y0: number, y1: number,
  milestone: boolean, w: number,
) {
  const out = kind === "FS" || kind === "FF" ? 1 : -1;
  const into = kind === "FS" || kind === "SS" ? 1 : -1;
  const x0 = out > 0 ? a[1] : a[0];
  const x1 = (into > 0 ? b[0] : b[1]) - (milestone ? into * 6 : 0);
  if (Math.max(x0, x1) < -30 || Math.min(x0, x1) > w + 30) return;
  const X0 = Math.round(x0) + 0.5, X1 = Math.round(x1) + 0.5, Y0 = Math.round(y0) + 0.5, Y1 = Math.round(y1) + 0.5;
  const down = Y1 > Y0 ? 1 : -1;
  g.beginPath();
  g.moveTo(X0, Y0);
  if (kind === "FS" && !milestone && X1 >= X0 && X1 - X0 < 9) {
    // The usual case: drop straight onto the start of the next bar.
    const x = X1 + 4;
    const tip = Y1 - down * 7;
    g.lineTo(x, Y0);
    g.lineTo(x, tip);
    g.stroke();
    head(g, x, tip, 0, down);
    return;
  }
  const ex = X0 + out * 6;
  const nx = X1 - into * 8;
  g.lineTo(ex, Y0);
  if (into > 0 ? nx >= ex : nx <= ex) g.lineTo(ex, Y1);
  else {
    const lane = Y1 - down * (ROW / 2);
    g.lineTo(ex, lane);
    g.lineTo(nx, lane);
    g.lineTo(nx, Y1);
  }
  g.lineTo(X1, Y1);
  g.stroke();
  head(g, X1, Y1, into, 0);
}

/** One straight line from the end of a bar the link type means to the end of the other, with a head. */
function straight(
  g: CanvasRenderingContext2D, a: [number, number], b: [number, number], kind: LinkType, y0: number, y1: number, w: number,
) {
  const x0 = kind === "FS" || kind === "FF" ? a[1] : a[0];
  const x1 = kind === "FS" || kind === "SS" ? b[0] : b[1];
  if (Math.max(x0, x1) < -30 || Math.min(x0, x1) > w + 30) return;
  g.beginPath();
  g.moveTo(x0, y0);
  g.lineTo(x1, y1);
  g.stroke();
  const turn = Math.atan2(y1 - y0, x1 - x0);
  g.beginPath();
  g.moveTo(x1, y1);
  g.lineTo(x1 - 6 * Math.cos(turn - 0.45), y1 - 6 * Math.sin(turn - 0.45));
  g.lineTo(x1 - 6 * Math.cos(turn + 0.45), y1 - 6 * Math.sin(turn + 0.45));
  g.fill();
}

function head(g: CanvasRenderingContext2D, x: number, y: number, dx: number, dy: number) {
  g.beginPath();
  g.moveTo(x, y);
  g.lineTo(x - dx * 5 - dy * 3.5, y - dy * 5 - dx * 3.5);
  g.lineTo(x - dx * 5 + dy * 3.5, y - dy * 5 + dx * 3.5);
  g.fill();
}
