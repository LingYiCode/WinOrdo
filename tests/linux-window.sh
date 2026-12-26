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

PATH="$work/bin" "$exe" &
pid=$!
wid=$(timeout 40 xdotool search --sync --onlyvisible --all --pid "$pid" --name 'WinOrdo')
[[ $(xdotool getwindowpid "$wid") == "$pid" ]]
xdotool windowsize "$wid" 820 530 windowfocus --sync "$wid"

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
wait_for_call '--system show alpha.service' 1
# Scroll a short window, then ensure each new selection returns to the title.
xdotool mousemove --window "$wid" 614 383 click --repeat 8 5
xdotool key ctrl+f
xdotool type --delay 30 beta
wait_for_call '--system show beta.service' 1
xdotool key Escape
wait_for_call '--system show alpha.service' 2
# Cancel once and then confirm the same action. F5 cannot dismiss the modal.
click_at 498 239
xdotool key F5 Escape
sleep 0.4
[[ $(grep -c '^--system list-units ' "$WINORDO_TEST_LOG") == 1 ]]
if grep -Ev '^--system (list-|show )' "$WINORDO_TEST_LOG"; then
    echo 'Unexpected operation before confirmation.' >&2
    exit 1
fi
click_at 498 239
click_at 587 327
wait_for_call '--system start alpha.service' 1
wait_for_call '--system show alpha.service' 4
[[ $(grep -Ev '^--system (list-|show )' "$WINORDO_TEST_LOG") == '--system start alpha.service' ]]
xdotool key ctrl+q
timeout 10 tail --pid="$pid" -f /dev/null
wait "$pid"
pid=
echo 'Verified CLI filters, desktop search, detail scrolling, cancellation, confirmation and refresh.'
