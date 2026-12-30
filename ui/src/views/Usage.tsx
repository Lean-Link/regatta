import { useEffect, useMemo, useRef, useState } from "react";
import { day, DAY, hours, money, MONTHS, ms, percent } from "../format";
import { FONT, useCanvas, useColors } from "../parts/canvas";
import { Grid, HEAD, ROW, type GridColumn } from "../parts/Grid";
import { Split, type Pane } from "../parts/Split";
import { floor, next, type Tick } from "../scale";
import { ask, setUi, useDoc, useUi } from "../store";
import { contourName, type Assignment, type Doc, type Uid } from "../types";

interface Usage {
  work: Record<string, [string, number, number, number][]>;
  capacity: Record<string, [string, number][]>;
  overallocations: { resource: Uid; start: string; finish: string; units: number; tasks: Uid[] }[];
}
interface Line {
  key: string; uid: Uid; name: string; depth: number; bold: boolean; summary: boolean;
  work: number; cost: number; start: string; finish: string;
  assignments: Uid[]; resource?: Uid;
  /** The work contour, on the line of one assignment of work. */
  contour?: string;
}
const CELL = 58;

function taskLines(doc: Doc): Line[] {
  const by = group(doc.assignments, (a) => a.taskUid);
  const out: Line[] = [];
  doc.tasks.forEach((t, i) => {
    // A summary adds up everything under it.
    const under: Uid[] = [];
    for (let k = i; k < doc.tasks.length && (k === i || doc.tasks[k].outlineLevel > t.outlineLevel); k++) {
      for (const a of by.get(doc.tasks[k].uid) ?? []) under.push(a.uid);
    }
    out.push({ key: `t${t.uid}`, uid: t.uid, name: t.name, depth: t.outlineLevel - 1, bold: t.calc.summary, summary: true,
      work: t.calc.work, cost: t.calc.cost, start: t.calc.start, finish: t.calc.finish, assignments: under });
    for (const a of by.get(t.uid) ?? []) {
      const r = doc.resourceByUid.get(a.resourceUid);
      out.push({ key: `a${a.uid}`, uid: t.uid, name: r?.name ?? "", depth: t.outlineLevel, bold: false, summary: false,
        work: r?.kind === "work" ? a.work : 0, cost: a.cost, start: t.calc.start, finish: t.calc.finish, assignments: [a.uid],
        contour: r?.kind === "work" ? contourName(a.contour) : undefined });
    }
  });
  return out;
}
function resourceLines(doc: Doc): Line[] {
  const by = group(doc.assignments, (a) => a.resourceUid);
  return doc.resources.filter((r) => r.kind === "work").flatMap((r) => {
    const mine = by.get(r.uid) ?? [];
    const tasks = mine.map((a) => doc.byUid.get(a.taskUid)!).filter(Boolean);
    const head: Line = { key: `r${r.uid}`, uid: r.uid, name: r.name, depth: 0, bold: true, summary: true,
      work: mine.reduce((n, a) => n + a.work, 0), cost: mine.reduce((n, a) => n + a.cost, 0),
      start: tasks.map((t) => t.calc.start).sort()[0] ?? "", finish: tasks.map((t) => t.calc.finish).sort().at(-1) ?? "",
      assignments: mine.map((a) => a.uid), resource: r.uid };
    return [head, ...mine.map((a) => {
      const t = doc.byUid.get(a.taskUid);
      return { key: `a${a.uid}`, uid: r.uid, name: t?.name ?? "", depth: 1, bold: false, summary: false, work: a.work, cost: a.cost,
        start: t?.calc.start ?? "", finish: t?.calc.finish ?? "", assignments: [a.uid], resource: r.uid, contour: contourName(a.contour) };
    })];
  });
}
function group(list: Assignment[], key: (a: Assignment) => Uid): Map<Uid, Assignment[]> {
  const out = new Map<Uid, Assignment[]>();
  for (const a of list) {
    const l = out.get(key(a));
    if (l) l.push(a);
    else out.set(key(a), [a]);
  }
  return out;
}

