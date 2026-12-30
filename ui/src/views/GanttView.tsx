import { useEffect, useMemo, useRef, useState } from "react";
import { Indicator } from "../parts/Indicator";
import { allOnTimeline, copySel, cutSel, deleteSel, fill, info, insertTask, onSel, paint, pasteTasks, rereadOutside, setSel, toggleSubproject, toggleTimeline } from "../actions";
import { FIXED_ON_SUMMARY, shownColumns, type Column } from "../columns";
import { day, duration, percent } from "../format";
import { Grid, type GridColumn, WRAPPED } from "../parts/Grid";
import { Icon } from "../parts/Icon";
import { Items, Popup, type Item } from "../parts/Menu";
import { sheetRows, Split, type Pane } from "../parts/Split";
import { FILTERS, visibleRows, type Row } from "../rows";
import { get, run, setUi, toast, useDoc, useUi } from "../store";
import { borderEvery, borderOf, css, textOf } from "../styles";
import type { Doc, OutsideTask, Task, Uid } from "../types";
import { Details } from "./Details";
import { Inspector } from "./Inspector";
import { GanttChart } from "./GanttChart";
import { Timeline } from "./Timeline";

export function GanttView() {
  const doc = useDoc();
  const ui = useUi();
  // Whatever changes the plan may move a subproject, so the tasks shown under it are read again.
  const open = Object.keys(ui.outside).length > 0;
  const seen = useRef(doc.version);
  useEffect(() => {
    if (open && seen.current !== doc.version) void rereadOutside();
    seen.current = doc.version;
  }, [doc.version]);
  const rows = useRows(doc);
  return (
    <>
      {ui.timeline && doc.tasks.length > 0 && <Timeline />}
      <div className="flex min-h-0 grow">
        {ui.inspect && <Inspector />}
        <div className="flex min-w-0 grow flex-col">
          <Split rows={sheetRows(rows.length)} left={(p) => <TaskSheet rows={rows} pane={p} />} right={(p) => <GanttChart rows={rows} pane={p} />}
            below={ui.details && <Details rows={rows} />} />
        </div>
      </div>
    </>
  );
}

function useRows(doc: Doc): Row[] {
  const ui = useUi();
  return useMemo(() => visibleRows(doc, ui), [doc, ui.filter, ui.columnFilters, ui.group, ui.sort, ui.summaries, ui.projectSummary, ui.outside]);
}

/** What a row of another plan's task shows in a column: the few things read from that plan's file. */
function outsideText(column: string, o: OutsideTask, d: Doc): string {
  switch (column) {
    case "name": return o.name;
    case "duration": return o.milestone ? duration(0, d.properties) : duration(o.duration, d.properties);
    case "start": return day(o.start);
    case "finish": return day(o.finish);
    case "percentComplete": return percent(o.percentComplete);
    default: return "";
  }
}

function indicators(t: Task, d: Doc): [string, string][] {
  const out: [string, string][] = [];
  if (t.calc.percentComplete >= 100) out.push(["check", `Completed${t.actualFinish ? ` on ${day(t.actualFinish)}` : ""}.`]);
  if (t.calc.deadlineMissed) out.push(["warn", `Finishes after its deadline, ${day(t.deadline)}.`]);
  if (t.calc.conflict) out.push(["warn", "Its dates break a link or a date constraint."]);
  if (t.calc.overallocated) out.push(["flame", "Someone on this task is overallocated."]);
  if (t.constraint !== "ASAP" && t.constraint !== "ALAP") out.push(["calendar", `Date constraint: ${t.constraint} ${day(t.constraintDate)}`]);
  if (t.calendarUid !== null) out.push(["clock", `Uses the calendar ${d.calendars.find((c) => c.uid === t.calendarUid)?.name}.`]);
  if (!t.active) out.push(["inactive", "Inactive: it does not affect the schedule."]);
  if (t.notes) out.push(["notes", t.notes]);
  if (t.hyperlink) out.push(["link", t.hyperlink]);
  if (t.subproject) {
    out.push(["project", `Subproject: stands for the plan in ${t.subproject.path} (${t.subproject.tasks} ${t.subproject.tasks === 1 ? "task" : "tasks"}, ${day(t.subproject.start)} to ${day(t.subproject.finish)} there).`]);
  }
  return out;
}


