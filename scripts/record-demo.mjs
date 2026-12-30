// Records the pictures of the README from the real program in a browser: the frames of
// docs/images/demo.gif. The plan is a starter template, saved as .mpp and opened again.
//
//   cd ui && npm run build && cd ..
//   cargo build --release -p app-core --example serve       (the backend the page talks to)
//   node scripts/record-demo.mjs [light|dark]                writes docs/images/frames/ (ignored by git)
//   python scripts/demo-gif.py                               puts them together (needs Pillow)
//
// It starts that backend on its own port and a headless Edge or Chrome, and drives the page with
// real clicks and keys over the browser's debugging port. BROWSER=<path> names another browser,
// SERVE=<path> another build of the backend. `--look <name>` stops after the frame of that name.
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const WIDTH = 1040, HEIGHT = 640;
const PORT = 4611, DEBUG_PORT = 9351;
const root = fileURLToPath(new URL("..", import.meta.url));
const out = join(root, "docs", "images", "frames");
const args = process.argv.slice(2);
const theme = args.includes("dark") ? "dark" : "light";
const stopAt = args.includes("--look") ? args[args.indexOf("--look") + 1] : null;

const first = (paths, what) => {
  const found = paths.find((p) => p && existsSync(p));
  if (!found) throw new Error(what);
  return found;
};
const browser = first([
  process.env.BROWSER,
  "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
  "C:/Program Files/Google/Chrome/Application/chrome.exe",
  "/usr/bin/chromium", "/usr/bin/google-chrome",
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
], "No Edge or Chrome found: set BROWSER to one");
const serve = first(
  [process.env.SERVE, ...["target/serve", "target"].flatMap((t) => ["serve.exe", "serve"].map((f) => join(root, t, "release", "examples", f)))],
  "The backend is not built: cargo build --release -p app-core --example serve",
);

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const work = await mkdtemp(join(tmpdir(), "regatta-demo-"));
const server = spawn(serve, [join(root, "ui", "dist"), String(PORT)], { stdio: "ignore" });
const page = spawn(browser, [
  "--headless=new", `--remote-debugging-port=${DEBUG_PORT}`, `--user-data-dir=${join(work, "browser")}`, "--no-first-run",
  "--disable-extensions", "--hide-scrollbars", "--force-device-scale-factor=1", `--window-size=${WIDTH},${HEIGHT}`, "about:blank",
], { stdio: "ignore" });

async function finish() {
  page.kill();
  server.kill();
  await sleep(500);
  await rm(work, { recursive: true, force: true }).catch(() => {});
}

class Stop extends Error {}

