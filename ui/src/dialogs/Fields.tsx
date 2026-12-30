import { useEffect, useRef, useState } from "react";
import { allKeys, fieldOf, inUse, KINDS, label, parts, TESTS, typed, type Kind, type Owner } from "../custom";
import { IMAGES, Indicator } from "../parts/Indicator";
import { ask, run, useDoc } from "../store";
import type { CustomField } from "../types";
import { close, Modal, Select, Tabs } from "./Modal";

type Values = "typed" | "list" | "formula";
interface Item { value: string; description: string }
/** What the dialog holds for one field while it is open. */
/** One graphical indicator as it is typed: its test, the value or the two ends of a range, and its picture. */
interface Rule { test: string; value: string; to: string; image: string }
interface Draft { name: string; values: Values; formula: string; summary: boolean; rollup: string; list: Item[]; other: boolean; rules: Rule[] }
interface Help { task: string[]; resource: string[]; functions: string[] }

/** The ways a field of each kind can be rolled up to summary tasks, with Microsoft Project's names. */
const ALL_ROLLUPS: [string, string][] = [
  ["average", "Average"], ["averageFirst", "Average First Sublevel"], ["countAll", "Count All"], ["countFirst", "Count First Sublevel"],
  ["countLeaves", "Count Nonsummaries"], ["maximum", "Maximum"], ["minimum", "Minimum"], ["sum", "Sum"],
];
export function rollups(kind: Kind): [string, string][] {
  if (kind === "text") return [];
  if (kind === "flag") return [["minimum", "AND"], ["maximum", "OR"]];
  if (kind === "number" || kind === "cost") return ALL_ROLLUPS;
  return ALL_ROLLUPS.filter(([id]) => (kind === "duration" ? !id.startsWith("count") : id === "maximum" || id === "minimum"));
}

const HINT: Record<Kind, string> = {
  text: "a text", number: "a number", cost: "an amount of money", date: "a date", flag: "Yes or No",
  duration: "a number of minutes, such as [Duration] * 2", start: "a date", finish: "a date",
};

/** Custom Fields: gives each field a name of the plan's own, and says where its values come
 *  from: typed in, chosen from a list, or worked out by a formula. */
