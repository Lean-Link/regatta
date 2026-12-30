import { useState } from "react";
import { run, useDoc } from "../store";
import {
  BAR_HEIGHTS, BAR_ITEMS, BAR_TEXTS, css, DATE_FORMATS, FONT_SIZES, FONTS, hasInterval, hasText, INTERVALS, isBarText, LINE_KINDS, LINES, LINK_SHAPES, PALETTE, shapesOf, TEXT_ITEMS,
  type BarStyle, type Layout as LayoutStyle, type Line, type TextStyle,
} from "../styles";
import { Check, close, Field, Modal } from "./Modal";

/** A colour to choose: the usual one, one of a few, or any other. */
export function Colour({ label, value, onChange }: { label: string; value: string | undefined; onChange: (v: string | undefined) => void }) {
  return (
    <div role="group" aria-label={label} className="flex items-center gap-1">
      <button type="button" aria-pressed={!value} title="The usual colour"
        className={`h-6 rounded border px-1.5 text-[11px] ${value ? "border-line" : "border-accent"}`} onClick={() => onChange(undefined)}>Auto</button>
      {PALETTE.map((c) => (
        <button key={c} type="button" aria-pressed={value === c} aria-label={c} title={c}
          className={`h-6 w-6 rounded border ${value === c ? "border-ink" : "border-line"}`} style={{ background: c }} onClick={() => onChange(c)} />
      ))}
      <input type="color" aria-label={`${label}: any colour`} title="Any colour" className="h-6 w-7 cursor-pointer rounded border border-line bg-transparent p-0"
        value={value ?? "#808080"} onChange={(e) => onChange(e.target.value)} />
    </div>
  );
}

/** Format > Text Styles: how the rows of each kind of task are written. */
export function TextStyles() {
  const doc = useDoc();
  const [all, setAll] = useState<Record<string, TextStyle>>(doc.properties.styles?.text ?? {});
  const [item, setItem] = useState("all");
  const now = all[item] ?? {};
  const set = (change: TextStyle) => setAll({ ...all, [item]: { ...now, ...change } });
  const changed = (id: string) => Object.values(all[id] ?? {}).some(Boolean);
  return (
    <Modal title="Text Styles" width={520} extra={<button type="button" className="btn" onClick={() => setAll({})}>Reset All</button>}
      onOk={async () => {
        if (JSON.stringify(all) === JSON.stringify(doc.properties.styles?.text ?? {})) return close();
        if (await run("setStyles", { text: all })) close();
      }}>
      <Field label="Item to change">
        <select className="field" value={item} onChange={(e) => setItem(e.target.value)}>
          {TEXT_ITEMS.map(([id, name]) => <option key={id} value={id}>{name}{changed(id) ? " •" : ""}</option>)}
        </select>
      </Field>
      <div className="mt-3 flex flex-wrap gap-x-5 gap-y-2">
        <Check label="Bold" value={!!now.bold} onChange={(bold) => set({ bold })} />
        <Check label="Italic" value={!!now.italic} onChange={(italic) => set({ italic })} />
        <Check label="Underline" value={!!now.underline} onChange={(underline) => set({ underline })} />
        <Check label="Strikethrough" value={!!now.strike} onChange={(strike) => set({ strike })} />
      </div>
      <div className="mt-3 grid grid-cols-[110px_1fr] items-center gap-y-2">
        <span className="text-soft">Font</span>
        <select aria-label="Font" className="field w-56" value={now.font ?? ""} onChange={(e) => set({ font: e.target.value || undefined })}>
          <option value="">The usual one</option>
          {[...new Set([...FONTS, ...(now.font ? [now.font] : [])])].map((f) => <option key={f} value={f}>{f}</option>)}
        </select>
        <span className="text-soft">Size</span>
        <select aria-label="Size" className="field w-56" value={now.size ?? ""} onChange={(e) => set({ size: Number(e.target.value) || undefined })}>
          <option value="">The usual one</option>
          {[...new Set([...FONT_SIZES, ...(now.size ? [now.size] : [])])].sort((a, b) => a - b).map((n) => <option key={n} value={n}>{n}</option>)}
        </select>
        <span className="text-soft">Colour</span><Colour label="Colour" value={now.color} onChange={(color) => set({ color })} />
        {!isBarText(item) && (
          <><span className="text-soft">Background</span><Colour label="Background" value={now.background} onChange={(background) => set({ background })} /></>
        )}
      </div>
      <div className="mt-4 rounded border border-line px-3 py-2">
        <span className="mr-3 text-soft">Sample</span><span data-sample className="rounded px-1" style={css(now)}>Task name 12-01-26</span>
      </div>
      <p className="mt-3 text-soft">
        Rows grow, all alike, to hold the largest size in use. A task takes the styles of every kind it is: All first, then critical or noncritical, milestone, summary, inactive. A later one adds to an earlier one, and its colours win.
      </p>
    </Modal>
  );
}

