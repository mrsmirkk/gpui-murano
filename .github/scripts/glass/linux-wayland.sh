#!/usr/bin/env bash
# Shows the glass example in a real Wayland window and saves screenshots of it.
# Usage: linux-wayland.sh OUTPUT_DIRECTORY
set -euo pipefail

out=$1
mkdir -p "$out"
unset DISPLAY WAYLAND_DISPLAY
export LIBGL_ALWAYS_SOFTWARE=1
XDG_RUNTIME_DIR="$(mktemp -d)"
export XDG_RUNTIME_DIR
trap 'kill $(jobs -p) 2>/dev/null || true' EXIT

convert -size 160x112 pattern:checkerboard -scale 800% "$out/behind.png"
cat > "$XDG_RUNTIME_DIR/sway.conf" <<SWAY
xwayland disable
output HEADLESS-1 resolution 1280x900
output * bg $out/behind.png fill
for_window [title="^Glass$"] floating enable, border none, move position center
SWAY
WLR_BACKENDS=headless WLR_HEADLESS_OUTPUTS=1 WLR_RENDERER=pixman \
    sway -c "$XDG_RUNTIME_DIR/sway.conf" > "$out/sway.log" 2>&1 &
for _ in {1..100}; do
    socket=$(find "$XDG_RUNTIME_DIR" -name 'wayland-*' -type s | head -1)
    [[ -n "$socket" ]] && break
    sleep 0.1
done
export WAYLAND_DISPLAY="${socket##*/}"
SWAYSOCK=$(find "$XDG_RUNTIME_DIR" -name 'sway-ipc.*' | head -1)
export SWAYSOCK

RUST_LOG=info ./target/debug/examples/glass > "$out/example.log" 2>&1 &
app=$!
sleep 8
swaymsg -t get_tree > "$out/tree.json"
grim "$out/opaque.png"
read -r x y width height < <(jq -r '.. | objects | select(.name? == "Glass") | .rect | "\(.x) \(.y) \(.width) \(.height)"' "$out/tree.json")
click() {
    swaymsg seat - cursor set "$1" "$2" > /dev/null
    sleep 0.3
    swaymsg seat - cursor press button1 > /dev/null
    swaymsg seat - cursor release button1 > /dev/null
    sleep 1.5
}
click $((x + width / 2)) $((y + height - 38))
grim "$out/transparent.png"
click $((x + width / 2 + 150)) $((y + height - 38))
grim "$out/blurred.png"
kill -0 "$app"
