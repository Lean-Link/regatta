import { Fragment, useEffect, useState } from "react";
import { fileCommands } from "../Backstage";
import { setUi } from "../store";

/** One command of the ribbon, as tell-me search lists it. */
export interface Found { name: string; where: string; tip: string; off: boolean; run: () => void }

/**
 * Every command of the ribbon and, after them, of the File page. The ribbon's are read from the copy of all its tabs that the ribbon keeps (out of sight) while the
 * search box is in use: buttons, the entries of menus, and check boxes.
 */
export function commands(): Found[] {
  const out: Found[] = [];
  for (const tab of document.querySelectorAll<HTMLElement>("[data-tellme] [data-tab]")) {
    for (const el of tab.querySelectorAll<HTMLElement>("button, label")) {
      const box = el.tagName === "LABEL" ? el.querySelector<HTMLInputElement>("input[type=checkbox]") : null;
      if (el.tagName === "LABEL" && !box) continue;
      const target = (box ?? el) as HTMLButtonElement | HTMLInputElement;
      const name = ((box ? el.textContent : el.getAttribute("aria-label") ?? el.textContent) ?? "").replace("▾", "").trim() || el.title;
      if (!name) continue;
      const group = el.closest("[role=group]")?.getAttribute("aria-label");
      const menu = el.closest<HTMLElement>("[data-menu]")?.dataset.menu;
      out.push({
        name, where: [tab.dataset.tab, group, menu].filter(Boolean).join(" > "), tip: el.title && el.title !== name ? el.title : "",
        off: target.disabled, run: () => target.click(),
      });
    }
  }
  // Only with the ribbon's own: the File page has none of its own to offer while the ribbon's copy is not there.
  return out.length ? [...out, ...fileCommands()] : out;
}

/** The commands that hold every word typed, those whose name begins with the text first. */
export function matches(all: Found[], text: string, most = 8): Found[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const first = text.trim().toLowerCase();
  return all
    .filter((c) => words.every((w) => `${c.name} ${c.where} ${c.tip}`.toLowerCase().includes(w)))
    .map((c, i) => ({ c, i, rank: c.name.toLowerCase().startsWith(first) ? 0 : words.every((w) => c.name.toLowerCase().includes(w)) ? 1 : 2 }))
    .sort((a, b) => a.rank - b.rank || Number(a.c.off) - Number(b.c.off) || a.i - b.i)
    .slice(0, most).map((x) => x.c);
}

/** What the empty box offers, as Microsoft Project offers a few suggested actions. */
const SUGGESTED = ["Critical Tasks", "Change Working Time", "Project Information"];
export const suggested = (all: Found[]): Found[] =>
  SUGGESTED.map((n) => all.find((c) => c.name === n)).filter((c) => c !== undefined);
const plain = (s: string) => s.replace("…", "").trim().toLowerCase();

/** The search box in the title bar: finds a command of the ribbon by what it is called and runs it. */
export function TellMe({ asking, setAsking, version }: { asking: boolean; setAsking: (on: boolean) => void; version: number }) {
  const [text, setText] = useState("");
  const [found, setFound] = useState<Found[]>([]);
  const [at, setAt] = useState(0);
  // After the ribbon has drawn its copy of all tabs.
  useEffect(() => {
    // Under the commands found, the help texts on what was typed.
    const help: Found = { name: `Search the help for "${text.trim()}"`, where: "Help", tip: "", off: false, run: () => setUi({ dialog: { kind: "help", search: text.trim() } }) };
    setFound(!asking ? [] : text.trim() ? [...matches(commands(), text), help] : suggested(commands()));
    setAt(0);
  }, [asking, text, version]);
  const leave = () => {
    setText("");
    setAsking(false);
  };
  const go = (c: Found | undefined) => {
    if (!c || c.off) return;
    c.run();
    leave();
    (document.activeElement as HTMLElement | null)?.blur();
  };
  // A name that is exactly the text is the best match; the rest are listed as commands.
  const best = text.trim() !== "" && found.length > 1 && plain(found[0].name) === plain(text);
  const last = found.length - 1;
  const heading = (i: number) =>
    text.trim() && i === last ? "Help" : !text.trim() ? (i === 0 ? "Suggestions" : "") : i === 0 ? (best ? "Best match" : "Commands") : i === 1 && best ? "Commands" : "";
  return (
    <div className="relative mr-1 w-60 shrink-0">
      <input id="tell-me" className="field h-6 w-full" role="combobox" aria-expanded={found.length > 0} aria-controls="tell-me-list"
        aria-label="Search commands" placeholder="Search commands" title="Type to search and use the up and down arrow keys to navigate (Alt+Q)" autoComplete="off"
        value={text} onFocus={() => setAsking(true)} onBlur={leave} onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            if (found.length) setAt((at + (e.key === "ArrowDown" ? 1 : found.length - 1)) % found.length);
          } else if (e.key === "Enter") {
            e.preventDefault();
            go(found[at]);
          } else if (e.key === "Escape") {
            e.preventDefault();
            e.currentTarget.blur();
          }
          e.stopPropagation();
        }} />
      {asking && (found.length > 0 || text.trim() !== "") && (
        <div id="tell-me-list" role="listbox" aria-label="Commands" className="absolute right-0 top-7 z-50 w-96 rounded-md border border-line bg-panel py-1 shadow-lg">
          {text.trim() !== "" && found.length < 2 && <div className="px-2.5 py-1 text-soft">No command is called that.</div>}
          {found.length ? found.map((c, i) => (
            <Fragment key={`${c.where}/${c.name}/${i}`}>
            {heading(i) && <div role="presentation" className="px-2.5 pb-0.5 pt-1 text-[11px] font-semibold text-soft">{heading(i)}</div>}
            <div key={`${c.where}/${c.name}/${i}`} role="option" aria-selected={i === at} aria-disabled={c.off} title={c.tip || undefined}
              className={`cursor-default px-2.5 py-1 ${i === at ? "bg-hover" : ""} ${c.off ? "opacity-45" : ""}`}
              onMouseDown={(e) => e.preventDefault()} onMouseEnter={() => setAt(i)} onClick={() => go(c)}>
              <div>{c.name}</div>
              {!(text.trim() && i === last) && <div className="text-[11px] text-soft">{c.where}{c.off ? " (not available now)" : ""}</div>}
            </div>
            </Fragment>
          )) : null}
        </div>
      )}
    </div>
  );
}
