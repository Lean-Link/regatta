import { useState, type ReactNode } from "react";
import {
  allOnTimeline, armPainter, cellFormat, copySel, cutSel, deleteSel, fill, gantt, info, insertTask, level, levelSelection, nextOverallocation, onSel, pasteTasks, refreshPool, save, selected,
  formatSel, insertSubproject, openSubproject, setSel, shift, show, toggleTimeline, updateSubprojects, weekDays,
} from "./actions";
import { BIG, Flat, Menu, SMALL, type Item } from "./parts/Menu";
import { TellMe } from "./parts/TellMe";
import { Icon } from "./parts/Icon";
import { shownColumns, TABLES } from "./columns";
import { day } from "./format";
import { FILTERS, GROUPS, SORTS } from "./rows";
import { ZOOMS } from "./scale";
import { compareProjects } from "./compare";
import { newReport, reportsOf } from "./reports";
import { PALETTE, FONTS, FONT_SIZES, GANTT_STYLES, PATHS, darker, hasGanttStyle, withGanttStyle } from "./styles";
import { run, setUi, toast, useDoc, useUi, type ReportId, type TabId, type Ui, type ViewId } from "./store";
import { cycled, DRAWING_KINDS, isLine, ordered, ORDERS } from "./drawings";
import { inDesktop } from "./api";
import { stopRecording } from "./macros";
import { arrangeAll, bringToFront, hideWindow, planNumber, useOtherWindows, windowName, windowNumber } from "./windows";

const TABS: TabId[] = ["Task", "Resource", "Report", "Project", "View", "Format", "Help"];

function Group({ name, children }: { name: string; children: ReactNode }) {
  return (
    <div role="group" aria-label={name} className="flex shrink-0 flex-col border-r border-line px-1.5">
      <div className="flex h-[70px] items-start gap-0.5">{children}</div>
      <div className="mt-auto pb-0.5 text-center text-[11px] text-soft">{name}</div>
    </div>
  );
}
const Column = ({ children }: { children: ReactNode }) => <div className="flex flex-col">{children}</div>;

/** The colours the Font group offers for a cell's text and background. */
const COLOURS: [string, string][] = [
  ["Red", "#d9534f"], ["Orange", "#e08a3c"], ["Yellow", "#d9b441"], ["Green", "#5fa55a"],
  ["Teal", "#4fa9a0"], ["Blue", "#5b8fd1"], ["Purple", "#9d7fc1"], ["Grey", "#7d8a97"],
];

function Button({ icon, label, run, big, on, off, tip }: {
  icon: string; label: string; run: () => unknown; big?: boolean; on?: boolean; off?: boolean; tip?: string;
}) {
  return (
    <button type="button" title={tip ?? label} aria-pressed={on} disabled={off}
      className={`${big ? BIG : SMALL} ${on ? "bg-sel" : ""}`}
      style={big && label.length > 18 ? { width: 92 } : undefined} onClick={() => void run()}>
      <Icon name={icon} size={big ? 24 : 15} />
      <span className={big ? "text-center leading-tight" : "whitespace-nowrap"}>{label}</span>
    </button>
  );
}

export const VIEWS: [ViewId, string, string][] = [
  ["gantt", "Gantt Chart", "gantt"], ["tracking", "Tracking Gantt", "tracking"], ["taskUsage", "Task Usage", "usage"],
  ["network", "Network Diagram", "network"], ["calendar", "Calendar", "calendar"],
  ["resourceSheet", "Resource Sheet", "people"], ["resourceUsage", "Resource Usage", "histogram"],
  ["teamPlanner", "Team Planner", "team"], ["reports", "Reports", "chart"],
];
const viewItems = (now: ViewId): Item[] =>
  VIEWS.map(([id, label, icon]) => ({ label, icon, on: now === id || undefined, run: () => show(id) }));

const choice = (all: Record<string, string>, now: string, key: keyof Ui): (() => Item[]) => () =>
  Object.entries(all).map(([id, label]) => ({ label, on: id === now, run: () => setUi({ [key]: id }) }));
const names = (o: Record<string, { name: string }>) =>
  Object.fromEntries(Object.entries(o).map(([k, v]) => [k, v.name]));

