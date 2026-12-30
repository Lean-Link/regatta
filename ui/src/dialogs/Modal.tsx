import { useEffect, useRef, type ReactNode } from "react";
import { setUi } from "../store";

export const close = () => setUi({ dialog: null });

/** A window over the app. Escape cancels, Enter presses the main button, Tab stays inside. */
export function Modal({ title, width = 560, children, ok = "OK", onOk, cancel = "Cancel", extra }: {
  title: string; width?: number; children: ReactNode; ok?: string | null; onOk?: () => unknown; cancel?: string | null; extra?: ReactNode;
}) {
  const ref = useRef<HTMLFormElement>(null);
  const before = useRef(document.activeElement as HTMLElement | null);
  useEffect(() => {
    const el = ref.current!;
    (el.querySelector<HTMLElement>("[autofocus],[data-first]") ?? el.querySelector<HTMLElement>("main input,main select,main button,footer button[type=submit]"))?.focus();
    return () => before.current?.focus?.({ preventScroll: true });
  }, []);
  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/30"
      onPointerDown={(e) => e.stopPropagation()}>
      <form ref={ref} role="dialog" aria-modal="true" aria-label={title} style={{ width }} noValidate
        className="flex max-h-[92vh] max-w-[96vw] flex-col rounded-md border border-line bg-panel shadow-2xl"
        onSubmit={(e) => {
          e.preventDefault();
          (onOk ?? close)();
        }}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Escape") close();
          if (e.key !== "Tab") return;
          const all = [...ref.current!.querySelectorAll<HTMLElement>("button:not(:disabled),input:not(:disabled),select:not(:disabled),textarea,[tabindex='0']")];
          const edge = e.shiftKey ? all[0] : all[all.length - 1];
          if (document.activeElement === edge) {
            e.preventDefault();
            (e.shiftKey ? all[all.length - 1] : all[0]).focus();
          }
        }}>
        <header className="flex items-center border-b border-line px-4 py-2.5 text-sm font-semibold">
          <span className="grow">{title}</span>
          <button type="button" aria-label="Close" className="rounded px-2 hover:bg-hover" onClick={close}>✕</button>
        </header>
        <main className="min-h-0 grow overflow-y-auto p-4">{children}</main>
        <footer className="flex items-center gap-2 border-t border-line px-4 py-3">
          {extra}<span className="grow" />
          {ok !== null && <button type="submit" className="btn primary">{ok}</button>}
          {cancel !== null && <button type="button" className="btn" onClick={close}>{cancel}</button>}
        </footer>
      </form>
    </div>
  );
}

export function Field({ label, children, wide }: { label: string; children: ReactNode; wide?: boolean }) {
  return (
    <label className={`flex min-w-0 flex-col gap-1 ${wide ? "col-span-2" : ""}`}>
      <span className="text-soft">{label}</span>{children}
    </label>
  );
}
export function Check({ label, value, onChange, disabled }: {
  label: string; value: boolean; onChange: (v: boolean) => void; disabled?: boolean;
}) {
  return (
    <label className={`flex items-center gap-2 ${disabled ? "text-soft" : ""}`}>
      <input type="checkbox" checked={value} disabled={disabled} onChange={(e) => onChange(e.target.checked)} />{label}
    </label>
  );
}
export function Select({ value, options, onChange, disabled }: {
  value: string; options: [string, string][]; onChange: (v: string) => void; disabled?: boolean;
}) {
  return (
    <select className="field" value={value} disabled={disabled} onChange={(e) => onChange(e.target.value)}>
      {options.map(([v, t]) => <option key={v} value={v}>{t}</option>)}
    </select>
  );
}
export function Tabs({ tabs, now, onChange }: { tabs: string[]; now: string; onChange: (t: string) => void }) {
  return (
    <div role="tablist" className="mb-4 flex border-b border-line">
      {tabs.map((t) => (
        <button key={t} type="button" role="tab" aria-selected={t === now} onClick={() => onChange(t)}
          className={`border-b-2 px-3 py-1.5 hover:bg-hover ${t === now ? "border-accent font-semibold" : "border-transparent"}`}>{t}</button>
      ))}
    </div>
  );
}
