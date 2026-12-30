import { useEffect, useRef, useState, type ReactNode } from "react";
import { close, exportAs, guarded, open, save, startPlan } from "./actions";
import { ask, get, setUi, useDoc } from "./store";
import type { Found } from "./parts/TellMe";
import { day, money } from "./format";
import { Icon } from "./parts/Icon";

interface Template { id: string; name: string; about: string }
type Page = "new" | "export" | "info";

const back = () => setUi({ file: false, filePage: null });
/** A new plan, blank or from a template, beside the plans that are open. */
const start = (template: string | null) => void startPlan(template).then(back);
const saveAndBack = (as: boolean) => void save(as).then((ok) => ok && back());
/** What the Export page offers. */
const EXPORTS: { kind: string; icon: string; title: string; about: string }[] = [
  { kind: "pdf", icon: "gantt", title: "PDF of the Gantt chart", about: "A4 landscape pages, ready to print." },
  { kind: "svg", icon: "gantt", title: "SVG of the Gantt chart", about: "One sharp picture for documents and slides." },
  { kind: "xml", icon: "project", title: "Microsoft Project XML", about: "Opens in Microsoft Project with File > Open." },
  { kind: "csv", icon: "table", title: "CSV", about: "The task list for a spreadsheet." },
  { kind: "json", icon: "file", title: "JSON", about: "Everything in the project, for scripts." },
];

/** The commands of the File page, for tell-me search: the same ones its side list and cards run. */
export function fileCommands(): Found[] {
  const page = (p: Page) => () => setUi({ file: true, filePage: p });
  const c = (name: string, where: string, tip: string, run: () => void): Found => ({ name, where, tip, off: false, run });
  return [
    c("Info", "File", "The plan's dates, cost and file", page("info")),
    c("New", "File", "A blank plan or one from a template", page("new")),
    c("Blank project", "File > New", "Start with an empty plan.", () => start(null)),
    c("Open…", "File", "Open a plan from a file", () => void open()),
    c("Save", "File", "Save the plan to its file", () => void save()),
    c("Save As…", "File", "Save the plan to another file", () => void save(true)),
    c("Export", "File", "PDF, SVG, Microsoft Project XML, CSV or JSON", page("export")),
    ...EXPORTS.map((e) => c(e.title, "File > Export", e.about, () => void exportAs(e.kind))),
    c("Exit", "File", "Close the program", () => guarded(close)),
  ];
}

export function Backstage() {
  const doc = useDoc();
  const [page, setPage] = useState<Page>(get().ui.filePage ?? "info");
  const [templates, setTemplates] = useState<Template[]>([]);
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    void ask<Template[]>("templates").then((t) => setTemplates(t ?? []));
    root.current?.querySelector<HTMLElement>("button")?.focus();
  }, []);
  const Side = ({ icon, label, run, on }: { icon: string; label: string; run: () => void; on?: boolean }) => (
    <button type="button" aria-current={on} onClick={run}
      className={`flex h-9 w-full items-center gap-3 px-5 text-left hover:bg-hover ${on ? "bg-sel font-semibold" : ""}`}>
      <Icon name={icon} />{label}
    </button>
  );
  const Card = ({ title, about, run, icon }: { title: string; about: string; run: () => void; icon: string }) => (
    <button type="button" onClick={run} className="flex w-72 gap-3 rounded border border-line bg-panel p-4 text-left hover:border-accent">
      <span className="text-accent"><Icon name={icon} size={26} /></span>
      <span><span className="block text-sm font-semibold">{title}</span><span className="mt-1 block text-soft">{about}</span></span>
    </button>
  );
  const tops = doc.tasks.filter((t) => t.outlineLevel === 1 && t.active);
  const pages: Record<Page, () => ReactNode> = {
    new: () => (
      <>
        <h1 className="text-2xl font-light">New</h1>
        <div className="mt-5 flex flex-wrap gap-3">
          <Card icon="file" title="Blank project" about="Start with an empty plan." run={() => start(null)} />
        </div>
        <h2 className="mt-7 mb-3 text-base">New from Template</h2>
        <div className="flex flex-wrap gap-3">
          {templates.map((t) => <Card key={t.id} icon="gantt" title={t.name} about={t.about} run={() => start(t.id)} />)}
        </div>
      </>
    ),
    export: () => (
      <>
        <h1 className="text-2xl font-light">Export</h1>
        <div className="mt-5 flex flex-wrap gap-3">
          {EXPORTS.map((e) => <Card key={e.kind} icon={e.icon} title={e.title} about={e.about} run={() => void exportAs(e.kind)} />)}
        </div>
      </>
    ),
    info: () => (
      <>
        <h1 className="text-2xl font-light">{doc.properties.title}</h1>
        <p className="mt-1 text-soft">{doc.path ?? "Not saved yet"}</p>
        <table className="tbl mt-6 max-w-lg">
          <tbody>
            {([
              ["Start", day(doc.start)], ["Finish", day(doc.finish)], ["Tasks", String(doc.tasks.length)],
              ["Resources", String(doc.resources.length)],
              ["Cost", money(tops.reduce((n, t) => n + t.calc.cost, 0), doc.properties.currencySymbol)],
              ["Manager", doc.properties.manager || "-"],
            ] as const).map(([k, v]) => <tr key={k}><th scope="row" className="w-40">{k}</th><td>{v}</td></tr>)}
          </tbody>
        </table>
        <button type="button" className="btn mt-5" onClick={() => setUi({ file: false, filePage: null, dialog: { kind: "project" } })}>Project Information…</button>
      </>
    ),
  };
  return (
    <div ref={root} role="dialog" aria-modal="true" aria-label="File" className="fixed inset-0 z-40 flex bg-bg"
      onKeyDown={(e) => e.key === "Escape" && back()}>
      <nav className="flex w-56 shrink-0 flex-col border-r border-line bg-panel py-3" aria-label="File">
        <Side icon="undo" label="Back" run={back} />
        <div className="my-2 h-px bg-line" />
        <Side icon="info" label="Info" on={page === "info"} run={() => setPage("info")} />
        <Side icon="file" label="New" on={page === "new"} run={() => setPage("new")} />
        <Side icon="open" label="Open…" run={() => void open()} />
        <Side icon="save" label="Save" run={() => saveAndBack(false)} />
        <Side icon="save" label="Save As…" run={() => saveAndBack(true)} />
        <Side icon="exportIcon" label="Export" on={page === "export"} run={() => setPage("export")} />
        <div className="grow" />
        <Side icon="cut" label="Exit" run={() => guarded(close)} />
      </nav>
      <main className="grow overflow-auto p-10">{pages[page]()}</main>
    </div>
  );
}