const TEXTS: ["left" | "right" | "top" | "bottom" | "inside", string][] = [["left", "Left"], ["right", "Right"], ["top", "Top"], ["bottom", "Bottom"], ["inside", "Inside"]];

/** Format > Bar Styles: the colour, the shape and the text of each kind of bar. */
export function BarStyles() {
  const doc = useDoc();
  const [all, setAll] = useState<Record<string, BarStyle>>(doc.properties.styles?.bars ?? {});
  const set = (item: string, change: BarStyle) => setAll({ ...all, [item]: { ...all[item], ...change } });
  return (
    <Modal title="Bar Styles" width={1180} extra={<button type="button" className="btn" onClick={() => setAll({})}>Reset All</button>}
      onOk={async () => {
        // "The usual one" is no setting at all.
        const clean = Object.fromEntries(Object.entries(all).map(([k, v]) => [k, Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined))]));
        if (JSON.stringify(clean) === JSON.stringify(doc.properties.styles?.bars ?? {})) return close();
        if (await run("setStyles", { bars: clean })) close();
      }}>
      <table className="w-full border-separate border-spacing-y-1.5">
        <thead>
          <tr className="text-left text-soft">
            <th className="font-normal">Bar</th><th className="font-normal">Colour</th><th className="font-normal">Shape</th>
            {TEXTS.map(([, name]) => <th key={name} className="font-normal">Text {name.toLowerCase()}</th>)}
          </tr>
        </thead>
        <tbody>
          {BAR_ITEMS.map(([item, name]) => {
            const now = all[item] ?? {};
            const shapes = shapesOf(item);
            return (
              <tr key={item}>
                <th scope="row" className="pr-2 text-left font-normal whitespace-nowrap">{name}</th>
                <td className="pr-2"><Colour label={`${name} colour`} value={now.color} onChange={(color) => set(item, { color })} /></td>
                <td className="pr-2">
                  {shapes.length > 0 && (
                    <select className="field" aria-label={`${name} shape`} value={now.shape ?? ""} onChange={(e) => set(item, { shape: e.target.value || undefined })}>
                      <option value="">{item === "critical" || item === "manual" ? "As Task" : shapes[0][1]}</option>
                      {shapes.slice(item === "critical" || item === "manual" ? 0 : 1).map(([id, text]) => <option key={id} value={id}>{text}</option>)}
                    </select>
                  )}
                </td>
                {TEXTS.map(([side, text]) => (
                  <td key={side} className="pr-1">
                    {hasText(item) && !(item === "milestone" && side === "inside") && (
                      <select className="field w-[124px]" aria-label={`${name} text ${text.toLowerCase()}`}
                        value={now[side] === undefined ? "usual" : now[side] || "none"}
                        onChange={(e) => set(item, { [side]: e.target.value === "usual" ? undefined : e.target.value === "none" ? "" : e.target.value })}>
                        <option value="usual">{item === "critical" || item === "manual" ? "As Task" : usual(item, side)}</option>
                        <option value="none">None</option>
                        {BAR_TEXTS.map(([id, title]) => <option key={id} value={id}>{title}</option>)}
                      </select>
                    )}
                  </td>
                ))}
              </tr>
            );
          })}
        </tbody>
      </table>
      <p className="mt-3 text-soft">
        A critical bar is drawn as such while Critical Tasks is ticked on this tab. A bar colour given to a single task wins over its style.
      </p>
    </Modal>
  );
}

/** What stands beside a bar while its style names no text. */
function usual(item: string, side: keyof BarStyle): string {
  if (side !== "right" || item === "summary") return "Usual (none)";
  return item === "milestone" ? "Usual (date)" : "Usual (resources)";
}

/** What is set, without the entries that say "the usual". */
const set = <T extends object>(all: Record<string, T>) =>
  Object.fromEntries(Object.entries(all).map(([k, v]) => [k, Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined))]));

