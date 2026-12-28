#!/usr/bin/env bash
# Shows the glass example in a real macOS window and saves screenshots of it.
# Usage: macos.sh OUTPUT_DIRECTORY
set -euo pipefail

mkdir -p "$1"
out="$(cd "$1" && pwd)"
./target/debug/examples/glass > "$out/example.log" 2>&1 &
app=$!
trap 'kill "$app" 2>/dev/null || true' EXIT
sleep 10
kill -0 "$app"
screencapture -x "$out/opaque.png"

# Clicking needs an accessibility permission that the runner may not have.
bounds=$(osascript -e "tell application \"System Events\" to tell (first process whose unix id is $app) to get {position, size} of window 1" | tr -d ' ') || exit 0
IFS=, read -r x y width height <<< "$bounds"
echo "window at $x,$y of $width by $height"
click() {
    cliclick "c:$1,$2"
    sleep 2
}
click $((x + width / 2)) $((y + height - 38))
screencapture -x "$out/transparent.png"
click $((x + width / 2 + 150)) $((y + height - 38))
screencapture -x "$out/blurred.png"
kill -0 "$app"
