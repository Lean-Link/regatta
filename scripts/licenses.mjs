// Gathers the licences of every library that is in the program into licenses/libraries.txt: those of the Rust crates that
// Cargo.lock names for Windows, and those of the packages in the interface. Each text stands there once, under the libraries
// it is for. Run it after changing a library (scripts/installer.sh does): node scripts/licenses.mjs
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const run = (program, ...args) => execFileSync(program, args, { cwd: root, encoding: "utf8", maxBuffer: 1 << 28 });

/** The licence files in a folder. Of a library that lets you choose, the MIT licence alone, if it has that. */
function texts(folder, license) {
  const files = readdirSync(folder).filter((f) => /^(licen[sc]e|copying|notice|copyright|unlicense)/i.test(f) && statSync(join(folder, f)).isFile());
  const choice = /\bMIT\b/.test(license) && /\bOR\b|\//.test(license) && !/\bAND\b/.test(license);
  const mit = files.filter((f) => /mit/i.test(f));
  const read = (f) => readFileSync(join(folder, f), "utf8").replace(/\r\n/g, "\n").replace(/[ \t]+$/gm, "").trim();
  return (choice && mit.length ? mit : files).sort().map(read).filter(Boolean);
}

const libraries = [];

// --- Rust ---
const target = /^host: (.*)$/m.exec(run("rustc", "-vV"))[1];
const { packages, resolve } = JSON.parse(run("cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target));
const crates = new Map(packages.map((p) => [p.id, p])), nodes = new Map(resolve.nodes.map((n) => [n.id, n]));
const seen = new Set(), next = packages.filter((p) => ["regatta", "regatta-mcp", "regatta-cli"].includes(p.name)).map((p) => p.id);
while (next.length) {
  const id = next.pop();
  if (seen.has(id)) continue;
  seen.add(id);
  // What is only needed to build or to test is not in the program.
  next.push(...nodes.get(id).deps.filter((d) => d.dep_kinds.some((k) => k.kind === null)).map((d) => d.pkg));
}
for (const p of [...seen].map((id) => crates.get(id)).filter((p) => p.source)) {
  libraries.push({ name: p.name, version: p.version, license: p.license ?? "see the text", from: `https://crates.io/crates/${p.name}/${p.version}`, texts: texts(dirname(p.manifest_path), p.license ?? "") });
}
const rust = join(run("rustc", "--print", "sysroot").trim(), "share/doc/rust/licenses");
libraries.push({ name: "Rust standard library", version: /^release: (.*)$/m.exec(run("rustc", "-vV"))[1], license: "MIT OR Apache-2.0", from: "https://github.com/rust-lang/rust",
  texts: existsSync(join(rust, "MIT.txt")) ? [readFileSync(join(rust, "MIT.txt"), "utf8").replace(/\r\n/g, "\n").trim()] : [] });

// --- the interface ---
const packed = new Set(), wanted = [...Object.keys(JSON.parse(readFileSync(join(root, "ui/package.json"), "utf8")).dependencies), "tailwindcss"];
while (wanted.length) {
  const name = wanted.pop(), folder = join(root, "ui/node_modules", name);
  if (packed.has(name)) continue;
  packed.add(name);
  const p = JSON.parse(readFileSync(join(folder, "package.json"), "utf8"));
  wanted.push(...Object.keys(p.dependencies ?? {}));
  libraries.push({ name: p.name, version: p.version, license: p.license, from: `https://www.npmjs.com/package/${p.name}/v/${p.version}`, texts: texts(folder, p.license) });
}

// --- what was published without its text ---
const of = (name) => libraries.find((l) => l.name === name)?.texts ?? [];
const STAND_INS = {
  "mpp-reader": { note: "The text is in LGPL-3.0.txt, and that of the licence it adds to in GPL-3.0.txt.", texts: [] },
  selectors: { texts: of("cssparser") },
  "alloc-stdlib": { texts: of("alloc-no-stdlib") },
};
const PLAIN_MIT = "Published without a text of its licence, which it says is the MIT licence. Its terms are those that stand under the other libraries with that licence.";
const missing = [];
for (const l of libraries.filter((l) => !l.texts.length)) {
  const other = STAND_INS[l.name] ?? (/\bMIT\b/.test(l.license) ? { note: PLAIN_MIT, texts: [] } : null);
  if (!other || !other.texts.length && !other.note) missing.push(`${l.name} ${l.version} (${l.license})`);
  else Object.assign(l, other);
}
if (missing.length) throw new Error(`no licence text for ${missing.join(", ")}: add it to STAND_INS in scripts/licenses.mjs`);

const order = (a, b) => a.name.toLowerCase() < b.name.toLowerCase() ? -1 : a.name.toLowerCase() > b.name.toLowerCase() ? 1 : a.version < b.version ? -1 : 1;
libraries.sort(order);
const under = new Map();
for (const l of libraries) for (const t of l.texts) under.set(t, [...(under.get(t) ?? []), l]);
const line = "=".repeat(100);
const out = [
  "The libraries in Regatta, and their licences", "",
  "Made by scripts/licenses.mjs. First every library with its licence and where its source is, then the texts.", "",
  ...libraries.flatMap((l) => [`${l.name} ${l.version}: ${l.license}`, `    ${l.from}`, ...(l.note ? [`    ${l.note}`] : [])]),
  ...[...under].flatMap(([text, of]) => ["", line, ...of.map((l) => `${l.name} ${l.version}`), line, "", text]), "",
];
writeFileSync(join(root, "licenses/libraries.txt"), out.join("\n"));
console.log(`${libraries.length} libraries, ${under.size} texts, ${Math.round(out.join("\n").length / 1024)} KB`);
