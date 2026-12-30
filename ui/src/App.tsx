import { useEffect } from "react";
import { macroFor, play } from "./macros";
import { fresh, gantt, guarded, info, onSel, open, openPath, save } from "./actions";
import { ask, get, run, setUi, toast, useDoc, useUi } from "./store";
import { inDesktop, startupFile } from "./api";
import { beginning, firstWindow, onOthers, planNumber, setTitle, sharedPlan, useOthers, windowNumber } from "./windows";
import { close } from "./actions";
import { Backstage } from "./Backstage";
import { Dialogs } from "./dialogs";
import { Ribbon } from "./Ribbon";
import { ZOOMS } from "./scale";
import { StatusBar } from "./StatusBar";
import { CalendarView } from "./views/CalendarView";
import { GanttView, TaskMenu } from "./views/GanttView";
import { NetworkView } from "./views/Network";
import { Reports } from "./views/Reports";
import { ResourceSheet } from "./views/ResourceSheet";
import { TeamPlanner } from "./views/TeamPlanner";
import { UsageView } from "./views/Usage";

export function App() {
  const doc = useDoc();
  const ui = useUi();

  useEffect(() => {
    void begin();
    window.addEventListener("keydown", shortcut);
    // The safety copy; the project's own file is only written by Save.
    const timer = window.setInterval(() => windowNumber === 1 && get().doc?.dirty && void ask("autosave"), 30_000);
    return () => {
      window.removeEventListener("keydown", shortcut);
      window.clearInterval(timer);
    };
  }, []);
  // A further window on the plan is told apart by its number, as Microsoft Project writes it: Plan:2.
  // While there are several, the first is numbered too.
  const several = useOthers() > 0 || windowNumber > 1;
  const title = doc ? `${doc.properties.title}${several ? `:${windowNumber}` : ""}${doc.dirty ? " •" : ""} - Regatta` : "Regatta";
  const name = doc?.properties.title;
  // The other windows list this one by its plan's title.
  useEffect(() => {
    if (name !== undefined) setTitle(name);
  }, [name]);
  useEffect(() => {
    document.title = title;
    if (inDesktop) void import("@tauri-apps/api/window").then((w) => w.getCurrentWindow().setTitle(title));
  }, [title]);

  if (!doc) return null;
  return (
    <div className="flex h-full flex-col">
      <Ribbon />
      <div className="flex min-h-0 grow flex-col">
        {(ui.view === "gantt" || ui.view === "tracking") && <GanttView />}
        {ui.view === "taskUsage" && <UsageView key="t" by="task" />}
        {ui.view === "resourceUsage" && <UsageView key="r" by="resource" />}
        {ui.view === "network" && <NetworkView />}
        {ui.view === "calendar" && <CalendarView />}
        {ui.view === "resourceSheet" && <ResourceSheet />}
        {ui.view === "teamPlanner" && <TeamPlanner />}
        {ui.view === "reports" && <Reports />}
      </div>
      <StatusBar />
      <TaskMenu />
      {ui.file && <Backstage />}
      <Dialogs />
      <div aria-live="polite" className="pointer-events-none fixed inset-x-0 bottom-10 z-50 flex justify-center">
        {ui.toast && (
          <div role={ui.toast.bad ? "alert" : "status"} className={`max-w-xl rounded bg-ink px-4 py-2 text-panel shadow-lg ${ui.toast.bad ? "border-l-4 border-bad" : ""}`}>{ui.toast.text}</div>
        )}
      </div>
    </div>
  );
}