export function Ribbon() {
  const doc = useDoc();
  const ui = useUi();
  const none = ui.sel.length === 0;
  const windows = useOtherWindows();
  const drawings = doc.properties.drawings ?? [];
  const drawing = ui.drawing === null ? undefined : drawings[ui.drawing];
  // While the search box is in use, every tab is drawn once more out of sight for it to read.
  const [asking, setAsking] = useState(false);
  const chart = ui.view === "gantt" || ui.view === "tracking";
  const sel = ui.sel.map((u) => doc.byUid.get(u)).filter((t) => t !== undefined);
  const body: Record<TabId, () => ReactNode> = {
    Help: () => (
      <Group name="Help">
        <Button big icon="info" label="Help" tip="Help: how to do things, with a search box (F1)" run={() => setUi({ dialog: { kind: "help" } })} />
        <Button big icon="keyboard" label="Keyboard Shortcuts" tip="Keyboard Shortcuts: what the keys and the mouse do" run={() => setUi({ dialog: { kind: "shortcuts" } })} />
        <Button big icon="project" label="About" tip="About: the version of Regatta and its licence" run={() => setUi({ dialog: { kind: "about" } })} />
      </Group>
    ),
    Task: () => (
      <>
        <Group name="View"><Menu big icon="gantt" label="View" items={() => viewItems(ui.view)} /></Group>
        <Group name="Clipboard">
          <Button big icon="paste" label="Paste" off={!ui.copied.length} run={pasteTasks} />
          <Column>
            <Button icon="cut" label="Cut" off={none} run={cutSel} />
            <Button icon="copy" label="Copy" off={none} run={copySel} />
            <Button icon="trash" label="Delete" off={none} run={deleteSel} />
          </Column>
          <Column>
            <Button icon="painter" label="Format Painter" on={!!ui.painter} off={!ui.painter && (none || !chart)}
              tip="Format Painter: picks up the format of the current cell; the next cell you click takes it" run={armPainter} />
          </Column>
        </Group>
        <Group name="Font">
          {(() => {
            // A button is on only when every selected cell has it, so one press makes mixed cells alike.
            const now = (chart && cellFormat()?.common) || {};
            // The two lists show the font and size of the current cell, as in Microsoft Project, whatever else is selected.
            const here = (chart && cellFormat()?.style) || {};
            const off = none || !chart;
            const colours = (key: "color" | "background", none: string): Item[] => [
              { label: none, on: !now[key], off, run: () => void formatSel({ [key]: null }) },
              "-",
              ...COLOURS.map(([label, hex]): Item => ({ label, on: now[key] === hex, off, run: () => void formatSel({ [key]: hex }) })),
            ];
            return (
              <>
                <Column>
                  <select aria-label="Font" title="Font" disabled={off} value={here.font ?? ""}
                    className="h-[22px] w-32 rounded border border-line bg-panel px-1 disabled:opacity-40"
                    onChange={(e) => void formatSel({ font: e.target.value || null })}>
                    <option value="">(Default font)</option>
                    {[...new Set([...FONTS, ...(here.font ? [here.font] : [])])].map((f) => <option key={f} value={f}>{f}</option>)}
                  </select>
                  <select aria-label="Font Size" title="Font Size" disabled={off} value={here.size ?? ""}
                    className="h-[22px] w-32 rounded border border-line bg-panel px-1 disabled:opacity-40"
                    onChange={(e) => void formatSel({ size: Number(e.target.value) || null })}>
                    <option value="">(Default size)</option>
                    {[...new Set([...FONT_SIZES, ...(here.size ? [here.size] : [])])].sort((a, b) => a - b).map((n) => <option key={n} value={n}>{n}</option>)}
                  </select>
                </Column>
                <Column>
                  <Button icon="bold" label="Bold" on={!!now.bold} off={off} run={() => formatSel({ bold: !now.bold })} />
                  <Button icon="italic" label="Italic" on={!!now.italic} off={off} run={() => formatSel({ italic: !now.italic })} />
                  <Button icon="underline" label="Underline" on={!!now.underline} off={off} run={() => formatSel({ underline: !now.underline })} />
                </Column>
                <Column>
                  <Menu icon="fontColor" label="Font Colour" on={!!now.color} items={() => colours("color", "Automatic")} />
                  <Menu icon="fillColor" label="Background Colour" on={!!now.background} items={() => colours("background", "No Colour")} />
                </Column>
              </>
            );
          })()}
        </Group>
        <Group name="Schedule">
          <Column>
            <div className="flex">
              {[0, 25, 50, 75, 100].map((n) => (
                <button key={n} type="button" disabled={none} title={`Set to ${n}% complete`}
                  className="h-[22px] rounded px-1 tabular-nums hover:bg-hover disabled:opacity-40"
                  onClick={() => void setSel({ percentComplete: n })}>{n}%</button>
              ))}
            </div>
            <div className="flex">
              <Button icon="outdent" label="Outdent" off={none} tip="Outdent (Alt+Shift+Left)" run={() => onSel("outdent")} />
              <Button icon="indent" label="Indent" off={none} tip="Indent (Alt+Shift+Right)" run={() => onSel("indent")} />
            </div>
            <div className="flex">
              <Button icon="link" label="Link" off={ui.sel.length < 2} tip="Link the selected tasks (Ctrl+F2)" run={() => onSel("link")} />
              <Button icon="unlink" label="Unlink" off={none} tip="Unlink (Ctrl+Shift+F2)" run={() => onSel("unlink")} />
            </div>
          </Column>
          <Column>
            <Button icon="split" label="Split Task" off={none || !sel[0] || sel[0].calc.summary || sel[0].calc.milestone}
              tip="Stop the task for a while, or join its parts again" run={() => setUi({ dialog: { kind: "split", uid: ui.sel[0] } })} />
            <Button icon="track" label="Mark on Track" off={none} run={() => onSel("markOnTrack")} />
            <Button icon="inactive" label={sel[0]?.active === false ? "Activate" : "Inactivate"} off={none}
              run={() => setSel({ active: sel[0]?.active === false })} />
          </Column>
        </Group>
        <Group name="Tasks">
          <Button big icon="manual" label="Manually Schedule" off={none} on={sel.length > 0 && sel.every((t) => t.mode === "manual")}
            run={() => setSel({ mode: "manual" })} />
          <Button big icon="auto" label="Auto Schedule" off={none} on={sel.length > 0 && sel.every((t) => t.mode === "auto")}
            run={() => setSel({ mode: "auto" })} />
          <Column>
            <Button icon="find" label="Inspect" on={ui.inspect} off={!chart}
              tip="Inspect: show beside the sheet what decides the selected task's dates, what is wrong with it and what can be done"
              run={() => setUi({ inspect: !ui.inspect })} />
            <Button icon="link" label="Respect Links" off={!sel.some((t) => t.mode === "manual")}
              tip="Respect Links: move the selected manually scheduled tasks to where their predecessors put them"
              run={() => run("respectLinks", { tasks: ui.sel })} />
            <Menu icon="move" label="Move" items={() => [
              { label: "Forward 1 Day", off: none, run: () => void shift(1) },
              { label: "Forward 1 Week", off: none, run: () => void shift(weekDays()) },
              { label: "Forward 4 Weeks", off: none, run: () => void shift(4 * weekDays()) },
              { label: "Forward, Custom…", off: none, run: () => setUi({ dialog: { kind: "moveTask", back: false } }) },
              { label: "Incomplete Parts to Status Date", off: none, run: () => void onSel("moveToStatus", { part: "incomplete" }) },
              "-",
              { label: "Back 1 Day", off: none, run: () => void shift(-1) },
              { label: "Back 1 Week", off: none, run: () => void shift(-weekDays()) },
              { label: "Back 4 Weeks", off: none, run: () => void shift(-4 * weekDays()) },
              { label: "Back, Custom…", off: none, run: () => setUi({ dialog: { kind: "moveTask", back: true } }) },
              { label: "Completed Parts to Status Date", off: none, run: () => void onSel("moveToStatus", { part: "completed" }) },
              "-",
              { label: "When Resources Are Available", off: sel.length !== 1, run: () => void run("reschedule", { uid: ui.sel[0] }) },
            ]} />
          </Column>
        </Group>
        <Group name="Insert">
          <Button big icon="task" label="Task" tip="Insert a task (Insert)" run={() => insertTask()} />
          <Column>
            <Button icon="summary" label="Summary" run={() => insertTask("summary")} />
            <Button icon="milestone" label="Milestone" run={() => insertTask("milestone")} />
          </Column>
        </Group>
        <Group name="Properties">
          <Button big icon="info" label="Information" off={none} tip="Task Information (Shift+F2)" run={() => info()} />
          <Column>
            <Button icon="notes" label="Notes" off={none} run={() => info("Notes")} />
            <Button icon="assign" label="Assign Resources" off={none} run={() => setUi({ dialog: { kind: "assign" } })} />
          </Column>
          <Column>
            <Button icon="details" label="Details" on={ui.details} off={!chart}
              tip="Details: show the selected task as a form under the chart" run={() => setUi({ details: !ui.details })} />
            <Button icon="timeline" label={allOnTimeline() ? "Remove from Timeline" : "Add to Timeline"} off={none} on={allOnTimeline()}
              tip="Show the selected tasks on the timeline above the chart, or take them off it" run={toggleTimeline} />
          </Column>
        </Group>
        <Group name="Editing">
          <Column>
            <Button icon="scroll" label="Scroll to Task" off={none || !chart} run={() => gantt.reveal(ui.sel[0])} />
            <Button icon="find" label="Find" tip="Find (Ctrl+F)" run={() => setUi({ dialog: { kind: "find" } })} />
          </Column>
          <Column>
            <Menu icon="down" label="Fill" items={() => [
              { label: "Down", keys: "Ctrl+D", off: ui.sel.length < 2 || !chart, run: () => void fill() },
              { label: "Up", off: ui.sel.length < 2 || !chart, run: () => void fill(true) },
            ]} />
            <Menu icon="clear" label="Clear" items={() => [
              { label: "Formatting", off: none || !chart, run: () => void formatSel(null) },
              { label: "Notes", off: none, run: () => void setSel({ notes: "" }) },
              { label: "Links", off: none, run: () => void setSel({ predecessors: "" }) },
              { label: "Resources", off: none, run: () => void setSel({ resourceNames: "" }) },
              { label: "Date constraint", off: none, run: () => void setSel({ constraint: "ASAP" }) },
              { label: "Progress", off: none, run: () => void setSel({ percentComplete: 0 }) },
            ]} />
          </Column>
        </Group>
      </>
    ),
    Resource: () => (
      <>
        <Group name="View">
          <Button big icon="team" label="Team Planner" on={ui.view === "teamPlanner"} run={() => show("teamPlanner")} />
          <Button big icon="people" label="Resource Sheet" on={ui.view === "resourceSheet"} run={() => show("resourceSheet")} />
          <Button big icon="histogram" label="Resource Usage" on={ui.view === "resourceUsage"} run={() => show("resourceUsage")} />
        </Group>
        <Group name="Assignments">
          <Button big icon="assign" label="Assign Resources" off={none} run={() => setUi({ dialog: { kind: "assign" } })} />
        </Group>
        <Group name="Insert">
          <Button big icon="addPerson" label="Add Resource" run={async () => {
            show("resourceSheet");
            const taken = new Set(doc.resources.map((r) => r.name));
            let name = "New Resource";
            for (let i = 2; taken.has(name); i++) name = `New Resource ${i}`;
            await run("setResourceField", { uid: null, field: "name", value: name });
          }} />
        </Group>
        <Group name="Share">
          <Menu big icon="pool" label="Resource Pool" on={!!doc.properties.pool} items={() => [
            { label: "Share Resources…", icon: "pool", run: () => setUi({ dialog: { kind: "sharing" } }) },
            "-",
            { label: "Refresh Resource Pool", off: !doc.properties.pool, run: () => void refreshPool() },
            { label: "Update Resource Pool (Save)", off: !doc.properties.pool, run: () => void save() },
          ]} />
        </Group>
        <Group name="Level">
          <Button big icon="level" label="Level All" off={!doc.assignments.length} run={() => level()} />
          <Column>
            <Button icon="levelSome" label="Level Selection" off={ui.sel.length < 2 || !doc.assignments.length} run={levelSelection}
              tip="Level Selection: level two or more selected tasks among themselves, as if no other task were there" />
            <Button icon="levelOne" label="Level Resource" off={!doc.resources.some((r) => r.kind === "work")}
              run={() => setUi({ dialog: { kind: "levelResource" } })} tip="Level Resource: level only the people you choose" />
            <Button icon="next" label="Next Overallocation" run={nextOverallocation} />
          </Column>
          <Column>
            <Button icon="options" label="Leveling Options" run={() => setUi({ dialog: { kind: "level" } })} />
            <Button icon="clear" label="Clear Leveling" run={() => setUi({ dialog: { kind: "clearLeveling" } })}
              tip="Clear Leveling: take back what leveling did, for the whole plan or for the selected tasks" />
          </Column>
        </Group>
      </>
    ),
    Report: () => {
      const reports: [ReportId, string, string][] = [
        ["overview", "Overview", "project"], ["cost", "Cost Overview", "money"], ["burndown", "Burndown", "burndown"],
        ["evm", "Earned Value", "curve"], ["milestones", "Milestones", "milestone"],
        ["resources", "Resource Overview", "people"], ["late", "Late Tasks", "late"],
      ];
      return (
        <>
          <Group name="Project">
            <Button big icon="copy" label="Compare Projects" on={ui.view === "reports" && !!ui.compare} run={compareProjects}
              tip="Compare Projects: choose another plan, such as an earlier version of this one, and see what differs" />
          </Group>
          <Group name="View Reports">
            {reports.map(([id, label, icon]) => (
              <Button key={id} big icon={icon} label={label} on={ui.view === "reports" && !ui.compare && ui.custom === null && ui.report === id}
                run={() => {
                  show("reports");
                  setUi({ report: id, custom: null, compare: null });
                }} />
            ))}
          </Group>
          <Group name="Custom Reports">
            <Menu big icon="chart" label="New Report" items={() => [
              { label: "Blank", run: () => void newReport("blank") },
              { label: "Chart", run: () => void newReport("chart") },
              { label: "Table", run: () => void newReport("table") },
            ]} />
            <Menu big icon="table" label="Custom" on={ui.view === "reports" && !ui.compare && ui.custom !== null} items={() => {
              const mine = reportsOf(doc);
              if (!mine.length) return [{ label: "No reports yet", off: true, run: () => {} }];
              return mine.map((r, i): Item => ({
                label: r.name, on: ui.view === "reports" && !ui.compare && ui.custom === i,
                run: () => {
                  show("reports");
                  setUi({ custom: i, compare: null });
                },
              }));
            }} />
          </Group>
          <Group name="Export">
            <Button big icon="table" label="Visual Reports" run={() => setUi({ dialog: { kind: "visualReports" } })}
              tip="Visual Reports: save the plan's figures as a table for a spreadsheet's pivot table or chart" />
          </Group>
        </>
      );
    },
    Project: () => (
      <>
        <Group name="Insert">
          <Button big icon="project" label="Subproject" run={() => void insertSubproject()}
            tip="Subproject: insert another plan as a task that takes its dates, cost and progress from that plan's file" />
          <Column>
            <Button icon="paste" label="Insert as Copy" run={() => void insertSubproject(true)}
              tip="Insert as Copy: bring another plan's tasks, people and work into this plan as its own, with no link to that plan's file" />
            <Button icon="calc" label="Update Subprojects" off={!doc.tasks.some((t) => t.subproject || t.outside?.length)} run={() => void updateSubprojects()}
              tip="Update Subprojects: read the files of the subprojects and of the links to other plans again" />
            <Button icon="open" label="Open Subproject" off={!doc.byUid.get(ui.sel[0])?.subproject} run={() => openSubproject(ui.sel[0])}
              tip="Open Subproject: open the plan the selected task stands for" />
          </Column>
          <Button big icon="link" label="Links Between Projects" off={!doc.byUid.get(ui.sel[0]) || !!doc.byUid.get(ui.sel[0])?.calc.summary}
            tip="Links Between Projects: make the selected task wait for a task of another plan" run={() => setUi({ dialog: { kind: "outsideLinks", uid: ui.sel[0] } })} />
        </Group>
        <Group name="Properties">
          <Button big icon="project" label="Project Information" run={() => setUi({ dialog: { kind: "project" } })} />
          <Button big icon="columns" label="Custom Fields" tip="Name the custom fields of tasks and resources, and give them a list of values or a formula" run={() => setUi({ dialog: { kind: "fields" } })} />
          <Menu big icon="outline" label="WBS" items={() => [
            { label: "Define Code…", run: () => setUi({ dialog: { kind: "wbsDefine" } }) },
            { label: "Renumber…", run: () => setUi({ dialog: { kind: "wbsRenumber" } }) },
          ]} />
          <Button big icon="clock" label="Change Working Time" run={() => setUi({ dialog: { kind: "calendar" } })} />
        </Group>
        <Group name="Schedule">
          <Button big icon="calc" label="Calculate Project" tip="Calculate (F9)" run={() => run("calculate")} />
          <Menu big icon="baseline" label="Set Baseline" items={() => [
            { label: "Set Baseline…", run: () => setUi({ dialog: { kind: "baseline", clear: false } }) },
            { label: "Clear Baseline…", run: () => setUi({ dialog: { kind: "baseline", clear: true } }) },
          ]} />
          <Button big icon="move" label="Move Project" run={() => setUi({ dialog: { kind: "move" } })} />
        </Group>
        <Group name="Status">
          <div className="flex h-full flex-col justify-center gap-1 px-1.5">
            <label className="text-soft" htmlFor="status-date">Status date</label>
            <input id="status-date" type="date" className="field" value={doc.properties.statusDate?.slice(0, 10) ?? ""}
              onChange={(e) => void run("setProperties", { properties: { statusDate: e.target.value } })} />
          </div>
          <Button big icon="track" label="Update Project" tip="Bring every task up to the status date"
            run={() => run("markOnTrack", { uids: doc.tasks.filter((t) => t.active).map((t) => t.uid) })} />
        </Group>
      </>
    ),
    View: () => (
      <>
        <Group name="Task Views">
          {VIEWS.slice(0, 5).map(([id, label, icon]) => (
            <Button key={id} big icon={icon} label={label} on={ui.view === id} run={() => show(id)} />
          ))}
        </Group>
        <Group name="Resource Views">
          {VIEWS.slice(5, 8).map(([id, label, icon]) => (
            <Button key={id} big icon={icon} label={label} on={ui.view === id} run={() => show(id)} />
          ))}
        </Group>
        <Group name="Data">
          <Column>
            <Menu icon="sort" label="Sort" on={ui.sort !== "id"} items={choice(SORTS, ui.sort, "sort")} />
            <Menu icon="outline" label="Outline" items={() => [
              { label: "Expand All", run: () => void run("collapse", { on: false }) },
              { label: "Collapse All", run: () => void run("collapse", { on: true }) },
              "-",
              ...[1, 2, 3, 4].map((n) => ({
                label: `Show Level ${n}`,
                run: async () => {
                  const list = (deep: boolean) =>
                    doc.tasks.filter((t) => t.calc.summary && t.outlineLevel >= n === deep).map((t) => t.uid);
                  await run("collapse", { on: false, uids: list(false) });
                  await run("collapse", { on: true, uids: list(true) });
                },
              })),
            ]} />
            <Menu icon="table" label="Tables" items={() => [
              ...Object.entries(TABLES).map(([id, t]) => ({
                label: t.name, on: ui.table === id && !ui.columns, run: () => setUi({ table: id, columns: null, col: 1 }),
              })),
              "-", { label: "Choose Columns…", icon: "columns", run: () => setUi({ dialog: { kind: "columns" } }) },
            ]} />
          </Column>
          <Column>
            <Menu icon="highlight" label="Highlight" on={ui.highlight !== "none"}
              items={choice({ none: "[No Highlight]", ...names(FILTERS) }, ui.highlight, "highlight")} />
            <Menu icon="filter" label="Filter" on={ui.filter !== "all" || Object.keys(ui.columnFilters).length > 0} items={() => [
              ...choice(names(FILTERS), ui.filter, "filter")(),
              "-", { label: "AutoFilter buttons", on: ui.autofilter, run: () => setUi({ autofilter: !ui.autofilter }) },
              { label: "Clear All Filters", run: () => setUi({ filter: "all", columnFilters: {} }) },
            ]} />
            <Menu icon="group" label="Group By" on={ui.group !== "none"} items={choice(names(GROUPS), ui.group, "group")} />
          </Column>
        </Group>
        <Group name="Zoom">
          <Column>
            <Menu icon="timeline" label={`Timescale: ${ZOOMS[ui.zoom].name}`}
              items={() => ZOOMS.map((z, i) => ({ label: z.name, on: i === ui.zoom, run: () => setUi({ zoom: i }) }))} />
            <Button icon="fit" label="Entire Project" off={!chart} run={() => gantt.fit(null)} />
            <Button icon="fitSel" label="Selected Tasks" off={!chart || none} run={() => gantt.fit(selected())} />
          </Column>
        </Group>
        <Group name="Split View">
          <Column>
            <Button icon="timeline" label="Timeline" on={ui.timeline} run={() => setUi({ timeline: !ui.timeline })} />
            <Button icon="details" label="Details" on={ui.details} off={!chart}
              tip="Details: show the selected task as a form under the chart" run={() => setUi({ details: !ui.details })} />
          </Column>
        </Group>
        <Group name="Window">
          <Button big icon="details" label="New Window" tip="New Window: one more window on this plan, with a view of its own"
            run={() => setUi({ dialog: { kind: "newWindow" } })} />
          <Column>
            <Menu icon="details" label="Switch Windows" items={() => {
              // Every window that shows, of every open plan, in the order of the plans; this one ticked.
              const me = { id: "", plan: planNumber, number: windowNumber, title: doc.properties.title, hidden: false };
              const all = [me, ...windows];
              return all.filter((o) => !o.hidden).sort((a, b) => a.plan - b.plan || a.number - b.number)
                .map((o, i): Item => ({ label: `${i + 1} ${windowName(o, all, doc.properties.title)}`, on: o === me, run: () => o !== me && bringToFront(o.id) }));
            }} />
            <Button icon="table" label="Arrange All" off={!inDesktop || !windows.some((o) => !o.hidden)}
              tip={inDesktop ? "Arrange All: the windows of all open plans side by side on the screen" : "Arrange All: only the desktop program can place its windows"}
              run={arrangeAll} />
            <Menu icon="down" label="Hide" items={() => [
              { label: "Hide", off: !inDesktop || !windows.some((o) => !o.hidden),
                run: () => void hideWindow().then((ok) => !ok && toast("The last window that shows cannot be hidden.", true), (e) => toast(`This window could not be hidden: ${e}`, true)) },
              { label: "Unhide…", off: !windows.some((o) => o.hidden), run: () => setUi({ dialog: { kind: "unhide" } }) },
            ]} />
          </Column>
          <Column>
            <Button icon="theme" label={ui.theme === "dark" ? "Light Theme" : "Dark Theme"}
              run={() => setUi({ theme: ui.theme === "dark" ? "light" : "dark" })} />
            <Button icon="keyboard" label="Shortcuts" run={() => setUi({ dialog: { kind: "shortcuts" } })} />
          </Column>
        </Group>
        <Group name="Macros">
          <Menu big icon="options" label="Macros" on={ui.recording !== null} items={() => [
            { label: "View Macros…", run: () => setUi({ dialog: { kind: "macros" } }) },
            ui.recording === null
              ? { label: "Record Macro…", run: () => setUi({ dialog: { kind: "recordMacro" } }) }
              : { label: "Stop Recording", run: () => void stopRecording() },
          ]} />
        </Group>
      </>
    ),
    Format: () => {
      const box = (key: "critical" | "slack" | "late" | "baseline" | "links" | "outlineNumbers" | "projectSummary" | "summaries", label: string) => (
        <label className="flex h-[22px] items-center gap-1.5 rounded px-1.5 whitespace-nowrap hover:bg-hover">
          <input type="checkbox" checked={ui[key]} onChange={(e) => setUi({ [key]: e.target.checked })} />{label}
        </label>
      );
      return (
        <>
          <Group name="Columns">
            <Button big icon="columns" label="Choose Columns" run={() => setUi({ dialog: { kind: "columns" } })} />
            <Button big icon="table" label="Field Settings" off={!shownColumns(ui.table, ui.columns, doc)[ui.col]}
              tip="Field Settings: the title, alignment and width of the current column (also a right click on its title)"
              run={() => setUi({ dialog: { kind: "fieldSettings", column: shownColumns(ui.table, ui.columns, doc)[ui.col].id } })} />
            <Column>
              {(["left", "center", "right"] as const).map((a) => {
                const c = shownColumns(ui.table, ui.columns, doc)[ui.col];
                const now = c ? ui.fields[c.id]?.alignData ?? (c.right ? "right" : "left") : null;
                return (
                  <Button key={a} icon="outline" label={a === "center" ? "Center" : a === "left" ? "Align Left" : "Align Right"} off={!c} on={now === a}
                    tip="How the cells of the current column are aligned"
                    run={() => {
                      const { alignData: _was, ...rest } = ui.fields[c.id] ?? {};
                      const setting = a === (c.right ? "right" : "left") ? rest : { ...rest, alignData: a };
                      const { [c.id]: _old, ...others } = ui.fields;
                      setUi({ fields: Object.keys(setting).length ? { ...others, [c.id]: setting } : others });
                    }} />
                );
              })}
            </Column>
            {(() => {
              const c = shownColumns(ui.table, ui.columns, doc)[ui.col];
              return (
                <Button big icon="notes" label="Wrap Text" off={!c} on={!!c && !!ui.fields[c.id]?.wrapText}
                  tip="Wrap Text: long texts in the current column go on over more lines, and the rows grow to hold them"
                  run={() => {
                    const { wrapText: was, ...rest } = ui.fields[c.id] ?? {};
                    const setting = was ? rest : { ...rest, wrapText: true };
                    const { [c.id]: _old, ...others } = ui.fields;
                    setUi({ fields: Object.keys(setting).length ? { ...others, [c.id]: setting } : others });
                  }} />
              );
            })()}
          </Group>
          <Group name="Format">
            <Button big icon="highlight" label="Text Styles" tip="Text Styles: how the rows of critical, summary and other kinds of task are written"
              run={() => setUi({ dialog: { kind: "textStyles" } })} />
            <Button big icon="gantt" label="Bar Styles" tip="Bar Styles: the colour, the shape and the text of each kind of bar"
              run={() => setUi({ dialog: { kind: "barStyles" } })} />
            <Column>
              <Button icon="table" label="Gridlines" tip="Gridlines: how the lines of the chart and the sheet are drawn" run={() => setUi({ dialog: { kind: "gridlines" } })} />
              <Button icon="arrows" label="Layout" tip="Layout: link lines, bar height, dates beside bars, split bars" run={() => setUi({ dialog: { kind: "layout" } })} />
            </Column>
          </Group>
          <Group name="Drawings">
            <Menu big icon="painter" label="Drawing" on={ui.drawTool !== null} items={() => [
              ...DRAWING_KINDS.map(([kind, label]): Item => ({
                label, on: ui.drawTool === kind,
                run: () => {
                  setUi({ drawTool: ui.drawTool === kind ? null : kind, drawing: null });
                  if (ui.drawTool !== kind) toast(kind === "polygon" ? "Click on the chart for each corner of the polygon; double-click to close it." : `Drag on the chart to draw the ${label.toLowerCase()}.`);
                },
              })),
              "-",
              { label: "Properties", off: drawing === undefined, run: () => ui.drawing !== null && setUi({ dialog: { kind: "drawing", index: ui.drawing } }) },
              { label: "Cycle Fill Color", off: drawing === undefined || isLine(drawing),
                run: () => void run("setDrawings", { drawings: drawings.map((d, i) => (i === ui.drawing ? cycled(d, PALETTE) : d)) }) },
              { label: "Delete Drawing", off: drawing === undefined, run: () => void run("setDrawings", { drawings: drawings.filter((_, i) => i !== ui.drawing) }).then(() => setUi({ drawing: null })) },
              "-",
              ...ORDERS.map(([how, label]): Item => {
                const next = drawing === undefined ? null : ordered(drawings, ui.drawing!, how);
                return { label, off: !next || next.index === ui.drawing, run: () => next && void run("setDrawings", { drawings: next.list }).then((v) => v && setUi({ drawing: next.index })) };
              }),
            ]} />
          </Group>
          <Group name="Bar Styles">
            <Column>{box("critical", "Critical Tasks")}{box("slack", "Slack")}{box("late", "Late Tasks")}</Column>
            <Column>{box("baseline", "Baseline")}{box("links", "Link Lines")}</Column>
            <Column>
              <Menu icon="link" label="Task Path" on={ui.path.length > 0} items={() => [
                ...PATHS.map(([id, label]): Item => ({
                  label, on: ui.path.includes(id),
                  run: () => setUi({ path: ui.path.includes(id) ? ui.path.filter((p) => p !== id) : [...ui.path, id] }),
                })),
                "-",
                { label: "Remove Highlighting", off: !ui.path.length, run: () => setUi({ path: [] }) },
              ]} />
              <Menu icon="baseline" label="Slippage" on={ui.slippage !== null} items={() => {
                const saved = [...new Set(doc.tasks.flatMap((t) => t.baselines.map((b) => b.number)))].sort((a, b) => a - b);
                if (!saved.length) return [{ label: "No baseline is set yet", off: true, run: () => {} }];
                return [
                  ...saved.map((n): Item => ({ label: n ? `Baseline ${n}` : "Baseline", on: ui.slippage === n, run: () => setUi({ slippage: ui.slippage === n ? null : n }) })),
                  "-",
                  { label: "No Slippage", off: ui.slippage === null, run: () => setUi({ slippage: null }) },
                ];
              }} />
            </Column>
          </Group>
          <Group name="Gantt Chart Style">
            <div className="grid grid-flow-col grid-rows-2 gap-1 p-1.5">
              {GANTT_STYLES.map((g) => {
                const on = hasGanttStyle(doc.properties.styles?.bars, g);
                return (
                  <button key={g.id} type="button" title={g.name} aria-label={g.name} aria-pressed={on}
                    className={`flex h-6 w-9 flex-col justify-center gap-0.5 rounded border px-1 ${on ? "border-accent bg-hover" : "border-line"}`}
                    onClick={() => void run("setStyles", { bars: withGanttStyle(doc.properties.styles?.bars, g) })}>
                    <span className="block h-1.5 w-5 rounded-sm" style={{ background: `linear-gradient(90deg, ${darker(g.task)} 50%, ${g.task} 50%)` }} />
                    <span className="ml-2 block h-1.5 w-5 rounded-sm" style={{ background: g.manual }} />
                  </button>
                );
              })}
            </div>
          </Group>
          <Group name="Bar Colour">
            <div className="grid grid-cols-4 gap-1 p-1.5">
              {[null, "#6d9bd1", "#4fa9a0", "#7fb069", "#d9a441", "#c97b63", "#9d7fc1", "#7d8a97"].map((c) => (
                <button key={c ?? "auto"} type="button" disabled={none} title={c ? `Bar colour ${c}` : "Automatic colour"}
                  className="h-6 w-6 rounded border border-line text-[10px] disabled:opacity-40" style={{ background: c ?? undefined }}
                  onClick={() => void setSel({ barColor: c })}>{c ? "" : "Auto"}</button>
              ))}
            </div>
          </Group>
          <Group name="Show/Hide">
            <Column>
              {box("outlineNumbers", "Outline Number")}{box("projectSummary", "Project Summary Task")}{box("summaries", "Summary Tasks")}
            </Column>
          </Group>
        </>
      );
    },
  };

  return (
    <header className="shrink-0 border-b border-line bg-panel">
      <div className="flex h-8 items-center gap-0.5 px-1">
        <button type="button" className="mr-1 h-7 rounded bg-accent px-4 font-semibold text-accent-ink" onClick={() => setUi({ file: true })}>File</button>
        <button type="button" className="rounded p-1.5 hover:bg-hover" title="Save (Ctrl+S)" aria-label="Save" onClick={() => void save()}><Icon name="save" /></button>
        <button type="button" className="rounded p-1.5 hover:bg-hover disabled:opacity-35" disabled={!doc.undo} aria-label="Undo"
          title={doc.undo ? `Undo ${doc.undo} (Ctrl+Z)` : "Nothing to undo"} onClick={() => void run("undo")}><Icon name="undo" /></button>
        <button type="button" className="rounded p-1.5 hover:bg-hover disabled:opacity-35" disabled={!doc.redo} aria-label="Redo"
          title={doc.redo ? `Redo ${doc.redo} (Ctrl+Y)` : "Nothing to redo"} onClick={() => void run("redo")}><Icon name="redo" /></button>
        <div role="tablist" aria-label="Ribbon" className="ml-1 flex h-full">
          {TABS.map((t) => (
            <button key={t} type="button" role="tab" aria-selected={ui.tab === t}
              className={`h-full border-b-2 px-3 hover:bg-hover ${ui.tab === t && ui.ribbon ? "border-accent font-semibold" : "border-transparent"}`}
              onClick={() => setUi({ tab: t, ribbon: ui.tab === t ? !ui.ribbon : true })}>
              {t === "Format" ? "Gantt Format" : t}
            </button>
          ))}
        </div>
        <div className="grow truncate px-3 text-center text-soft">
          {doc.properties.title}{doc.dirty ? " •" : ""}
          <span className="sr-only">{doc.dirty ? "has unsaved changes" : ""}</span>
          {doc.properties.statusDate && <span className="ml-3">Status {day(doc.properties.statusDate)}</span>}
        </div>
        <TellMe asking={asking} setAsking={setAsking} version={doc.version} />
        <button type="button" className="rounded p-1.5 hover:bg-hover" aria-label={ui.ribbon ? "Collapse the ribbon" : "Show the ribbon"}
          title={ui.ribbon ? "Collapse the ribbon (Ctrl+F1)" : "Show the ribbon (Ctrl+F1)"} onClick={() => setUi({ ribbon: !ui.ribbon })}>
          <Icon name={ui.ribbon ? "up" : "down"} />
        </button>
      </div>
      {ui.ribbon && (
        <div role="tabpanel" aria-label={ui.tab} className="flex h-[92px] overflow-x-auto overflow-y-hidden border-t border-line pt-1">
          {body[ui.tab]()}
        </div>
      )}
      {asking && (
        <div hidden data-tellme="">
          <Flat.Provider value>
            {TABS.map((t) => <div key={t} data-tab={t === "Format" ? "Gantt Format" : t}>{body[t]()}</div>)}
          </Flat.Provider>
        </div>
      )}
    </header>
  );
}
