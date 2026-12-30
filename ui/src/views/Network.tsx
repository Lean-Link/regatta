import { useEffect, useMemo, useRef, useState } from "react";
import { taskDuration } from "../columns";
import { day, percent } from "../format";
import { setUi, useDoc, useUi } from "../store";
import type { Doc, Task, Uid } from "../types";

const W = 196, H = 74, GAP_X = 64, GAP_Y = 20;
interface Node { task: Task; x: number; y: number }
interface Edge { from: Uid; to: Uid; kind: string }

/** Places tasks in columns by how many links lead to them, and orders each column so that lines
 *  cross as little as a few averaging passes can manage. */
export function layout(doc: Doc): { nodes: Map<Uid, Node>; edges: Edge[] } {
  const leaves = doc.tasks.filter((t) => !t.calc.summary && t.active);
  const under = (uid: Uid): Task[] => {
    const i = doc.tasks.findIndex((t) => t.uid === uid);
    const out: Task[] = [];
    for (let k = i; k < doc.tasks.length && (k === i || doc.tasks[k].outlineLevel > doc.tasks[i].outlineLevel); k++) {
      if (!doc.tasks[k].calc.summary && doc.tasks[k].active) out.push(doc.tasks[k]);
    }
    return out;
  };
  // A link to a summary is drawn to the task that decides it.
  const ends = (t: Task, last: boolean): Task | undefined => !t.calc.summary ? t : under(t.uid).sort((a, b) =>
    last ? b.calc.finish.localeCompare(a.calc.finish) : a.calc.start.localeCompare(b.calc.start))[0];
  const edges: Edge[] = [];
  const known = new Set(leaves.map((t) => t.uid));
  for (const t of doc.tasks) {
    for (const d of t.predecessors) {
      const p = doc.byUid.get(d.predecessor);
      const a = p && ends(p, true), b = ends(t, false);
      if (a && b && a.uid !== b.uid && known.has(a.uid) && known.has(b.uid)) edges.push({ from: a.uid, to: b.uid, kind: d.kind });
    }
  }
  const into = new Map<Uid, Uid[]>(), out = new Map<Uid, Uid[]>();
  for (const e of edges) {
    into.set(e.to, [...(into.get(e.to) ?? []), e.from]);
    out.set(e.from, [...(out.get(e.from) ?? []), e.to]);
  }
  const waiting = new Map(leaves.map((t) => [t.uid, into.get(t.uid)?.length ?? 0]));
  const depth = new Map<Uid, number>();
  const ready = leaves.filter((t) => !waiting.get(t.uid)).map((t) => t.uid);
  ready.forEach((u) => depth.set(u, 0));
  for (let i = 0; i < ready.length; i++) {
    for (const s of out.get(ready[i]) ?? []) {
      depth.set(s, Math.max(depth.get(s) ?? 0, depth.get(ready[i])! + 1));
      const left = waiting.get(s)! - 1;
      waiting.set(s, left);
      if (left === 0) ready.push(s);
    }
  }
  const linked = leaves.filter((t) => into.has(t.uid) || out.has(t.uid));
  const loose = leaves.filter((t) => !into.has(t.uid) && !out.has(t.uid));
  const columns: Uid[][] = [];
  for (const t of linked) (columns[depth.get(t.uid) ?? 0] ??= []).push(t.uid);
  for (let i = 0; i < columns.length; i++) columns[i] ??= [];

  const y = new Map<Uid, number>();
  columns.forEach((c) => c.forEach((u, i) => y.set(u, i)));
  const mean = (list: Uid[] | undefined, own: number) =>
    list?.length ? list.reduce((n, u) => n + y.get(u)!, 0) / list.length : own;
  for (let pass = 0; pass < 8; pass++) {
    const forward = pass % 2 === 0;
    for (const c of forward ? columns : [...columns].reverse()) {
      const want = new Map(c.map((u) => [u, mean((forward ? into : out).get(u), y.get(u)!)]));
      c.sort((a, b) => want.get(a)! - want.get(b)!);
      // Each box sits near its neighbours, without overlapping the one above it.
      let free = -Infinity;
      for (const u of c) {
        const at = Math.max(want.get(u)!, free);
        y.set(u, at);
        free = at + 1;
      }
      const shift = c.reduce((n, u) => n + y.get(u)! - want.get(u)!, 0) / (c.length || 1);
      for (const u of c) y.set(u, y.get(u)! - shift);
    }
  }
  const low = Math.min(0, ...y.values());
  const high = Math.max(-1, ...[...y.values()].map((v) => v - low));
  const nodes = new Map<Uid, Node>();
  for (const t of linked) nodes.set(t.uid, { task: t, x: (depth.get(t.uid) ?? 0) * (W + GAP_X), y: (y.get(t.uid)! - low) * (H + GAP_Y) });
  const across = Math.max(4, Math.min(8, columns.length));
  loose.forEach((t, i) => nodes.set(t.uid, {
    task: t, x: (i % across) * (W + GAP_X), y: (high + 1.6 + Math.floor(i / across)) * (H + GAP_Y),
  }));
  return { nodes, edges };
}

