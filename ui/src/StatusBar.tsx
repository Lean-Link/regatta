import { show } from "./actions";
import { stopRecording } from "./macros";
import { Icon } from "./parts/Icon";
import { FILTERS } from "./rows";
import { ZOOMS } from "./scale";
import { run, setUi, useDoc, useUi, type ViewId } from "./store";
import { day } from "./format";

export function StatusBar() {
  const doc = useDoc();
  const ui = useUi();
  const views: [ViewId, string, string][] = [
    ["gantt", "Gantt Chart", "gantt"], ["taskUsage", "Task Usage", "usage"], ["network", "Network Diagram", "network"],
    ["calendar", "Calendar", "calendar"], ["resourceSheet", "Resource Sheet", "people"],
    ["teamPlanner", "Team Planner", "team"], ["reports", "Reports", "chart"],
  ];
  const manual = doc.properties.newTasksManual;
  const over = doc.overallocated.length;
  const zoom = (n: number) => setUi({ zoom: Math.max(0, Math.min(ZOOMS.length - 1, n)) });
  return (
    <footer className="flex h-6 shrink-0 items-center gap-3 border-t border-line bg-raised px-2 whitespace-nowrap">
      <span>{doc.tasks.length === 1 ? "1 task" : `${doc.tasks.length} tasks`}</span>
      {ui.sel.length > 1 && <span>{ui.sel.length} selected</span>}
      {ui.recording !== null && (
        <button type="button" className="flex items-center gap-1 rounded bg-sel px-1.5" title="Stop recording and keep the macro" onClick={() => void stopRecording()}>
          <span aria-hidden className="h-2 w-2 rounded-sm bg-bad" />Recording a macro: {ui.recording === 1 ? "1 step" : `${ui.recording} steps`}. Stop Recording
        </button>
      )}
      <button type="button" className="rounded px-1 hover:bg-hover" title="Change how new tasks are scheduled"
        onClick={() => void run("setProperties", { properties: { newTasksManual: !manual } })}>
        New Tasks: {manual ? "Manually" : "Auto"} Scheduled
      </button>
      <span className="text-soft">Finish {day(doc.finish)}</span>
      {over > 0 && <span className="flex items-center gap-1"><Icon name="warn" size={13} />{over === 1 ? "1 resource" : `${over} resources`} overallocated</span>}
      {doc.warnings.length > 0 && (
        <button type="button" className="flex items-center gap-1 rounded px-1 hover:bg-hover" onClick={() => setUi({
          dialog: {
            kind: "message", title: "Schedule warnings",
            lines: doc.warnings.map((w) => `${doc.byUid.get(w.task)?.calc.id ?? ""} ${doc.byUid.get(w.task)?.name ?? ""}: ${w.message}`),
          },
        })}>
          <Icon name="warn" size={13} />{doc.warnings.length === 1 ? "1 warning" : `${doc.warnings.length} warnings`}
        </button>
      )}
      {(ui.filter !== "all" || Object.keys(ui.columnFilters).length > 0) && (
        <button type="button" className="flex items-center gap-1 rounded bg-sel px-1.5" title="Clear the filter"
          onClick={() => setUi({ filter: "all", columnFilters: {} })}>
          <Icon name="filter" size={12} />{ui.filter !== "all" ? FILTERS[ui.filter].name : "Filtered"} ✕
        </button>
      )}
      <span className="grow" />
      <div className="flex">
        {views.map(([id, label, icon]) => (
          <button key={id} type="button" title={label} aria-label={label} aria-pressed={ui.view === id}
            className={`flex h-5.5 w-7 items-center justify-center rounded ${ui.view === id ? "bg-sel" : "hover:bg-hover"}`}
            onClick={() => show(id)}><Icon name={icon} size={15} /></button>
        ))}
      </div>
      <div className="flex items-center gap-1">
        <button type="button" className="rounded px-1.5 hover:bg-hover" aria-label="Zoom out" onClick={() => zoom(ui.zoom - 1)}>−</button>
        <input type="range" min={0} max={ZOOMS.length - 1} value={ui.zoom} aria-label="Timescale zoom" aria-valuetext={ZOOMS[ui.zoom].name}
          className="w-24 accent-(--accent)" onChange={(e) => zoom(Number(e.target.value))} />
        <button type="button" className="rounded px-1.5 hover:bg-hover" aria-label="Zoom in" onClick={() => zoom(ui.zoom + 1)}>+</button>
      </div>
    </footer>
  );
}
