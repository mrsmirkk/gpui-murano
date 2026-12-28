#!/usr/bin/env bash
# Shows the glass example in a real Wayland window and saves screenshots of it. Sway runs in an
# X11 window, so that it has a pointer, which xdotool moves.
# Usage: linux-wayland.sh OUTPUT_DIRECTORY
set -euo pipefail

mkdir -p "$1"
out="$(cd "$1" && pwd)"
unset WAYLAND_DISPLAY
export DISPLAY=:98 LIBGL_ALWAYS_SOFTWARE=1
XDG_RUNTIME_DIR="$(mktemp -d)"
export XDG_RUNTIME_DIR
trap 'kill $(jobs -p) 2>/dev/null || true' EXIT

Xvfb "$DISPLAY" -screen 0 1280x900x24 -noreset &
sleep 2
convert -size 160x112 pattern:checkerboard -scale 800% "$out/behind.png"
cat > "$XDG_RUNTIME_DIR/sway.conf" <<SWAY
xwayland disable
output X11-1 resolution 1280x900
output * bg $out/behind.png fill
for_window [title="^Glass$"] floating enable, border none, move position center
SWAY
WLR_BACKENDS=x11 WLR_X11_OUTPUTS=1 WLR_RENDERER=pixman \
    sway -c "$XDG_RUNTIME_DIR/sway.conf" > "$out/sway.log" 2>&1 &
socket=''
for _ in {1..100}; do
    socket=$(find "$XDG_RUNTIME_DIR" -name 'wayland-*' -type s | head -1)
    [[ -n "$socket" ]] && break
    sleep 0.1
done
SWAYSOCK=$(find "$XDG_RUNTIME_DIR" -name 'sway-ipc.*' | head -1)
export SWAYSOCK

WAYLAND_DISPLAY="${socket##*/}" ./target/debug/examples/glass > "$out/example.log" 2>&1 &
app=$!
sleep 8
export WAYLAND_DISPLAY="${socket##*/}"
swaymsg -t get_tree > "$out/tree.json"
grim "$out/opaque.png"
read -r x y width height < <(jq -r '.. | objects | select(.name? == "Glass") | .rect | "\(.x) \(.y) \(.width) \(.height)"' "$out/tree.json")
click() {
    xdotool mousemove "$1" "$2"
    sleep 0.5
    xdotool click 1
    sleep 2
}
click $((x + width / 2)) $((y + height - 38))
grim "$out/transparent.png"
click $((x + width / 2 + 150)) $((y + height - 38))
grim "$out/blurred.png"
kill -0 "$app"
if cmp -s "$out/opaque.png" "$out/transparent.png"; then
    echo 'The window did not become transparent.' >&2
    exit 1
fi