export function NetworkView() {
  const doc = useDoc();
  const ui = useUi();
  const { nodes, edges } = useMemo(() => layout(doc), [doc.version]);
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 800, h: 600 });
  const [cam, setCam] = useState({ x: 30, y: 30, k: 1 });
  const all = [...nodes.values()];
  const fit = () => {
    const el = box.current!;
    const w = Math.max(...all.map((n) => n.x + W), 1), h = Math.max(...all.map((n) => n.y + H), 1);
    const k = Math.max(0.08, Math.min(1, (el.clientWidth - 60) / w, (el.clientHeight - 60) / h));
    setCam({ k, x: Math.max(30, (el.clientWidth - w * k) / 2), y: Math.max(30, (el.clientHeight - h * k) / 2) });
  };
  useEffect(() => {
    const el = box.current!;
    const seen = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }));
    seen.observe(el);
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      const [px, py] = [e.clientX - r.left, e.clientY - r.top];
      setCam((c) => {
        const k = Math.max(0.08, Math.min(2.5, c.k * Math.exp(-e.deltaY / 600)));
        return { k, x: px - ((px - c.x) * k) / c.k, y: py - ((py - c.y) * k) / c.k };
      });
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => {
      seen.disconnect();
      el.removeEventListener("wheel", wheel);
    };
  }, []);
  const inView = (x0: number, y0: number, x1: number, y1: number) =>
    x1 * cam.k + cam.x > 0 && x0 * cam.k + cam.x < size.w && y1 * cam.k + cam.y > 0 && y0 * cam.k + cam.y < size.h;
  const zoom = (f: number) => setCam((c) => {
    const k = Math.max(0.08, Math.min(2.5, c.k * f));
    return { k, x: size.w / 2 - ((size.w / 2 - c.x) * k) / c.k, y: size.h / 2 - ((size.h / 2 - c.y) * k) / c.k };
  });
  const pan = (e: React.PointerEvent) => {
    if (e.button > 1) return;
    const el = box.current!;
    const [x, y, from] = [e.clientX, e.clientY, cam];
    const move = (m: PointerEvent) => setCam((c) => ({ ...c, x: from.x + m.clientX - x, y: from.y + m.clientY - y }));
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", () => window.removeEventListener("pointermove", move), { once: true });
    el.focus();
  };
  const plain = cam.k < 0.45;
  return (
    <div ref={box} tabIndex={0} className="relative min-h-0 grow cursor-grab overflow-hidden bg-bg active:cursor-grabbing" onPointerDown={pan} aria-label="Network diagram">
      <svg width={size.w} height={size.h} className="absolute inset-0">
        <defs>
          {["link", "crit"].map((c) => (
            <marker key={c} id={`tip-${c}`} viewBox="0 0 8 8" refX="8" refY="4" markerWidth="7" markerHeight="7" orient="auto"><path d="M0 0L8 4L0 8z" fill={`var(--${c})`} /></marker>
          ))}
        </defs>
        <g transform={`translate(${cam.x} ${cam.y}) scale(${cam.k})`}>
          {edges.map((e) => {
            const a = nodes.get(e.from)!, b = nodes.get(e.to)!;
            const [x0, y0, x1, y1] = [a.x + W, a.y + H / 2, b.x, b.y + H / 2];
            if (!inView(Math.min(x0, x1), Math.min(y0, y1), Math.max(x0, x1), Math.max(y0, y1))) return null;
            const hot = a.task.calc.critical && b.task.calc.critical;
            const mid = x1 - GAP_X / 2;
            return (
              <g key={`${e.from}-${e.to}`}>
                <path d={`M${x0} ${y0}H${mid}V${y1}H${x1}`} fill="none" stroke={hot ? "var(--crit)" : "var(--link)"} strokeWidth={hot ? 2 : 1.2} markerEnd={`url(#tip-${hot ? "crit" : "link"})`} />
                {e.kind !== "FS" && <text x={x1 - 28} y={y1 - 5} fontSize="10" fill="var(--soft)">{e.kind}</text>}
              </g>
            );
          })}
          {all.map(({ task: t, x, y }) => {
            if (!inView(x, y, x + W, y + H)) return null;
            const on = ui.sel.includes(t.uid);
            const color = t.calc.critical ? "var(--crit)" : "var(--bar)";
            return (
              <g key={t.uid} transform={`translate(${x} ${y})`} className="cursor-default" role="button" tabIndex={-1} aria-label={t.name}
                onPointerDown={(e) => {
                  e.stopPropagation();
                  setUi({ sel: [t.uid] });
                }}
                onDoubleClick={() => setUi({ dialog: { kind: "task", uid: t.uid } })}>
                <title>{t.name}</title>
                <rect width={W} height={H} rx={t.calc.milestone ? H / 2 : 4} fill={on ? "var(--sel)" : "var(--panel)"} stroke={color} strokeWidth={on ? 3 : 1.6} />
                <foreignObject width={W} height={H} pointerEvents="none">
                  <div className={`flex h-full flex-col justify-center ${t.calc.milestone ? "px-6 text-center" : "px-2.5"}`}>
                    <div className="truncate font-semibold" style={{ fontSize: plain ? 18 : 12 }}>{t.name}</div>
                    {!plain && (
                      <>
                        <div className="flex justify-between text-[11px] text-soft"><span>ID {t.calc.id}</span><span>{taskDuration(t, doc)}</span><span>{percent(t.calc.percentComplete)}</span></div>
                        <div className="flex justify-between text-[11px]"><span>{day(t.calc.start)}</span><span>{day(t.calc.finish)}</span></div>
                      </>
                    )}
                  </div>
                </foreignObject>
              </g>
            );
          })}
        </g>
      </svg>
      <div className="absolute top-3 right-3 flex gap-1" onPointerDown={(e) => e.stopPropagation()}>
        <button type="button" className="btn" aria-label="Zoom out" onClick={() => zoom(1 / 1.25)}>−</button>
        <button type="button" className="btn" aria-label="Zoom in" onClick={() => zoom(1.25)}>+</button>
        <button type="button" className="btn" onClick={fit}>Fit</button>
      </div>
      <div className="absolute bottom-3 left-3 flex gap-4 rounded border border-line bg-panel px-3 py-1.5">
        <span className="flex items-center gap-1.5"><span className="h-3 w-4 rounded-sm border-2" style={{ borderColor: "var(--crit)" }} />Critical</span>
        <span className="flex items-center gap-1.5"><span className="h-3 w-4 rounded-sm border-2" style={{ borderColor: "var(--bar)" }} />Not critical</span>
        <span className="flex items-center gap-1.5"><span className="h-3 w-5 rounded-full border-2 border-soft" />Milestone</span>
      </div>
      {!all.length && <p className="absolute inset-0 flex items-center justify-center text-soft">Add some tasks to see how they depend on each other.</p>}
    </div>
  );
}