export function TaskSheet({ rows, pane }: { rows: Row[]; pane: Pane }) {
  const doc = useDoc();
  const ui = useUi();
  const anchor = useRef(0);
  const [filter, setFilter] = useState<{ column: Column; x: number; y: number } | null>(null);
  const columns = shownColumns(ui.table, ui.columns, doc);
  const task = (r: number) => {
    const row = rows[r];
    return row?.kind === "task" ? row.task : undefined;
  };
  const chosen = new Set(ui.sel);
  const marked = ui.highlight === "none" ? null : FILTERS[ui.highlight].test;

  const name = (r: number) => {
    const row = rows[r];
    if (!row) return null;
    if (row.kind === "group") return <span className="truncate font-semibold">{row.label} ({row.count})</span>;
    if (row.kind === "outside") {
      const o = row.task;
      return (
        <div className="flex min-w-0 items-center text-soft" style={{ paddingLeft: row.depth * 14 + 16 }}>
          <span title={`${o.name} (in the other plan; change it there)`} className={`truncate pr-1 ${o.summary ? "font-semibold" : ""} ${o.active ? "" : "line-through"}`}>{o.name}</span>
        </div>
      );
    }
    const t = row.task;
    const opened = !!ui.outside[t.uid];
    return (
      <div className="flex min-w-0 items-center" style={{ paddingLeft: row.depth * 14 }}>
        {t.calc.summary && t.uid !== 0 ? (
          <button type="button" tabIndex={-1} aria-label={t.collapsed ? "Expand" : "Collapse"} className="mr-0.5 w-4 shrink-0 text-soft hover:text-ink"
            onMouseDown={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}
            onClick={() => void run("collapse", { on: !t.collapsed, uids: [t.uid] })}>
            {t.collapsed ? "▸" : "▾"}
          </button>
        ) : t.subproject ? (
          <button type="button" tabIndex={-1} aria-label={opened ? "Hide the subproject's tasks" : "Show the subproject's tasks"} className="mr-0.5 w-4 shrink-0 text-soft hover:text-ink"
            onMouseDown={(e) => e.stopPropagation()} onDoubleClick={(e) => e.stopPropagation()}
            onClick={() => void toggleSubproject(t.uid)}>
            {opened ? "▾" : "▸"}
          </button>
        ) : <span className="w-4 shrink-0" />}
        <span title={t.name} className={`${ui.fields.name?.wrapText ? WRAPPED : "truncate"} pr-1 ${t.calc.summary ? "font-semibold" : ""} ${t.active ? "" : "text-soft line-through"}`}>
          {ui.outlineNumbers && <span className="mr-1.5 text-soft">{t.calc.outline}</span>}{t.name}
        </span>
      </div>
    );
  };

  const grid: GridColumn[] = columns.map((c) => ({
    ...c,
    width: ui.widths[c.id] ?? c.width,
    // Field Settings: a title of the user's own, and where the title and the cells stand.
    title: ui.fields[c.id]?.title || c.title,
    align: ui.fields[c.id]?.alignData, titleAlign: ui.fields[c.id]?.alignTitle, oneLine: ui.fields[c.id]?.wrap === false,
    wrapText: ui.fields[c.id]?.wrapText,
    text: (r) => {
      const t = task(r);
      const row = rows[r];
      return t ? c.text(t, doc) : row?.kind === "outside" ? outsideText(c.id, row.task, doc) : "";
    },
    node: c.id === "name" ? name
      : c.id === "indicators" ? (r) => {
        const t = task(r);
        return t && (
          <div className="flex gap-0.5">
            {indicators(t, doc).slice(0, 3).map(([icon, text], i) => (
              <span key={i} title={text} aria-label={text} role="img" className={icon === "warn" || icon === "flame" ? "text-bad" : "text-soft"}>
                <Icon name={icon} size={13} />
              </span>
            ))}
          </div>
        );
      }
      : c.id === "mode" ? (r) => {
        const t = task(r);
        return t && <span title={c.text(t, doc)} aria-label={c.text(t, doc)} role="img" className="text-soft"><Icon name={t.mode} size={15} /></span>;
      }
      // Graphical indicators: a picture in place of the value, which the pointer still reads out.
      : c.image ? (r) => {
        const t = task(r);
        const image = t && c.image!(t, doc);
        return image ? <Indicator image={image} text={c.text(t!, doc)} /> : null;
      } : undefined,
    editable: (r) => {
      const t = task(r);
      if (!t) return !rows[r] && !!c.field && !c.options;
      return t.uid !== 0 && !!c.field && !(t.calc.summary && FIXED_ON_SUMMARY.includes(c.id));
    },
  }));

  const move = (row: number, col: number, how: { range: boolean; toggle: boolean }) => {
    const uid = task(row)?.uid;
    let sel = uid ? [uid] : [];
    if (how.range) {
      const [a, b] = [Math.min(anchor.current, row), Math.max(anchor.current, row)];
      sel = rows.slice(a, b + 1).flatMap((r) => (r.kind === "task" && r.task.uid ? [r.task.uid] : []));
    } else anchor.current = row;
    if (how.toggle && uid) sel = chosen.has(uid) ? ui.sel.filter((u) => u !== uid) : [...ui.sel, uid];
    // Format Painter: the cell that is clicked takes the format that was picked up.
    if (ui.painter && uid && columns[col]) void paint(uid, columns[col].id);
    setUi({ row, col, sel });
  };

  const commit = async (row: number, column: string, text: string) => {
    const c = columns.find((x) => x.id === column);
    const t = task(row);
    if (!c?.field) return;
    const value = c.options === undefined ? text : text === "true" ? true : text === "false" ? false : text;
    if (t) return void run("setField", { uid: t.uid, field: c.field, value });
    if (!text.trim()) return;
    // Typing in an empty row makes a new task there.
    const before = new Set(doc.byUid.keys());
    if (!(await run("addTask", { index: doc.tasks.length, name: column === "name" ? text : undefined }))) return;
    const added = get().doc?.tasks.find((x) => !before.has(x.uid));
    if (added && column !== "name") await run("setField", { uid: added.uid, field: c.field, value });
  };

  const keys = (e: React.KeyboardEvent): boolean => {
    const ctrl = e.ctrlKey || e.metaKey;
    if (e.altKey && e.shiftKey && e.key === "ArrowRight") void onSel("indent");
    else if (e.altKey && e.shiftKey && e.key === "ArrowLeft") void onSel("outdent");
    else if (e.altKey && e.shiftKey && (e.key === "+" || e.key === "-" || e.key === "_")) {
      void run("collapse", { on: e.key !== "+", uids: ui.sel });
    } else if (e.key === "Escape" && ui.painter) setUi({ painter: null });
    else if (e.key === "Insert") void insertTask();
    else if (e.key === "Delete") void deleteSel();
    else if (ctrl && e.key.toLowerCase() === "c") copySel();
    else if (ctrl && e.key.toLowerCase() === "x") cutSel();
    else if (ctrl && e.key.toLowerCase() === "v") void pasteTasks();
    else if (ctrl && e.key.toLowerCase() === "d") {
      e.preventDefault();
      void fill();
    }
    else if (ctrl && e.key.toLowerCase() === "a") {
      setUi({ sel: rows.flatMap((r) => (r.kind === "task" && r.task.uid ? [r.task.uid] : [])) });
    } else if (e.key === "Escape") setUi({ sel: [], copied: [], cut: false });
    else return false;
    return true;
  };

  const drag = (from: number, to: number) => {
    const t = task(from);
    if (!t?.uid) return;
    if (ui.sort !== "id" || ui.group !== "none") return toast("Clear the sort and group first, then move rows.", true);
    const before = task(to);
    const index = before ? doc.tasks.findIndex((x) => x.uid === before.uid) : doc.tasks.length;
    void run("moveTasks", { uids: [t.uid], index });
  };

  return (
    <>
      <Grid label="Tasks" columns={grid} count={sheetRows(rows.length)} top={pane.top} height={pane.height} row={ui.row} col={ui.col}
        number={(r) => {
          const t = task(r);
          return t ? String(t.calc.id) : "";
        }}
        selected={(r) => {
          const t = task(r);
          return !!t && chosen.has(t.uid);
        }}
        rowStyle={(r) => {
          const t = task(r);
          return t && css(textOf(t, doc));
        }}
        cellStyle={(r, id) => css(task(r)?.formats?.[id])}
        headStyle={css(doc.properties.styles?.text?.titles)}
        rowLine={borderOf(doc.properties.styles, "sheetRows", "Bottom")} rowLineEvery={borderEvery(doc.properties.styles, "sheetRows")} cellLine={borderOf(doc.properties.styles, "sheetColumns", "Right")}
        rowClass={(r) => {
          const t = task(r);
          if (!t) return rows[r] ? "bg-raised!" : "";
          return `${marked?.(t, doc) && !chosen.has(t.uid) ? "bg-mark!" : ""} ${ui.cut && ui.copied.includes(t.uid) ? "opacity-50" : ""}`;
        }}
        onMove={move} onReveal={pane.reveal} onCommit={commit} onKey={keys} onDragRow={drag}
        onWidth={(id, width) => setUi({ widths: { ...ui.widths, [id]: width } })}
        onHeadMenu={(column) => setUi({ dialog: { kind: "fieldSettings", column } })}
        onOpen={(r) => {
          const uid = task(r)?.uid;
          if (uid) setUi({ dialog: { kind: "task", uid } });
        }}
        onContext={(_, x, y) => setUi({ menu: { x, y } })}
        filterFor={ui.autofilter ? (id) => ({
          on: !!ui.columnFilters[id],
          open: (x, y) => {
            const column = columns.find((c) => c.id === id);
            if (column) setFilter({ column, x, y });
          },
        }) : undefined} />
      {filter && <AutoFilter {...filter} onClose={() => setFilter(null)} />}
    </>
  );
}

