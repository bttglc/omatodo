#!/usr/bin/env python3
"""Draws the Omarchy desktop icon from its pixel grid, the way Omarchy's own mark is drawn: square
pixels on a 15x15 grid in one flat color.

    python3 tools/pixel_icon.py    # reads packaging/omatodo.txt, writes packaging/omatodo.svg
                                   # and packaging/icons/omatodo-<size>.png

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


def main():
    grid = load_grid()
    (ROOT / "packaging/omatodo.svg").write_text(svg(grid))
    icons = ROOT / "packaging/icons"
    icons.mkdir(exist_ok=True)
    for size in SIZES:
        (icons / f"omatodo-{size}.png").write_bytes(png(grid, size))
    print("wrote packaging/omatodo.svg and", ", ".join(f"{s}px" for s in SIZES))


if __name__ == "__main__":
    main()
