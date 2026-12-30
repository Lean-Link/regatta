import { useState } from "react";
import { allKeys, choices, fullName, inUse, KINDS, label, listOnly, parts, shown, typed, worked, type Owner } from "../custom";
import { useDoc } from "../store";
import type { CustomValues } from "../types";

/** The Custom Fields page of Task Information and Resource Information: one row per field the
 *  plan uses, and a list to start using another. What is typed goes to `onChange` as typed. */
export function CustomFields({ owner, values, draft, onChange }: {
  owner: Owner; values: CustomValues | undefined; draft: Record<string, unknown>;
  onChange: (key: string, value: string | boolean) => void;
}) {
  const doc = useDoc();
  const [more, setMore] = useState<string[]>([]);
  const fields = [...new Set([...inUse(doc, owner), ...more])];
  const now = (key: string) => (key in draft ? draft[key] : typed(values?.[key], key, doc.properties));
  const box = (key: string) => {
    const kind = parts(key)!.kind;
    const name = fullName(doc.properties, owner, key);
    if (kind === "flag") {
      const on = key in draft ? draft[key] === true : values?.[key] !== undefined;
      return <input type="checkbox" aria-label={name} checked={on} onChange={(e) => onChange(key, e.target.checked)} />;
    }
    if (worked(doc.properties, owner, key)) {
      return <input className="field w-full" aria-label={name} disabled title="Worked out by a formula"
        value={values?.[key] ? shown(values[key], key, doc.properties) : ""} />;
    }
    const date = kind === "date" || kind === "start" || kind === "finish";
    const list = choices(doc.properties, owner, key);
    if (list && listOnly(doc.properties, owner, key)) {
      // A value from before the list was made stays until another is chosen.
      const held = String(now(key));
      return (
        <select className="field w-full" aria-label={name} value={held} onChange={(e) => onChange(key, e.target.value)}>
          {(list.some((o) => o[0] === held) ? list : [...list, [held, held] as [string, string]]).map(([v, t]) => <option key={v} value={v}>{t}</option>)}
        </select>
      );
    }
    return (
      <input className="field w-full" aria-label={name} type={date ? "date" : "text"} list={list ? `values-${owner}-${key}` : undefined}
        inputMode={kind === "number" || kind === "cost" ? "decimal" : undefined}
        placeholder={kind === "duration" ? "such as 3d or 2w" : undefined}
        value={String(now(key))} onChange={(e) => onChange(key, e.target.value)} />
    );
  };
  // The lists of the fields that take other values too.
  const offered = (key: string) => {
    const list = listOnly(doc.properties, owner, key) ? undefined : choices(doc.properties, owner, key);
    return list && <datalist key={key} id={`values-${owner}-${key}`}>{list.slice(1).map(([v, t]) => <option key={v} value={v}>{t}</option>)}</datalist>;
  };
  return (
    <div className="flex flex-col gap-3">
      {fields.length === 0
        ? <p className="text-soft">This plan does not use any custom field yet. Choose one below to keep a value of your own here: a text, a number, a cost, a date, a yes or no, or a duration.</p>
        : (
          <table className="tbl">
            <thead><tr><th>Field</th><th className="w-64">Value</th></tr></thead>
            <tbody>{fields.map((key) => <tr key={key}><td>{fullName(doc.properties, owner, key)}</td><td>{box(key)}</td></tr>)}</tbody>
          </table>
        )}
      {fields.map(offered)}
      <div className="flex items-center gap-3">
        <select className="field" aria-label="Add a field" value="" onChange={(e) => e.target.value && setMore([...more, e.target.value])}>
          <option value="">Add a field…</option>
          {KINDS.map(([kind, name]) => (
            <optgroup key={kind} label={name}>
              {allKeys(kind).filter((k) => !fields.includes(k)).map((k) => <option key={k} value={k}>{label(k)}</option>)}
            </optgroup>
          ))}
        </select>
        <span className="text-soft">To give a field a name, a list of values or a formula, use Custom Fields on the Project tab.</span>
      </div>
    </div>
  );
}