function AutoFilter({ column, x, y, onClose }: { column: Column; x: number; y: number; onClose: () => void }) {
  const doc = useDoc();
  const ui = useUi();
  const values = useMemo(() => {
    const seen = new Map<string, number | string>();
    for (const t of doc.tasks) {
      const text = column.text(t, doc);
      if (!seen.has(text)) seen.set(text, column.key?.(t) ?? text);
    }
    return [...seen].sort((a, b) => (a[1] < b[1] ? -1 : a[1] > b[1] ? 1 : 0)).map((v) => v[0]);
  }, []);
  const [on, setOn] = useState(new Set(ui.columnFilters[column.id] ?? values));
  const [find, setFind] = useState("");
  const shown = values.filter((v) => v.toLowerCase().includes(find.toLowerCase()));
  const apply = () => {
    const { [column.id]: _, ...rest } = ui.columnFilters;
    const picked = find ? shown.filter((v) => on.has(v)) : [...on];
    setUi({ columnFilters: picked.length === values.length ? rest : { ...rest, [column.id]: picked } });
    onClose();
  };
  return (
    <Popup x={x} y={y} onClose={onClose}>
      <div className="w-60 p-2">
        <input className="field w-full" placeholder={`Search ${column.title}`} value={find} onChange={(e) => setFind(e.target.value)} />
        <label className="mt-2 flex items-center gap-2 px-1">
          <input type="checkbox" checked={shown.every((v) => on.has(v))}
            onChange={(e) => setOn(new Set(e.target.checked ? [...on, ...shown] : [...on].filter((v) => !shown.includes(v))))} />
          (Select All)
        </label>
        <div className="my-1 max-h-56 overflow-y-auto border-y border-line py-1">
          {shown.map((v) => (
            <label key={v} className="flex items-center gap-2 px-1 py-0.5">
              <input type="checkbox" checked={on.has(v)} onChange={(e) => {
                const next = new Set(on);
                if (e.target.checked) next.add(v);
                else next.delete(v);
                setOn(next);
              }} />
              <span className="truncate">{v || "(Blank)"}</span>
            </label>
          ))}
        </div>
        <div className="flex justify-end gap-2 pt-1">
          <button type="button" className="btn primary" onClick={apply}>Apply</button>
          <button type="button" className="btn" onClick={onClose}>Cancel</button>
        </div>
      </div>
    </Popup>
  );
}

