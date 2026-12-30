import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { gantt } from "../actions";
import { DAY, day, iso, isoDay, ms, percent } from "../format";
import { taskDuration } from "../columns";
import { useCanvas, useColors } from "../parts/canvas";
import { HEAD, ROW } from "../parts/Grid";
import type { Pane } from "../parts/Split";
import type { Row } from "../rows";
import { ZOOMS } from "../scale";
import { ask, run, setUi, useDoc, useUi } from "../store";
import { pathColors, type TaskPath } from "../styles";
import type { Task } from "../types";
import { draw, pieces, span, type Drag } from "./chart";
import { dragged, drawingAt, polygonOf, sketched, whereIn, type Drawing } from "../drawings";

export function useRange() {
  const doc = useDoc();
  return useMemo(() => {
    let [a, b] = [ms(doc.start), ms(doc.finish)];
    for (const t of doc.tasks) {
      for (const x of t.baselines) {
        a = Math.min(a, ms(x.start));
        b = Math.max(b, ms(x.finish));
      }
      if (t.deadline) b = Math.max(b, ms(t.deadline));
    }
    return { from: Math.floor(a / DAY) * DAY, to: b };
  }, [doc.version]);
}

export function GanttChart({ rows, pane }: { rows: Row[]; pane: Pane }) {
  const doc = useDoc();
  const ui = useUi();
  const colors = useColors();
  const z = ZOOMS[ui.zoom];
  const range = useRange();
  const scroller = useRef<HTMLDivElement>(null);
  const [left, setLeft] = useState(0);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [cursor, setCursor] = useState("default");
  const [tip, setTip] = useState<{ x: number; y: number; task: Task } | null>(null);

  useEffect(() => setTip(null), [doc.version, pane.top]);

  // Room around the project so bars can be dragged out of its present range.
  const pad = Math.max(7, Math.ceil(300 / z.px));
  const from = range.from - pad * DAY;
  const total = ((range.to - from) / DAY + pad * 2) * z.px;
  // Task Path: asked for the first selected task while any of its four kinds is switched on.
  const chosen = ui.path.length ? doc.tasks.find((t) => ui.sel.includes(t.uid))?.uid : undefined;
  const [around, setAround] = useState<TaskPath | null>(null);
  useEffect(() => {
    let live = true;
    if (chosen === undefined) setAround(null);
    else void ask<TaskPath>("taskPath", { uid: chosen }).then((v) => live && setAround(v));
    return () => { live = false; };
  }, [chosen, doc.version]);
  const path = useMemo(() => pathColors(around, ui.path), [around, ui.path]);
  // Drawings: the plan's, with the one being drawn or dragged as it will be.
  const kept = doc.properties.drawings ?? [];
  const [pending, setPending] = useState<{ index: number; d: Drawing } | null>(null);
  const drawings = pending ? [...kept.slice(0, pending.index), pending.d, ...kept.slice(pending.index + 1)] : kept;
  const picked = pending ? pending.index : ui.drawing !== null && ui.drawing < kept.length ? ui.drawing : null;
  const where = useMemo(() => whereIn(rows), [rows]);
  // A polygon is drawn corner by corner: the corners set so far, and where the pointer is.
  const [corners, setCorners] = useState<{ points: [number, number][]; at: [number, number] } | null>(null);
  const finished = useRef(0);
  const scene = { doc, ui, rows, z, from, left, top: pane.top, colors, drag, path, drawings, chosen: picked, where };
  const { ref, w } = useCanvas((g, w, h) => draw(g, w, h, scene));
  const width = Math.max(total, w);

  // Zooming keeps the middle of the chart in place.
  const last = useRef({ zoom: ui.zoom, from, left });
  useLayoutEffect(() => {
    const was = last.current;
    if (was.zoom !== ui.zoom || was.from !== from) {
      const keep = was.zoom === ui.zoom ? 0 : w / 2;
      const t = was.from + ((was.left + keep) / ZOOMS[was.zoom].px) * DAY;
      scroller.current!.scrollLeft = ((t - from) / DAY) * z.px - keep;
      setLeft(scroller.current!.scrollLeft);
    }
    last.current = { zoom: ui.zoom, from, left: scroller.current!.scrollLeft };
  }, [ui.zoom, from]);
  useEffect(() => {
    last.current.left = left;
  }, [left]);

  const scrollTo = (t: number) => {
    // The chart may have gone by the time a plan that was just opened asks for its start.
    if (scroller.current) scroller.current.scrollLeft = ((t - from) / DAY) * z.px - 60;
  };
  useEffect(() => {
    gantt.home = () => scrollTo(range.from);
    gantt.reveal = (uid) => {
      const t = doc.byUid.get(uid);
      const r = rows.findIndex((x) => x.kind === "task" && x.task.uid === uid);
      if (t) scrollTo(ms(t.calc.start));
      if (r >= 0) {
        pane.reveal(r);
        setUi({ row: r });
      }
    };
    gantt.fit = (uids) => {
      const list = uids?.map((u) => doc.byUid.get(u)).filter((t) => t !== undefined) ?? doc.tasks;
      if (!list.length) return;
      const a = Math.min(...list.map((t) => ms(t.calc.start)));
      const days = (Math.max(...list.map((t) => ms(t.calc.finish))) - a) / DAY;
      let zoom = 0;
      ZOOMS.forEach((x, i) => {
        if (days * x.px < w - 120) zoom = i;
      });
      setUi({ zoom });
      requestAnimationFrame(() => {
        const newPad = Math.max(7, Math.ceil(300 / ZOOMS[zoom].px));
        scroller.current!.scrollLeft = ((a - range.from) / DAY + newPad) * ZOOMS[zoom].px - 60;
      });
    };
  });
  useEffect(() => {
    if (w) scrollTo(range.from);
  }, [w > 0]);

  useEffect(() => {
    const el = scroller.current!.parentElement!;
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey) {
        e.preventDefault();
        const step = e.deltaY < 0 ? 1 : -1;
        setUi({ zoom: Math.max(0, Math.min(ZOOMS.length - 1, last.current.zoom + step)) });
      } else if (e.shiftKey || (e.deltaX && !e.deltaY)) {
        scroller.current!.scrollLeft += e.deltaX || e.deltaY;
      }
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, []);

  const hit = (x: number, y: number) => {
    const row = Math.floor((y - HEAD + pane.top) / ROW);
    const r = y < HEAD ? undefined : rows[row];
    if (r?.kind !== "task") return null;
    const t = r.task;
    const [a, b] = span(t, scene);
    if (t.calc.milestone ? Math.abs(x - a) > 8 : x < a - 3 || x > Math.max(b, a + 4) + 4) return { row, task: t, part: null, piece: 0 };
    const fixed = t.calc.summary || t.uid === 0;
    const part = fixed ? "none" : !t.calc.milestone && x > b - 5 ? "resize" : "move";
    // On a later part of a split task, that part is what moves; on a break, the whole task.
    const piece = part === "move" ? Math.max(0, pieces(t, scene).findIndex(([p, q]) => x >= p - 3 && x <= q + 3)) : 0;
    return { row, task: t, part, piece };
  };
  const point = (e: { clientX: number; clientY: number }) => {
    const r = ref.current!.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };

  /** Follows the pointer from a press to its release; Escape gives the drag up. */
  const follow = (e: React.PointerEvent, move: (dx: number, dy: number, x: number, y: number) => void, end: (save: boolean) => void) => {
    const [x, y] = point(e);
    const el = ref.current!;
    el.setPointerCapture?.(e.pointerId);
    const moved = (m: PointerEvent) => {
      const [mx, my] = point(m);
      move(mx - x, my - y, mx, my);
    };
    const stop = (save: boolean) => {
      el.removeEventListener("pointermove", moved);
      el.removeEventListener("pointerup", up);
      window.removeEventListener("keydown", key, true);
      end(save);
    };
    const up = () => stop(true);
    const key = (k: KeyboardEvent) => {
      if (k.key !== "Escape") return;
      k.stopPropagation();
      stop(false);
    };
    el.addEventListener("pointermove", moved);
    el.addEventListener("pointerup", up);
    window.addEventListener("keydown", key, true);
  };
  const keep = async (list: Drawing[], choose: number | null) => {
    setPending(null);
    if (JSON.stringify(list) === JSON.stringify(kept)) return false;
    const ok = !!(await run("setDrawings", { drawings: list }));
    setUi({ drawing: ok ? choose : null });
    return ok;
  };
  /** Ends the polygon that is being drawn: kept with three corners or more, given up with fewer. */
  const closePolygon = (points: [number, number][]) => {
    finished.current = Date.now();
    setCorners(null);
    setUi({ drawTool: null });
    if (points.length < 3) return setPending(null);
    void keep([...kept, polygonOf(points, scene)], kept.length);
  };
  /** A press with a drawing tool draws; a press on a drawing chooses it and may drag it. Says whether it took the press. */
  const drawingDown = (e: React.PointerEvent, x: number, y: number): boolean => {
    if (y < HEAD) return false;
    if (ui.drawTool === "polygon" && e.button === 0) {
      // Each click sets a corner; a double click, or a click on the first corner, closes the polygon.
      const points = corners?.points ?? [];
      const closes = points.length >= 3 && (e.detail > 1 || Math.hypot(x - points[0][0], y - points[0][1]) <= 6);
      if (closes) closePolygon(points);
      else if (e.detail <= 1) {
        setUi({ sel: [], drawing: null, menu: null });
        ref.current!.focus({ preventScroll: true });
        const next: [number, number][] = [...points, [x, y]];
        setCorners({ points: next, at: [x, y] });
        setPending({ index: kept.length, d: polygonOf(next, scene) });
      }
      return true;
    }
    if (ui.drawTool && e.button === 0) {
      const kind = ui.drawTool;
      let now = sketched(kind, [x, y], [x, y], scene);
      setUi({ sel: [], drawing: null, menu: null });
      follow(e, (_dx, _dy, mx, my) => {
        now = sketched(kind, [x, y], [mx, my], scene);
        setPending({ index: kept.length, d: now });
      }, (save) => {
        setUi({ drawTool: null });
        if (!save) return setPending(null);
        void keep([...kept, now], kept.length).then((ok) => ok && kind === "text" && setUi({ dialog: { kind: "drawing", index: kept.length } }));
      });
      return true;
    }
    const on = drawingAt(kept, x, y, scene);
    if (!on) {
      if (ui.drawing !== null) setUi({ drawing: null });
      return false;
    }
    setUi({ sel: [], drawing: on.index, menu: null });
    ref.current!.focus({ preventScroll: true });
    if (e.button || e.detail > 1) return true;
    let now: Drawing | null = null;
    follow(e, (dx, dy) => {
      if (!now && Math.abs(dx) < 3 && Math.abs(dy) < 3) return;
      now = dragged(kept[on.index], on.corner ? "size" : "move", dx, dy, scene);
      setPending({ index: on.index, d: now });
    }, (save) => {
      if (!save || !now) return setPending(null);
      const d = now;
      void keep(kept.map((k, i) => (i === on.index ? d : k)), on.index);
    });
    return true;
  };

  const down = (e: React.PointerEvent) => {
    const [x, y] = point(e);
    setTip(null);
    if (drawingDown(e, x, y)) return;
    const h = hit(x, y);
    if (!h || h.task.uid === 0) return setUi({ sel: [], menu: null });
    const has = ui.sel.includes(h.task.uid);
    const sel = e.ctrlKey ? (has ? ui.sel.filter((u) => u !== h.task.uid) : [...ui.sel, h.task.uid])
      : e.button === 2 && has ? ui.sel : [h.task.uid];
    setUi({ sel, row: h.row });
    if (e.button || !h.part || h.part === "none" || e.detail > 1) return;
    const kind = h.part === "move" && h.piece > 0 ? "part" : (h.part as "move" | "resize");
    const el = ref.current!;
    el.setPointerCapture(e.pointerId);
    let now: Drag | null = null;
    const move = (m: PointerEvent) => {
      const [mx, my] = point(m);
      const dx = mx - x, dy = my - y;
      if (!now && Math.abs(dx) < 4 && Math.abs(dy) < 6) return;
      // While the pointer is on another row the drag draws a link; on its own row it moves the bar.
      const away = Math.floor((my - HEAD + pane.top) / ROW) !== h.row;
      const decided = kind !== "resize" && away ? "link" : kind;
      now = { kind: decided, row: h.row, x0: x, x: mx, y: my, part: h.piece };
      setCursor(decided === "link" ? "crosshair" : decided === "resize" ? "ew-resize" : "grabbing");
      setDrag(now);
    };
    const end = (save: boolean) => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      window.removeEventListener("keydown", key, true);
      setDrag(null);
      if (save && now) drop(h.task, now);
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

  const drop = (t: Task, d: Drag) => {
    if (d.kind === "link") {
      const target = hit(d.x, d.y)?.task;
      if (target && target.uid !== t.uid && target.uid !== 0) {
        void run("setLink", { predecessor: t.uid, successor: target.uid });
      }
      return;
    }
    const now = edge(t, d);
    const then = dropped(now, d, z.px);
    if (then === now) return;
    const value = z.px >= 100 ? iso(then) : isoDay(then);
    if (d.kind === "part") return void run("moveSplit", { uid: t.uid, part: d.part, date: value });
    void run("setField", { uid: t.uid, field: d.kind === "move" ? "start" : "stretchTo", value });
  };

  const hover = (e: React.PointerEvent) => {
    if (drag) return;
    const [x, y] = point(e);
    if (ui.drawTool && y >= HEAD) {
      // The polygon being drawn reaches to the pointer.
      if (corners) setPending({ index: kept.length, d: polygonOf([...corners.points, [x, y]], scene) });
      return setCursor("crosshair");
    }
    const on = y >= HEAD ? drawingAt(kept, x, y, scene) : null;
    if (on) {
      setTip(null);
      return setCursor(on.corner ? "nwse-resize" : "move");
    }
    const h = hit(x, y);
    setCursor(h?.part === "resize" ? "ew-resize" : h?.part === "move" ? "grab" : "default");
    setTip(h?.part ? { x, y, task: h.task } : null);
  };

  const label = drag && drag.kind !== "link" && rows[drag.row]?.kind === "task" ? dragLabel(rows[drag.row], drag, z.px) : null;
  return (
    <div className="absolute inset-0">
      <div className="absolute inset-x-0 top-0 bottom-3.5 overflow-hidden">
        <canvas ref={ref} role="img" aria-label="Gantt chart. The sheet beside it holds the same tasks as text."
          style={{ cursor, touchAction: "none", outline: "none" }} tabIndex={-1}
          onPointerDown={down} onPointerMove={hover} onPointerLeave={() => setTip(null)}
          onKeyDown={(e) => {
            // The chosen drawing is deleted with Delete; Escape lets go of it or of the drawing tool.
            if (corners && (e.key === "Enter" || e.key === "Escape")) closePolygon(e.key === "Enter" ? corners.points : []);
            else if (e.key === "Escape" && (ui.drawTool || ui.drawing !== null)) setUi({ drawTool: null, drawing: null });
            else if ((e.key === "Delete" || e.key === "Backspace") && picked !== null && !pending) void keep(kept.filter((_, i) => i !== picked), null);
            else return;
            e.preventDefault();
            e.stopPropagation();
          }}
          onDoubleClick={(e) => {
            const [x, y] = point(e);
            // The double click that closed a polygon opens nothing.
            if (Date.now() - finished.current < 600) return;
            const on = y >= HEAD ? drawingAt(kept, x, y, scene) : null;
            if (on) return setUi({ drawing: on.index, dialog: { kind: "drawing", index: on.index } });
            const h = hit(x, y);
            if (h?.task.uid) setUi({ dialog: { kind: "task", uid: h.task.uid } });
          }}
          onContextMenu={(e) => {
            e.preventDefault();
            const [x, y] = point(e);
            if (hit(x, y)?.task.uid) setUi({ menu: { x: e.clientX, y: e.clientY } });
          }} />
        {label && (
          <div className="pointer-events-none absolute rounded bg-ink px-2 py-1 text-panel" style={{ left: drag!.x + 12, top: drag!.y + 14 }}>
            {label}
          </div>
        )}
        {tip && !drag && <Tip {...tip} right={tip.x > w - 260} />}
      </div>
      <div ref={scroller} className="absolute inset-x-0 bottom-0 h-3.5 overflow-x-scroll" tabIndex={-1}
        onScroll={(e) => setLeft(e.currentTarget.scrollLeft)}>
        <div style={{ width, height: 1 }} />
      </div>
    </div>
  );
}

function dragLabel(row: Row, d: Drag, px: number): string {
  if (row.kind !== "task") return "";
  const t = row.task;
  const then = dropped(edge(t, d), d, px);
  const time = px >= 100 ? ` ${iso(then).slice(11, 16)}` : "";
  return `${d.kind === "move" ? "Start" : d.kind === "part" ? "Goes on" : "Finish"}: ${day(then)}${time}`;
}

/** The moment of a task that a drag moves: its start, its finish, or the start of one part. */
function edge(t: Task, d: Drag): number {
  if (d.kind === "part") return ms(t.calc.parts?.[d.part ?? 0]?.start ?? t.calc.start);
  return ms(d.kind === "move" ? t.calc.start : t.calc.finish);
}

/** Where a dragged edge lands: by the day while days are narrow, by the quarter hour otherwise. */
function dropped(edge: number, d: Drag, px: number): number {
  const shift = ((d.x - d.x0) / px) * DAY;
  const quarter = 15 * 60_000;
  return px >= 100 ? Math.round((edge + shift) / quarter) * quarter : edge + Math.round(shift / DAY) * DAY;
}

export function Tip({ x, y, task: t, right }: { x: number; y: number; task: Task; right: boolean }) {
  const doc = useDoc();
  const kind = t.calc.summary ? "Summary" : t.calc.milestone ? "Milestone" : "Task";
  return (
    <div className="pointer-events-none absolute z-30 w-60 rounded border border-line bg-panel p-2 shadow-lg"
      style={{ left: right ? x - 250 : x + 14, top: y + 18 }}>
      <div className="font-semibold">{t.name}</div>
      <div className="mt-1 grid grid-cols-[70px_1fr] text-soft">
        <span>{kind}</span><span className="text-ink">{taskDuration(t, doc)}</span>
        <span>Start</span><span className="text-ink">{day(t.calc.start)}</span>
        <span>Finish</span><span className="text-ink">{day(t.calc.finish)}</span>
        <span>Complete</span><span className="text-ink">{percent(t.calc.percentComplete)}</span>
        {t.calc.parts && <><span>Split</span><span className="text-ink">{t.calc.parts.length} parts</span></>}
      </div>
    </div>
  );
}
