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

unset WAYLAND_DISPLAY WAYLAND_SOCKET WINORDO_TEST_ALPHA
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
# "d" matches Second service and Daily timer. Trailing whitespace must keep the timer.
xdotool key --delay 100 ctrl+f d
wait_for_call '--system show beta.service' 1
xdotool key Down
wait_for_call '--system show demo.timer' 1
before_space=$(wc -l < "$WINORDO_TEST_LOG")
xdotool key space
sleep 0.4
[[ $(wc -l < "$WINORDO_TEST_LOG") == "$before_space" ]]
# "d serv" matches Second service. "dserv" would match nothing if Space was swallowed.
xdotool type --delay 30 serv
wait_for_call '--system show beta.service' 2
# Ctrl+F while editing selects the old text without changing the results.
before_find=$(wc -l < "$WINORDO_TEST_LOG")
xdotool key ctrl+f
sleep 0.4
[[ $(wc -l < "$WINORDO_TEST_LOG") == "$before_find" ]]
xdotool type --delay 30 demo
wait_for_call '--system show demo.timer' 2
# The prompt must keep Ctrl+F and typing out of search. Escape dismisses only the prompt.
before_prompt=$(wc -l < "$WINORDO_TEST_LOG")
xdotool key --delay 100 Tab Return ctrl+f b e t a Escape
sleep 0.4
[[ $(wc -l < "$WINORDO_TEST_LOG") == "$before_prompt" ]]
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
wait_for_call '--system show demo.timer' 3
click_at 312 121
click_at 42 121
wait_for_call '--system show beta.service' 3
click_at 615 78
wait_for_call '--user show beta.service' 1
close_window

# Exercise the same minimum viewport in Chinese, including a timer stop prompt.
mkdir -p "$XDG_CONFIG_HOME/winordo"
printf 'language = "zh"\ntheme = "dark"\n' > "$XDG_CONFIG_HOME/winordo/config.toml"
open_window --user --timers
wait_for_call '--user show demo.timer' 1
click_at 738 230  # Stop is the rightmost action on the active timer.
xdotool key F5 Escape
sleep 0.4
[[ $(grep -c '^--user list-units ' "$WINORDO_TEST_LOG") == 2 ]]
# From the root, change only the temporary preferences. Keep focus across scope changes.
xdotool key --delay 100 Tab space Tab Return
sleep 0.4
grep -qx 'theme = "light"' "$XDG_CONFIG_HOME/winordo/config.toml"
grep -qx 'language = "en"' "$XDG_CONFIG_HOME/winordo/config.toml"
xdotool key --delay 100 Tab Return
wait_for_call '--system show demo.timer' 4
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

# Only this window gets the 255-byte instance name. It sorts before beta.
: > "$WINORDO_TEST_LOG"
long_unit="00-worker@$(printf 'W%.0s' {1..235})24.service"
WINORDO_TEST_ALPHA="$long_unit" open_window --user --services
xdotool windowsize "$wid" 752 380 mousemove --window "$wid" 5 5
wait_for_call "--user show $long_unit" 1
python3 - "$wid" "$long_unit" <<'PY'
import ctypes as c
import os, subprocess, sys, time
from pathlib import Path

wid = int(sys.argv[1])
x11 = c.CDLL("libX11.so.6")
x11.XOpenDisplay.restype = x11.XGetImage.restype = c.c_void_p
display = c.c_void_p(x11.XOpenDisplay(None))
assert display

def body(*keys, region=(156, 80, 440, 220), stride=4):
    assert int(subprocess.check_output(["xdotool", "getwindowfocus"])) == wid
    if keys:
        subprocess.run(["xdotool", "key", "--delay", "100", *keys], check=True)
    time.sleep(0.4)
    # Sample the interior of this window only, excluding the footer and scrollbar.
    _, _, width, height = region
    image = c.c_void_p(x11.XGetImage(display, c.c_ulong(wid), *region, c.c_ulong(-1), 2))
    assert image
    try:
        return [x11.XGetPixel(image, x, y) for y in range(0, height, stride) for x in range(0, width, stride)]
    finally:
        x11.XDestroyImage(image)

def changed(a, b):
    return sum(x != y for x, y in zip(a, b)) > len(a) // 20

def click(x, y):
    assert int(subprocess.check_output(["xdotool", "getwindowfocus"])) == wid
    subprocess.run(["xdotool", "mousemove", "--window", str(wid), str(x), str(y), "click", "1",
                    "mousemove", "--window", str(wid), "5", "5"], check=True)

# Request the clipboard on an unmapped child of the fixture window, without xclip.
receiver = c.c_ulong(x11.XCreateSimpleWindow(display, c.c_ulong(wid), 0, 0, 1, 1, 0, 0, 0))
clipboard, utf8 = (c.c_ulong(x11.XInternAtom(display, name, 0)) for name in (b"CLIPBOARD", b"UTF8_STRING"))

