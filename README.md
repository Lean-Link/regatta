<img src="src-tauri/icons/icon.svg" width="96" height="96" alt="The Regatta icon: three boats in lanes, each further along than the one above, like the bars of a Gantt chart">

# Regatta

A project planner for the desktop that opens and saves `.mpp` files: task sheet, Gantt chart,
critical path, resources, costs, baselines and earned value. An AI assistant can work on a plan
too, through the MCP server that comes with it.

Regatta is free and open source, from [Lean-Link](https://lean-link.com). It is written in Rust
with [Tauri 2](https://tauri.app) and a React interface, and licensed MIT or Apache-2.0.

**Download version 0.2.1**: [Windows](https://github.com/Lean-Link/regatta/releases/download/v0.2.1/Regatta_0.2.1_x64-setup.exe) ·
Linux [.deb](https://github.com/Lean-Link/regatta/releases/download/v0.2.1/Regatta_0.2.1_amd64.deb) or [.rpm](https://github.com/Lean-Link/regatta/releases/download/v0.2.1/Regatta-0.2.1-1.x86_64.rpm) ·
Mac with an [Apple processor](https://github.com/Lean-Link/regatta/releases/download/v0.2.1/Regatta_0.2.1_aarch64.dmg) or an [Intel processor](https://github.com/Lean-Link/regatta/releases/download/v0.2.1/Regatta_0.2.1_x64.dmg)

[How to install it](#install), with what Windows and macOS say the first time · [all versions](https://github.com/Lean-Link/regatta/releases)

![A plan from an .mpp file on the Gantt chart; the critical path is shown, a task is made longer and the finish moves, the Inspector says what decides a start, and leveling takes away a person's double work](docs/images/demo.gif)

*Recorded from the program itself. The plan is one of its starter templates, saved as `.mpp` and
opened again.*

> **Version 0.2, for Windows, Linux and macOS.** New is that it opens and saves `.mpp` files ([below](#files-from-microsoft-project)). The scheduling engine, the file handling and the interface are covered
> by tests. Files were exchanged with Microsoft Project in both directions between 2026-12-22 and
> 2026-12-24: a 30-task export opened there and a 110-task plan it saved opened here, and the values
> matched except one task's variance. A plan it saved with costs, progress and two baselines read back
> with 6 of 1,829 values different. Links, split tasks, custom fields with their formulas and lists,
> work contours, cost resources, WBS codes and links between plans go both ways. Overtime gives the
> same dates and lengths there, but it reports the regular work differently.
> [PARITY.md](PARITY.md) (Files) lists what is not kept. Opening one of its files says what was left
> out. Keep copies of plans that matter.

## Install

**Windows 11.** Run [the setup file](https://github.com/Lean-Link/regatta/releases/download/v0.2.1/Regatta_0.2.1_x64-setup.exe) (10 MB). It installs for your Windows
account only and needs no administrator rights. It is not signed, so Windows may say that it protected your PC: choose
**More info**, then **Run anyway**.

**Linux**, for 64-bit Intel and AMD processors (16 MB):

- Debian 12, Ubuntu 22.04 and newer: get [the .deb package](https://github.com/Lean-Link/regatta/releases/download/v0.2.1/Regatta_0.2.1_amd64.deb), then
  `sudo apt install ./Regatta_0.2.1_amd64.deb` in the folder it is in.
- Fedora: get [the .rpm package](https://github.com/Lean-Link/regatta/releases/download/v0.2.1/Regatta-0.2.1-1.x86_64.rpm), then
  `sudo dnf install ./Regatta-0.2.1-1.x86_64.rpm`.

**macOS 13 or newer.** Get the disk image for your Mac (Apple menu > About This Mac says which processor it has):
[Apple processor](https://github.com/Lean-Link/regatta/releases/download/v0.2.1/Regatta_0.2.1_aarch64.dmg), M1 and later (14 MB), or
[Intel processor](https://github.com/Lean-Link/regatta/releases/download/v0.2.1/Regatta_0.2.1_x64.dmg) (15 MB). Open it and drag Regatta onto the Applications folder.
Apple has not checked the app, so macOS refuses to open it the first time. Close that message, then choose
**Open Anyway** under System Settings > Privacy & Security. This is needed once.

Regatta is developed and used on Windows. The packages for Linux and macOS are new: scripts tried the installed program
on Ubuntu 22.04 and on macOS 15, with both processors, and on Fedora its programs without the window. Nobody has worked
with it there day to day yet, so [say what you see](https://github.com/Lean-Link/regatta/issues). A double-click on an
`.mpp` file does not open Regatta there: use File > Open. On a Mac, shortcuts such as Ctrl+S and Ctrl+Z are
Command+S and Command+Z.

The release page gives the files' SHA-256 checksums, if you want to compare them first.

## Why another planner

- **Your plans stay in the files you have.** Regatta opens `.mpp` files and saves them again, and
  reads and writes Microsoft Project's public XML format. It says what it could not show or keep,
  and the first time it saves over a file it keeps the file as it was beside it.
- **An assistant can work on a plan.** Regatta comes with an MCP server, `regatta-mcp`. An
  assistant such as Claude, or a model running on your own hardware, can open a plan, say what is
  on the critical path, add and link tasks, level the work and read the reports. It works on the
  plan in memory: a change to the plan can be undone, and nothing reaches the disk until it is
  asked to save.
- **Private.** No account, no telemetry, no cloud service. The program does not use the network.
- **Free.** MIT or Apache-2.0, as you prefer, and the whole source is here.

## The name

A regatta is boats in lanes from a start line to a finish line, which is what a plan looks like on
a Gantt chart. Lean-Link names its open tools that an assistant can work with after boats
([Catamaran](https://github.com/Lean-Link/catamaran), a file manager, is the other one): on a boat
the crew does the work and the skipper decides, as an assistant proposes and a person decides.

## What it does

- **Scheduling**: all four link types with lag, eight constraint types, deadlines, task and resource
  calendars, manual tasks, split tasks, slack and the critical path. An Inspector says what
  decides a task's dates and offers repairs.
- **Looks**: text styles for kinds of task, bar styles (colour, shape, text beside the bar),
  gridlines and chart layout (link lines, bar height), all kept with the plan.
- **Views**: Gantt, Tracking Gantt, Task Usage, Resource Usage with histogram, Resource Sheet, Team
  Planner, Network Diagram, Calendar, and seven reports.
- **Resources**: work, material and cost resources, rate tables, overallocations, and leveling that
  delays tasks, splits them or makes one person on a task wait, for the whole plan, for chosen
  tasks or for chosen people.
- **Tracking**: 11 baselines, progress, variance and earned value.
- **Files**: its own `.regatta` format, Microsoft Project `.mpp` and XML, JSON; PDF, SVG and CSV export.
- Undo for every edit, crash recovery, light and dark themes, three starter templates.
- A resource pool: plans share the people of one file, and each sees the work the others have
  given them.
- An MCP server, so that an assistant such as Claude can open, read and change plans.
- A converter for the command line: `.mpp` to PDF, XML, JSON and back, without the window.

[PARITY.md](PARITY.md) lists what is missing compared with Microsoft Project.

## Build and run

You need Rust and Node. It was built with Rust 1.100 and Node 26; older versions are untested. Windows
also needs WebView2, which Windows 11 includes.

```sh
cd ui && npm ci && npm run build && cd ..
cargo build --release
```

The program is `target/release/regatta.exe`. Build the UI first: it is embedded in the program.
Linux needs the libraries that `.github/workflows/ci.yml` installs.

`bash scripts/installer.sh` builds what people install, for the system it runs on, in `target/release/bundle`: on
Linux a `.deb` and an `.rpm` package, on a Mac a disk image for that kind of Mac, on Windows a setup file. All bring
the MCP server, the converter and the licences along. `.github/workflows/packages.yml` builds those for Linux and macOS
and tries them: the installed program opens an `.mpp`, changes it, saves it and closes.

The Windows setup file installs for the current user and needs no administrator rights. It adds the program to Windows' "Open with" list for `.mpp` files
and leaves a double-click on them as it is. The licences of all libraries go along. It is not signed, so Windows
warns that the publisher is unknown.

## Use it from Claude

`regatta-mcp` is an MCP server: an assistant such as Claude starts it, and can then open,
read and change plan files (`.regatta`, Microsoft Project `.mpp` and XML) without the window being open.

It is installed along with the program. To tell Claude Code about it, on Windows, in PowerShell:

```powershell
claude mcp add --scope user regatta -- "$env:LOCALAPPDATA\Regatta\regatta-mcp.exe"
```

On Linux:

```sh
claude mcp add --scope user regatta -- /usr/bin/regatta-mcp
```

On a Mac:

```sh
claude mcp add --scope user regatta -- /Applications/Regatta.app/Contents/MacOS/regatta-mcp
```

For the Claude desktop app, add it to `claude_desktop_config.json` (Settings > Developer > Edit Config) and start the
app again. On Windows, with the path of your own user folder (elsewhere, the path above):

```json
{
  "mcpServers": {
    "regatta": { "command": "C:\\Users\\you\\AppData\\Local\\Regatta\\regatta-mcp.exe" }
  }
}
```

Any other program that speaks the Model Context Protocol starts it the same way: the file, without arguments.

Then start a new Claude session and ask, for example, "open C:\Plans\move.xml with Regatta and
tell me what is on the critical path". `--scope user` makes it available in every folder. Built from
the source with `cargo build --release -p regatta-mcp`, the server is
`target/release/regatta-mcp.exe`.

It keeps one plan in memory and writes to disk only when asked to save or export, and it does not replace a
file that is there already unless it is told to. Only leaving a resource pool changes the pool's file at once. It does not
talk to the running program: if the same file is open in the window, open it again there to see
the changes, and do not save from both. Close Claude's sessions before installing a new version,
since a server that is running cannot be replaced.

## From the command line

`regatta-cli` converts plan files and tells about them, without the window: for scripts, and for
turning many plans into PDF or XML at once. It is installed along with the program. On Windows, in PowerShell:

```powershell
& "$env:LOCALAPPDATA\Regatta\regatta-cli.exe" convert C:\Plans\move.mpp C:\Plans\move.pdf
```

On Linux it is `regatta-cli`, on a Mac `/Applications/Regatta.app/Contents/MacOS/regatta-cli`.

The ending of each name says its format. It reads `.mpp` (Project 2010 or newer), Microsoft Project XML, `.regatta`
and JSON, and writes those and CSV, SVG and PDF (the Gantt chart; `--critical` and `--baseline` mark it).
`info <file>` prints what is in a plan as JSON: dates, counts, work, cost, warnings.

What could not be kept from a Microsoft Project file is said, one note a line. A file that is there already is
not written over unless `--force` is given, and the plan that is read is never changed. It ends with 0 when
done, 1 when a file could not be read or written, and 2 when it was called wrongly. Built from the source with
`cargo build --release -p regatta-cli`, it is `target/release/regatta-cli.exe`.

## Files from Microsoft Project

**File > Open** opens `.mpp` files saved by Project 2010 or newer. What this program cannot show is listed
when the plan opens, and stays in the file. Ctrl+S saves to the same `.mpp`; the first time, the file as it was is kept
beside it.

**File > Save As** writes `.mpp` files too: choose Microsoft Project (.mpp) as the type. What such a file has no
place for is listed after saving, and what cannot be written is refused by name, with no file changed. A file that you
save over is kept beside it the first time. This is new. It was tried with 73 test plans, and with 15 public plans of other
people: 13 opened, the two others are of Project 2007, and Microsoft Project opened the changed copies of 12 without a message. **File > Export > Microsoft Project XML** is the other way. Files with a password, and those from Project 2007 or older, do not open: save them
again in a newer Microsoft Project without the password, or as XML.

## Development

| Folder | Holds |
|---|---|
| `crates/core-model` | Tasks, resources, calendars, commands and undo |
| `crates/scheduler` | Dates, slack, costs, leveling, earned value |
| `crates/mspdi` | Microsoft Project XML, CSV and JSON |
| `crates/mpp` | Opens and saves Microsoft Project's `.mpp` files |
| `crates/exchange` | From what a Microsoft Project file says to a plan: the rules both formats share |
| `crates/storage` | `.regatta` files (SQLite) |
| `crates/app-core` | Everything the interface can ask for, as one call |
| `crates/mcp` | The MCP server, for assistants such as Claude |
| `crates/cli` | The converter for the command line |
| `src-tauri` | The desktop window |
| `ui` | The interface |

```sh
bash scripts/check.sh       # lints and tests for every crate, side by side
cd ui && npm run typecheck
cd ui && npm test           # the tests of the interface
bash scripts/serve.sh       # the real backend and UI in a browser, for testing
bash scripts/installer.sh   # the setup file or packages for this system, in target/release/bundle
node scripts/record-demo.mjs && python scripts/demo-gif.py   # the picture at the top of this page
cargo deny check            # known faults and licences of the libraries (cargo install cargo-deny --locked)
```

The tests of the interface run in a simulated page, on answers of the backend kept in
`ui/tests/fixture.json`. A test of `app-core` fails when the backend no longer gives those answers;
write the file again with `UPDATE_FIXTURE=1 cargo test -p app-core --test fixture` and run
`npm test`. `.github/workflows/ci.yml` runs all of the above on Windows, Linux and macOS for every push
and pull request and keeps the Windows setup file it builds.

[DECISIONS.md](DECISIONS.md) explains the main choices, and [CHANGELOG.md](CHANGELOG.md) says what changed.

Bug reports, ideas and changes are welcome: [CONTRIBUTING.md](CONTRIBUTING.md) says how. For a security
problem, see [SECURITY.md](SECURITY.md) first.

## How it was made

Regatta was written independently, from what can be seen of Microsoft Project from outside: how a running
window behaves and what it tells accessibility tools, the published XML format, and the `.mpp` files that it
saves from test plans we made up (`testdata/mpp`). Its program files, resources and icons were not read or
taken apart, and none of its code is in here. A new `.mpp` begins as an empty file saved by Microsoft Project,
from which its views and styles were taken out; they were taken out of the test plans too. Icons, styling and
algorithms were made for this project. It is not affiliated with or
endorsed by Microsoft; "Microsoft Project" is a trademark of Microsoft.

## Licence

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), as you prefer. The library that reads `.mpp` files has a
licence of its own, the LGPL: see [THIRD-PARTY.md](THIRD-PARTY.md) before passing the program on. The licences of all
libraries are in `licenses/`.
