#!/usr/bin/env bash
# Uses the installed Regatta on Linux as a person would, on a screen that nobody sees (Xvfb): opens an .mpp file, makes a
# task longer, saves, undoes and saves again. What it did is read back from the file with the converter, and a picture of
# the screen is kept after each step. .github/workflows/packages.yml runs it; on a Linux PC:
#
#   bash scripts/linux-smoke.sh /tmp/pictures
#
# It needs regatta, regatta-mcp and regatta-cli installed, and xvfb, openbox, xdotool, imagemagick and dbus. The program
# gets a home folder of its own, made for the run.
set -u

if [ "${1:-}" != "--inside" ]; then
  out="$(realpath -m "$1")"
  mkdir -p "$out"
  work="$(mktemp -d)"
  export HOME="$work/home" XDG_RUNTIME_DIR="$work/run"
  unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME
  mkdir -p "$HOME" "$XDG_RUNTIME_DIR"
  chmod 700 "$XDG_RUNTIME_DIR"
  # Software drawing: the screen has no graphics card.
  export LIBGL_ALWAYS_SOFTWARE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 WEBKIT_DISABLE_COMPOSITING_MODE=1
  exec dbus-run-session -- xvfb-run -a -s "-screen 0 1600x1000x24" bash "$0" --inside "$out"
fi

out="$2"
state=0
fail() { echo "::error::$1"; state=1; }
shot() { import -window root "$out/$1.png" 2>/dev/null || echo "no picture: $1"; }
# A click somewhere in the sheet, then with the keys: the first cell, three rows down to "Permit review", and to its
# duration, the fourth column.
to_duration() {
  xdotool mousemove --window "$win" 257 420 click 1
  sleep 1
  key ctrl+Home
  key Down Down Down Right Right Right
}
key() { xdotool key --delay 150 "$@"; sleep 0.8; }
mcp="$(command -v regatta-mcp)" cli="$(command -v regatta-cli)"
. "$(dirname "$0")/smoke-plan.sh"

plan="$HOME/House.mpp"
make_plan "$plan"
finish_is "$plan" 2027-07-29 "The new plan is not as it should be"

openbox >/dev/null 2>&1 &
sleep 1
regatta "$plan" > "$out/app.log" 2>&1 &
pid=$!
win=""
for _ in $(seq 1 40); do win="$(xdotool search --onlyvisible --name 'Regatta' | head -1)"; [ -n "$win" ] && break; sleep 1; done
[ -n "$win" ] || fail "No window"
sleep 8
shot 1-opened
kill -0 "$pid" 2>/dev/null || fail "Regatta is not running any more"

if [ "$state" = 0 ]; then
  xdotool windowactivate --sync "$win"
  xdotool getwindowgeometry "$win"
  to_duration
  shot 2-duration-selected
  xdotool type --delay 100 "30d"
  sleep 0.5
  key Return
  sleep 1
  shot 3-longer
  key ctrl+s
  sleep 3
  shot 4-saved
  finish_is "$plan" 2027-08-12 "The longer task was not saved"
  # The first time, a message says that the file as it was is kept beside it.
  key Escape
  key ctrl+z
  key ctrl+s
  sleep 3
  shot 5-undone
  finish_is "$plan" 2027-07-29 "The undone change was not saved"
  key F1
  sleep 1
  shot 6-help
  key Escape
  # Closing the window with a change that is not saved: it asks, and Enter saves.
  to_duration
  xdotool type --delay 100 "40d"
  key Return
  key alt+F4
  sleep 2
  shot 7-asks
  kill -0 "$pid" 2>/dev/null || fail "Regatta closed without asking about the change"
  key Return
  sleep 4
  shot 8-closed
  finish_is "$plan" 2027-08-26 "The change was not saved on closing"
  kill -0 "$pid" 2>/dev/null && fail "Regatta still runs after its window was closed"
fi
ls -la "$HOME"
kill "$pid" 2>/dev/null
wait "$pid" 2>/dev/null
echo "--- what the program wrote:"
cat "$out/app.log"
exit "$state"