async function begin() {
  await run("state");
  // The other windows are told this plan's title with the first word they hear from this one.
  setTitle(get().doc?.properties.title ?? "");
  // Whatever another window changes, this one reads again.
  onOthers(() => void run("state"));
  if (inDesktop) {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    await getCurrentWindow().onCloseRequested(async (e) => {
      e.preventDefault();
      // The plan stays open in its other windows, so only its last one asks about unsaved changes;
      // with that window the plan itself closes, whatever other plans are open.
      if (sharedPlan()) close();
      else guarded(() => void ask("closePlan").then(close));
    });
  }
  // A window that New Window opened joins the plan as it is: no file to open, no copy to recover.
  if (windowNumber > 1) return;
  firstWindow();
  // A window that New or Open made for one more plan begins with that file or template.
  if (planNumber > 1) {
    const what = beginning();
    if (what?.path) await openPath(what.path);
    else if (what?.template && (await run("new", { template: what.template }))) fresh();
    return;
  }
  const file = await startupFile();
  if (file) await openPath(file);
  const copy = await ask<{ path: string; target: string | null } | null>("recovery");
  if (copy) {
    setUi({
      dialog: {
        kind: "confirm", title: "Recover unsaved work?", yes: "Recover", no: "Discard it",
        text: `Regatta closed before ${copy.target ?? "a new project"} was saved. A copy from just before is available.`,
        run: async (yes) => {
          if (yes) await run("recover", copy);
          else await ask("discardRecovery");
        },
      },
    });
  }
}

/** Shortcuts that work wherever the focus is, except in a dialog. */
function shortcut(e: KeyboardEvent) {
  const { ui } = get();
  const ctrl = e.ctrlKey || e.metaKey;
  const key = e.key.toLowerCase();
  const typing = (e.target as HTMLElement).matches?.("input:not([type=checkbox]):not([type=range]),textarea,select");
  if (ctrl && key === "s") {
    e.preventDefault();
    if (typing) (e.target as HTMLElement).blur();
    return void save(e.shiftKey);
  }
  if (ui.dialog || ui.file) return;
  const all: [boolean, () => unknown][] = [
    [ctrl && !e.shiftKey && key === "z" && !typing, () => run("undo")],
    [((ctrl && key === "y") || (ctrl && e.shiftKey && key === "z")) && !typing, () => run("redo")],
    [ctrl && key === "f", () => setUi({ dialog: { kind: "find" } })],
    [e.altKey && !ctrl && key === "q", () => document.getElementById("tell-me")?.focus()],
    [ctrl && key === "o", open],
    [ctrl && key === "n", () => setUi({ file: true })],
    [ctrl && !e.shiftKey && e.key === "F2", () => onSel("link")],
    [ctrl && e.shiftKey && e.key === "F2", () => onSel("unlink")],
    [!ctrl && e.shiftKey && e.key === "F2", () => info()],
    [ctrl && e.key === "F1", () => setUi({ ribbon: !ui.ribbon })],
    // Ctrl and a letter that a macro was given.
    [ctrl && !e.shiftKey && !e.altKey && !typing && /^[a-z]$/.test(key) && !!macroFor(key), () => play(macroFor(key)!)],
    [!ctrl && !e.altKey && !e.shiftKey && e.key === "F1", () => setUi({ dialog: { kind: "help" } })],
    [e.key === "F9", () => run("calculate").then((v) => v && toast("Calculated."))],
    [ctrl && (e.key === "/" || e.code === "NumpadDivide"), () => setUi({ zoom: Math.min(ZOOMS.length - 1, ui.zoom + 1) })],
    [ctrl && (e.key === "*" || e.code === "NumpadMultiply"), () => setUi({ zoom: Math.max(0, ui.zoom - 1) })],
    [!typing && e.altKey && !e.shiftKey && !ctrl && e.key === "Home", () => gantt.home()],
    [!typing && e.altKey && e.shiftKey && e.key === "ArrowRight", () => onSel("indent")],
    [!typing && e.altKey && e.shiftKey && e.key === "ArrowLeft", () => onSel("outdent")],
    // The browser's own reload would drop the view and look like lost work.
    [e.key === "F5" || (ctrl && key === "r"), () => undefined],
  ];
  // The sheet has already handled its own keys.
  if (e.defaultPrevented) return;
  const hit = all.find(([when]) => when);
  if (!hit) return;
  e.preventDefault();
  void hit[1]();
}
