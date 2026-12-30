import { useSyncExternalStore } from "react";
import { inDesktop } from "./api";

const asked = new URLSearchParams(window.location.search);
/** Which of the open plans this window shows: 1 for the plan the program starts with. */
export const planNumber = Math.max(1, Number(asked.get("plan")) || 1);
/** Which window on the plan this is: 1 for the first, 2 and up for those New Window opened. */
export const windowNumber = Math.max(1, Number(asked.get("window")) || 1);
/** The view a new window was asked to start with. */
export const startView = asked.get("view");

const me = `${Date.now()}-${Math.random()}`;
const NAME = "regatta";
const channel = !inDesktop && typeof BroadcastChannel !== "undefined" ? new BroadcastChannel(NAME) : null;

/** What one window tells the others: the plan changed; it has come, is there or is going; or it asks one of
 *  them to come to the front, all of them to line up, or a hidden one to show itself again. */
interface Note {
  from: string; kind: "changed" | "hello" | "here" | "bye" | "front" | "arrange" | "show";
  /** The sender's number and whether it is hidden; the plan it shows and that plan's title. */
  number: number; hidden: boolean; plan?: number; title?: string;
  /** For "front" and "show": the window that is meant. For "arrange": the windows to line up. */
  to?: string; ids?: string[];
}
let hidden = false;
let title = "";
/** Whether this window has said that it has come. */
let joined = false;
function send(kind: Note["kind"], more: Partial<Note> = {}) {
  const note: Note = { from: me, kind, number: windowNumber, hidden, plan: planNumber, title, ...more };
  if (inDesktop) void import("@tauri-apps/api/event").then((e) => e.emit(NAME, note));
  else channel?.postMessage(note);
}

/** Tells the other windows that the plan has changed, so they read it again. */
export const tellOthers = () => send("changed");
/** Tells the other windows that this one is closing. */
export const leave = () => send("bye");

/** Tells the other windows what this window's plan is called, when that changes. */
export function setTitle(now: string) {
  if (now === title) return;
  title = now;
  if (joined) send("here");
}

/** Another window of the program: on this plan or on another plan that is open. */
export interface Other { id: string; number: number; hidden: boolean; plan: number; title: string }
const others = new Map<string, Other>();
let list: Other[] = [];
let onPlan = 0;
const watchers = new Set<() => void>();
const watch = (f: () => void) => {
  watchers.add(f);
  return () => void watchers.delete(f);
};
const changedList = () => {
  list = [...others.values()].sort((a, b) => a.plan - b.plan || a.number - b.number);
  onPlan = list.filter((o) => o.plan === planNumber).length;
  watchers.forEach((f) => f());
};
/** How many other windows are open on this window's plan. */
export const useOthers = () => useSyncExternalStore(watch, () => onPlan);
/** Whether another window shows this window's plan. */
export const sharedPlan = () => onPlan > 0;
/** The other windows of the program, by their plan and their number. */
export const useOtherWindows = () => useSyncExternalStore(watch, () => list);
/** What a window is called in the lists: its plan's title, and its number while the plan has several windows. */
export function windowName(w: { plan: number; number: number; title: string }, all: { plan: number }[], own: string): string {
  const name = w.title || (w.plan === planNumber ? own : `Plan ${w.plan}`);
  return all.filter((o) => o.plan === w.plan).length > 1 || w.number > 1 ? `${name}:${w.number}` : name;
}

/** Where each of `n` windows goes when they are lined up on a screen area: side by side, in as many rows as columns need. */
export function tiles(n: number, area: { x: number; y: number; width: number; height: number }) {
  const columns = Math.ceil(Math.sqrt(n));
  const rows = Math.ceil(n / columns);
  const [w, h] = [Math.floor(area.width / columns), Math.floor(area.height / rows)];
  return Array.from({ length: n }, (_, i) => ({ x: area.x + (i % columns) * w, y: area.y + Math.floor(i / columns) * h, width: w, height: h }));
}

/** Whether a hidden window has to show itself: when no other window on the plan shows any more. */
export const mustShow = (isHidden: boolean, rest: { hidden: boolean }[]) => isHidden && !rest.some((o) => !o.hidden);

/** This window, for the desktop program's window calls. */
const own = async () => (await import("@tauri-apps/api/window")).getCurrentWindow();
async function comeToFront() {
  if (!inDesktop) return window.focus();
  const w = await own();
  await w.show();
  await w.unminimize();
  await w.setFocus();
}
/** Takes this window's place among the windows that are lined up. */
async function takePlace(ids: string[]) {
  const at = ids.indexOf(me);
  if (!inDesktop || at < 0) return;
  const api = await import("@tauri-apps/api/window");
  const w = api.getCurrentWindow();
  const screen = await api.currentMonitor();
  if (!screen) return;
  const area = screen.workArea ?? { position: screen.position, size: screen.size };
  const t = tiles(ids.length, { x: area.position.x, y: area.position.y, width: area.size.width, height: area.size.height })[at];
  await w.unmaximize();
  await w.setPosition(new api.PhysicalPosition(t.x, t.y));
  await w.setSize(new api.PhysicalSize(t.width, t.height));
}

