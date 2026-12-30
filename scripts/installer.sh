#!/usr/bin/env bash
# Builds the Windows installer: the interface first, since the program embeds it, then the MCP
# server and the command line converter that go along, then the program and its setup file with the Tauri command line tool (a
# dev package of ui). The first run fetches NSIS, the installer builder, into the Tauri tools folder.
set -eu
cd "$(dirname "$0")/.."
(cd ui && npm ci)
# The licences of all libraries, which Help > About shows and the setup file brings.
node scripts/licenses.mjs
(cd ui && npm run build)
# Where Cargo builds. Set CARGO_TARGET_DIR to another folder, by its whole path, when a program in target is running and
# cannot be replaced.
out="${CARGO_TARGET_DIR:-target}"
# Tauri takes another program only under a name that ends in the machine it is built for. They are
# named in a config of its own, so that ordinary builds and tests do not need the files.
cargo build --release -p regatta-mcp -p regatta-cli
mkdir -p target/sidecar
for program in regatta-mcp regatta-cli; do
  cp "$out/release/$program.exe" "target/sidecar/$program-$(rustc -vV | sed -n 's/^host: //p').exe"
done
ui/node_modules/.bin/tauri build --config src-tauri/tauri.installer.json
ls -l "$out"/release/bundle/nsis/*.exe
