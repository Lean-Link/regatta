#!/usr/bin/env bash
# Builds what people install, for the system it runs on:
#
#   bash scripts/installer.sh            Windows: the setup file. Linux: a .deb and an .rpm package.
#                                        macOS: a disk image (.dmg) for the kind of Mac it is built on.
#   bash scripts/installer.sh deb        only the kinds named (Tauri's names for them)
#
# The interface comes first, since the program embeds it, then the MCP server and the command line converter that go
# along, then the program and its package with the Tauri command line tool (a dev package of ui). On Windows the first
# run fetches NSIS, the installer builder, into the Tauri tools folder.
set -eu
cd "$(dirname "$0")/.."
case "$(uname -s)" in
  Linux) exe="" kinds="deb rpm" ;;
  Darwin) exe="" kinds="dmg" ;;
  *) exe=".exe" kinds="nsis" ;;
esac
[ $# -gt 0 ] && kinds="$*"
(cd ui && npm ci)
# The licences of all libraries, which Help > About shows and the package brings. The file in the repository is the one
# for Windows; on another system it is written for that system, for this build.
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
  cp "$out/release/$program$exe" "target/sidecar/$program-$(rustc -vV | sed -n 's/^host: //p')$exe"
done
# shellcheck disable=SC2086 (one word for each kind)
ui/node_modules/.bin/tauri build --config src-tauri/tauri.installer.json --bundles $kinds
for kind in $kinds; do ls -l "$out/release/bundle/$kind"; done
