import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { gantt, level, levelOptions } from "../actions";
import { offDays } from "../calendar";
import { DAY, day, iso, isoDay, ms } from "../format";
import { clip, FONT, timescale, useCanvas, useColors } from "../parts/canvas";
import { HEAD } from "../parts/Grid";
import { floor, next, ZOOMS } from "../scale";
import { ask, run, setUi, useDoc, useUi } from "../store";
import type { Task, Uid } from "../types";
import { pieces, place } from "./chart";
import { Tip, useRange } from "./GanttChart";

/** With `start` and `finish` when the person works on the task at another time than the task runs. */
interface Item { task: Uid; lane: number; start?: string; finish?: string }
/** Work a person has in another plan that shares the same resource pool. */
interface Outside { project: string; task: string; start: string; finish: string; units: number; lane: number }
interface Team {
  rows: { resource: Uid; lanes: number; items: Item[]; over: [string, string][]; outside?: Outside[] }[];
  unassigned: { lanes: number; items: Item[] };
}
/** A task as drawn in somebody's row; `from` is null in the pane of unassigned tasks. */
interface Box { task: Task; from: Uid | null; x: number; y: number; w: number; h: number }
interface Drag { box: Box; x0: number; y0: number; x: number; y: number }

const LANE = 24, GAP = 6, NAMES = 190, BAR = 14;

/** The pane of unassigned tasks: room for two lines at least, and never more than 40% of the view. */
function lowHeight(h: number, lanes: number): number {
  const least = 2 * LANE + GAP + 2;
  return Math.min(Math.max(least, lanes * LANE + GAP + 2), Math.max(least, Math.round((h - HEAD) * 0.4)));
}

/** Where a dragged task starts: by the day while days are narrow, by the quarter hour otherwise. */
function dropped(start: number, dx: number, px: number): number {
  const shift = (dx / px) * DAY;
  const quarter = 15 * 60_000;
  return px >= 100 ? Math.round((start + shift) / quarter) * quarter : start + Math.round(shift / DAY) * DAY;
}

