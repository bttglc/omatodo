#!/usr/bin/env python3
"""Draws the omatodo icon from its pixel grid, the way Omarchy's own mark is drawn: square
pixels on a 15x15 grid in one flat color.

    python3 tools/pixel_icon.py    # reads packaging/omatodo.txt, writes packaging/omatodo.svg,
                                   # packaging/icons/omatodo-<size>.png and the phone's launcher icon

PNGs are rendered at whole pixels per grid cell (padded to the standard icon sizes), so
the pixels stay sharp instead of being smoothed by a scaler.
"""
import pathlib
import struct
import zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
COLOR = (0x9E, 0xCE, 0x6A)  # Omarchy's green, as in its logo
SIZES = [16, 32, 48, 64, 128, 256]


def load_grid():
    rows = [r for r in (ROOT / "packaging/omatodo.txt").read_text().splitlines() if r]
    assert all(len(r) == len(rows) for r in rows), "the grid must be square"
    return rows


def runs(grid):
    for y, row in enumerate(grid):
        x = 0
        while x < len(row):
            if row[x] != "#":
                x += 1
                continue
            start = x
            while x < len(row) and row[x] == "#":
                x += 1
            yield start, y, x - start


# The Omarchy launcher draws app icons 18 px square (twice that on HiDPI) and prefers the SVG.
# Framing the 15-cell grid in 18 units, one cell from the top left, puts every cell on a whole
# screen pixel there, so the art stays sharp instead of being smoothed.
SVG_FRAME = 18


def svg(grid):
    rects = "\n    ".join(f'<rect x="{x + 1}" y="{y + 1}" width="{w}" height="1"/>' for x, y, w in runs(grid))
    color = "#%02x%02x%02x" % COLOR
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {SVG_FRAME} {SVG_FRAME}" width="256" height="256" '
        f'shape-rendering="crispEdges">\n  <g fill="{color}">\n    {rects}\n  </g>\n</svg>\n'
    )


def png(grid, size):
    n = len(grid)
    scale = size // n
    pad = (size - n * scale) // 2
    clear, ink = bytes(4), bytes((*COLOR, 255))
    raw = bytearray()
    for y in range(size):
        raw.append(0)
        gy = (y - pad) // scale if y >= pad else -1
        for x in range(size):
            gx = (x - pad) // scale if x >= pad else -1
            on = 0 <= gy < n and 0 <= gx < n and grid[gy][gx] == "#"
            raw += ink if on else clear

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b"")


# The phone's launcher icon: an adaptive icon, the grid's pixels in Omarchy's green on black. Its
# 108-unit canvas keeps a 66-unit circle always shown; 4 units per cell puts the 15-cell grid
# (60 units) inside it, on whole units.
ANDROID_RES = ROOT / "android/app/src/main/res"
ANDROID_CELL, ANDROID_OFFSET = 4, 24


def android_foreground(grid):
    color = "#ff%02x%02x%02x" % COLOR
    cell, off = ANDROID_CELL, ANDROID_OFFSET
    path = " ".join(f"M{off + x * cell},{off + y * cell}h{w * cell}v{cell}h-{w * cell}z" for x, y, w in runs(grid))
    return (
        '<?xml version="1.0" encoding="utf-8"?>\n'
        "<!-- Drawn by tools/pixel_icon.py from packaging/omatodo.txt: don't edit by hand. -->\n"
        '<vector xmlns:android="http://schemas.android.com/apk/res/android"\n'
        '    android:width="108dp" android:height="108dp" android:viewportWidth="108" android:viewportHeight="108">\n'
        f'    <path android:fillColor="{color}" android:pathData="{path}" />\n'
        "</vector>\n"
    )


ANDROID_ICON = """<?xml version="1.0" encoding="utf-8"?>
<!-- omatodo's mark (tools/pixel_icon.py); the monochrome layer is for themed icons. -->
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@color/ic_launcher_background" />
    <foreground android:drawable="@drawable/ic_launcher_foreground" />
    <monochrome android:drawable="@drawable/ic_launcher_foreground" />
</adaptive-icon>
"""


def main():
    grid = load_grid()
    (ANDROID_RES / "drawable").mkdir(parents=True, exist_ok=True)
    (ANDROID_RES / "drawable/ic_launcher_foreground.xml").write_text(android_foreground(grid))
    (ANDROID_RES / "mipmap-anydpi").mkdir(parents=True, exist_ok=True)
    (ANDROID_RES / "mipmap-anydpi/ic_launcher.xml").write_text(ANDROID_ICON)
    (ROOT / "packaging/omatodo.svg").write_text(svg(grid))
    icons = ROOT / "packaging/icons"
    icons.mkdir(exist_ok=True)
    for size in SIZES:
        (icons / f"omatodo-{size}.png").write_bytes(png(grid, size))
    print("wrote packaging/omatodo.svg, the phone's launcher icon and", ", ".join(f"{s}px" for s in SIZES))


if __name__ == "__main__":
    main()