export function UsageView({ by }: { by: "task" | "resource" }) {
  const doc = useDoc();
  const ui = useUi();
  const [usage, setUsage] = useState<Usage | null>(null);
  const [at, setAt] = useState({ row: 0, col: 0 });
  const [left, setLeft] = useState(0);
  useEffect(() => {
    let live = true;
    void ask<Usage>("usage").then((u) => live && u && setUsage(u));
    return () => void (live = false);
  }, [doc.version]);
  const lines = useMemo(() => (by === "task" ? taskLines(doc) : resourceLines(doc)), [doc, by]);

  const buckets = useMemo(() => {
    const list: number[] = [];
    for (let t = floor(ms(doc.start), ui.bucket); t <= ms(doc.finish) + 7 * DAY && list.length < 6000; t = next(t, ui.bucket)) list.push(t);
    return list;
  }, [doc.start, doc.finish, ui.bucket]);
  // Minutes by row and bucket.
  const table = useMemo(() => {
    const index = new Map(buckets.map((t, i) => [t, i]));
    const spot = (d: string) => index.get(floor(ms(d), ui.bucket)) ?? -1;
    const one = new Map<string, Map<number, number>>();
    for (const [uid, days] of Object.entries(usage?.work ?? {})) {
      const m = new Map<number, number>();
      for (const [d, minutes] of days) m.set(spot(d), (m.get(spot(d)) ?? 0) + minutes);
      one.set(uid, m);
    }
    const rows = lines.map((l) => {
      const m = new Map<number, number>();
      for (const a of l.assignments) for (const [i, v] of one.get(String(a)) ?? []) m.set(i, (m.get(i) ?? 0) + v);
      return m;
    });
    const over = new Map<Uid, Set<number>>();
    for (const o of usage?.overallocations ?? []) {
      const s = over.get(o.resource) ?? new Set();
      for (let t = floor(ms(o.start), "day"); t < ms(o.finish); t += DAY) s.add(spot(new Date(t).toISOString()));
      over.set(o.resource, s);
    }
    const capacity = new Map<Uid, Map<number, number>>();
    for (const [uid, days] of Object.entries(usage?.capacity ?? {})) {
      const m = new Map<number, number>();
      for (const [d, minutes] of days) m.set(spot(d), (m.get(spot(d)) ?? 0) + minutes);
      capacity.set(Number(uid), m);
    }
    return { rows, over, capacity };
  }, [usage, lines, buckets]);

  const symbol = doc.properties.currencySymbol;
  const column = (id: string, title: string, width: number, text: (l: Line) => string, more: Partial<GridColumn> = {}): GridColumn => ({
    id, title, width: ui.widths[`u-${id}`] ?? width, text: (i) => (lines[i] ? text(lines[i]) : ""), ...more,
  });
  const columns: GridColumn[] = [
    column("name", by === "task" ? "Task Name" : "Resource Name", 260, (l) => l.name, {
      node: (i) => {
        const l = lines[i];
        const red = l?.resource && l.summary && table.over.has(l.resource);
        return l && (
          <span title={l.name} style={{ paddingLeft: l.depth * 14 }} className={`truncate ${l.bold ? "font-semibold" : ""} ${red ? "text-bad" : l.summary ? "" : "text-soft"}`}>{l.name}</span>
        );
      },
    }),
    column("work", "Work", 84, (l) => hours(l.work), { right: true }),
    column("cost", "Cost", 96, (l) => money(l.cost, symbol), { right: true }),
    column("start", "Start", 92, (l) => day(l.start)),
    column("finish", "Finish", 92, (l) => day(l.finish)),
    column("contour", "Work Contour", 110, (l) => l.contour ?? ""),
  ];
  const chosen = lines[at.row]?.resource;

  return (
    <>
      <div className="flex shrink-0 items-center gap-2 border-b border-line bg-raised px-3 py-1">
        <span className="font-semibold">{by === "task" ? "Task Usage" : "Resource Usage"}</span>
        <span className="text-soft">Hours of work per</span>
        {(["day", "week", "month"] as const).map((b) => (
          <button key={b} type="button" aria-pressed={ui.bucket === b} className={`rounded px-2 py-0.5 ${ui.bucket === b ? "bg-sel" : "hover:bg-hover"}`} onClick={() => setUi({ bucket: b })}>{b}</button>
        ))}
      </div>
      <Split rows={lines.length} left={(p) => (
        <Grid label={by === "task" ? "Task usage" : "Resource usage"} columns={columns} count={lines.length} top={p.top} height={p.height} row={at.row} col={at.col}
          selected={(i) => i === at.row} onReveal={p.reveal}
          onMove={(row, col) => {
            setAt({ row, col });
            if (by === "task" && lines[row]) setUi({ sel: [lines[row].uid] });
          }}
          onWidth={(id, w) => setUi({ widths: { ...ui.widths, [`u-${id}`]: w } })}
          onOpen={(i) => {
            const l = lines[i];
            // The line of one assignment opens that assignment; a task or a person, theirs.
            if (l && !l.summary) setUi({ dialog: { kind: "assignment", uid: l.assignments[0] } });
            else if (l) setUi({ dialog: by === "task" ? { kind: "task", uid: l.uid } : { kind: "resource", uid: l.uid } });
          }} />
      )} right={(p) => (
        <TimeGrid pane={p} lines={lines} rows={table.rows} over={table.over} buckets={buckets} unit={ui.bucket} left={left} onLeft={setLeft} row={at.row} />
      )} below={by === "resource" && chosen !== undefined && (
        <Histogram name={doc.resourceByUid.get(chosen)?.name ?? ""} work={sumFor(lines, table.rows, chosen)} max={doc.resourceByUid.get(chosen)?.maxUnits ?? 1}
          capacity={table.capacity.get(chosen) ?? new Map()} over={table.over.get(chosen) ?? new Set()} buckets={buckets} unit={ui.bucket} left={left} split={ui.split} />
      )} />
    </>
  );
}
const sumFor = (lines: Line[], rows: Map<number, number>[], uid: Uid) => rows[lines.findIndex((l) => l.resource === uid)] ?? new Map();
const short = (m: number) => `${Math.round((m / 60) * 10) / 10}h`;