/** Format > Gridlines: how the lines of the chart and of the sheet are drawn. */
export function Gridlines() {
  const doc = useDoc();
  const [all, setAll] = useState<Record<string, Line>>(doc.properties.styles?.gridlines ?? {});
  const change = (line: string, c: Line) => setAll({ ...all, [line]: { ...all[line], ...c } });
  return (
    <Modal title="Gridlines" width={900} extra={<button type="button" className="btn" onClick={() => setAll({})}>Reset All</button>}
      onOk={async () => {
        if (JSON.stringify(set(all)) === JSON.stringify(doc.properties.styles?.gridlines ?? {})) return close();
        if (await run("setStyles", { gridlines: set(all) })) close();
      }}>
      <table className="w-full border-separate border-spacing-y-1.5">
        <thead><tr className="text-left text-soft"><th className="font-normal">Line</th><th className="font-normal">Type</th><th className="font-normal">Colour</th><th className="font-normal">At interval</th></tr></thead>
        <tbody>
          {LINES.map(([id, name, usual]) => (
            <tr key={id}>
              <th scope="row" className="pr-2 text-left font-normal whitespace-nowrap">{name}</th>
              <td className="pr-2">
                <select className="field" aria-label={`${name} type`} value={all[id]?.kind ?? ""} onChange={(e) => change(id, { kind: e.target.value || undefined })}>
                  <option value="">Usual ({LINE_KINDS.find((k) => k[0] === usual)![1].toLowerCase()})</option>
                  {LINE_KINDS.map(([kind, text]) => <option key={kind} value={kind}>{text}</option>)}
                </select>
              </td>
              <td className="pr-2"><Colour label={`${name} colour`} value={all[id]?.color} onChange={(color) => change(id, { color })} /></td>
              <td>
                {hasInterval(id) && (
                  <div className="flex items-center gap-1.5">
                    <select className="field" aria-label={`${name} at interval`}
                      value={!all[id]?.interval ? "" : INTERVALS.includes(all[id].interval!) ? all[id].interval : "other"}
                      onChange={(e) => change(id, e.target.value === "" ? { interval: undefined, intervalKind: undefined, intervalColor: undefined }
                        : { interval: e.target.value === "other" ? 5 : Number(e.target.value) })}>
                      <option value="">None</option>
                      {INTERVALS.map((n) => <option key={n} value={n}>{n}</option>)}
                      <option value="other">Other</option>
                    </select>
                    {all[id]?.interval && !INTERVALS.includes(all[id].interval!) && (
                      <input className="field w-14" aria-label={`${name} at interval, other`} inputMode="numeric" value={all[id].interval}
                        onChange={(e) => change(id, { interval: Math.max(5, Math.min(99, Math.round(Number(e.target.value)) || 5)) })} />
                    )}
                    {all[id]?.interval && (
                      <>
                        <select className="field" aria-label={`${name} at interval type`} value={all[id]?.intervalKind ?? "solid"}
                          onChange={(e) => change(id, { intervalKind: e.target.value === "solid" ? undefined : e.target.value })}>
                          {LINE_KINDS.map(([kind, text]) => <option key={kind} value={kind}>{text}</option>)}
                        </select>
                        <Colour label={`${name} at interval colour`} value={all[id]?.intervalColor} onChange={(intervalColor) => change(id, { intervalColor })} />
                      </>
                    )}
                  </div>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </Modal>
  );
}

/** Format > Layout: link lines, the height of task bars, dates beside bars, split bars. */
export function Layout() {
  const doc = useDoc();
  const [now, setNow] = useState<LayoutStyle>(doc.properties.styles?.layout ?? {});
  const clean = Object.fromEntries(Object.entries(now).filter(([, x]) => x !== undefined));
  return (
    <Modal title="Layout" width={460} extra={<button type="button" className="btn" onClick={() => setNow({})}>Reset</button>}
      onOk={async () => {
        if (JSON.stringify(clean) === JSON.stringify(doc.properties.styles?.layout ?? {})) return close();
        if (await run("setStyles", { layout: clean })) close();
      }}>
      <fieldset>
        <legend className="mb-1 text-soft">Links</legend>
        <div className="flex flex-col gap-1.5">
          {LINK_SHAPES.map(([id, text]) => (
            <label key={id} className="flex items-center gap-2">
              <input type="radio" name="links" checked={(now.links ?? "elbow") === id} onChange={() => setNow({ ...now, links: id === "elbow" ? undefined : id })} />{text}
            </label>
          ))}
        </div>
      </fieldset>
      <div className="mt-4 grid grid-cols-2 gap-3">
        <Field label="Date format">
          <select className="field" value={now.dateFormat ?? ""} onChange={(e) => setNow({ ...now, dateFormat: e.target.value || undefined })}>
            <option value="">Usual</option>
            {DATE_FORMATS.map(([id, text]) => <option key={id} value={id}>{text}</option>)}
          </select>
        </Field>
        <Field label="Bar height">
          <select className="field" value={now.barHeight ?? ""} onChange={(e) => setNow({ ...now, barHeight: e.target.value ? Number(e.target.value) : undefined })}>
            <option value="">Usual (13)</option>
            {BAR_HEIGHTS.map((h) => <option key={h} value={h}>{h}</option>)}
          </select>
        </Field>
      </div>
      <div className="mt-4">
        <Check label="Show bar splits" value={now.splits !== false} onChange={(on) => setNow({ ...now, splits: on ? undefined : false })} />
        <div className="mt-1.5"><Check label="Round bars to whole days" value={now.round !== false} onChange={(on) => setNow({ ...now, round: on ? undefined : false })} /></div>
      </div>
      <p className="mt-3 text-soft">Link lines are drawn while Link Lines is ticked on this tab. The date format is for dates beside bars; the usual one beside a milestone is the short one, 28-01.</p>
    </Modal>
  );
}
