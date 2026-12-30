import {
  useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type MouseEvent, type ReactNode,
} from "react";
import { flushSync } from "react-dom";
import { Icon } from "./Icon";

import { ROW } from "../row";
export { ROW };
export const HEAD = 44;
const JUSTIFY = { left: "", center: "justify-center", right: "justify-end" };
const NUMBER = 40;

export interface GridColumn {
  id: string; title: string; width: number; right?: boolean;
  /** Where the cells and the title stand in the column; without it numbers stand right and the rest left. */
  align?: "left" | "center" | "right"; titleAlign?: "left" | "center" | "right";
  /** A long title stays on one line. */
  oneLine?: boolean;
  /** Long texts in the cells go on over more lines. */
  wrapText?: boolean;
  text: (row: number) => string;
  node?: (row: number) => ReactNode;
  editable?: (row: number) => boolean;
  options?: [string, string][];
}
/** How a cell that wraps its text is written: up to four lines, broken inside a word when it must be. */
export const WRAPPED = "min-w-0 whitespace-normal break-words leading-[16px] line-clamp-4";
interface Props {
  columns: GridColumn[];
  count: number;
  top: number;
  height: number;
  row: number;
  col: number;
  label: string;
  number?: (row: number) => string;
  selected: (row: number) => boolean;
  rowClass?: (row: number) => string;
  /** How the text of a row is written: a text style of the plan. */
  rowStyle?: (row: number) => CSSProperties | undefined;
  /** How the text of one cell is written, over the style of its row. */
  cellStyle?: (row: number, column: string) => CSSProperties | undefined;
  /** The same for the column titles and the row numbers. */
  headStyle?: CSSProperties;
  /** A right click on a column's title. */
  onHeadMenu?: (column: string) => void;
  /** The line under each row and the line right of each cell, where the plan draws them its own way. */
  rowLine?: CSSProperties;
  /** A line at interval: every so many rows the line under the row is drawn this way. */
  rowLineEvery?: { every: number; style: CSSProperties };
  cellLine?: CSSProperties;
  onMove: (row: number, col: number, how: { range: boolean; toggle: boolean }) => void;
  onCommit?: (row: number, column: string, text: string) => void;
  onReveal: (row: number) => void;
  onWidth: (column: string, width: number) => void;
  onKey?: (e: KeyboardEvent) => boolean;
  onOpen?: (row: number) => void;
  onContext?: (row: number, x: number, y: number) => void;
  onDragRow?: (from: number, to: number) => void;
  filterFor?: (column: string) => { on: boolean; open: (x: number, y: number) => void } | null;
}

