import { invoke } from "@tauri-apps/api/core";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";

export const inDesktop = "__TAURI_INTERNALS__" in window;

/** Runs a backend command on one of the open plans. In a browser it goes to the local test server instead of Tauri. */
export async function call<T>(cmd: string, args: object = {}, plan = 1): Promise<T> {
  if (inDesktop) return invoke<T>("call", { cmd, args, plan });
  const r = await fetch("/ipc", {
    method: "POST",
    headers: { "X-Regatta": "1" },
    body: JSON.stringify({ cmd, args, plan }),
  });
  const body = await r.json();
  if (!r.ok) throw body;
  return body as T;
}

const PROJECT = { name: "Regatta project", extensions: ["regatta"] };
const KINDS: Record<string, { name: string; extensions: string[] }> = {
  regatta: PROJECT,
  mpp: { name: "Microsoft Project", extensions: ["mpp"] },
  xml: { name: "Microsoft Project XML", extensions: ["xml"] },
  csv: { name: "CSV for spreadsheets", extensions: ["csv"] },
  json: { name: "JSON", extensions: ["json"] },
  svg: { name: "SVG picture", extensions: ["svg"] },
  pdf: { name: "PDF document", extensions: ["pdf"] },
};

export async function pickOpen(): Promise<string | null> {
  if (!inDesktop) return window.prompt("Path of the file to open");
  const all = { name: "Projects", extensions: ["regatta", "mpp", "xml", "json"] };
  return openDialog({ multiple: false, filters: [all, PROJECT, KINDS.mpp, KINDS.xml, KINDS.json] });
}

/** Asks for a plan to share resources from: only Regatta files can be a pool. */
export async function pickPool(): Promise<string | null> {
  if (!inDesktop) return window.prompt("Path of the resource pool (.regatta)");
  return openDialog({ multiple: false, filters: [PROJECT] });
}

/** Asks where to save, as one of these kinds of file. The first is the one that is offered. */
export async function pickSave(kinds: string | string[], title: string): Promise<string | null> {
  const [kind, ...others] = [kinds].flat();
  const name = title.replace(/[\\/:*?"<>|]/g, " ").trim() || "Project";
  if (!inDesktop) return window.prompt("Path to save to", `${name}.${kind}`);
  return saveDialog({ defaultPath: `${name}.${kind}`, filters: [kind, ...others].map((k) => KINDS[k]) });
}

export const startupFile = () =>
  inDesktop ? invoke<string | null>("startup_file") : Promise.resolve(null);