/** The right-click menu of a task, in the sheet and the chart. */
export function TaskMenu() {
  const ui = useUi();
  const doc = useDoc();
  if (!ui.menu) return null;
  const close = () => setUi({ menu: null });
  const none = !ui.sel.length;
  const first: Uid | undefined = ui.sel[0];
  const active = first === undefined || doc.byUid.get(first)?.active !== false;
  const one = first === undefined ? undefined : doc.byUid.get(first);
  const splitOff = !one || one.calc.summary || one.calc.milestone;
  const items: Item[] = [
    { label: "Cut", icon: "cut", keys: "Ctrl+X", off: none, run: cutSel },
    { label: "Copy", icon: "copy", keys: "Ctrl+C", off: none, run: copySel },
    { label: "Paste", icon: "paste", keys: "Ctrl+V", off: !ui.copied.length, run: () => void pasteTasks() },
    "-",
    { label: "Insert Task", icon: "task", keys: "Ins", run: () => void insertTask() },
    { label: "Delete Task", icon: "trash", keys: "Del", off: none, run: () => void deleteSel() },
    { label: active ? "Inactivate Task" : "Activate Task", icon: "inactive", off: none, run: () => void setSel({ active: !active }) },
    "-",
    { label: "Indent", icon: "indent", keys: "Alt+Shift+→", off: none, run: () => void onSel("indent") },
    { label: "Outdent", icon: "outdent", keys: "Alt+Shift+←", off: none, run: () => void onSel("outdent") },
    { label: "Link", icon: "link", keys: "Ctrl+F2", off: ui.sel.length < 2, run: () => void onSel("link") },
    { label: "Unlink", icon: "unlink", keys: "Ctrl+Shift+F2", off: none, run: () => void onSel("unlink") },
    "-",
    { label: "Split Task…", icon: "split", off: splitOff, run: () => setUi({ dialog: { kind: "split", uid: first! } }) },
    { label: "Assign Resources…", icon: "assign", off: none, run: () => setUi({ dialog: { kind: "assign" } }) },
    { label: allOnTimeline() ? "Remove from Timeline" : "Add to Timeline", icon: "timeline", off: none, run: () => void toggleTimeline() },
    { label: "Notes…", icon: "notes", off: none, run: () => info("Notes") },
    { label: "Information…", icon: "info", keys: "Shift+F2", off: none, run: () => info() },
  ];
  return <Popup {...ui.menu} onClose={close}><Items items={items} onClose={close} /></Popup>;
}