export function Fields() {
  const doc = useDoc();
  const [owner, setOwner] = useState<Owner>("task");
  const [kind, setKind] = useState<Kind>("text");
  const [at, setAt] = useState("text1");
  const [drafts, setDrafts] = useState<Record<string, Draft>>({});
  const [help, setHelp] = useState<Help | null>(null);
  const box = useRef<HTMLTextAreaElement>(null);
  useEffect(() => void ask<Help>("formulaHelp").then(setHelp), []);
  const used = new Set(inUse(doc, owner));

  const saved = (o: Owner, key: string): Draft => {
    const f: CustomField | undefined = fieldOf(doc.properties, o, key);
    return {
      name: f?.name ?? "", values: f?.formula ? "formula" : f?.list?.length ? "list" : "typed",
      formula: f?.formula ?? "", summary: f?.summaryFormula ?? false, rollup: f?.rollup ?? "",
      list: (f?.list ?? []).map((i) => ({ value: typed(i.value, key, doc.properties), description: i.description ?? "" })),
      other: f?.allowOther ?? false,
      rules: (f?.indicators ?? []).map((r) => ({
        test: r.test, image: r.image,
        value: r.values?.[0] ? typed(r.values[0], key, doc.properties) : "", to: r.values?.[1] ? typed(r.values[1], key, doc.properties) : "",
      })),
    };
  };
  const id = `${owner}:${at}`;
  const draft = (o: Owner, key: string) => drafts[`${o}:${key}`] ?? saved(o, key);
  const now = draft(owner, at);
  const set = (change: Partial<Draft>, key = at) =>
    setDrafts({ ...drafts, [`${owner}:${key}`]: { ...draft(owner, key), ...change } });
  const choose = (k: Kind) => {
    setKind(k);
    setAt(`${k}1`);
  };

  const ok = async () => {
    const fields = Object.entries(drafts).flatMap(([fid, d]) => {
      const [o, key] = fid.split(":") as [Owner, string];
      const was = saved(o, key);
      const list = d.values === "list" ? d.list.filter((i) => i.value.trim() !== "") : [];
      const formula = d.values === "formula" ? d.formula.trim() : "";
      // Summary tasks use the formula or a roll-up, not both.
      const rollup = o === "task" && !(formula && d.summary) ? d.rollup : "";
      const rules = d.rules.filter((r) => r.image);
      const next = { ...d, name: d.name.trim(), list, formula, rollup, rules, values: formula ? "formula" : list.length ? "list" : "typed" };
      if (JSON.stringify(next) === JSON.stringify({ ...was, name: was.name.trim() })) return [];
      return [{
        owner: o, key, name: next.name, formula: formula || null, summaryFormula: !!formula && d.summary,
        list, allowOther: list.length > 0 && d.other, ...(rollup !== was.rollup ? { rollup } : {}),
        ...(JSON.stringify(rules) !== JSON.stringify(was.rules)
          ? { indicators: rules.map((r) => ({ test: r.test, values: [r.value, r.to].slice(0, TESTS.find((t) => t[0] === r.test)?.[2] ?? 1), image: r.image })) } : {}),
      }];
    });
    // Names that go away first, so two fields can swap names.
    fields.sort((a, b) => Number(a.name !== "") - Number(b.name !== ""));
    if (!fields.length || (await run("setCustomFields", { fields }))) close();
  };

  /** Puts a field or function into the formula where the caret is. */
  const insert = (text: string) => {
    const el = box.current;
    const [from, to] = el ? [el.selectionStart, el.selectionEnd] : [now.formula.length, now.formula.length];
    set({ formula: now.formula.slice(0, from) + text + now.formula.slice(to) });
    el?.focus();
  };
  const others = [...inUse(doc, owner), ...Object.keys(drafts).filter((d) => d.startsWith(`${owner}:`)).map((d) => d.split(":")[1])]
    .filter((k, i, all) => k !== at && all.indexOf(k) === i);
  const names = [...(help?.[owner] ?? []), ...others.map((k) => draft(owner, k).name.trim() || label(k))];
  const date = kind === "date" || kind === "start" || kind === "finish";
  const title = now.name.trim() || label(at);
  const source = (d: Draft) => (d.values === "formula" ? "Formula" : d.values === "list" ? `List (${d.list.filter((i) => i.value.trim()).length})` : "");

  return (
    <Modal title="Custom Fields" width={760} onOk={() => void ok()}>
      <Tabs tabs={["Task fields", "Resource fields"]} now={owner === "task" ? "Task fields" : "Resource fields"}
        onChange={(t) => setOwner(t === "Task fields" ? "task" : "resource")} />
      <div className="grid grid-cols-[300px_1fr] gap-4">
        <div>
          <div className="mb-2 flex items-center gap-2">
            <span className="text-soft">Kind</span>
            <Select value={kind} options={KINDS.map(([k, name]) => [k, name])} onChange={(k) => choose(k as Kind)} />
          </div>
          <div className="h-80 overflow-y-auto border border-line">
            <table className="tbl">
              <thead><tr><th>Field</th><th className="w-20">Values</th><th className="w-12">Used</th></tr></thead>
              <tbody>
                {allKeys(kind).map((key) => {
                  const d = draft(owner, key);
                  return (
                    <tr key={`${owner}:${key}`} aria-selected={key === at} className={key === at ? "bg-sel" : "cursor-pointer hover:bg-hover"}
                      onClick={() => setAt(key)}>
                      <td>
                        <button type="button" className="w-full text-left" aria-pressed={key === at} onClick={() => setAt(key)}>
                          {d.name.trim() ? `${d.name.trim()} (${label(key)})` : label(key)}
                        </button>
                      </td>
                      <td className="text-soft">{source(d)}</td>
                      <td className="text-soft">{used.has(key) ? "Yes" : ""}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>

        <div key={id} className="flex flex-col gap-3">
          <label className="flex items-center gap-2">
            <span className="w-14 text-soft">Name</span>
            <input className="field flex-1" aria-label={`Name of ${label(at)}`} placeholder={label(at)} value={now.name}
              onChange={(e) => set({ name: e.target.value })} />
          </label>
          <p className="text-soft">A name shows as the column title. Leave it empty to keep the usual one.</p>
          <fieldset className="flex flex-col gap-1">
            <legend className="mb-1 font-semibold">Values of {title}</legend>
            {([["typed", "Typed in"], ["list", "Chosen from a list"], ["formula", "Worked out by a formula"]] as [Values, string][])
              // Yes or No is a list already.
              .filter(([v]) => !(v === "list" && kind === "flag"))
              .map(([v, text]) => (
                <label key={v} className="flex items-center gap-2">
                  <input type="radio" name="values" checked={now.values === v} onChange={() => set({ values: v })} />{text}
                </label>
              ))}
          </fieldset>

          {owner === "task" && rollups(kind).length > 0 && (
            <label className="flex items-center gap-2">
              <span className="text-soft">Summary tasks show</span>
              <select className="field" aria-label={`Roll-up of ${label(at)}`} disabled={now.values === "formula" && now.summary}
                value={now.values === "formula" && now.summary ? "" : now.rollup} onChange={(e) => set({ rollup: e.target.value })}>
                <option value="">{now.values === "formula" && now.summary ? "The formula's value" : "Nothing of their own"}</option>
                {rollups(kind).map(([id, name]) => <option key={id} value={id}>{name}</option>)}
              </select>
              <span className="text-soft">of the tasks under them</span>
            </label>
          )}

          <details open={now.rules.length > 0}>
            <summary className="cursor-pointer font-semibold">Graphical indicators{now.rules.length ? ` (${now.rules.length})` : ""}</summary>
            <div className="mt-2 flex flex-col gap-2">
              <table className="tbl">
                <thead><tr><th>Test for {title}</th><th className="w-40">Value</th><th className="w-44">Picture</th><th className="w-8" /></tr></thead>
                <tbody>
                  {[...now.rules, { test: "equals", value: "", to: "", image: "" }].map((rule, i) => {
                    const put = (change: Partial<Rule>) => {
                      const rules = [...now.rules];
                      rules[i] = { ...rule, ...change };
                      set({ rules });
                    };
                    const takes = TESTS.find((t) => t[0] === rule.test)?.[2] ?? 1;
                    const box = (which: "value" | "to", name: string) => (
                      <input className="field w-full min-w-0" aria-label={`${name} of indicator ${i + 1}`} type={date ? "date" : "text"}
                        placeholder={kind === "flag" ? "Yes or No" : kind === "duration" ? "such as 3d" : undefined}
                        value={rule[which]} onChange={(e) => put({ [which]: e.target.value })} />
                    );
                    return (
                      <tr key={i}>
                        <td><select className="field w-full" aria-label={`Test of indicator ${i + 1}`} value={rule.test} onChange={(e) => put({ test: e.target.value })}>
                          {TESTS.filter(([id]) => kind === "text" || !id.toLowerCase().includes("contain")).map(([id, name]) => <option key={id} value={id}>{name}</option>)}
                        </select></td>
                        <td>{takes > 0 && <div className="flex items-center gap-1">{box("value", "Value")}{takes > 1 && <>and{box("to", "Upper value")}</>}</div>}</td>
                        <td><div className="flex items-center gap-1.5">
                          {rule.image && <Indicator image={rule.image} />}
                          <select className="field w-full" aria-label={`Picture of indicator ${i + 1}`} value={rule.image} onChange={(e) => put({ image: e.target.value })}>
                            <option value="">{i < now.rules.length ? "None" : "Choose…"}</option>
                            {IMAGES.map(([id, name]) => <option key={id} value={id}>{name}</option>)}
                          </select>
                        </div></td>
                        <td>{i < now.rules.length && (
                          <button type="button" className="btn px-1" aria-label={`Remove indicator ${i + 1}`} title="Remove this indicator"
                            onClick={() => set({ rules: now.rules.filter((_, n) => n !== i) })}>×</button>
                        )}</td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
              <p className="text-soft">The sheets show the picture of the first test that holds in place of the value, and nothing when none holds. Rest the pointer on a picture to read the value.</p>
            </div>
          </details>

          {now.values === "list" && (
            <div className="flex flex-col gap-2">
              <table className="tbl">
                <thead><tr><th className="w-44">Value</th><th>Description</th><th className="w-8" /></tr></thead>
                <tbody>
                  {[...now.list, { value: "", description: "" }].map((item, i) => {
                    const put = (change: Partial<Item>) => {
                      const list = [...now.list];
                      list[i] = { ...item, ...change };
                      set({ list });
                    };
                    return (
                      <tr key={i}>
                        <td><input className="field w-full" aria-label={`Value ${i + 1}`} type={date ? "date" : "text"}
                          placeholder={kind === "duration" ? "such as 3d or 2w" : undefined}
                          value={item.value} onChange={(e) => put({ value: e.target.value })} /></td>
                        <td><input className="field w-full" aria-label={`Description of value ${i + 1}`} value={item.description}
                          onChange={(e) => put({ description: e.target.value })} /></td>
                        <td>{i < now.list.length && (
                          <button type="button" className="btn px-1" aria-label={`Remove value ${i + 1}`} title="Remove this value"
                            onClick={() => set({ list: now.list.filter((_, n) => n !== i) })}>×</button>
                        )}</td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
              <label className="flex items-center gap-2">
                <input type="checkbox" checked={now.other} onChange={(e) => set({ other: e.target.checked })} />
                Allow other values to be typed in
              </label>
              <p className="text-soft">Without that, a value that is not in the list is taken out of the tasks or resources that have it.</p>
            </div>
          )}

          {now.values === "formula" && (
            <div className="flex flex-col gap-2">
              <textarea ref={box} className="field h-24 w-full font-mono" aria-label={`Formula of ${label(at)}`} spellCheck={false}
                placeholder={'such as IIf([Finish] > [Deadline], "Late", "On time")'}
                value={now.formula} onChange={(e) => set({ formula: e.target.value })} />
              <div className="flex flex-wrap items-center gap-2">
                <select className="field" aria-label="Insert a field" value="" onChange={(e) => e.target.value && insert(`[${e.target.value}]`)}>
                  <option value="">Insert a field…</option>
                  {names.map((n) => <option key={n} value={n}>{n}</option>)}
                </select>
                <select className="field" aria-label="Insert a function" value="" onChange={(e) => e.target.value && insert(`${e.target.value}(`)}>
                  <option value="">Insert a function…</option>
                  {(help?.functions ?? []).map((n) => <option key={n} value={n}>{n}</option>)}
                </select>
              </div>
              {owner === "task" && (
                <label className="flex items-center gap-2">
                  <input type="checkbox" checked={now.summary} onChange={(e) => set({ summary: e.target.checked })} />
                  Use the formula for summary tasks too
                </label>
              )}
              <p className="text-soft">
                The result should be {HINT[parts(at)!.kind]}. Durations and work count in minutes: divide by 480 for days of 8 hours.
                The values typed into this field so far are replaced.
              </p>
            </div>
          )}
        </div>
      </div>
    </Modal>
  );
}
