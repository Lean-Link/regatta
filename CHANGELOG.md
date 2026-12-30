# Changelog

What a user notices, newest first. The reasons are in [DECISIONS.md](DECISIONS.md).

## 0.2.1, 2026-12-30

### Added

- Packages for Linux (`.deb` and `.rpm`) and for macOS (a disk image for Apple and one for Intel processors), with the
  MCP server and the converter in them. The [README](README.md#install) says how to install them and how far they were
  tried.

### Fixed

- The sign over the task sheet's first column was an empty box on Linux.

## 0.2.0, 2026-12-30

The first version that is published. Changes are named against 0.1.0, which was not.

### Changed

- The program is called **Regatta**. It was called OpenProjector until 2026-12-29 and never published as that.
- Its own files end in `.regatta`.
- The search box in the title bar says "Search commands", and its list has headings of its own.
- New icon.
- A new `.mpp` no longer brings views of its own along: Microsoft Project shows it in the views that you have there.
  An `.mpp` that was opened keeps its views, as before.

### Added

- Opens `.mpp` files saved by Project 2010 or newer, and says what it could not show.
- Saves `.mpp` files: Ctrl+S to the file that was opened, File > Save As to a new one. The first time, the file as it
  was is kept beside it.
- The setup file adds the program to "Open with" for `.mpp` files, and brings the licences of all libraries.
- `regatta-cli`, a converter for the command line: `.mpp`, XML, JSON and `.regatta` to those formats and to CSV,
  SVG and PDF, without the window. The setup file installs it.
- The MCP server reads calendars, a resource with all its rates, a task's path and work over time, and handles
  subprojects and links to other plans: 33 tools.
- It says of every tool whether it can take away something that undo does not bring back.

### Fixed

- The MCP server no longer replaces a file that is there already, unless it is told to with `overwrite`.
- A new `.mpp` with a task that starts before the project no longer makes Microsoft Project say so whenever it is opened.
- The repairs that the Inspector names can be made through the MCP server.
- Security: a newer SQLite. The old one could hand out leftover memory when a made-up `.regatta` file was opened with
  a made-up `-wal` file beside it (CVE-2026-119375).
- On Linux and macOS, a resource pool or subproject that a plan names by a Windows path is found beside the plan.
- Undo and redo that could be refused after inserting or unlinking tasks.

## 0.1.0, 2026-12-26 (not published)

The first complete version: scheduling with the critical path, resources with leveling, costs, baselines and
earned value; Gantt, usage, Team Planner, network and calendar views; reports; custom fields with formulas;
subprojects and a resource pool; Microsoft Project XML, CSV, JSON, SVG and PDF; an MCP server; a Windows setup file.
