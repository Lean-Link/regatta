import { useState } from "react";
import { pickPool } from "../api";
import { day } from "../format";
import { openPlan } from "../actions";
import { run, toast, useDoc } from "../store";
import { close, Modal } from "./Modal";

/** Share Resources: whether this plan uses its own resources or those of a resource pool. */
export function Sharing() {
  const doc = useDoc();
  const link = doc.properties.pool;
  const sharers = doc.properties.sharers ?? [];
  const [own, setOwn] = useState(!link);
  const [path, setPath] = useState(link?.path ?? "");
  const [poolWins, setPoolWins] = useState(link?.poolWins ?? true);

  // A pool cannot share from another pool: this window then shows who shares from it.
  if (sharers.length) {
    return (
      <Modal title="Share Resources" width={520} ok={null} cancel="Close">
        <p className="mb-2 font-semibold">'{doc.properties.title}' is a pool</p>
        <p className="mb-1">Sharing links:</p>
        <ul aria-label="Sharing links" className="flex max-h-72 flex-col overflow-y-auto rounded border border-line">
          {sharers.map((s) => (
            <li key={s.id} className="flex items-center gap-3 border-b border-line px-2.5 py-1.5 last:border-b-0">
              <span className="min-w-0 grow">
                <span className="block truncate font-semibold">{s.title}</span>
                <span className="block truncate text-soft" title={s.path ?? undefined}>{s.path ?? "Not saved to a file"}</span>
              </span>
              <span className="shrink-0 text-soft">updated {day(s.updated)}</span>
              {s.path && (
                <button type="button" className="btn shrink-0" aria-label={`Open ${s.title}`} onClick={() => {
                  const path = s.path!;
                  close();
                  void openPlan(path);
                }}>Open</button>
              )}
              <button type="button" className="btn shrink-0" aria-label={`Break link to ${s.title}`}
                onClick={() => void run("dropSharer", { id: s.id })}>Break Link</button>
            </li>
          ))}
        </ul>
        <p className="mt-3 text-soft">
          Breaking a link forgets the work that plan has told this pool about, once the pool is saved. The plan comes back when it is saved again; to stop that, open it and choose "Use own resources".
        </p>
      </Modal>
    );
  }

  const apply = async () => {
    if (own) {
      if (link && !(await run("unsharePool"))) return;
      close();
      if (link) toast("This plan uses its own resources again. It keeps the resources it uses.");
      return;
    }
    const v = await run("sharePool", { path: path.trim(), poolWins });
    if (!v) return;
    close();
    const n = v.properties.pool?.outside.length ?? 0;
    toast(`Sharing ${v.pool?.resources ?? 0} resources from the pool${n ? `, with ${n === 1 ? "1 stretch" : `${n} stretches`} of work in other plans` : ""}. Save the plan to tell the pool about its work.`);
  };
  return (
    <Modal title="Share Resources" width={520} ok="OK" onOk={own || path.trim() ? apply : close}>
      <fieldset className="flex flex-col gap-2">
        <legend className="mb-2 font-semibold">Resources for '{doc.properties.title}'</legend>
        <label className="flex items-center gap-2">
          <input type="radio" name="source" checked={own} onChange={() => setOwn(true)} />Use own resources
        </label>
        <label className="flex items-center gap-2">
          <input type="radio" name="source" checked={!own} onChange={() => setOwn(false)} />Use resources (from a resource pool file)
        </label>
        <div className="ml-6 flex items-center gap-2">
          <span className={own ? "text-soft" : ""}>From:</span>
          <input className="field min-w-0 grow" aria-label="Resource pool file" placeholder="A plan saved as .regatta" disabled={own}
            value={path} onChange={(e) => setPath(e.target.value)} />
          <button type="button" className="btn shrink-0" disabled={own} onClick={async () => {
            const picked = await pickPool();
            if (picked) setPath(picked);
          }}>Browse…</button>
        </div>
      </fieldset>
      <fieldset className="mt-4 flex flex-col gap-2">
        <legend className={`mb-2 font-semibold ${own ? "text-soft" : ""}`}>On conflict with resource information</legend>
        <label className={`flex items-center gap-2 ${own ? "text-soft" : ""}`}>
          <input type="radio" name="wins" disabled={own} checked={poolWins} onChange={() => setPoolWins(true)} />Pool takes precedence
        </label>
        <label className={`flex items-center gap-2 ${own ? "text-soft" : ""}`}>
          <input type="radio" name="wins" disabled={own} checked={!poolWins} onChange={() => setPoolWins(false)} />Sharer takes precedence
        </label>
      </fieldset>
      <p className="mt-4 text-soft">
        {link?.refreshed
          ? `The pool was last read on ${day(link.refreshed)}: ${link.outside.length === 1 ? "1 stretch" : `${link.outside.length} stretches`} of work in other plans count here.`
          : "Resources are matched by name. The work other plans have given them counts here toward who has too much to do, and leveling works around it."}
      </p>
    </Modal>
  );
}
