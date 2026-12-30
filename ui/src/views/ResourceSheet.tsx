import { useState } from "react";
import { ACCRUALS, YES } from "../columns";
import { choices, fieldName, fieldOf, indicator, inUse, listOnly, parts, shown, worked } from "../custom";
import { Indicator } from "../parts/Indicator";
import { money, percent } from "../format";
import { Grid, type GridColumn } from "../parts/Grid";
import { Icon } from "../parts/Icon";
import { sheetRows, Split } from "../parts/Split";
import { run, setUi, toast, useDoc, useUi } from "../store";
import type { Resource } from "../types";

const KINDS: [string, string][] = [["work", "Work"], ["material", "Material"], ["cost", "Cost"]];

export function ResourceSheet() {
  const doc = useDoc();
  const over = new Set(doc.overallocated);
  const ui = useUi();
  const [at, setAt] = useState({ row: 0, col: 1 });
  const sel = ui.people;
  const list = doc.resources;
  const symbol = doc.properties.currencySymbol;
  const rate = (r: Resource, k: "standard" | "overtime" | "perUse") => r.rateTables[0]?.[0]?.[k] ?? 0;
  const perHour = (r: Resource, k: "standard" | "overtime") => `${money(rate(r, k), symbol)}${r.kind === "work" ? "/hr" : ""}`;
  const calendars: [string, string][] = [["", "Project"], ...doc.calendars.map((c) => [String(c.uid), c.name] as [string, string])];
  type C = [string, string, number, (r: Resource) => string, Partial<GridColumn>?, ((r: Resource) => boolean)?];
  const defs: C[] = [
    ["info", "ⓘ", 40, () => "", {
      node: (i) => {
        const r = list[i];
        return r && (
          <div className="flex gap-0.5 text-soft">
            {over.has(r.uid) && <span role="img" className="text-bad" title="Overallocated: level the project or change the assignments." aria-label="Overallocated"><Icon name="flame" size={13} /></span>}
            {r.notes && <span role="img" title={r.notes} aria-label="Has notes"><Icon name="notes" size={13} /></span>}
          </div>
        );
      },
    }, () => false],
    ["name", "Resource Name", 190, (r) => r.name],
    ["kind", "Type", 70, (r) => KINDS.find((k) => k[0] === r.kind)![1], { options: KINDS }],
    ["materialLabel", "Material", 70, (r) => r.materialLabel, {}, (r) => r.kind === "material"],
    ["initials", "Initials", 58, (r) => r.initials],
    ["group", "Group", 100, (r) => r.group],
    ["maxUnits", "Max. Units", 70, (r) => (r.kind === "work" ? percent(r.maxUnits * 100) : ""), { right: true }, (r) => r.kind === "work"],
    ["standardRate", "Std. Rate", 96, (r) => (r.kind === "cost" ? "" : perHour(r, "standard")), { right: true }, (r) => r.kind !== "cost"],
    ["overtimeRate", "Ovt. Rate", 96, (r) => (r.kind === "work" ? perHour(r, "overtime") : ""), { right: true }, (r) => r.kind === "work"],
    ["perUse", "Cost/Use", 80, (r) => (r.kind === "cost" ? "" : money(rate(r, "perUse"), symbol)), { right: true }, (r) => r.kind !== "cost"],
    ["accrueAt", "Accrue At", 80, (r) => ACCRUALS.find((a) => a[0] === r.accrueAt)![1], { options: ACCRUALS }],
    ["calendar", "Base Calendar", 110, (r) => (r.kind === "work" ? calendars.find((c) => c[0] === String(r.calendarUid ?? ""))?.[1] ?? "" : ""), { options: calendars }, (r) => r.kind === "work"],
    ["code", "Code", 80, (r) => r.code],
    // The custom fields the plan uses for resources.
    ...inUse(doc, "resource").map((id): C => {
      const kind = parts(id)!.kind;
      return [id, fieldName(doc.properties, "resource", id), kind === "text" ? 130 : 96, (r) => shown(r.custom?.[id], id, doc.properties),
        { right: kind === "number" || kind === "cost" || kind === "duration",
          node: fieldOf(doc.properties, "resource", id)?.indicators?.length ? (i: number) => {
            const r = list[i];
            const image = r && indicator(doc.properties, "resource", id, r.custom?.[id]);
            return image ? <Indicator image={image} text={shown(r.custom?.[id], id, doc.properties)} /> : null;
          } : undefined,
          options: kind === "flag" ? YES : listOnly(doc.properties, "resource", id) ? choices(doc.properties, "resource", id) : undefined },
        () => !worked(doc.properties, "resource", id)];
    }),
  ];
  const columns: GridColumn[] = defs.map(([id, title, width, text, more, can]) => ({
    id, title, width: ui.widths[`r-${id}`] ?? width,
    text: (i) => (list[i] ? text(list[i]) : ""),
    editable: (i) => (list[i] ? can?.(list[i]) ?? true : id === "name"),
    ...more,
  }));
  return (
    <Split rows={sheetRows(list.length)} left={(p) => (
      <Grid label="Resources" columns={columns} count={sheetRows(list.length)} top={p.top} height={p.height} row={at.row} col={at.col}
        number={(i) => (list[i] ? String(i + 1) : "")}
        selected={(i) => !!list[i] && sel.includes(list[i].uid)}
        rowClass={(i) => (list[i] && over.has(list[i].uid) ? "text-bad font-semibold" : "")}
        onMove={(row, col) => {
          setAt({ row, col });
          setUi({ people: list[row] ? [list[row].uid] : [] });
        }}
        onReveal={p.reveal}
        onWidth={(id, w) => setUi({ widths: { ...ui.widths, [`r-${id}`]: w } })}
        onOpen={(i) => list[i] && setUi({ dialog: { kind: "resource", uid: list[i].uid } })}
        onKey={(e) => {
          if (e.key !== "Delete") return false;
          const r = list[at.row];
          if (!r) return true;
          const jobs = doc.assignments.filter((a) => a.resourceUid === r.uid).length;
          void run("deleteResource", { uid: r.uid }).then((v) => v && toast(`Deleted ${r.name}${jobs ? ` and ${jobs === 1 ? "1 assignment" : `${jobs} assignments`}` : ""}. Undo brings it back.`));
          return true;
        }}
        onCommit={(i, field, text) => {
          const value = field === "calendar" ? (text ? Number(text) : null) : text;
          if (list[i] || text.trim()) void run("setResourceField", { uid: list[i]?.uid ?? null, field, value });
        }} />
    )} />
  );
}