function heads(t: number, unit: Tick): [string, string] {
  const d = new Date(t);
  const month = MONTHS[d.getUTCMonth()].slice(0, 3);
  if (unit === "month") return [String(d.getUTCFullYear()), month];
  if (unit === "week") return [`${month} ${d.getUTCFullYear()}`, `${d.getUTCDate()} ${month}`];
  const monday = new Date(floor(t, "week"));
  return [`${monday.getUTCDate()} ${MONTHS[monday.getUTCMonth()].slice(0, 3)} '${String(monday.getUTCFullYear()).slice(2)}`, `${"SMTWTFS"[d.getUTCDay()]} ${d.getUTCDate()}`];
}

function TimeGrid({ pane, lines, rows, over, buckets, unit, left, onLeft, row }: {
  pane: Pane; lines: Line[]; rows: Map<number, number>[]; over: Map<Uid, Set<number>>; buckets: number[]; unit: Tick;
  left: number; onLeft: (n: number) => void; row: number;
}) {
  const c = useColors();
  const scroller = useRef<HTMLDivElement>(null);
  // Choosing a row whose work is out of sight brings its first day into view.
  useEffect(() => {
    const cells = [...(rows[row]?.keys() ?? [])].sort((a, b) => a - b);
    const el = scroller.current!;
    const seen = (i: number) => i * CELL >= el.scrollLeft && (i + 1) * CELL <= el.scrollLeft + el.clientWidth;
    if (cells.length && !cells.some(seen)) el.scrollLeft = Math.max(0, cells[0] - 1) * CELL;
  }, [row, rows]);
  const { ref } = useCanvas((g, w, h) => {
    g.fillStyle = c.panel;
    g.fillRect(0, 0, w, h);
    g.textBaseline = "middle";
    const i0 = Math.floor(left / CELL), i1 = Math.min(buckets.length, Math.ceil((left + w) / CELL));
    const r0 = Math.floor(pane.top / ROW), r1 = Math.min(lines.length, Math.ceil((pane.top + h - HEAD) / ROW));
    for (let r = r0; r < r1; r++) {
      const y = HEAD + r * ROW - pane.top;
      const l = lines[r];
      if (r === row || l.summary) {
        g.fillStyle = r === row ? c.sel : c.raised;
        g.fillRect(0, y, w, ROW - 1);
      }
      g.fillStyle = c.line;
      g.fillRect(0, y + ROW - 1, w, 1);
      g.textAlign = "right";
      for (let i = i0; i < i1; i++) {
        const v = rows[r]?.get(i);
        if (!v) continue;
        const red = l.resource !== undefined && over.get(l.resource)?.has(i);
        g.font = `${l.summary ? "600 " : ""}11px ${FONT}`;
        g.fillStyle = red ? c.bad : l.summary ? c.ink : c.soft;
        g.fillText(short(v), (i + 1) * CELL - left - 6, y + ROW / 2);
      }
    }
    g.fillStyle = c.raised;
    g.fillRect(0, 0, w, HEAD);
    g.font = `11px ${FONT}`;
    let shown = "";
    for (let i = i0; i < i1; i++) {
      const x = i * CELL - left;
      const [top, bottom] = heads(buckets[i], unit);
      g.fillStyle = c.line;
      g.fillRect(x, HEAD / 2, 1, h);
      if (top !== shown) {
        g.fillRect(x, 0, 1, HEAD / 2);
        g.fillStyle = c.ink;
        g.textAlign = "left";
        // The first label may be cut by the next one when little of its period is left.
        if (i > i0 || (i + 1 < i1 && heads(buckets[i + 1], unit)[0] === top)) g.fillText(top, Math.max(x, 0) + 5, HEAD / 4 + 1);
        shown = top;
      }
      g.fillStyle = c.soft;
      g.textAlign = "center";
      g.fillText(bottom, x + CELL / 2, (HEAD * 3) / 4);
    }
    g.fillStyle = c.line;
    g.fillRect(0, HEAD / 2, w, 1);
    g.fillRect(0, HEAD - 1, w, 1);
  });
  return (
    <div className="absolute inset-0">
      <div className="absolute inset-x-0 top-0 bottom-3.5 overflow-hidden"><canvas ref={ref} role="img" aria-label="Work over time" /></div>
      <div ref={scroller} className="absolute inset-x-0 bottom-0 h-3.5 overflow-x-scroll" tabIndex={-1} onScroll={(e) => onLeft(e.currentTarget.scrollLeft)}>
        <div style={{ width: buckets.length * CELL, height: 1 }} />
      </div>
    </div>
  );
}