/** An editable, virtual sheet. It never scrolls vertically itself: `top` comes from the parent. */
export function Grid(p: Props) {
  const root = useRef<HTMLDivElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const [edit, setEdit] = useState<{ row: number; col: number; text: string } | null>(null);
  const [drop, setDrop] = useState<number | null>(null);
  const done = useRef(false);

  const lefts: number[] = [];
  let width = NUMBER;
  for (const c of p.columns) {
    lefts.push(width);
    width += c.width;
  }
  const col = Math.min(p.col, p.columns.length - 1);

  // Keep the active cell in view sideways; the parent does it vertically.
  useLayoutEffect(() => {
    const s = scroller.current;
    const c = p.columns[col];
    if (!s || !c) return;
    const left = lefts[col];
    if (left - NUMBER < s.scrollLeft) s.scrollLeft = left - NUMBER;
    else if (left + c.width > s.scrollLeft + s.clientWidth) s.scrollLeft = left + c.width - s.clientWidth;
  }, [col, p.row]);

  // A deleted or filtered row must not keep an open editor.
  useEffect(() => {
    if (edit && edit.row >= p.count) setEdit(null);
  }, [p.count]);

  const start = (row: number, c: number, text?: string) => {
    const column = p.columns[c];
    if (!column || !p.onCommit || !(column.editable?.(row) ?? false)) return;
    done.current = false;
    setEdit({ row, col: c, text: text ?? column.text(row) });
  };
  const finish = (save: boolean, text?: string) => {
    if (!edit || done.current) return;
    done.current = true;
    const column = p.columns[edit.col];
    const value = text ?? edit.text;
    setEdit(null);
    if (save && value !== column.text(edit.row)) p.onCommit?.(edit.row, column.id, value);
    root.current?.focus({ preventScroll: true });
  };
  const go = (row: number, c: number, range = false) => {
    const r = Math.max(0, Math.min(p.count - 1, row));
    p.onMove(r, Math.max(0, Math.min(p.columns.length - 1, c)), { range, toggle: false });
    p.onReveal(r);
  };
  const tab = (back: boolean) => {
    const c = col + (back ? -1 : 1);
    if (c < 0) go(p.row - 1, p.columns.length - 1);
    else if (c >= p.columns.length) go(p.row + 1, 0);
    else go(p.row, c);
  };

  const keys = (e: KeyboardEvent) => {
    if (edit) return;
    if (p.onKey?.(e)) return e.preventDefault();
    const page = Math.max(1, Math.floor((p.height - HEAD) / ROW) - 1);
    const ctrl = e.ctrlKey || e.metaKey;
    const moves: Record<string, () => void> = {
      ArrowUp: () => go(p.row - 1, col, e.shiftKey),
      ArrowDown: () => go(p.row + 1, col, e.shiftKey),
      ArrowLeft: () => go(p.row, col - 1),
      ArrowRight: () => go(p.row, col + 1),
      PageUp: () => go(p.row - page, col, e.shiftKey),
      PageDown: () => go(p.row + page, col, e.shiftKey),
      Home: () => go(ctrl ? 0 : p.row, 0),
      End: () => go(ctrl ? p.count - 1 : p.row, p.columns.length - 1),
      Tab: () => tab(e.shiftKey),
      Enter: () => (e.shiftKey ? go(p.row - 1, col) : go(p.row + 1, col)),
      F2: () => start(p.row, col),
    };
    // Ctrl+F2 and Shift+F2 belong to the window: link, and Task Information.
    if (e.altKey || (e.key === "F2" && (ctrl || e.shiftKey))) return;
    const move = moves[e.key];
    if (move) {
      e.preventDefault();
      move();
    } else if (["Dead", "Process"].includes(e.key) || (e.key.length === 1 && !ctrl && e.key !== " ")) {
      // The editor opens empty and focused before the browser delivers the character, so accents
      // and other composed input arrive whole.
      flushSync(() => start(p.row, col, p.columns[col]?.options ? undefined : ""));
    }
  };

  const resize = (e: MouseEvent, c: GridColumn) => {
    e.preventDefault();
    e.stopPropagation();
    const from = e.clientX;
    const move = (m: globalThis.MouseEvent) => p.onWidth(c.id, Math.max(28, c.width + m.clientX - from));
    const up = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };

  /** Dragging a row number moves the row. */
  const dragRow = (e: MouseEvent, row: number) => {
    if (!p.onDragRow || e.button !== 0) return;
    const box = root.current!.getBoundingClientRect();
    let to: number | null = null;
    const move = (m: globalThis.MouseEvent) => {
      if (to === null && Math.abs(m.clientY - e.clientY) < 6) return;
      to = Math.max(0, Math.min(p.count, Math.round((m.clientY - box.top - HEAD + p.top) / ROW)));
      setDrop(to);
    };
    const up = () => {
      window.removeEventListener("mousemove", move);
      window.removeEventListener("mouseup", up);
      setDrop(null);
      if (to !== null && to !== row && to !== row + 1) p.onDragRow?.(row, to);
    };
    window.addEventListener("mousemove", move);
    window.addEventListener("mouseup", up);
  };

  const first = Math.max(0, Math.floor(p.top / ROW));
  const last = Math.min(p.count, Math.ceil((p.top + p.height - HEAD) / ROW) + 1);
  const rows = [];
  for (let r = first; r < last; r++) {
    const on = p.selected(r);
    rows.push(
      <div key={r} role="row" aria-rowindex={r + 2} aria-selected={on}
        className={`absolute flex border-b border-line ${on ? "bg-sel" : "bg-panel"} ${p.rowClass?.(r) ?? ""}`}
        style={{ ...(on ? { ...p.rowStyle?.(r), background: undefined } : p.rowStyle?.(r)), ...p.rowLine, ...(p.rowLineEvery && (r + 1) % p.rowLineEvery.every === 0 ? p.rowLineEvery.style : undefined), top: r * ROW - p.top, height: ROW, width }}
        onContextMenu={(e) => {
          e.preventDefault();
          if (!on) p.onMove(r, col, { range: false, toggle: false });
          p.onContext?.(r, e.clientX, e.clientY);
        }}>
        <div role="rowheader" style={{ ...p.headStyle, width: NUMBER }}
          className={`sticky left-0 z-10 flex shrink-0 items-center justify-center border-r border-line text-soft ${on ? "bg-sel" : "bg-raised"}`}
          onMouseDown={(e) => {
            if (e.button) return;
            p.onMove(r, col, { range: e.shiftKey, toggle: e.ctrlKey || e.metaKey });
            dragRow(e, r);
          }}
          onDoubleClick={() => p.onOpen?.(r)}>
          {p.number ? p.number(r) : r + 1}
        </div>
        {p.columns.map((c, i) => {
          const editing = edit?.row === r && edit.col === i;
          const active = r === p.row && i === col;
          const own = p.cellStyle?.(r, c.id);
          return (
            <div key={c.id} role="gridcell" aria-colindex={i + 2}
              style={{ ...p.cellLine, ...(on && own ? { ...own, background: undefined } : own), width: c.width }}
              className={`relative flex shrink-0 items-center overflow-hidden border-r border-line ${c.right ? "tabular-nums" : ""} ${JUSTIFY[c.align ?? (c.right ? "right" : "left")]} ${editing ? "" : "px-1.5"} ${active && !editing ? "outline-2 -outline-offset-2 outline-accent" : ""}`}
              onMouseDown={(e) => {
                if (e.button || editing) return;
                const again = active && on && !e.shiftKey && !e.ctrlKey;
                p.onMove(r, i, { range: e.shiftKey, toggle: e.ctrlKey || e.metaKey });
                // A second click on the active cell edits it, unless it becomes a double click.
                if (again && e.detail === 1) {
                  const cell = e.currentTarget;
                  const t = window.setTimeout(() => cell.isConnected && start(r, i), 280);
                  cell.addEventListener("dblclick", () => window.clearTimeout(t), { once: true });
                }
              }}
              onDoubleClick={() => (p.onOpen ? p.onOpen(r) : start(r, i))}>
              {editing ? (
                c.options ? (
                  <select autoFocus className="cell-input" aria-label={c.title}
                    defaultValue={c.options.find((o) => o[1] === c.text(r))?.[0] ?? ""}
                    onChange={(e) => finish(true, e.target.value)}
                    onBlur={() => finish(false)}
                    onKeyDown={(e) => {
                      if (e.key === "Escape") finish(false);
                      if (e.key === "Enter") finish(true, e.currentTarget.value);
                    }}>
                    {c.options.map(([v, t]) => <option key={v} value={v}>{t}</option>)}
                  </select>
                ) : (
                  <input autoFocus className="cell-input" aria-label={c.title} value={edit.text}
                    onFocus={(e) => edit.text === c.text(r) && e.target.select()}
                    onChange={(e) => setEdit({ ...edit, text: e.target.value })}
                    onBlur={() => finish(true)}
                    onKeyDown={(e) => {
                      e.stopPropagation();
                      if (e.key === "Escape") finish(false);
                      else if (e.key === "Enter") {
                        finish(true);
                        go(r + (e.shiftKey ? -1 : 1), i);
                      } else if (e.key === "Tab") {
                        e.preventDefault();
                        finish(true);
                        tab(e.shiftKey);
                      }
                    }} />
                )
              ) : c.node ? c.node(r) : <span className={c.wrapText ? WRAPPED : "truncate"} title={c.text(r)}>{c.text(r)}</span>}
            </div>
          );
        })}
      </div>,
    );
  }

  return (
    <div ref={root} role="grid" aria-label={p.label} aria-rowcount={p.count + 1} tabIndex={0} onKeyDown={keys}
      className="sheet relative h-full min-w-0 bg-panel">
      <div ref={scroller} className="relative h-full overflow-x-scroll overflow-y-hidden">
        <div role="row" className="sticky top-0 z-20 flex border-b border-line bg-raised" style={{ height: HEAD, width }}>
          <div className="sticky left-0 z-10 shrink-0 border-r border-line bg-raised" style={{ width: NUMBER }} />
          {p.columns.map((c) => {
            const f = p.filterFor?.(c.id);
            return (
              <div key={c.id} role="columnheader" title={c.title} style={{ ...p.headStyle, width: c.width }}
                className="relative flex shrink-0 items-center border-r border-line px-1.5 text-soft"
                onContextMenu={p.onHeadMenu && ((e) => {
                  e.preventDefault();
                  p.onHeadMenu!(c.id);
                })}>
                <span className={`grow ${c.oneLine ? "truncate" : "line-clamp-2"}`} style={{ textAlign: c.titleAlign ?? "left" }}>
                  {/* Drawn, since not every system has a font with this sign. */}
                  {c.title === "ⓘ" ? <Icon name="info" size={14} /> : c.title}
                </span>
                {f && (
                  <button type="button" aria-label={`Filter ${c.title}`}
                    className={`rounded p-0.5 hover:bg-hover ${f.on ? "text-accent" : ""}`}
                    onClick={(e) => {
                      const r = e.currentTarget.getBoundingClientRect();
                      f.open(r.left, r.bottom + 2);
                    }}>
                    <Icon name={f.on ? "filter" : "down"} size={12} />
                  </button>
                )}
                <div className="absolute top-0 -right-1 z-10 h-full w-2 cursor-col-resize" onMouseDown={(e) => resize(e, c)} />
              </div>
            );
          })}
        </div>
        <div className="absolute left-0 overflow-hidden" style={{ top: HEAD, bottom: 0, width }}>
          {rows}
          {drop !== null && (
            <div className="absolute left-0 z-20 h-0.5 w-full bg-accent" style={{ top: drop * ROW - p.top - 1 }} />
          )}
        </div>
      </div>
    </div>
  );
}
