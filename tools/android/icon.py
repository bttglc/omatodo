#!/usr/bin/env python3
"""Generates omatodo's Android launcher icon in the Arcticons style: a thin rounded white circle
and checkmark on pure black, as an adaptive icon (with monochrome layer) plus raster fallbacks.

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
CHECK = ((13.5, 24.5), (20.5, 31.5), (35.0, 17.0))

# Adaptive icon (108dp canvas, 72dp visible mask): 48 * 1.25 = 60dp centered at (54, 54).
ADAPTIVE_SCALE = 1.25
ADAPTIVE_OFFSET = 24.0
ADAPTIVE_STROKE = 1.35

SVG = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48" width="48" height="48">
  <g fill="none" stroke="#ffffff" stroke-width="1" stroke-linecap="round" stroke-linejoin="round">
    <circle cx="{CX:g}" cy="{CY:g}" r="{RADIUS:g}"/>
    <path d="M{CHECK[0][0]:g},{CHECK[0][1]:g} L{CHECK[1][0]:g},{CHECK[1][1]:g} L{CHECK[2][0]:g},{CHECK[2][1]:g}"/>
  </g>
</svg>
"""

FOREGROUND_XML = f"""<?xml version="1.0" encoding="utf-8"?>
<!-- Drawn by tools/android/icon.py (Arcticons-style circle mark): don't edit by hand. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="108dp"
    android:height="108dp"
    android:viewportWidth="108"
    android:viewportHeight="108">
    <group
        android:translateX="{ADAPTIVE_OFFSET:g}"
        android:translateY="{ADAPTIVE_OFFSET:g}"
        android:scaleX="{ADAPTIVE_SCALE:g}"
        android:scaleY="{ADAPTIVE_SCALE:g}">
        <path
            android:fillColor="#00000000"
            android:strokeColor="#FFFFFFFF"
            android:strokeWidth="{ADAPTIVE_STROKE:g}"
            android:strokeLineCap="round"
            android:strokeLineJoin="round"
            android:pathData="M24,2.5 A21.5,21.5 0 1,0 24,45.5 A21.5,21.5 0 1,0 24,2.5 Z" />
        <path
            android:fillColor="#00000000"
            android:strokeColor="#FFFFFFFF"
            android:strokeWidth="{ADAPTIVE_STROKE:g}"
            android:strokeLineCap="round"
            android:strokeLineJoin="round"
            android:pathData="M{CHECK[0][0]:g},{CHECK[0][1]:g} L{CHECK[1][0]:g},{CHECK[1][1]:g} L{CHECK[2][0]:g},{CHECK[2][1]:g}" />
    </group>
</vector>
"""

ADAPTIVE_XML = """<?xml version="1.0" encoding="utf-8"?>
<!-- omatodo's launcher icon (tools/android/icon.py); the monochrome layer is for themed icons. -->
<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@color/ic_launcher_background" />
    <foreground android:drawable="@drawable/ic_launcher_foreground" />
    <monochrome android:drawable="@drawable/ic_launcher_foreground" />
</adaptive-icon>
"""


def seg_dist(px, py, ax, ay, bx, by):
    vx, vy = bx - ax, by - ay
    wx, wy = px - ax, py - ay
    t = max(0.0, min(1.0, (wx * vx + wy * vy) / (vx * vx + vy * vy)))
    return math.hypot(px - (ax + t * vx), py - (ay + t * vy))


def render_png(size):
    """Anti-aliased fallback launcher icon matching the 72dp visible adaptive crop."""
    half_stroke = (ADAPTIVE_STROKE * ADAPTIVE_SCALE) / 2.0
    aa = 72.0 / size  # 1 pixel in 108dp viewport units
    # Map pixel center (x+0.5, y+0.5) in [0, size] to [18, 90] (the 72dp visible crop).
    c_x = ADAPTIVE_OFFSET + CX * ADAPTIVE_SCALE
    c_y = ADAPTIVE_OFFSET + CY * ADAPTIVE_SCALE
    rad = RADIUS * ADAPTIVE_SCALE
    p0 = (ADAPTIVE_OFFSET + CHECK[0][0] * ADAPTIVE_SCALE, ADAPTIVE_OFFSET + CHECK[0][1] * ADAPTIVE_SCALE)
    p1 = (ADAPTIVE_OFFSET + CHECK[1][0] * ADAPTIVE_SCALE, ADAPTIVE_OFFSET + CHECK[1][1] * ADAPTIVE_SCALE)
    p2 = (ADAPTIVE_OFFSET + CHECK[2][0] * ADAPTIVE_SCALE, ADAPTIVE_OFFSET + CHECK[2][1] * ADAPTIVE_SCALE)

    raw = bytearray()
    for y in range(size):
        raw.append(0)
        vy = 18.0 + (y + 0.5) * aa
        for x in range(size):
            vx = 18.0 + (x + 0.5) * aa
            d_ring = abs(math.hypot(vx - c_x, vy - c_y) - rad)
            d_check = min(seg_dist(vx, vy, *p0, *p1), seg_dist(vx, vy, *p1, *p2))
            d = min(d_ring, d_check) - half_stroke
            cov = max(0.0, min(1.0, 0.5 - d / aa))
            v = int(round(cov * 255))
            raw.extend((v, v, v, 255))

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(bytes(raw), 9)) + chunk(b"IEND", b"")


def main():
    (ROOT / "android/icon").mkdir(parents=True, exist_ok=True)
    (ROOT / "android/icon/omatodo-arcticons.svg").write_text(SVG)
    (RES / "drawable").mkdir(parents=True, exist_ok=True)
    (RES / "drawable/ic_launcher_foreground.xml").write_text(FOREGROUND_XML)
    (RES / "mipmap-anydpi-v26").mkdir(parents=True, exist_ok=True)
    (RES / "mipmap-anydpi-v26/ic_launcher.xml").write_text(ADAPTIVE_XML)
    for bucket, size in [("mipmap-xhdpi", 96), ("mipmap-xxhdpi", 144), ("mipmap-xxxhdpi", 192)]:
        (RES / bucket).mkdir(parents=True, exist_ok=True)
        (RES / bucket / "ic_launcher.png").write_bytes(render_png(size))
    print("wrote android/icon/omatodo-arcticons.svg and Android launcher icons")


if __name__ == "__main__":
    main()
