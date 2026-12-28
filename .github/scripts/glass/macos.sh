#!/usr/bin/env bash
# Shows the glass example in a real macOS window and saves screenshots of it.
# Usage: macos.sh OUTPUT_DIRECTORY
set -euo pipefail

mkdir -p "$1"
out="$(cd "$1" && pwd)"
# Something sharp behind the window, to see whether it is blurred.
python3 - "$out/behind.png" <<'PY'
import struct, sys, zlib
width, height, cell = 1920, 1200, 60
rows = b"".join(
    b"\0" + bytes(0x66 if (x // cell + y // cell) % 2 else 0x99 for x in range(width)) for y in range(height)
)
chunk = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
with open(sys.argv[1], "wb") as image:
    image.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)))
    image.write(chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
PY
osascript -e "tell application \"System Events\" to tell every desktop to set picture to \"$out/behind.png\"" || true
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
