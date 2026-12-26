#!/usr/bin/env bash
# Run in a private Xvfb display. The application sees only our fake systemctl.
set -euo pipefail
cd "$(dirname "$0")/.."
exe=$(realpath "${1:-${CARGO_TARGET_DIR:-target}/debug/winordo}")
[[ -x $exe && -n ${DISPLAY:-} ]]
work=$(mktemp -d)
pid=
cleanup() {
    if [[ -n $pid ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
    rm -rf -- "$work"
}
trap cleanup EXIT
trap 'echo "Window test failed at line $LINENO: $BASH_COMMAND" >&2; cat "$WINORDO_TEST_LOG" >&2' ERR

unset WAYLAND_DISPLAY WAYLAND_SOCKET
export LC_ALL=C LANG=C XDG_SESSION_TYPE=x11 XDG_CONFIG_HOME="$work/config"
export XDG_RUNTIME_DIR="$work/runtime" WINORDO_TEST_LOG="$work/systemctl.log"
mkdir -m 700 "$XDG_RUNTIME_DIR"
install -Dm755 tests/fixtures/systemctl "$work/bin/systemctl"
: > "$WINORDO_TEST_LOG"
driver=$(find /usr/share/vulkan/icd.d -name 'lvp_icd*.json' -print -quit)
if [[ -n $driver ]]; then
    export VK_DRIVER_FILES="$driver" VK_ICD_FILENAMES="$driver" LIBGL_ALWAYS_SOFTWARE=1
fi

PATH="$work/bin" "$exe" --user --timers --json > "$work/timers.json"
python3 - "$work/timers.json" <<'PY'
import json, sys
with open(sys.argv[1]) as f:
    data = json.load(f)
assert not data["warnings"]
timer, = data["units"]
assert timer["name"] == "demo.timer" and timer["next"] == 1798365600
assert timer["triggers"] == ["alpha.service"]
PY
grep -q '^--user list-timers ' "$WINORDO_TEST_LOG"
PATH="$work/bin" "$exe" --failed --search SECOND --list > "$work/failed"
[[ $(tail -n +2 "$work/failed" | cut -f1) == beta.service ]]
if grep -Ev '^--(system|user) list-' "$WINORDO_TEST_LOG"; then
    echo 'Unexpected non-inventory command in CLI mode.' >&2
    exit 1
fi
: > "$WINORDO_TEST_LOG"

open_window() {
    PATH="$work/bin" "$exe" "$@" &
    pid=$!
    wid=$(timeout 40 xdotool search --sync --onlyvisible --all --pid "$pid" --name 'WinOrdo')
    [[ $(xdotool getwindowpid "$wid") == "$pid" ]]
    xdotool windowsize "$wid" 820 530 windowfocus --sync "$wid"
}

close_window() {
    xdotool key ctrl+q
    timeout 10 tail --pid="$pid" -f /dev/null
    wait "$pid"
    pid=
}

wait_for_call() {
    for _ in {1..80}; do
        kill -0 "$pid" || return 1
        if [[ $(grep -Fxc -- "$1" "$WINORDO_TEST_LOG") -ge $2 ]]; then
            sleep 0.4
            return
        fi
        sleep 0.1
    done
    return 1
}
click_at() {
    xdotool mousemove --window "$wid" "$1" "$2" click 1
    sleep 0.35
}
open_window
wait_for_call '--system show alpha.service' 1
# Scroll the properties in a short window. The action row stays in place.
xdotool mousemove --window "$wid" 614 383 click --repeat 8 5
click_at 498 230
xdotool key F5 Escape
sleep 0.4
[[ $(grep -c '^--system list-units ' "$WINORDO_TEST_LOG") == 1 ]]
# Tab from search to Start. While the prompt is open, F5 must not refresh.
# Escape from the confirm button must leave Return harmless and search usable.
xdotool key --delay 100 ctrl+f Tab Return
sleep 0.35
xdotool key --delay 100 Tab F5 Escape Return
sleep 0.4
[[ $(grep -c '^--system list-units ' "$WINORDO_TEST_LOG") == 1 ]]
if grep -Ev '^--system (list-|show )' "$WINORDO_TEST_LOG"; then
    echo 'Keyboard cancellation triggered an operation.' >&2
    exit 1
fi
xdotool key ctrl+f
xdotool type --delay 30 beta
wait_for_call '--system show beta.service' 1
xdotool key Escape
wait_for_call '--system show alpha.service' 2
# Enter defaults to cancellation. Explicitly move to the action before confirming.
click_at 498 230
xdotool key Return
sleep 0.4
# Moving past the action must wrap back to Cancel in both directions.
click_at 498 230
xdotool key Tab Tab Return
sleep 0.4
click_at 498 230
xdotool key shift+Tab shift+Tab Return
sleep 0.4
if grep -Ev '^--system (list-|show )' "$WINORDO_TEST_LOG"; then
    echo 'Unexpected operation before confirmation.' >&2
    exit 1
fi
# Space opens the same prompt. Only an explicit Tab and Return may start alpha.
xdotool key --delay 100 ctrl+f Tab space
sleep 0.35
xdotool key Tab Return
wait_for_call '--system start alpha.service' 1
wait_for_call '--system show alpha.service' 4

# Timers → failed timers (empty) → all failures. Scope keeps these filters.
click_at 204 121
wait_for_call '--system show demo.timer' 1
click_at 312 121
click_at 42 121
wait_for_call '--system show beta.service' 2
click_at 615 78
wait_for_call '--user show beta.service' 1
close_window

# Exercise the same minimum viewport in Chinese, including a timer stop prompt.
mkdir -p "$XDG_CONFIG_HOME/winordo"
printf 'language = "zh"\ntheme = "dark"\n' > "$XDG_CONFIG_HOME/winordo/config.toml"
open_window --user --timers
wait_for_call '--user show demo.timer' 1
click_at 498 230
xdotool key F5 Escape
sleep 0.4
[[ $(grep -c '^--user list-units ' "$WINORDO_TEST_LOG") == 2 ]]
# From the root, change only the temporary preferences. Keep focus across scope changes.
xdotool key --delay 100 Tab space Tab Return
sleep 0.4
grep -qx 'theme = "light"' "$XDG_CONFIG_HOME/winordo/config.toml"
grep -qx 'language = "en"' "$XDG_CONFIG_HOME/winordo/config.toml"
xdotool key --delay 100 Tab Return
wait_for_call '--system show demo.timer' 2
xdotool key --delay 100 Tab space
wait_for_call '--user show demo.timer' 2
xdotool key --delay 100 Tab Return
wait_for_call '--user show demo.timer' 3
# Move backward from search to Services, then forward to Failed only.
xdotool key --delay 100 ctrl+f shift+Tab shift+Tab shift+Tab Return
wait_for_call '--user show alpha.service' 1
xdotool key --delay 100 Tab Tab space
wait_for_call '--user show beta.service' 2
close_window
[[ $(grep -Ev '^--(system|user) (list-|show )' "$WINORDO_TEST_LOG") == '--system start alpha.service' ]]
echo 'Verified CLI, both languages, scope, filters, search, pinned actions, keyboard access and safe confirmation.'
