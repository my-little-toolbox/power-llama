#!/bin/bash
# Runs the program on a screen of its own, away from the desktop, the settings and the D-Bus session of
# the user. Linux only.
#
#   try.sh start [ARGUMENT]...   builds and starts it; the arguments are those of the program
#   TRY=FILE try.sh start        starts this program instead, such as an AppImage
#   FIRST=1 try.sh start         starts as the first time, without settings nor sound: it asks which view to show
#   try.sh shot FILE.png         takes a picture of the whole screen
#   try.sh x COMMAND...          runs a command there: xdotool, xprop, or the program again
#   try.sh log                   shows what it wrote
#   try.sh stop                  stops everything that `start` started, and nothing else
#
# Everything is in target/try. The settings stay there from one start to the next: delete
# target/try/home to begin with new ones.
set -euo pipefail
root=$(cd "$(dirname -- "$0")/../../.." && pwd)
try=$root/target/try
program=${TRY:-$root/target/debug/power-llama}

fail() { echo "$1" >&2; exit 1; }

isolate() {
    # The sound server is that of the user: without an output, nothing plays. The volume is 0.
    export PULSE_SERVER=${PULSE_SERVER:-unix:${XDG_RUNTIME_DIR:-/run/user/$(id -u)}/pulse/native}
    unset DBUS_SESSION_BUS_ADDRESS WAYLAND_DISPLAY WAYLAND_SOCKET XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME
    export HOME=$try/home XDG_RUNTIME_DIR=$try/run XDG_SESSION_TYPE=x11 LIBGL_ALWAYS_SOFTWARE=1
    DISPLAY=:$(cat "$try/display")
    export DISPLAY
}

running() { [ -f "$try/$1.pid" ] && kill -0 -- "-$(cat "$try/$1.pid")" 2>/dev/null; }

stop() {
    for name in session screen; do
        # Each one leads a group of its own.
        if running $name; then kill -- "-$(cat "$try/$name.pid")" 2>/dev/null || true; fi
        rm -f "$try/$name.pid"
    done
}

case "${1-}" in
start)
    shift
    if running session; then fail "Already started: $0 stop"; fi
    stop
    for tool in Xvfb dbus-run-session xdotool import pgrep; do
        command -v $tool >/dev/null || fail "$tool is missing."
    done
    for manager in xfwm4 marco openbox mutter; do
        if command -v $manager >/dev/null; then break; fi
        manager=
    done
    [ -n "$manager" ] || fail "A window manager is missing."
    if [ -z "${TRY-}" ]; then (cd "$root" && cargo build --quiet); fi

    config=$try/home/.config/power-llama
    mkdir -p "$config" "$try/run"
    chmod 700 "$try/run"
    [ -f "$config/config.toml" ] || printf 'volume = 0.0\nauto_update = false\n' >"$config/config.toml"
    # The volume that the program wrote after a first launch is not 0.
    sed -i 's/^volume = .*/volume = 0.0/' "$config/config.toml"
    sizes='275|412|550|7[6-9][0-9]|[89][0-9]{2}|1[0-9]{3}'
    if [ -n "${FIRST-}" ]; then
        rm "$config/config.toml"
        # The volume is not 0 without settings: the sound goes nowhere.
        printf 'pcm.!default { type null }\nctl.!default { type null }\n' >"$try/silence.conf"
        export PULSE_SERVER=unix:/nowhere ALSA_CONFIG_PATH=$try/silence.conf
        sizes=640
    fi
    : >"$try/display"
    setsid Xvfb -displayfd 3 -screen 0 1280x1200x24 -nolisten tcp 3>"$try/display" >"$try/screen.log" 2>&1 &
    echo $! >"$try/screen.pid"
    for _ in $(seq 50); do [ -s "$try/display" ] && break; sleep 0.1; done
    [ -s "$try/display" ] || fail "No screen: $(cat "$try/screen.log")"
    isolate
    # A bus of its own: no icon, media controls nor shortcuts on the desktop of the user.
    # After an update, the program starts another one and ends: the bus stays for it.
    setsid dbus-run-session -- sh -c '"$1" >/dev/null 2>&1 & shift; sleep 1; "$@"
        while sleep 1; pgrep -g 0 -x power-llama >/dev/null; do :; done' \
        sh "$manager" "$program" "$@" >"$try/log" 2>&1 &
    echo $! >"$try/session.pid"
    for _ in $(seq 100); do
        # The title is that of the song, and the splash screen is of the same class: the player is a window of 275 pixels, or twice as many, or of 412 or at least 760 in the modern view.
        for window in $(xdotool search --onlyvisible --class power-llama 2>/dev/null); do
            if xdotool getwindowgeometry --shell "$window" 2>/dev/null | grep -qxE "WIDTH=($sizes)"; then
                echo "Started on $DISPLAY."
                exit
            fi
        done
        running session || fail "It ended: $(cat "$try/log")"
        sleep 0.2
    done
    fail "No window yet: look with $0 shot, or $0 log"
    ;;
shot)
    [ $# -eq 2 ] || fail "Usage: $0 shot FILE.png"
    isolate
    import -window root "$2"
    ;;
x)
    shift
    isolate
    if [ "${1-}" = power-llama ]; then shift; set -- "$program" "$@"; fi
    "$@"
    ;;
log) cat "$try/log" ;;
stop) stop ;;
*) sed -n '2,/^set /{/^set /d;s/^# \{0,1\}//;p}' "$0"; exit 2 ;;
esac