/** Work against what the person can do, under the same dates as the table above it. */
function Histogram({ name, work, capacity, over, buckets, unit, left, split, max }: {
  name: string; work: Map<number, number>; capacity: Map<number, number>; over: Set<number>; buckets: number[]; unit: Tick; left: number; split: number; max: number;
}) {
  const c = useColors();
  const [tip, setTip] = useState<number | null>(null);
  const top = Math.max(60, ...work.values(), ...capacity.values()) * 1.12;
  const { ref } = useCanvas((g, w, h) => {
    const base = h - 6;
    const y = (v: number) => base - (v / top) * (base - 8);
    g.font = `11px ${FONT}`;
    const step = [1, 2, 4, 5, 8, 10, 20, 40, 50, 80, 100, 200, 400, 800].find((s) => (top / 60) / s <= 4) ?? 1000;
    for (let v = 0; v <= top / 60; v += step) {
      g.fillStyle = c.line;
      g.fillRect(0, Math.round(y(v * 60)), w, 1);
    }
    const i0 = Math.floor(left / CELL), i1 = Math.min(buckets.length, Math.ceil((left + w) / CELL));
    for (let i = i0; i < i1; i++) {
      const v = work.get(i) ?? 0, cap = capacity.get(i) ?? 0;
      const x = i * CELL - left + CELL / 2 - 12;
      if (v) {
        const normal = Math.min(v, cap);
        g.fillStyle = c.s1;
        if (normal > 0) g.fillRect(x, y(normal), 24, base - y(normal));
        g.fillStyle = c.bad;
        if (v > cap) g.fillRect(x, y(v), 24, Math.max(1, y(normal) - y(v) - (normal > 0 ? 2 : 0)));
        else if (over.has(i)) g.fillRect(x, y(v) - 5, 24, 3);
      }
      if (i === tip) {
        g.strokeStyle = c.ink;
        g.strokeRect(x - 2.5, y(Math.max(v, cap)) - 7.5, 29, base - y(Math.max(v, cap)) + 8);
      }
    }
    g.strokeStyle = c.soft;
    g.lineWidth = 1.5;
    g.beginPath();
    for (let i = i0; i < i1; i++) {
      const cy = y(capacity.get(i) ?? 0);
      if (i === i0) g.moveTo(i * CELL - left, cy);
      else g.lineTo(i * CELL - left, cy);
      g.lineTo((i + 1) * CELL - left, cy);
    }
    g.stroke();
    g.fillStyle = c.soft;
    g.textBaseline = "bottom";
    for (let v = step; v <= top / 60; v += step) g.fillText(`${v}h`, 3, y(v * 60) - 1);
  });
  return (
    <section aria-label={`Work of ${name}`} className="flex h-40 shrink-0 border-t-2 border-line bg-panel">
      <div className="shrink-0 p-3" style={{ width: `calc(${split}% + 3px)` }}>
        <div className="font-semibold">{name}</div>
        <div className="text-soft">Up to {percent(max * 100)} available</div>
        <ul className="mt-3 flex flex-col gap-1">
          <li className="flex items-center gap-2"><span className="h-3 w-3" style={{ background: c.s1 }} />Work within capacity</li>
          <li className="flex items-center gap-2"><span className="h-3 w-3" style={{ background: c.bad }} />Overallocated</li>
          <li className="flex items-center gap-2"><span className="h-0.5 w-3" style={{ background: c.soft }} />Capacity</li>
        </ul>
      </div>
      <div className="relative min-w-0 grow overflow-hidden border-l border-line"
        onPointerMove={(e) => setTip(Math.floor((e.clientX - e.currentTarget.getBoundingClientRect().left + left) / CELL))}
        onPointerLeave={() => setTip(null)}>
        <canvas ref={ref} role="img" aria-label={`Work of ${name} against capacity. The table above holds the numbers.`} />
        {tip !== null && buckets[tip] !== undefined && (
          <div className="pointer-events-none absolute top-2 right-3 rounded border border-line bg-panel px-2 py-1 shadow">
            <strong>{unit === "day" ? day(buckets[tip]) : heads(buckets[tip], unit).reverse().join(", ")}</strong><br />
            Work {short(work.get(tip) ?? 0)} of {short(capacity.get(tip) ?? 0)}{over.has(tip) ? ", overallocated" : ""}
          </div>
        )}
      </div>
      <div className="w-3.5 shrink-0" />
    </section>
  );
}
