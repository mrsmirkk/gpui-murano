"""Compares rendered scenes: this fork with GPUI on each platform, and glass between platforms.

Usage: compare.py DIRECTORY, which holds fork-<platform> and gpui-<platform> directories.
Fails when a scene that GPUI also has renders differently.
"""

import sys
from pathlib import Path

from PIL import Image, ImageChops


def difference(first, second):
    """The largest channel difference, and the share of pixels that differ by more than 2."""
    a, b = (Image.open(path).convert("RGBA") for path in (first, second))
    if a.size != b.size:
        return 255, 1.0
    r, g, b, a = ImageChops.difference(a, b).split()
    counts = ImageChops.lighter(ImageChops.lighter(r, g), ImageChops.lighter(b, a)).histogram()
    largest = max((value for value, count in enumerate(counts) if count), default=0)
    return largest, sum(counts[3:]) / sum(counts)


root = Path(sys.argv[1])
platforms = sorted(path.name.removeprefix("fork-") for path in root.glob("fork-*"))
failed = not platforms
print("## Scenes that GPUI has, in this fork and in GPUI\n")
for platform in platforms:
    fork, gpui = root / f"fork-{platform}", root / f"gpui-{platform}"
    files = sorted(path.name for path in gpui.glob("*.png"))
    changed = []
    for file in files:
        if not (fork / file).exists():
            changed.append((file, "missing"))
            continue
        largest, share = difference(fork / file, gpui / file)
        if largest:
            changed.append((file, f"up to {largest}/255, {share:.3%} of pixels by more than 2"))
    failed |= bool(changed) or not files
    print(f"- **{platform}**: {len(files) - len(changed)} of {len(files)} images identical")
    for file, change in changed:
        print(f"  - `{file}`: {change}")

print("\n## Glass scenes between renderers\n")
print("| Image | Renderers | Largest difference | Pixels differing by more than 2 |")
print("| --- | --- | --- | --- |")
sets = {path.name.removeprefix("fork-"): path for path in root.glob("fork-*")}
sets |= {path.name: path for path in root.glob("wgpu-*")}
names = sorted(sets)
for file in sorted({path.name for name in names for path in sets[name].glob("glass*.png")}):
    for index, first in enumerate(names):
        for second in names[index + 1 :]:
            paths = sets[first] / file, sets[second] / file
            if all(path.exists() for path in paths):
                largest, share = difference(*paths)
                print(f"| `{file}` | {first}, {second} | {largest}/255 | {share:.3%} |")
sys.exit(failed)