/** Switch Windows: brings another window to the front. */
export const bringToFront = (id: string) => send("front", { to: id });
/** Arrange All: lines up every window that is not hidden, side by side on the screen. */
export function arrangeAll() {
  const showing = [{ id: me, plan: planNumber, number: windowNumber }, ...list.filter((o) => !o.hidden)];
  const ids = showing.sort((a, b) => a.plan - b.plan || a.number - b.number).map((o) => o.id);
  send("arrange", { ids });
  void takePlace(ids);
}
/** Hide: takes this window off the screen; another window can bring it back. The last one that shows stays. */
export async function hideWindow(): Promise<boolean> {
  if (!inDesktop || !list.some((o) => !o.hidden)) return false;
  hidden = true;
  send("here");
  await (await own()).hide();
  return true;
}
/** Unhide: brings a hidden window back. */
export const unhide = (id: string) => send("show", { to: id });

/** Joins the windows on the plan; calls back whenever another window has changed it. */
export function onOthers(changed: () => void) {
  const got = (n: Note) => {
    if (!n || n.from === me) return;
    // Only the windows on the same plan read it again.
    if (n.kind === "changed") return (n.plan ?? 1) === planNumber ? changed() : undefined;
    if (n.kind === "arrange") return void takePlace(n.ids ?? []);
    if (n.kind === "front" || n.kind === "show") {
      if (n.to !== me) return;
      if (hidden) {
        hidden = false;
        send("here");
      }
      return void comeToFront();
    }
    if (n.kind === "bye") {
      others.delete(n.from);
      // The last window that showed has closed: a hidden one comes back, or the program would run unseen.
      if (mustShow(hidden, [...others.values()])) {
        hidden = false;
        send("here");
        void comeToFront();
      }
    }
    else others.set(n.from, { id: n.from, number: n.number ?? 0, hidden: !!n.hidden, plan: n.plan ?? 1, title: n.title ?? "" });
    // A window that has just come is told who is there.
    if (n.kind === "hello") send("here");
    changedList();
  };
  const hello = () => {
    joined = true;
    send("hello");
  };
  if (inDesktop) void import("@tauri-apps/api/event").then((e) => e.listen<Note>(NAME, (m) => got(m.payload))).then(hello);
  else if (channel) {
    channel.onmessage = (m) => got(m.data as Note);
    hello();
  }
  window.addEventListener("pagehide", leave);
}

/** The number the next window gets: counted up in storage that all windows of the plan share. */
const COUNT = planNumber > 1 ? `windows-${planNumber}` : "windows";
function nextNumber(): number {
  const n = Math.max(windowNumber, Number(localStorage.getItem(COUNT)) || 1) + 1;
  localStorage.setItem(COUNT, String(n));
  return n;
}
/** The first window of a plan starts its count again; the first window of the program, the count of plans too. */
export function firstWindow() {
  if (windowNumber !== 1) return;
  localStorage.setItem(COUNT, "1");
  if (planNumber === 1) localStorage.setItem("plans", "1");
}

/** What a new plan's window begins with: a file to open, or a template (none for a blank plan). */
export interface Beginning { path?: string; template?: string | null }
/** One more plan, in a window of its own, beside the plans that are open. Says its number. */
export async function newPlan(what: Beginning): Promise<number> {
  const n = Math.max(planNumber, Number(localStorage.getItem("plans")) || 1) + 1;
  localStorage.setItem("plans", String(n));
  // The new window reads this when it starts; a path stays out of the address.
  localStorage.setItem(`plan-${n}`, JSON.stringify(what));
  const url = `index.html?plan=${n}`;
  if (inDesktop) {
    const { WebviewWindow } = await import("@tauri-apps/api/webviewWindow");
    new WebviewWindow(`plan-${n}-${Date.now()}`, { url, title: "Regatta", width: 1280, height: 800, minWidth: 900, minHeight: 600 });
  } else {
    window.open(url, "_blank");
  }
  return n;
}
/** What this window was opened to begin with, if New or Open in another window made it. Read once. */
export function beginning(): Beginning | null {
  const key = `plan-${planNumber}`;
  const kept = localStorage.getItem(key);
  localStorage.removeItem(key);
  try {
    return kept ? (JSON.parse(kept) as Beginning) : null;
  } catch {
    return null;
  }
}
/** Brings a window of another plan to the front, a hidden one included. Says whether there is one. */
export function showPlan(plan: number): boolean {
  const w = list.find((o) => o.plan === plan && !o.hidden) ?? list.find((o) => o.plan === plan);
  if (w) send(w.hidden ? "show" : "front", { to: w.id });
  return !!w;
}

/** New Window: one more window on the same plan, starting in the given view. Says its number. */
export async function newWindow(view: string, title: string): Promise<number> {
  const n = nextNumber();
  const url = `index.html?${planNumber > 1 ? `plan=${planNumber}&` : ""}window=${n}&view=${encodeURIComponent(view)}`;
  if (inDesktop) {
    const { WebviewWindow } = await import("@tauri-apps/api/webviewWindow");
    new WebviewWindow(`window-${n}-${Date.now()}`, { url, title: `${title}:${n}`, width: 1280, height: 800, minWidth: 900, minHeight: 600 });
  } else {
    window.open(url, "_blank");
  }
  return n;
}