def copied_text():
    x11.XConvertSelection(display, clipboard, utf8, clipboard, receiver, 0)
    for _ in range(40):
        kind, count, remaining = c.c_ulong(), c.c_ulong(), c.c_ulong()
        bits, data = c.c_int(), c.c_void_p()
        x11.XGetWindowProperty(display, receiver, clipboard, 0, 1024, 1, utf8,
                               c.byref(kind), c.byref(bits), c.byref(count), c.byref(remaining), c.byref(data))
        if data:
            try:
                assert kind.value == utf8.value and bits.value == 8 and not remaining.value
                return c.string_at(data, count.value).decode()
            finally:
                x11.XFree(data)
        time.sleep(0.025)
    raise AssertionError("No UTF-8 clipboard response")

name = sys.argv[2]
copy_icon = (693, 170, 24, 24)
idle = body(region=copy_icon)
assert changed(idle, body("ctrl+c", region=copy_icon)), "No copy feedback"
assert copied_text() == name, "Ctrl+C copied a shortened unit name"
body("ctrl+f", "2", "4", "ctrl+f", "ctrl+c", "Escape")
assert copied_text() == "24", "Ctrl+C did not preserve the search selection"

# Only the right-hand properties below the fixed action row. This fixture
# spans several pages, so End must go farther than a single Page Down.
properties = (394, 262, 252, 68)
summary = body(region=properties)
page = body("Page_Down", region=properties)
assert changed(summary, page), "Page Down did not scroll unit properties"
last = body("End", region=properties)
assert changed(page, last), "End did not advance past the first page of properties"
assert not changed(last, body("Page_Down", region=properties)), "End did not reach the last property"
assert not changed(summary, body("Home", region=properties)), "Home did not restore the unit summary"
assert not changed(idle, body(region=copy_icon)), "Copy feedback did not expire"

preview = ("ctrl+f", "Tab", "Tab", "Return")  # Enable
initial = body()
top = body(*preview)
assert changed(initial, top), "Confirmation did not open"
assert not changed(top, body("ctrl+9", "ctrl+comma")), "A shortcut replaced the confirmation"
body("ctrl+c")
assert copied_text() == "24", "Confirmation captured the copy shortcut"
bottom = body("Page_Down")
assert changed(top, bottom), "Long confirmation did not scroll"
assert not changed(top, body("Page_Up")), "Page Up did not restore the scope"
assert not changed(bottom, body("End")), "End did not reveal the permissions"
assert not changed(initial, body("Return")), "Enter did not cancel after scrolling"
assert not changed(top, body(*preview)), "Reopened confirmation kept a stale offset"
assert not changed(initial, body("Escape")), "Escape did not close the confirmation"

# Compare thin focus borders against this window's normal Tab order.
def settings(*keys):
    return body(*keys, region=(395, 5, 350, 40), stride=1)

calls = Path(os.environ["WINORDO_TEST_LOG"])
before = calls.read_bytes()
config = Path(os.environ["XDG_CONFIG_HOME"]) / "winordo/config.toml"
saved = config.read_bytes()
root, theme, language = settings(), settings("Tab"), settings("Tab")
assert root != theme and theme != language and root != language, "Settings lack distinct keyboard focus"
assert settings("ctrl+f", "ctrl+comma") == theme, "Ctrl+, did not move from search to theme"
assert settings("Tab") == language, "Tab did not reach language after Ctrl+,"
assert settings("ctrl+9", "ctrl+comma", "Escape") == language, "About lost the language button"
assert config.read_bytes() == saved and calls.read_bytes() == before, "Focusing settings caused a change"

# About is local. It must trap keyboard input, then restore the editing position.
editing = body("ctrl+f", "w")
about = body("ctrl+9")
assert changed(editing, about), "Ctrl+9 did not open About from search"
assert not changed(about, body("Tab", "shift+Tab", "F5", "ctrl+comma", "ctrl+f", "b")), "About leaked input"
assert not changed(editing, body("Escape")), "Escape did not return to search"
body("w", "ctrl+f", "ctrl+c", "Escape")
assert copied_text() == "ww", "About lost search focus or the insertion point"

# The footer follows Start, Enable and Copy in the keyboard order.
about = body("ctrl+f", "Tab", "Tab", "Tab", "Tab", "Return")
assert changed(initial, about), "The About button was not keyboard accessible"
assert not changed(initial, body("Return")), "Enter did not close About"
click(660, 363)
assert not changed(about, body()), "The footer version did not open About"
click(545, 327)
assert not changed(initial, body()), "About Close did not restore the list"
assert calls.read_bytes() == before, "About ran a systemctl command"
click(705, 182)
assert changed(idle, body(region=copy_icon)), "Copy button did not show feedback"
assert copied_text() == name, "Copy button did not use the full unit name"
x11.XCloseDisplay(display)
PY
close_window
[[ $(grep -Fxc -- "--user show $long_unit" "$WINORDO_TEST_LOG") == 1 ]]
if grep -Ev '^--user (list-|show )' "$WINORDO_TEST_LOG"; then
    echo 'Unexpected operation in the short window.' >&2
    exit 1
fi
echo 'Verified CLI, both languages, scope, filters, search, About, pinned actions, keyboard access and safe scrollable confirmation.'
