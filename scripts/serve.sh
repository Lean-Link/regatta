#!/usr/bin/env bash
# Rebuilds and restarts the local test server: the real backend with the built UI, in a browser,
# at http://127.0.0.1:4599/. Uses its own build folder so it never waits for other builds.
set -eu
cd "$(dirname "$0")/.."
[ -f target/serve.pid ] && kill "$(cat target/serve.pid)" 2>/dev/null && sleep 1
CARGO_TARGET_DIR=target/serve cargo build --release -q -p app-core --example serve
nohup target/serve/release/examples/serve ui/dist 4599 > target/serve.log 2>&1 &
echo $! > target/serve.pid
sleep 1
curl -s -o /dev/null -w "test server: HTTP %{http_code}\n" http://127.0.0.1:4599/
