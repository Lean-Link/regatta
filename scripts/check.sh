#!/usr/bin/env bash
# Runs clippy and the tests of the given crates (default: all) side by side.
# Separate target folders keep the two from waiting on each other's lock.
cd "$(dirname "$0")/.." || exit 1
pk=(); for c in "$@"; do pk+=(-p "$c"); done; [ ${#pk[@]} -eq 0 ] && pk=(--workspace)
mkdir -p target
CARGO_TARGET_DIR=target/clippy cargo clippy "${pk[@]}" --all-targets -- -D warnings > target/clippy.log 2>&1 & c=$!
cargo test "${pk[@]}" --no-fail-fast > target/test.log 2>&1 & t=$!
wait $c; cs=$?; wait $t; ts=$?
grep -E "^error|^ +--> |panicked at|^test .*FAILED|minimal failing|^  left|^ right" target/test.log | head -${LINES_MAX:-60}
[ $cs -ne 0 ] && grep -A12 -E "^error" target/clippy.log | head -80
awk '/^test result/{p+=$4;f+=$6} END{print "tests passed:",p+0," failed:",f+0}' target/test.log
echo "clippy exit $cs, tests exit $ts"; [ $cs -eq 0 ] && [ $ts -eq 0 ]
