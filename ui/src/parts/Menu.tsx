import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Icon } from "./Icon";

export type Item = "-" | { label: string; icon?: string; on?: boolean; keys?: string; off?: boolean; run: () => void };

/** A list of choices at a point on the screen, worked with the mouse or the arrow keys. */
export function Popup({ x, y, onClose, children }: { x: number; y: number; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState({ x, y });
  useLayoutEffect(() => {
    const r = ref.current!.getBoundingClientRect();
    setAt({
      x: Math.max(4, Math.min(x, window.innerWidth - r.width - 6)),
      y: Math.max(4, Math.min(y, window.innerHeight - r.height - 6)),
    });
    ref.current!.querySelector<HTMLElement>("button:not(:disabled),input")?.focus();
  }, []);
  useEffect(() => {
    const outside = (e: PointerEvent) => !ref.current?.contains(e.target as Node) && onClose();
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("blur", onClose);
    return () => {
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("blur", onClose);
    };
  }, []);
  return createPortal(
    <div ref={ref} role="menu" style={{ left: at.x, top: at.y }}
      className="fixed z-50 max-h-[80vh] min-w-44 overflow-y-auto rounded border border-line bg-panel py-1 shadow-xl"
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Escape") onClose();
        const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
        if (!step) return;
        e.preventDefault();
        const all = [...ref.current!.querySelectorAll<HTMLElement>("button:not(:disabled),input")];
        const i = all.indexOf(document.activeElement as HTMLElement);
        all[(i + step + all.length) % all.length]?.focus();
      }}>
      {children}
    </div>,
    document.body,
  );
}

export function Items({ items, onClose }: { items: Item[]; onClose: () => void }) {
  return items.map((m, i) => m === "-" ? <div key={i} className="my-1 h-px bg-line" /> : (
    <button key={m.label} type="button" role={m.on === undefined ? "menuitem" : "menuitemradio"} aria-checked={m.on} disabled={m.off}
      className="flex h-7 w-full items-center gap-2 px-2.5 text-left hover:bg-hover focus:bg-hover focus:outline-none disabled:opacity-40"
      onClick={() => {
        onClose();
        m.run();
      }}>
      <span className="w-4">{m.on ? <Icon name="check" size={14} /> : m.icon ? <Icon name={m.icon} size={14} /> : null}</span>
      <span className="grow">{m.label}</span>
      {m.keys && <span className="pl-6 text-soft">{m.keys}</span>}
    </button>
  ));
}

/** Inside it a menu lays its entries out as plain buttons: how tell-me search reads every command. */
export const Flat = createContext(false);

/** A ribbon button that opens a menu. */
export function Menu({ icon, label, items, big, on }: {
  icon: string; label: string; items: () => Item[]; big?: boolean; on?: boolean;
}) {
  const [at, setAt] = useState<{ x: number; y: number } | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const close = () => {
    setAt(null);
    button.current?.focus();
  };
  const flat = useContext(Flat);
  if (flat) {
    return (
      <div data-menu={label}>
        {items().map((m, i) => m === "-" ? null : <button key={i} type="button" disabled={m.off} onClick={() => m.run()}>{m.label}</button>)}
      </div>
    );
  }
  return (
    <>
      <button ref={button} type="button" aria-haspopup="menu" aria-expanded={!!at} title={label}
        className={`${big ? BIG : SMALL} ${on ? "bg-sel" : ""}`}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setAt({ x: r.left, y: r.bottom + 2 });
        }}>
        <Icon name={icon} size={big ? 24 : 15} />
        <span className={big ? "text-center leading-tight" : "whitespace-nowrap"}>
          {label} <span aria-hidden="true" className="text-[9px] text-soft">▾</span>
        </span>
      </button>
      {at && <Popup {...at} onClose={close}><Items items={items()} onClose={close} /></Popup>}
    </>
  );
}
export const BIG = "flex h-[68px] w-[62px] flex-col items-center gap-1 rounded px-1 pt-1.5 hover:bg-hover disabled:opacity-40 disabled:hover:bg-transparent";
export const SMALL = "flex h-[22px] items-center gap-1.5 rounded px-1.5 hover:bg-hover disabled:opacity-40 disabled:hover:bg-transparent";
