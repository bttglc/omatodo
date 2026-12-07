#!/usr/bin/env python3
"""Generates omatodo's Android launcher icon in the Arcticons style: a thin rounded white circle
and checkmark on a transparent background (no adaptive-icon plate), matching Arcticons' 48x48
canvas and 1px stroke across all standard mipmap densities.

    python3 tools/android/icon.py
"""
import math
import pathlib
import struct
import zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
RES = ROOT / "android/app/src/main/res"

# Geometry on Arcticons' 48x48 canvas (43x43 circle optical template, checkmark fully inside).
CX, CY, RADIUS = 24.0, 24.0, 21.5
STROKE = 1.0
CHECK = ((13.5, 24.5), (20.5, 31.5), (35.0, 17.0))

SVG = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" width="48" height="48">
  <g fill="none" stroke="#ffffff" stroke-width="{STROKE:g}" stroke-linecap="round" stroke-linejoin="round">
    <circle cx="{CX:g}" cy="{CY:g}" r="{RADIUS:g}"/>
    <path d="M{CHECK[0][0]:g},{CHECK[0][1]:g} L{CHECK[1][0]:g},{CHECK[1][1]:g} L{CHECK[2][0]:g},{CHECK[2][1]:g}"/>
  </g>
</svg>
"""

BUCKETS = [
    ("mipmap-mdpi", 48),
    ("mipmap-hdpi", 72),
    ("mipmap-xhdpi", 96),
    ("mipmap-xxhdpi", 144),
    ("mipmap-xxxhdpi", 192),
]


def seg_dist(px, py, ax, ay, bx, by):
    vx, vy = bx - ax, by - ay
    wx, wy = px - ax, py - ay
    t = max(0.0, min(1.0, (wx * vx + wy * vy) / (vx * vx + vy * vy)))
    return math.hypot(px - (ax + t * vx), py - (ay + t * vy))


def render_png(size):
    """Anti-aliased transparent RGBA PNG matching Arcticons' 48x48 canvas."""
    half_stroke = STROKE / 2.0
    aa = 48.0 / size  # 1 pixel in 48-unit canvas coordinates
    p0, p1, p2 = CHECK

    raw = bytearray()
    for y in range(size):
        raw.append(0)
        vy = (y + 0.5) * aa
        for x in range(size):
            vx = (x + 0.5) * aa
            d_ring = abs(math.hypot(vx - CX, vy - CY) - RADIUS)
            d_check = min(seg_dist(vx, vy, *p0, *p1), seg_dist(vx, vy, *p1, *p2))
            d = min(d_ring, d_check) - half_stroke
            cov = max(0.0, min(1.0, 0.5 - d / aa))
            alpha = int(round(cov * 255))
            if alpha:
                raw.extend((255, 255, 255, alpha))
            else:
                raw.extend((0, 0, 0, 0))

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b"")


def main():
    (ROOT / "android/icon").mkdir(parents=True, exist_ok=True)
    (ROOT / "android/icon/omatodo-arcticons.svg").write_text(SVG)
    for bucket, size in BUCKETS:
        (RES / bucket).mkdir(parents=True, exist_ok=True)
        (RES / bucket / "ic_launcher.png").write_bytes(render_png(size))
    print("wrote android/icon/omatodo-arcticons.svg and transparent mipmap icons")


if __name__ == "__main__":
    main()
