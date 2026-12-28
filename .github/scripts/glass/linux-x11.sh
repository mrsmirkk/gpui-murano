#!/usr/bin/env bash
# Shows the glass example in a real X11 window and saves screenshots of it.
# Usage: linux-x11.sh openbox|kwin OUTPUT_DIRECTORY
set -euo pipefail

manager=$1
mkdir -p "$2"
out="$(cd "$2" && pwd)"
export DISPLAY=:97 LIBGL_ALWAYS_SOFTWARE=1 XDG_SESSION_TYPE=x11
unset WAYLAND_DISPLAY
XDG_RUNTIME_DIR="$(mktemp -d)"
export XDG_RUNTIME_DIR
trap 'kill $(jobs -p) 2>/dev/null || true' EXIT

Xvfb "$DISPLAY" -screen 0 1280x900x24 +extension GLX +extension Composite -noreset &
sleep 2
case "$manager" in
    openbox)
        openbox --sm-disable &
        sleep 1
        picom --backend xrender --config /dev/null &
        ;;
    kwin)
        # KWin leaves blur off when it renders on the processor.
        XDG_CONFIG_HOME="$(mktemp -d)"
        export XDG_CONFIG_HOME
        printf '[Plugins]\nblurEnabled=true\n[Compositing]\nBackend=OpenGL\n' > "$XDG_CONFIG_HOME/kwinrc"
        eval "$(dbus-launch --sh-syntax)"
        KWIN_COMPOSE=O2 kwin_x11 --replace > "$out/kwin.log" 2>&1 &
        ;;
esac
sleep 5

# Something sharp behind the window, to see whether the compositor blurs it.
convert -size 160x112 pattern:checkerboard -scale 800% "$out/behind.png"
feh --title behind --geometry 1280x900+0+0 "$out/behind.png" &
sleep 2

./target/debug/examples/glass > "$out/example.log" 2>&1 &
app=$!
window=$(timeout 60 xdotool search --sync --onlyvisible --name '^Glass$' | head -1)
xdotool windowactivate --sync "$window" || true
sleep 3
xdotool getwindowgeometry "$window"
import -window root "$out/opaque.png"

property() { xprop -id "$window" _KDE_NET_WM_BLUR_BEHIND_REGION; }
property | tee "$out/blur-property.txt"
if property | grep -q '='; then
    echo 'An opaque window asks for blur.' >&2
    exit 1
fi

eval "$(xdotool getwindowgeometry --shell "$window")"
click() {
    xdotool mousemove --window "$window" "$1" "$2"
    sleep 0.3
    xdotool click 1
    sleep 1.5
}
click $((WIDTH / 2)) $((HEIGHT - 38))
import -window root "$out/transparent.png"
click $((WIDTH / 2 + 150)) $((HEIGHT - 38))
import -window root "$out/blurred.png"
if [[ "$manager" == kwin ]]; then
    dbus-send --session --print-reply --dest=org.kde.KWin /Effects org.freedesktop.DBus.Properties.Get \
        string:org.kde.kwin.Effects string:loadedEffects | tee "$out/effects.txt" || true
    dbus-send --session --print-reply --dest=org.kde.KWin /KWin org.kde.KWin.supportInformation > "$out/kwin-support.txt" || true
fi
property | tee -a "$out/blur-property.txt"
if ! property | grep -Eq '= [0-9]+, [0-9]+, [0-9]+, [0-9]+$'; then
    echo 'A blurred window does not ask for blur.' >&2
    exit 1
fi
click $((WIDTH / 2 - 150)) $((HEIGHT - 38))
if property | grep -q '='; then
    echo 'The window still asks for blur after it became opaque.' >&2
    exit 1
fi
kill -0 "$app"
if cmp -s "$out/opaque.png" "$out/transparent.png"; then
    echo 'The window did not become transparent.' >&2
    exit 1
fi
