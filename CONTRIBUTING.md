# Contributing to Regatta

Regatta is a side project of [Lean-Link](https://lean-link.com). Bug reports, ideas and changes are
welcome. Answers can take a while, and not every request will be taken up. For anything larger than a
small fix, open an issue first, so that nobody writes something that does not fit.

A security problem does not belong in an issue: see [SECURITY.md](SECURITY.md).

## Never send a real plan

Plans hold names, rates and customers, and an `.mpp` file also keeps the name and the folders of
whoever saved it, even where Microsoft Project does not show them. Make a small plan with invented
content that shows the same problem, and look through it before you attach it.

## Build and test

What you need and how to build it is in the [README](README.md#build-and-run). Before you send a change:

```sh
bash scripts/check.sh                                    # clippy and all Rust tests
cd ui && npm run typecheck && npm test && npm run build  # the interface
```

GitHub runs the same on Windows, Linux and macOS for every pull request.

Some files are made by scripts. Run the script when its input changed, and send the result along:

- `node scripts/licenses.mjs` after changing a library. It makes `licenses/libraries.txt`.
- `UPDATE_FIXTURE=1 cargo test -p app-core --test fixture` after changing what the backend answers. It
  makes `ui/tests/fixture.json`, which the tests of the interface use.
- `python src-tauri/icons/make_icon.py` after changing the icon, whose shapes stand in that script.
- `node scripts/record-demo.mjs` and then `python scripts/demo-gif.py` (needs Pillow) after the
  interface changed in a way the README's picture shows.

Where the code for something is, says the table in the [README](README.md#development).

## Rules

- **Nothing from Microsoft Project.** Regatta is written from what can be seen from outside: how the
  program behaves, its published XML format, and `.mpp` files saved from plans we made up. Do not copy
  its code, icons, help or texts, and do not take the program apart. If you describe how it behaves, say
  how you observed it.
- **What it is called.** Regatta is a project planner that opens and saves `.mpp` files. It is not a
  clone of Microsoft Project, and is not described as one.
- **Test plans** in `testdata/mpp` have invented content only and a name that begins with `opx-`. Run
  `python scripts/private.py <file>` on each before you commit it. It looks for the words of
  your own computer, folder names included, so run it from a folder whose name says nothing special.
  Then `MPP_STRIP=1 cargo test -p mpp --lib views_of` takes out the views that Microsoft Project puts in
  every file. A test fails if they are there.
- **Never lose a plan.** What a file cannot hold is said when it is opened or saved, and a file is not
  written over without its old state being kept or the user having agreed.
- **New libraries** need a licence that `deny.toml` allows. `cargo deny check` tells you.
- **Choices** that someone may later ask about get a row at the end of [DECISIONS.md](DECISIONS.md), with
  the reason. What a user notices gets a line in [CHANGELOG.md](CHANGELOG.md) under "Unreleased", a heading above the newest version.
- Write the texts of the interface in plain English.

## Licence of what you send

Unless you say otherwise, what you contribute is licensed like Regatta itself: under the MIT licence or
the Apache License 2.0, as the user prefers, without further terms.