export function TeamPlanner() {
  const doc = useDoc();
  const ui = useUi();
  const c = useColors();
  const z = ZOOMS[ui.zoom];
  const range = useRange();
  const [team, setTeam] = useState<Team | null>(null);
  const [left, setLeft] = useState(0);
  const [top, setTop] = useState(0);
  const [low, setLow] = useState(0);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [tip, setTip] = useState<{ x: number; y: number; task: Task } | null>(null);
  const [grab, setGrab] = useState(false);
  /** Whose copy of the selected task was chosen: a task with two people is in two rows. */
  const [picked, setPicked] = useState<Uid | null>(null);
  const across = useRef<HTMLDivElement>(null);
  const topBar = useRef<HTMLDivElement>(null);
  const lowBar = useRef<HTMLDivElement>(null);
  const boxes = useRef<Box[]>([]);

  useEffect(() => {
    let live = true;
    void ask<Team>("team").then((t) => live && t && setTeam(t));
    return () => void (live = false);
  }, [doc.version]);
  useEffect(() => setTip(null), [doc.version, top, low, left]);

  const people = doc.resources.filter((r) => r.kind === "work");
  const rows = useMemo(() => (team?.rows ?? []).filter((r) => doc.resourceByUid.has(r.resource)), [team, doc]);
  const free = team?.unassigned ?? { lanes: 0, items: [] };
  const heights = rows.map((r) => Math.max(1, r.lanes) * LANE + GAP);
  const offs: number[] = [];
  let all = 0;
  for (const x of heights) {
    offs.push(all);
    all += x;
  }
  const off = useMemo(() => {
    const known = new Map<Uid, (t: number) => boolean>();
    return (uid: Uid) => {
      if (!known.has(uid)) known.set(uid, offDays(doc.calendars, uid));
      return known.get(uid)!;
    };
  }, [doc.calendars]);

  // Room around the project so tasks can be dragged out of its present range.
  const pad = Math.max(7, Math.ceil(300 / z.px));
  const from = range.from - pad * DAY;
  const total = ((range.to - from) / DAY + pad * 2) * z.px;
  const scene = { doc, z, from, left };
  const chosen = new Set(ui.sel);

  const paint = (g: CanvasRenderingContext2D, w: number, h: number) => {
    const lowH = lowHeight(h, free.lanes);
    const topH = h - HEAD - lowH;
    const at = (t: number) => ((t - from) / DAY) * z.px - left;
    const first = from + (left / z.px) * DAY;
    const last = first + (w / z.px) * DAY;
    boxes.current = [];
    g.fillStyle = c.panel;
    g.fillRect(0, 0, w, h);
    const shade = (uid: Uid, y: number, height: number) => {
      if (z.px < 4) return;
      const rests = off(uid);
      g.fillStyle = c.off;
      for (let t = floor(first, "day"); t < last; t += DAY) if (rests(t)) g.fillRect(at(t), y, z.px, height);
    };
    const grid = (y: number, height: number) => {
      g.fillStyle = c.line;
      g.globalAlpha = 0.6;
      for (let t = floor(first, z.top); t < last; t = next(t, z.top)) g.fillRect(Math.round(at(t)), y, 1, height);
      g.globalAlpha = 1;
    };
    const lit = (y: number, height: number) => {
      g.globalAlpha = 0.5;
      g.fillStyle = c.sel;
      g.fillRect(0, y, w, height);
      g.globalAlpha = 1;
    };
    const item = (t: Task, who: Uid | null, y: number, over: [number, number][], turn?: Item) => {
      // A person leveling made wait is drawn where they work, not for the whole of the task.
      const own = turn?.start && turn.finish
        ? { ...t, calc: { ...t.calc, start: turn.start, finish: turn.finish, parts: [] } }
        : t;
      const segs = pieces(own, scene);
      const [a, b] = [segs[0][0], segs[segs.length - 1][1]];
      const [boxTop, height] = [y + 2, LANE - 4];
      const moving = drag?.box.task.uid === t.uid && drag.box.from === who;
      const marked = chosen.has(t.uid) && (ui.sel.length > 1 || holder === who);
      const fill = t.barColor ?? (t.mode === "manual" ? c.manual : c.bar);
      if (moving) g.globalAlpha = 0.35;
      if (t.calc.milestone) {
        g.fillStyle = marked ? c.accent : c.summary;
        g.beginPath();
        g.moveTo(a, boxTop + 1);
        g.lineTo(a + 8, boxTop + height / 2);
        g.lineTo(a, boxTop + height - 1);
        g.lineTo(a - 8, boxTop + height / 2);
        g.fill();
        g.globalAlpha = 1;
        boxes.current.push({ task: t, from: who, x: a - 8, y: boxTop, w: 16, h: height });
        return;
      }
      const widths = segs.map(([p, q]) => Math.max(q - p, 3));
      const dim = moving ? 0.35 : 1;
      segs.forEach(([p], i) => {
        g.globalAlpha = 0.28 * dim;
        g.fillStyle = fill;
        g.beginPath();
        g.roundRect(p, boxTop, widths[i], height, Math.min(3, widths[i] / 2));
        g.fill();
        g.globalAlpha = dim;
        g.fillRect(p, boxTop, Math.min(3, widths[i]), height);
        g.strokeStyle = marked ? c.accent : fill;
        g.lineWidth = marked ? 2 : 1;
        const inset = marked ? 1 : 0.5;
        g.strokeRect(p + inset, boxTop + inset, widths[i] - 2 * inset, height - 2 * inset);
      });
      // A dotted line joins the parts of a split task over its breaks.
      g.strokeStyle = fill;
      g.lineWidth = 1.5;
      g.setLineDash([2, 3]);
      for (let i = 1; i < segs.length; i++) {
        g.beginPath();
        g.moveTo(segs[i - 1][0] + widths[i - 1], Math.round(boxTop + height / 2) + 0.5);
        g.lineTo(segs[i][0], Math.round(boxTop + height / 2) + 0.5);
        g.stroke();
      }
      g.setLineDash([]);
      if (t.calc.percentComplete > 0) {
        // Progress fills the parts one after another, along their lower edge.
        g.fillStyle = c["bar-done"];
        let done = (widths.reduce((x, y) => x + y, 0) * t.calc.percentComplete) / 100;
        segs.forEach(([p], i) => {
          g.fillRect(p, boxTop + height - 4, Math.min(done, widths[i]), 4);
          done = Math.max(0, done - widths[i]);
        });
      }
      // Red edges mark the time in which the person has more to do than they can.
      g.fillStyle = c.bad;
      for (const [o0, o1] of over) {
        segs.forEach(([p], i) => {
          const [x0, x1] = [Math.max(p, o0), Math.min(p + widths[i], o1)];
          if (x1 <= x0) return;
          g.fillRect(x0, boxTop, x1 - x0, 2);
          g.fillRect(x0, boxTop + height - 2, x1 - x0, 2);
        });
      }
      const k = segs.findIndex(([p], i) => p + widths[i] > 0 && widths[i] > 30);
      if (k >= 0) {
        const x = Math.max(segs[k][0], 0) + 7;
        g.font = `11px ${FONT}`;
        g.textBaseline = "middle";
        g.textAlign = "left";
        g.fillStyle = c.ink;
        g.fillText(clip(g, t.name, segs[k][0] + widths[k] - x - 4), x, boxTop + height / 2 - (t.calc.percentComplete > 0 ? 1 : 0));
      }
      g.globalAlpha = 1;
      boxes.current.push({ task: t, from: who, x: a, y: boxTop, w: Math.max(b - a, 3), h: height });
    };
    const within = (y: number, height: number, body: () => void) => {
      g.save();
      g.beginPath();
      g.rect(0, y, w, height);
      g.clip();
      body();
      g.restore();
    };

    within(HEAD, topH, () => {
      rows.forEach((r, i) => {
        const y = HEAD + offs[i] - top;
        if (y > HEAD + topH || y + heights[i] < HEAD) return;
        const person = doc.resourceByUid.get(r.resource);
        shade(person?.calendarUid ?? doc.properties.calendarUid, y, heights[i]);
        if (drag && target === r.resource) lit(y, heights[i] - 1);
      });
      grid(HEAD, topH);
      rows.forEach((r, i) => {
        const y = HEAD + offs[i] - top;
        if (y > HEAD + topH || y + heights[i] < HEAD) return;
        g.fillStyle = c.line;
        g.fillRect(0, y + heights[i] - 1, w, 1);
        // Stretches a few pixels apart (the lunch break, while days are narrow) read as one.
        const over: [number, number][] = [];
        for (const [s, f] of r.over) {
          const [x0, x1] = [place(ms(s), scene), place(ms(f), scene)];
          const before = over[over.length - 1];
          if (before && x0 - before[1] <= 3) before[1] = Math.max(before[1], x1);
          else over.push([x0, x1]);
        }
        for (const it of r.items) {
          const t = doc.byUid.get(it.task);
          if (t) item(t, r.resource, y + GAP / 2 + it.lane * LANE, over, it);
        }
        // Work in other plans: grey, with a broken edge, and not to be taken hold of.
        for (const o of r.outside ?? []) {
          const [x0, x1] = [place(ms(o.start), scene), place(ms(o.finish), scene)];
          if (x1 < 0 || x0 > w) continue;
          const [boxTop, height, width] = [y + GAP / 2 + o.lane * LANE + 2, LANE - 4, Math.max(3, x1 - x0)];
          g.globalAlpha = 0.16;
          g.fillStyle = c.soft;
          g.fillRect(x0, boxTop, width, height);
          g.globalAlpha = 1;
          g.strokeStyle = c.soft;
          g.setLineDash([4, 3]);
          g.strokeRect(x0 + 0.5, boxTop + 0.5, width - 1, height - 1);
          g.setLineDash([]);
          const x = Math.max(x0, 0) + 7;
          if (x0 + width - x > 24) {
            g.font = `11px ${FONT}`;
            g.textBaseline = "middle";
            g.fillStyle = c.soft;
            g.fillText(clip(g, `${o.project}: ${o.task}`, x0 + width - x - 4), x, boxTop + height / 2);
          }
        }
      });
    });
    const lowTop = HEAD + topH;
    within(lowTop, lowH, () => {
      g.fillStyle = c.raised;
      g.fillRect(0, lowTop, w, lowH);
      if (drag && target === null) lit(lowTop, lowH);
      grid(lowTop, lowH);
      for (const it of free.items) {
        const t = doc.byUid.get(it.task);
        if (t) item(t, null, lowTop + 2 + GAP / 2 + it.lane * LANE - low, []);
      }
    });
    g.fillStyle = c.line;
    g.fillRect(0, lowTop, w, 2);

    const line = (t: number, color: string, dash: number[]) => {
      const x = Math.round(place(t, scene)) + 0.5;
      if (x < 0 || x > w) return;
      g.strokeStyle = color;
      g.lineWidth = 1.5;
      g.setLineDash(dash);
      g.beginPath();
      g.moveTo(x, HEAD);
      g.lineTo(x, h);
      g.stroke();
      g.setLineDash([]);
    };
    const now = new Date();
    line(Date.UTC(now.getFullYear(), now.getMonth(), now.getDate(), now.getHours(), now.getMinutes()), c.today, [5, 4]);
    if (doc.properties.statusDate) line(ms(doc.properties.statusDate), c.bad, []);

    if (drag) {
      const b = drag.box;
      const [x, y] = [b.x + drag.x - drag.x0, b.y + drag.y - drag.y0];
      g.globalAlpha = 0.9;
      g.fillStyle = c.sel;
      g.fillRect(x, y, b.w, b.h);
      g.globalAlpha = 1;
      g.strokeStyle = c.accent;
      g.lineWidth = 2;
      g.strokeRect(x + 1, y + 1, b.w - 2, b.h - 2);
      if (b.w > 30) {
        g.font = `11px ${FONT}`;
        g.textBaseline = "middle";
        g.textAlign = "left";
        g.fillStyle = c.ink;
        g.fillText(clip(g, b.task.name, b.w - 11), x + 7, y + b.h / 2);
      }
    }
    timescale(g, c, z, w, first, last, at);
  };
  const { ref, w, h } = useCanvas(paint);
  const lowH = lowHeight(h, free.lanes);
  const topH = Math.max(0, h - HEAD - lowH);

  /** Whose row a height on the chart is in: null for the unassigned tasks, undefined for nobody's. */
  const rowAt = (y: number): Uid | null | undefined => {
    if (y < HEAD) return undefined;
    if (y >= HEAD + topH) return null;
    const v = y - HEAD + top;
    const i = offs.findIndex((o, k) => v >= o && v < o + heights[k]);
    return i < 0 ? undefined : rows[i].resource;
  };
  const aim = (d: Drag): Uid | null => {
    const row = rowAt(d.y);
    return row === undefined ? d.box.from : row;
  };
  const target = drag ? aim(drag) : undefined;
  /** The start a drag gives the task; a move to another row needs a clear sideways pull as well. */
  const landing = (d: Drag): number => {
    const start = ms(d.box.task.calc.start);
    if (aim(d) !== d.box.from && Math.abs(d.x - d.x0) < 12) return start;
    return dropped(start, d.x - d.x0, z.px);
  };

  // Zooming keeps the middle of the chart in place.
  const kept = useRef({ zoom: ui.zoom, from, left });
  useLayoutEffect(() => {
    const was = kept.current;
    if (was.zoom !== ui.zoom || was.from !== from) {
      const keep = was.zoom === ui.zoom ? 0 : w / 2;
      const t = was.from + ((was.left + keep) / ZOOMS[was.zoom].px) * DAY;
      across.current!.scrollLeft = ((t - from) / DAY) * z.px - keep;
      setLeft(across.current!.scrollLeft);
    }
    kept.current = { zoom: ui.zoom, from, left: across.current!.scrollLeft };
  }, [ui.zoom, from]);
  useEffect(() => {
    kept.current.left = left;
  }, [left]);
  const scrollTo = (t: number) => {
    across.current!.scrollLeft = ((t - from) / DAY) * z.px - 60;
  };
  useEffect(() => {
    gantt.home = () => scrollTo(range.from);
  });
  useEffect(() => {
    if (w) scrollTo(range.from);
  }, [w > 0]);

  const edge = useRef(0);
  edge.current = HEAD + topH;
  useEffect(() => {
    const el = across.current!.parentElement!;
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey) {
        e.preventDefault();
        const step = e.deltaY < 0 ? 1 : -1;
        setUi({ zoom: Math.max(0, Math.min(ZOOMS.length - 1, kept.current.zoom + step)) });
      } else if (e.shiftKey || (e.deltaX && !e.deltaY)) {
        across.current!.scrollLeft += e.deltaX || e.deltaY;
      } else if (e.deltaY) {
        e.preventDefault();
        const under = e.clientY - el.getBoundingClientRect().top >= edge.current ? lowBar : topBar;
        under.current!.scrollTop += e.deltaMode ? e.deltaY * LANE : e.deltaY;
      }
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, []);

  const point = (e: { clientX: number; clientY: number }) => {
    const r = ref.current!.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  const hit = (x: number, y: number) => {
    if (y < HEAD) return undefined;
    const lower = y >= HEAD + topH;
    return [...boxes.current].reverse().find((b) =>
      (b.from === null) === lower && x >= b.x - 2 && x <= b.x + b.w + 2 && y >= b.y && y <= b.y + b.h);
  };

  const down = (e: React.PointerEvent) => {
    const [x, y] = point(e);
    const b = hit(x, y);
    setTip(null);
    ref.current!.focus();
    if (!b) return setUi({ sel: [], menu: null });
    setPicked(b.from);
    if (!(e.button === 2 && ui.sel.includes(b.task.uid))) setUi({ sel: [b.task.uid] });
    if (e.button || e.detail > 1) return;
    const el = ref.current!;
    el.setPointerCapture(e.pointerId);
    let now: Drag | null = null;
    const move = (m: PointerEvent) => {
      const [mx, my] = point(m);
      if (!now && Math.abs(mx - x) < 4 && Math.abs(my - y) < 4) return;
      now = { box: b, x0: x, y0: y, x: mx, y: my };
      setGrab(true);
      setDrag(now);
    };
    const end = (save: boolean) => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      window.removeEventListener("keydown", key, true);
      setDrag(null);
      setGrab(false);
      if (save && now) drop(now);
    };
    const up = () => end(true);
    const key = (k: KeyboardEvent) => {
      if (k.key !== "Escape") return;
      k.stopPropagation();
      end(false);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    window.addEventListener("keydown", key, true);
  };
  const reassign = (task: Uid, was: Uid | null, to: Uid | null, date?: string) => {
    setPicked(to);
    // With the switch on, the plan is leveled afresh in the same step, by the Leveling Options.
    void run("reassign", { task, from: was, to, date, ...(ui.prevent ? { level: levelOptions } : {}) });
  };
  const drop = (d: Drag) => {
    const t = d.box.task;
    const [to, then] = [aim(d), landing(d)];
    const moved = then !== ms(t.calc.start);
    if (to === d.box.from && !moved) return;
    reassign(t.uid, d.box.from, to, moved ? (z.px >= 100 ? iso(then) : isoDay(then)) : undefined);
  };
  const hover = (e: React.PointerEvent) => {
    if (drag) return;
    const [x, y] = point(e);
    const b = hit(x, y);
    setGrab(false);
    setTip(b ? { x, y, task: b.task } : null);
  };

  // The one selected task, for the keyboard and for the list of people in the heading.
  const one = ui.sel.length === 1 ? doc.byUid.get(ui.sel[0]) : undefined;
  const holders = one ? rows.filter((r) => r.items.some((i) => i.task === one.uid)).map((r) => r.resource) : [];
  const planned = one && (holders.length > 0 || free.items.some((i) => i.task === one.uid));
  const holder = picked !== null && holders.includes(picked) ? picked : holders[0] ?? null;
  const order = useMemo(() => {
    const byStart = (list: Item[]) => list
      .map((i) => doc.byUid.get(i.task))
      .filter((t) => t !== undefined)
      .sort((a, b) => ms(a.calc.start) - ms(b.calc.start));
    return [
      ...rows.flatMap((r, row) => byStart(r.items).map((task) => ({ task, from: r.resource as Uid | null, row }))),
      ...byStart(free.items).map((task) => ({ task, from: null as Uid | null, row: -1 })),
    ];
  }, [rows, free, doc]);
  const keys = (e: React.KeyboardEvent) => {
    const step = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (e.key === "Enter" && one) return setUi({ dialog: { kind: "task", uid: one.uid } });
    if (!step || !order.length) return;
    e.preventDefault();
    const now = order.findIndex((o) => o.task.uid === one?.uid && o.from === holder);
    const to = order[now < 0 ? 0 : Math.max(0, Math.min(order.length - 1, now + step))];
    setPicked(to.from);
    setUi({ sel: [to.task.uid] });
    const x = place(ms(to.task.calc.start), scene);
    if (x < 0 || x > w - 40) scrollTo(ms(to.task.calc.start));
    if (to.row >= 0 && (offs[to.row] < top || offs[to.row] + heights[to.row] > top + topH)) topBar.current!.scrollTop = offs[to.row];
  };

  const label = drag && (() => {
    const who = aim(drag);
    const name = who === null ? "Unassigned" : doc.resourceByUid.get(who)?.name ?? "";
    const then = landing(drag);
    const time = z.px >= 100 ? ` ${iso(then).slice(11, 16)}` : "";
    return `${name} · Start: ${day(then)}${time}`;
  })();
  const fixed = "absolute inset-x-0 flex items-center overflow-hidden border-line px-2";
  return (
    <>
      {/* One height whatever it holds: choosing a task must not move the chart under the pointer. */}
      <div className="flex h-8 shrink-0 items-center gap-3 border-b border-line bg-raised px-3">
        <span className="font-semibold">Team Planner</span>
        {planned ? (
          <label className="flex min-w-0 items-center gap-2">
            <span className="truncate text-soft">{one.name} is done by</span>
            <select className="field h-6 py-0" value={holder ?? ""} onChange={(e) => reassign(one.uid, holder, e.target.value === "" ? null : Number(e.target.value))}>
              <option value="">Nobody (unassigned)</option>
              {people.map((r) => <option key={r.uid} value={r.uid} disabled={r.uid !== holder && holders.includes(r.uid)}>{r.name}</option>)}
            </select>
          </label>
        ) : <span className="truncate text-soft">Drag a task to another person or to another day.</span>}
        <span className="grow" />
        <label className="flex shrink-0 items-center gap-1.5" title="Levels the plan now and again after every move in this view, so nobody gets too much work: of two tasks that clash, the one that begins later waits.">
          <input type="checkbox" checked={ui.prevent} onChange={(e) => {
            setUi({ prevent: e.target.checked });
            // Switching it on clears what is there already, as leveling everything does.
            if (e.target.checked && doc.overallocated.length) void level();
          }} />Prevent Overallocations
        </label>
        <span className="flex shrink-0 items-center gap-1.5"><span className="h-3 w-4 rounded-sm border" style={{ background: `color-mix(in srgb, ${c.bar} 28%, transparent)`, borderColor: c.bar }} />Automatic</span>
        <span className="flex shrink-0 items-center gap-1.5"><span className="h-3 w-4 rounded-sm border" style={{ background: `color-mix(in srgb, ${c.manual} 28%, transparent)`, borderColor: c.manual }} />Manual</span>
        <span className="flex shrink-0 items-center gap-1.5"><span className="h-3 w-4 border-y-2" style={{ borderColor: c.bad }} />Too much work at once</span>
        {rows.some((r) => r.outside?.length) && (
          <span className="flex shrink-0 items-center gap-1.5"><span className="h-3 w-4 border border-dashed" style={{ borderColor: c.soft }} />In another plan</span>
        )}
      </div>
      <div className="flex min-h-0 grow bg-panel">
        <div className="relative shrink-0 border-r border-line" style={{ width: NAMES }}>
          <div className={`${fixed} top-0 border-b bg-raised font-semibold text-soft`} style={{ height: HEAD }}>Resource Name</div>
          <ul aria-label="People" className="absolute inset-x-0 overflow-hidden" style={{ top: HEAD, height: topH }}>
            {rows.map((r, i) => {
              const person = doc.resourceByUid.get(r.resource);
              const red = doc.overallocated.includes(r.resource);
              return (
                <li key={r.resource} className={`${fixed} border-b ${drag && target === r.resource ? "bg-sel" : ""}`} style={{ top: offs[i] - top, height: heights[i] }}>
                  <button type="button" title={red ? `${person?.name}: more work than time on some days` : person?.name}
                    className={`truncate text-left hover:underline ${red ? "text-bad" : ""}`}
                    onClick={() => setUi({ dialog: { kind: "resource", uid: r.resource } })}>{person?.name}</button>
                </li>
              );
            })}
          </ul>
          <div className={`${fixed} border-t-2 bg-raised font-semibold text-soft ${drag && target === null ? "bg-sel!" : ""}`} style={{ top: HEAD + topH, height: lowH }}>
            Unassigned Tasks: {free.items.length}
          </div>
        </div>
        <div className="relative min-w-0 grow">
          <div className="absolute inset-x-0 top-0 overflow-hidden" style={{ bottom: BAR }}>
            <canvas ref={ref} tabIndex={0} role="img"
              aria-label="Team Planner: every person's tasks along the calendar, and below them the tasks nobody has yet. The arrow keys go from task to task; the Resource Usage view holds the same assignments as text."
              style={{ cursor: grab ? "grabbing" : tip ? "grab" : "default", touchAction: "none" }}
              onPointerDown={down} onPointerMove={hover} onPointerLeave={() => setTip(null)} onKeyDown={keys}
              onDoubleClick={(e) => {
                const [x, y] = point(e);
                const b = hit(x, y);
                if (b) setUi({ dialog: { kind: "task", uid: b.task.uid } });
              }}
              onContextMenu={(e) => {
                e.preventDefault();
                const [x, y] = point(e);
                if (hit(x, y)) setUi({ menu: { x: e.clientX, y: e.clientY } });
              }} />
            {label && (
              <div className="pointer-events-none absolute rounded bg-ink px-2 py-1 whitespace-nowrap text-panel" style={{ left: drag!.x + 12, top: drag!.y + 16 }}>{label}</div>
            )}
            {tip && !drag && <Tip {...tip} right={tip.x > w - 260} />}
            {team && !people.length && (
              <div className="pointer-events-none absolute inset-x-0 flex items-center justify-center text-soft" style={{ top: HEAD, height: topH }}>
                Nobody yet. Add people in the Resource Sheet, then drag tasks up to them.
              </div>
            )}
          </div>
          <div ref={across} className="absolute inset-x-0 bottom-0 overflow-x-scroll" style={{ height: BAR }} tabIndex={-1}
            onScroll={(e) => setLeft(e.currentTarget.scrollLeft)}>
            <div style={{ width: Math.max(total, w), height: 1 }} />
          </div>
        </div>
        <div className="flex shrink-0 flex-col bg-raised">
          <div className="shrink-0" style={{ height: HEAD }} />
          <div ref={topBar} className="shrink-0 overflow-y-scroll" style={{ height: topH }} tabIndex={-1} onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
            {/* One pixel wide: content without width would not count, and the bar would not scroll. */}
            <div style={{ width: 1, height: all }} />
          </div>
          <div ref={lowBar} className="shrink-0 overflow-y-scroll" style={{ height: lowH }} tabIndex={-1} onScroll={(e) => setLow(e.currentTarget.scrollTop)}>
            <div style={{ width: 1, height: free.lanes * LANE + GAP + 2 }} />
          </div>
        </div>
      </div>
    </>
  );
}
