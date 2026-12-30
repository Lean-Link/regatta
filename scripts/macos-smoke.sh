#!/usr/bin/env bash
# Uses Regatta.app on a Mac as a person would: opens an .mpp file, makes a task longer, saves, undoes and saves again. What
# it did is read back from the file with the converter, and a picture of the screen is kept after each step.
# .github/workflows/packages.yml runs it; on a Mac:
#
#   bash scripts/macos-smoke.sh /Applications/Regatta.app /tmp/pictures
#
# The program that runs this script (Terminal, on a Mac of your own) needs "Accessibility" and "Screen Recording" in System
# Settings > Privacy & Security. Regatta gets a home folder of its own, made for the run.
set -u

bin="${1%/}/Contents/MacOS"
mkdir -p "$2"
out="$(cd "$2" && pwd)"
state=0
fail() { echo "::error::$1"; state=1; }
shot() { screencapture -x "$out/$1.png" 2>/dev/null || echo "no picture: $1"; }
events() { osascript -e "tell application \"System Events\" to $1"; }
press() { events "$1" || fail "Could not do this (is Accessibility allowed for this program?): $1"; sleep 1; }
click() {
  osascript -l JavaScript -e "ObjC.import('CoreGraphics'); const at = {x: $1, y: $2};
    for (const kind of [\$.kCGEventMouseMoved, \$.kCGEventLeftMouseDown, \$.kCGEventLeftMouseUp]) {
      \$.CGEventPost(\$.kCGHIDEventTap, \$.CGEventCreateMouseEvent(\$(), kind, at, \$.kCGMouseButtonLeft)); delay(0.2); }" || fail "Could not click"
  sleep 1
}
# A click somewhere in the sheet, below the title bar of 28 points, then with the keys: the first cell, three rows down to
# "Permit review", and to its duration, the fourth column.
to_duration() {
  click "$((${at%%,*} + 257))" "$((${at##*, } + 28 + 420))"
  press "key code 115 using {command down}"
  for code in 125 125 125 124 124 124; do press "key code $code"; done
}
mcp="$bin/regatta-mcp" cli="$bin/regatta-cli"
. "$(dirname "$0")/smoke-plan.sh"

sw_vers
work="$(cd "$(mktemp -d)" && pwd -P)"
mkdir -p "$work/home/Library"
plan="$work/home/House.mpp"
make_plan "$plan"
finish_is "$plan" 2027-07-29 "The new plan is not as it should be"

HOME="$work/home" "$bin/regatta" "$plan" > "$out/app.log" 2>&1 &
pid=$!
me="(first process whose unix id is $pid)"
for _ in $(seq 1 60); do [ "$(events "count windows of $me" 2>/dev/null || echo 0)" -gt 0 ] && break; kill -0 "$pid" 2>/dev/null || break; sleep 1; done
sleep 8
kill -0 "$pid" 2>/dev/null || fail "Regatta is not running any more"
events "set frontmost of $me to true" || fail "Regatta could not be brought to the front"
sleep 1
shot 1-opened

if [ "$state" = 0 ]; then
  at="$(events "get position of window 1 of $me")"
  echo "window at $at, size $(events "get size of window 1 of $me")"
  to_duration
  shot 2-duration-selected
  press 'keystroke "30d"'
  press "key code 36"
  shot 3-longer
  press 'keystroke "s" using {command down}'
  sleep 2
  shot 4-saved
  finish_is "$plan" 2027-08-12 "The longer task was not saved"
  # The first time, a message says that the file as it was is kept beside it.
  press "key code 53"
  # Command+Z is also in the menu bar, which must not keep it from the plan.
  press 'keystroke "z" using {command down}'
  press 'keystroke "s" using {command down}'
  sleep 2
  shot 5-undone
  finish_is "$plan" 2027-07-29 "The undone change was not saved"
  press "key code 122"
  shot 6-help
  press "key code 53"
  # Quitting with a change that is not saved: it asks, and Enter saves.
  to_duration
  press 'keystroke "40d"'
  press "key code 36"
  press 'keystroke "q" using {command down}'
  sleep 2
  shot 7-asks
  kill -0 "$pid" 2>/dev/null || fail "Regatta quit without asking about the change"
  press "key code 36"
  sleep 4
  shot 8-closed
  finish_is "$plan" 2027-08-26 "The change was not saved on quitting"
  kill -0 "$pid" 2>/dev/null && fail "Regatta still runs after it was quit"
fi
ls -la "$work/home"
kill "$pid" 2>/dev/null
wait "$pid" 2>/dev/null
echo "--- what the program wrote:"
cat "$out/app.log"
exit "$state"
