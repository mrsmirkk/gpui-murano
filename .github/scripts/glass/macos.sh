#!/usr/bin/env bash
# Shows the glass example in a real macOS window, saves screenshots of it, and checks what a
# blurred window shows of what is behind it: a blur, or nothing with "Reduce transparency".
# Usage: macos.sh OUTPUT_DIRECTORY [reduced]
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
# Between the title bar and the title, nothing covers the background.
save() {
    screencapture -x "$out/$1.png"
    screencapture -x -R "$((x + 20)),$((y + 38)),$((width - 40)),6" "$out/strip.png"
    sips -s format bmp "$out/strip.png" --out "$out/$1.bmp" > /dev/null
}

# Clicking needs an accessibility permission that the runner may not have.
bounds=$(osascript -e "tell application \"System Events\" to tell (first process whose unix id is $app) to get {position, size} of window 1" | tr -d ' ') || exit 0
IFS=, read -r x y width height <<< "$bounds"
echo "window at $x,$y of $width by $height"
click() {
    cliclick "c:$1,$2"
    sleep 2
}
click $((x + width / 2)) $((y + height - 38))
save transparent
click $((x + width / 2 + 150)) $((y + height - 38))
save blurred
kill -0 "$app"
python3 - "$out" "${2:-}" <<'PY'
import struct, sys
def measure(name):
    data = open(f"{sys.argv[1]}/{name}.bmp", "rb").read()
    start, width, bits = *struct.unpack_from("<I4xi", data, 10), struct.unpack_from("<H", data, 28)[0]
    row = [data[start + x * bits // 8 + 1] for x in range(width)]
    edge = max(abs(a - b) for a, b in zip(row, row[4:]))
    print(f"{name}: sharpest edge {edge}, brightness {sum(row) / width:.0f}")
    return edge, sum(row) / width
(sharp, transparent), (edge, blurred) = measure("transparent"), measure("blurred")
if sharp < 15:
    sys.exit("The transparent window does not show what is behind it.")
if edge > sharp / 3:
    sys.exit("The blurred window shows what is behind it sharply.")
if (abs(blurred - transparent) > 25) != (sys.argv[2] == "reduced"):
    sys.exit("The blurred window must show what is behind it, except with reduced transparency.")
PY
rm "$out"/*.bmp "$out/strip.png"