try {
  let target;
  for (let i = 0; i < 50 && !target; i++) {
    await sleep(200);
    target = await fetch(`http://127.0.0.1:${DEBUG_PORT}/json/list`).then((r) => r.json()).then((l) => l.find((t) => t.type === "page")).catch(() => null);
  }
  if (!target) throw new Error("The browser's debugging port didn't answer");

  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((ok, fail) => { socket.onopen = ok; socket.onerror = fail; });
  const waiting = new Map();
  let nextId = 0;
  socket.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    if (!waiting.has(m.id)) return;
    const { ok, fail } = waiting.get(m.id);
    waiting.delete(m.id);
    m.error ? fail(new Error(m.error.message)) : ok(m.result);
  };
  const send = (method, params = {}) => new Promise((ok, fail) => {
    waiting.set(++nextId, { ok, fail });
    socket.send(JSON.stringify({ id: nextId, method, params }));
  });
  async function evaluate(expression) {
    const r = await send("Runtime.evaluate", { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  }
  /** A command of the backend, as the page sends it. */
  const backend = (cmd, a = {}) => evaluate(`fetch("/ipc", { method: "POST", headers: { "X-Regatta": "1" }, body: ${JSON.stringify(JSON.stringify({ cmd, args: a, plan: 1 }))} }).then(async (r) => { const b = await r.json(); if (!r.ok) throw new Error(String(b)); return b; })`);

  const mouse = async (x, y, clicks = 1) => {
    await send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });
    for (let i = 1; i <= clicks; i++) {
      await send("Input.dispatchMouseEvent", { type: "mousePressed", x, y, button: "left", clickCount: i });
      await send("Input.dispatchMouseEvent", { type: "mouseReleased", x, y, button: "left", clickCount: i });
    }
    await sleep(250);
  };
  /** Where the thing with this text or name is: the middle of the first one that shows. `within` narrows it to a CSS selector. */
  async function where(text, within = "body") {
    const at = await evaluate(`(() => {
      const want = ${JSON.stringify(text)};
      const said = (e) => [e.getAttribute("aria-label"), e.getAttribute("title"), e.textContent].map((s) => (s ?? "").trim());
      const shows = (e) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0; };
      const all = [...document.querySelectorAll(${JSON.stringify(within)} + " :is(button, [role=tab], [role=menuitem], [role=option], [role=gridcell], label, td, li, a)")].filter(shows);
      const e = all.find((e) => said(e).includes(want)) ?? all.find((e) => said(e).some((s) => s.startsWith(want)));
      if (!e) return null;
      // The ribbon is wider than the window: bring the button into it first.
      e.scrollIntoView({ block: "nearest", inline: "nearest" });
      const r = e.getBoundingClientRect();
      return [r.left + r.width / 2, r.top + r.height / 2];
    })()`);
    if (!at) throw new Error(`Nothing on the page is called "${text}"`);
    return at;
  }
  const click = async (text, within) => mouse(...(await where(text, within)));
  const doubleClick = async (text, within) => mouse(...(await where(text, within)), 2);

  const KEYS = { Tab: 9, Enter: 13, Escape: 27, " ": 32, ArrowUp: 38, ArrowDown: 40, Home: 36, End: 35, F2: 113, Delete: 46 };
  /** press("Ctrl+Z"), press("Enter"), press("ArrowDown", 3) */
  async function press(combo, times = 1) {
    const parts = combo.split("+");
    const key = parts.pop();
    const modifiers = (parts.includes("Alt") ? 1 : 0) | (parts.includes("Ctrl") ? 2 : 0) | (parts.includes("Shift") ? 8 : 0);
    const code = KEYS[key] ?? key.toUpperCase().charCodeAt(0);
    const event = {
      key: key.length === 1 && !parts.includes("Shift") ? key.toLowerCase() : key,
      code: key === " " ? "Space" : key.length === 1 ? `Key${key.toUpperCase()}` : key,
      windowsVirtualKeyCode: code, nativeVirtualKeyCode: code, modifiers,
    };
    for (let i = 0; i < times; i++) {
      await send("Input.dispatchKeyEvent", { type: "rawKeyDown", ...event });
      const text = modifiers ? null : key === " " ? " " : key === "Enter" ? "\r" : null;
      if (text) await send("Input.dispatchKeyEvent", { type: "char", text, ...event });
      await send("Input.dispatchKeyEvent", { type: "keyUp", ...event });
      await sleep(120);
    }
  }
  /** Types into the cell or field that has the keys, letter by letter. */
  async function type(text) {
    for (const c of text) {
      await send("Input.dispatchKeyEvent", { type: "keyDown", key: c, text: c });
      await send("Input.dispatchKeyEvent", { type: "keyUp", key: c });
      await sleep(60);
    }
  }

  await mkdir(out, { recursive: true });
  let shot = 0;
  /** Saves what the page shows now. The name's number keeps the frames in order. */
  async function frame(name) {
    await sleep(450);
    // The ribbon scrolls sideways to reach a button: show it from its start again.
    await evaluate(`document.querySelectorAll("header *, [role=tabpanel], [role=tabpanel] *").forEach((e) => { if (e.scrollLeft) e.scrollLeft = 0; })`);
    await sleep(100);
    const { data } = await send("Page.captureScreenshot", { format: "png" });
    const file = `${String(++shot).padStart(2, "0")}-${name}.png`;
    await writeFile(join(out, file), Buffer.from(data, "base64"));
    console.log(file);
    if (name === stopAt) throw new Stop();
  }

  await send("Emulation.setDeviceMetricsOverride", { width: WIDTH, height: HEIGHT, deviceScaleFactor: 1, mobile: false });
  const url = `http://127.0.0.1:${PORT}/`;
  await send("Page.navigate", { url });
  await sleep(1500);
  // How the window is laid out: the theme, the timescale in months and weeks, a narrow sheet.
  await evaluate(`localStorage.setItem("ui", ${JSON.stringify(JSON.stringify({ theme, zoom: 3, split: 40, widths: { name: 196 }, timeline: false, inspect: false }))})`);
  // The plan: a starter template, saved as .mpp by the program and opened from that file.
  const file = join(work, "House.mpp");
  await backend("new", { template: "construction", start: "2027-03-01" });
  await backend("save", { path: file });
  await backend("open", { path: file });
  await send("Page.navigate", { url });
  await sleep(2000);

  try {
    await story({ click, doubleClick, mouse, where, press, type, frame, evaluate, backend, sleep });
  } catch (e) {
    if (!(e instanceof Stop)) {
      await frame("failed").catch(() => {});
      throw e;
    }
  }
  socket.close();
} finally {
  await finish();
}

/** What the pictures show. scripts/demo-gif.py has the line that goes under each. */
async function story({ click, press, type, frame, evaluate, sleep }) {
  /** Waits until the message at the bottom of the window is gone. */
  async function noMessage() {
    for (let i = 0; i < 60 && (await evaluate(`!!document.querySelector("[role=status], [role=alert]")`)); i++) await sleep(200);
  }

  await frame("start");

  await click("Gantt Format");
  await click("Critical Tasks");
  await frame("critical");

  // A longer permit review: every task after it moves, and so does the finish.
  await click("Task");
  await click("20 days");
  await type("30d");
  await frame("typing");
  await press("Enter");
  await frame("moved");

  await click("Erect frame");
  await click("Inspect");
  await frame("inspect");
  await click("Inspect");

  await click("Team Planner");
  await frame("team");

  await click("Resource");
  await click("Level All");
  await frame("leveled");
  await noMessage();

  await click("Reports");
  await frame("report");
}
