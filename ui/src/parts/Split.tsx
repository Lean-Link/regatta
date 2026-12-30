import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { setUi, useUi } from "../store";
import { HEAD, ROW } from "./Grid";

/** Rows to show for `used` rows of data: some empty ones to type into, and enough to fill the window. */
export const sheetRows = (used: number) => Math.max(used + 12, Math.floor((window.innerHeight - 260) / ROW));

export interface Pane { top: number; height: number; reveal: (row: number) => void }

/** Two panes over one list of rows. The only vertical scroll position is here, so the panes
 *  cannot drift apart. */
export function Split({ rows, left, right, below }: {
  rows: number;
  left: (p: Pane) => ReactNode;
  /** Without it the left pane takes the whole width. */
  right?: (p: Pane) => ReactNode;
  below?: ReactNode;
}) {
  const { split } = useUi();
  const box = useRef<HTMLDivElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const [top, setTop] = useState(0);
  const [height, setHeight] = useState(600);

  useLayoutEffect(() => {
    const el = box.current!;
    const seen = new ResizeObserver(() => setHeight(el.clientHeight));
    seen.observe(el);
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.shiftKey || !e.deltaY) return;
      e.preventDefault();
      bar.current!.scrollTop += e.deltaMode ? e.deltaY * ROW : e.deltaY;
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => {
      seen.disconnect();
      el.removeEventListener("wheel", wheel);
    };
  }, []);

  // The horizontal scroll bars take a strip at the bottom of both panes.
  const view = height - HEAD - 14;
  const reveal = (row: number) => {
    const b = bar.current;
    if (!b) return;
    if (row * ROW < b.scrollTop) b.scrollTop = row * ROW;
    else if ((row + 1) * ROW > b.scrollTop + view) b.scrollTop = (row + 1) * ROW - view;
  };
  const drag = (e: React.PointerEvent) => {
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const r = box.current!.getBoundingClientRect();
    const move = (m: PointerEvent) =>
      setUi({ split: Math.max(8, Math.min(92, (100 * (m.clientX - r.left)) / r.width)) });
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", () => el.removeEventListener("pointermove", move), { once: true });
  };
  const pane = { top, height, reveal };
  return (
    <div className="flex min-h-0 grow flex-col">
      <div ref={box} className="flex min-h-0 grow">
        <div className={right ? "min-w-0 shrink-0" : "min-w-0 grow"} style={right && { width: `calc(${split}% - 3px)` }}>{left(pane)}</div>
        {right && <div role="separator" aria-orientation="vertical" aria-label="Resize the panes"
          className="w-1.5 shrink-0 cursor-col-resize bg-bg hover:bg-accent" onPointerDown={drag} />}
        {right && <div className="relative min-w-0 grow">{right(pane)}</div>}
        <div ref={bar} className="shrink-0 overflow-y-scroll bg-raised" tabIndex={-1}
          onScroll={(e) => setTop(e.currentTarget.scrollTop)}>
          {/* One pixel wide: content without width would not count, and the bar would not scroll. */}
          <div style={{ width: 1, height: rows * ROW + HEAD + 14 }} />
        </div>
      </div>
      {below}
    </div>
  );
}
