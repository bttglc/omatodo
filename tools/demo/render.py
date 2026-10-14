#!/usr/bin/env python3
"""Turns recorded omatodo frames into the demo video: the real window, in Omarchy's font and theme
colors, with camera moves, captions, keycaps and a few motion graphics between.

    render.py FRAMES.jsonl OUT.mp4 [--fps 30] [--width 1920]

FRAMES comes from `cargo test --lib record_demo_frames -- --ignored` (see make.sh). Needs Pillow, numpy
and ffmpeg.
"""
import argparse
import json
import math
import os
import subprocess
import sys
import tomllib

from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
FONT = os.path.join(ROOT, "android/app/src/main/res/font/omatodo_mono.ttf")
FONT_BOLD = os.path.join(ROOT, "android/app/src/main/res/font/omatodo_mono_bold.ttf")

W, H = 1920, 1080  # the design size; the output is scaled from it


def theme(name):
    with open(os.path.join(HERE, "themes", f"{name}.toml"), "rb") as f:
        return tomllib.load(f)


def rgb(hex_color, alpha=255):
    h = hex_color.lstrip("#")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16), alpha)


def mix(a, b, t):
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(len(a)))


def ease(t):
    t = max(0.0, min(1.0, t))
    return t * t * (3 - 2 * t)


def ease_out(t):
    t = max(0.0, min(1.0, t))
    return 1 - (1 - t) ** 3


fonts = {}


def font(size, bold=False):
    key = (size, bold)
    if key not in fonts:
        fonts[key] = ImageFont.truetype(FONT_BOLD if bold else FONT, size)
    return fonts[key]


# ---- the terminal --------------------------------------------------------------------------------

CELL_SIZE = 22


class Grid:
    def __init__(self):
        f = font(CELL_SIZE)
        self.cw = f.getlength("M")
        ascent, descent = f.getmetrics()
        self.ascent = ascent
        self.ch = ascent + descent

    def render(self, frame, palette):
        """One recorded frame as an image, in `palette`'s colors (cells without a color take the
        theme's foreground and background, as a terminal does)."""
        rows = frame["rows"]
        cols = sum(len(run[0]) for run in rows[0])
        img = Image.new("RGBA", (math.ceil(cols * self.cw), len(rows) * self.ch), rgb(palette["background"]))
        draw = ImageDraw.Draw(img)
        fg_default = rgb(palette["foreground"])
        bg_default = rgb(palette["background"])
        for y, row in enumerate(rows):
            x = 0
            for text, fg, bg, flags in row:
                fgc = rgb(fg) if fg else fg_default
                bgc = rgb(bg) if bg else None
                if flags & 2:  # reversed
                    fgc, bgc = (bgc or bg_default), fgc
                for ch in text:
                    left = x * self.cw
                    top = y * self.ch
                    if bgc:
                        draw.rectangle([left, top, left + self.cw + 1, top + self.ch], fill=bgc)
                    if ch != " ":
                        draw.text((left, top), ch, font=font(CELL_SIZE, bool(flags & 1)), fill=fgc)
                    if flags & 4:
                        mid = top + self.ch // 2
                        draw.line([left, mid, left + self.cw, mid], fill=fgc, width=2)
                    x += 1
        cursor = frame.get("cursor")
        if cursor:
            cx, cy = cursor
            draw.rectangle(
                [cx * self.cw, cy * self.ch + 3, cx * self.cw + 2, (cy + 1) * self.ch - 3], fill=rgb(palette["accent"])
            )
        return img


def window(term, palette, title="omatodo"):
    """The terminal in a floating window, as Hyprland shows one: a gap, a border in the accent color."""
    pad = 22
    bar = 0
    w, h = term.size[0] + pad * 2, term.size[1] + pad * 2 + bar
    win = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(win)
    d.rounded_rectangle([0, 0, w - 1, h - 1], radius=10, fill=rgb(palette["background"]), outline=rgb(palette["accent"]), width=2)
    win.alpha_composite(term, (pad, pad + bar))
    return win


def shadowed(img, radius=28, alpha=150):
    shadow = Image.new("RGBA", (img.size[0] + radius * 4, img.size[1] + radius * 4), (0, 0, 0, 0))
    mask = Image.new("L", img.size, alpha)
    shadow.paste((0, 0, 0, alpha), (radius * 2, radius * 2 + 12), mask)
    shadow = shadow.filter(ImageFilter.GaussianBlur(radius))
    shadow.alpha_composite(img, (radius * 2, radius * 2))
    return shadow


# ---- backgrounds, captions, keycaps --------------------------------------------------------------


def backdrop(palette):
    """A quiet desktop: the theme's darker background with a soft light from the top."""
    top = rgb(palette.get("lighter_background", palette["background"]))
    bottom = rgb(palette.get("darker_background", palette["background"]))
    img = Image.new("RGBA", (W, H))
    d = ImageDraw.Draw(img)
    for y in range(H):
        d.line([0, y, W, y], fill=mix(top, bottom, ease(y / H)))
    return img


def caption(frame, text, palette, t, y: float = H - 108, size=40):
    """A line of text that rises and fades in over 0.35 s."""
    a = ease_out(t / 0.35)
    if a <= 0:
        return
    f = font(size, True)
    width = f.getlength(text)
    layer = Image.new("RGBA", frame.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    top = y + (1 - a) * 18
    d.rounded_rectangle([(W - width) / 2 - 28, top - 14, (W + width) / 2 + 28, top + size + 16], radius=14,
                        fill=rgb(palette.get("darker_background", palette["background"]), round(205 * a)))
    d.text(((W - width) / 2, top), text, font=f, fill=rgb(palette["bright_foreground"], round(255 * a)))
    frame.alpha_composite(layer)


def keycap(frame, label, palette, t, x=None, y: float = 40):
    """A key being pressed: pops in, then fades after 0.6 s."""
    if t < 0 or t > 0.9:
        return
    a = ease_out(t / 0.12) * (1 - ease((t - 0.6) / 0.3))
    f = font(30, True)
    w = max(64, f.getlength(label) + 40)
    x = (W - w) / 2 if x is None else x
    scale = 0.85 + 0.15 * ease_out(t / 0.15)
    layer = Image.new("RGBA", frame.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    cw, ch = w * scale, 64 * scale
    cx, cy = x + w / 2, y + 32
    d.rounded_rectangle([cx - cw / 2, cy - ch / 2 + 5, cx + cw / 2, cy + ch / 2 + 5], radius=12, fill=rgb(palette["darker_background"], round(220 * a)))
    d.rounded_rectangle(
        [cx - cw / 2, cy - ch / 2, cx + cw / 2, cy + ch / 2],
        radius=12,
        fill=rgb(palette["lighter_background"], round(255 * a)),
        outline=rgb(palette["accent"], round(255 * a)),
        width=2,
    )
    d.text((cx, cy), label, font=f, fill=rgb(palette["bright_foreground"], round(255 * a)), anchor="mm")
    frame.alpha_composite(layer)


def place(frame, img, zoom=1.0, focus=(0.5, 0.5), center=(W / 2, H / 2 - 70), alpha=1.0, lift=0.0):
    """Pastes `img` scaled by `zoom` so that its point `focus` (fractions) sits at `center`."""
    base = min((W - 160) / img.size[0], (H - 260) / img.size[1])
    s = base * zoom
    scaled = img.resize((round(img.size[0] * s), round(img.size[1] * s)), Image.Resampling.LANCZOS)
    if alpha < 1:
        scaled.putalpha(scaled.getchannel("A").point(lambda v: round(v * alpha)))
    x = round(center[0] - focus[0] * scaled.size[0])
    y = round(center[1] - focus[1] * scaled.size[1] + lift)
    frame.alpha_composite(scaled, (x, y)) if 0 <= x and 0 <= y and x + scaled.size[0] <= W and y + scaled.size[1] <= H else paste_clipped(frame, scaled, x, y)


def paste_clipped(frame, img, x, y):
    left, top = max(0, -x), max(0, -y)
    right, bottom = min(img.size[0], W - x), min(img.size[1], H - y)
    if right > left and bottom > top:
        frame.alpha_composite(img.crop((left, top, right, bottom)), (x + left, y + top))


# ---- the scenes ----------------------------------------------------------------------------------


class Film:
    def __init__(self, frames, fps):
        self.fps = fps
        self.grid = Grid()
        self.frames = frames
        self.palettes = {}
        self.cache = {}
        self.shots = []  # (duration, draw(frame_image, t))

    def palette(self, name):
        if name not in self.palettes:
            self.palettes[name] = theme(name)
        return self.palettes[name]

    def term(self, i):
        if i not in self.cache:
            f = self.frames[i]
            pal = self.palette(f["theme"])
            self.cache[i] = shadowed(window(self.grid.render(f, pal), pal))
        return self.cache[i]

    def shot(self, duration, draw):
        self.shots.append((duration, draw))

    def scene(self, name):
        return [i for i, f in enumerate(self.frames) if f.get("scene") == name]

    def total(self):
        return sum(d for d, _ in self.shots)


def build(film):
    main = film.palette("tokyo-night")
    bg = backdrop(main)
    today = film.scene("today")[0]
    typed = film.scene("type")
    lists = film.scene("lists")
    find = film.scene("find")
    themes = film.scene("themes")
    cards = [film.frames[i]["card"] for i in film.scene("quick")]

    # 1. The name, typed.
    def intro(img, t):
        img.alpha_composite(bg)
        name = "omatodo"
        shown = name[: min(len(name), int(t / 0.11))]
        f = font(150, True)
        total = f.getlength(name)
        d = ImageDraw.Draw(img)
        x0 = (W - total) / 2
        d.text((x0, H / 2 - 120), shown, font=f, fill=rgb(main["bright_foreground"]))
        if (t * 2.2) % 1 < 0.6 or len(shown) < len(name):
            cx = x0 + f.getlength(shown) + 8
            d.rectangle([cx, H / 2 - 95, cx + 14, H / 2 + 45], fill=rgb(main["accent"]))
        caption(img, "a keyboard-only to-do list that wears your Omarchy theme", main, t - 1.1, y=H / 2 + 90, size=42)

    film.shot(3.2, intro)

    # 2. Today, rising into place.
    def rise(img, t):
        img.alpha_composite(bg)
        place(img, film.term(today), zoom=0.96 + 0.04 * ease(t / 1.2), alpha=ease(t / 0.5), lift=(1 - ease_out(t / 0.7)) * 60)
        caption(img, "Your day, in your terminal", main, t - 0.3)

    film.shot(2.6, rise)

    # 3. One line typed: the camera leans in on the row; the meaning appears as you type.
    edit_row = 5.0 / 19
    focus = (0.5, edit_row)

    def typing(img, t):
        img.alpha_composite(bg)
        step = min(len(typed) - 3, int(t / 0.085))
        i = typed[step]
        z = 0.94
        f = (0.5 + (focus[0] - 0.5) * ease(t / 0.9), 0.5 + (focus[1] - 0.5) * ease(t / 0.9))
        place(img, film.term(i), zoom=z, focus=f, center=(W / 2, H / 2 - 110))
        caption(img, "One line says it all, and omatodo shows what it understood", main, t - 0.2)
        if step < 1:
            keycap(img, "n", main, t)

    film.shot(0.085 * (len(typed) - 2) + 1.6, typing)

    def answer(img, t):
        img.alpha_composite(bg)
        question, created = typed[-2], typed[-1]
        i = question if t < 1.5 else created
        z = 0.94 + 0.06 * ease((t - 1.5) / 0.8)
        f = (0.5 + (focus[0] - 0.5) * (1 - ease((t - 1.5) / 0.8)), 0.5 + (focus[1] - 0.5) * (1 - ease((t - 1.5) / 0.8)))
        place(img, film.term(i), zoom=z, focus=f, center=(W / 2, H / 2 - 110 + 40 * ease((t - 1.5) / 0.8)))
        caption(img, "A new project? It asks once." if t < 1.5 else "Added to Garden.", main, t if t < 1.5 else t - 1.5)
        keycap(img, "Enter", main, t)
        keycap(img, "Enter", main, t - 1.5)

    film.shot(3.0, answer)

    # 4. The lists, one key each.
    names = {"1": "Inbox", "3": "Upcoming", "4": "Anytime", "5": "Someday", "2": "Today"}
    per = 0.9

    def show_lists(img, t):
        img.alpha_composite(bg)
        k = min(len(lists) - 1, int(t / per))
        i = lists[k]
        place(img, film.term(i))
        key = film.frames[i]["key"]
        caption(img, "Seven lists, one key each", main, t)
        keycap(img, f"{key}  {names.get(key, '')}", main, t - k * per)

    film.shot(per * len(lists) + 0.4, show_lists)

    # 5. Find anything: letters in order, even apart.
    def finding(img, t):
        img.alpha_composite(bg)
        k = min(len(find) - 2, int(t / 0.3))
        if t > 0.3 * (len(find) - 1) + 0.9:
            k = len(find) - 1
        i = find[k]
        place(img, film.term(i), zoom=1.0 + 0.12 * ease((t - 0.4) / 1.0), focus=(0.55, 0.55))
        caption(img, "F finds anything: “bnkfee” is “Call the bank about fees”", main, t)
        key = film.frames[i]["key"]
        keycap(img, "Enter" if key == "\n" else key, main, (t - k * 0.3) if k < len(find) - 1 else t - (0.3 * (len(find) - 1) + 0.9))

    film.shot(0.3 * (len(find) - 1) + 2.2, finding)

    # 6. The same Today in four Omarchy themes, wiped across.
    hold = 1.3

    def theming(img, t):
        k = min(len(themes) - 1, int(t / hold))
        local = t - k * hold
        current = film.frames[themes[k]]["theme"]
        img.alpha_composite(backdrop(film.palette(current)) if (k, "bg") not in film.cache else film.cache[(k, "bg")])
        film.cache[(k, "bg")] = film.cache.get((k, "bg")) or backdrop(film.palette(current))
        place(img, film.term(themes[k]))
        if k > 0 and local < 0.45:
            # The previous theme still covers the right part, a diagonal edge sweeping right.
            prev = Image.new("RGBA", img.size, (0, 0, 0, 0))
            prev.alpha_composite(film.cache.get((k - 1, "bg")) or backdrop(film.palette(film.frames[themes[k - 1]]["theme"])))
            place(prev, film.term(themes[k - 1]))
            edge = ease(local / 0.45) * (W + 400) - 200
            mask = Image.new("L", img.size, 0)
            ImageDraw.Draw(mask).polygon([(edge + 200, 0), (W, 0), (W, H), (edge - 200, H)], fill=255)
            img.paste(prev, (0, 0), mask)
        pal = film.palette(current)
        caption(img, "Wears your Omarchy theme, and switches with it", pal, t if k == 0 else 1)
        f = font(30)
        ImageDraw.Draw(img).text((W / 2, 70), current, font=f, fill=rgb(pal["accent"]), anchor="mm")

    film.shot(hold * len(themes), theming)

    # 7. Quick entry over the screen, as the Omarchy overlay draws it.
    def quick(img, t):
        img.alpha_composite(bg)
        d = ImageDraw.Draw(img)
        # The Omarchy bar with Today on it.
        d.rectangle([0, 0, W, 52], fill=rgb(main["background"]))
        for k in range(5):
            shade = main["accent"] if k == 0 else main["dark_foreground"]
            d.text((40 + k * 40, 26), str(k + 1), font=font(26), fill=rgb(shade), anchor="lm")
        d.text((W - 230, 26), "\uf005 4", font=font(28), fill=rgb(main["foreground"]), anchor="lm")
        d.text((W - 110, 26), "09:30", font=font(28), fill=rgb(main["foreground"]), anchor="lm")
        if t < 0.9:
            keycap(img, "Super + Alt + T", main, t, y=H / 2 - 32)
            caption(img, "Quick entry from anywhere", main, t)
            return
        local = t - 0.9
        k = min(len(cards) - 1, int(local / 0.11))
        card = cards[k]
        scrim = Image.new("RGBA", img.size, rgb(main["background"], round(128 * ease(local / 0.2))))
        img.alpha_composite(scrim)
        draw_card(img, card, main, ease_out(local / 0.25))
        caption(img, "Quick entry from anywhere, over the screen", main, 1)

    film.shot(0.9 + 0.11 * len(cards) + 1.6, quick)

    # 8. Sync: two screens and a folder between them.
    def syncing(img, t):
        img.alpha_composite(bg)
        draw_sync(img, main, t)
        caption(img, "Sync through a folder you already sync: encrypted, no account", main, t - 0.2, y=H - 190)
        if t > 2.2:
            caption(img, "and an Android app, made for GrapheneOS", main, t - 2.2, y=H - 110, size=34)

    film.shot(4.6, syncing)

    # 9. The end.
    def outro(img, t):
        img.alpha_composite(bg)
        d = ImageDraw.Draw(img)
        a = ease(t / 0.5)
        d.text((W / 2, H / 2 - 50), "omatodo", font=font(130, True), fill=rgb(main["bright_foreground"], round(255 * a)), anchor="mm")
        caption(img, "Keyboard only. Local. Yours.", main, t - 0.4, y=H / 2 + 60, size=42)

    film.shot(3.0, outro)


def draw_card(img, card, pal, appear):
    """The quick-entry card as `QuickEntry.qml` draws it: Omarchy's menu colors, the typed line in the
    pieces' colors, the lines under it, the keys dimmed."""
    f = font(26)
    fb = font(26, True)
    lh = 40
    width = 1180
    height = 64 + lh * (2 + len(card["lines"])) + 20
    x0, y0 = (W - width) / 2, (H - height) / 2 - 40 + (1 - appear) * 24
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    alpha = round(255 * appear)
    d.rounded_rectangle([x0, y0, x0 + width, y0 + height], radius=12, fill=rgb(pal["background"], alpha), outline=rgb(pal["foreground"], alpha), width=2)
    x, y = x0 + 32, y0 + 28
    d.text((x, y), card["title"], font=fb, fill=rgb(pal["accent"], alpha))
    y += lh + 6
    d.text((x, y), "› ", font=f, fill=rgb(pal["accent"], alpha))
    px = x + f.getlength("› ")
    for piece in card["pieces"]:
        color = rgb(piece["color"], alpha) if piece["color"] else rgb(pal["foreground"], alpha)
        face = fb if piece["bold"] else f
        d.text((px, y), piece["text"], font=face, fill=color)
        px += face.getlength(piece["text"])
    d.rectangle([px + 2, y + 3, px + 5, y + 33], fill=rgb(pal["foreground"], alpha))
    y += lh
    for line in card["lines"]:
        lx = x + f.getlength("› ")
        for piece in line:
            color = rgb(piece["color"], alpha) if piece["color"] else rgb(pal["foreground"], alpha)
            face = fb if piece["bold"] else f
            d.text((lx, y), piece["text"], font=face, fill=color)
            lx += face.getlength(piece["text"])
        y += lh
    d.text((x + f.getlength("› "), y), card["keys"], font=f, fill=rgb(pal["foreground"], round(alpha * 0.58)))
    img.alpha_composite(layer)


def draw_sync(img, pal, t):
    d = ImageDraw.Draw(img)
    fg, acc = rgb(pal["foreground"]), rgb(pal["accent"])
    panel = rgb(pal["background"])
    # A computer on the left: a small omatodo Today.
    lx, ly, lw, lh = 150, 250, 560, 380
    d.rounded_rectangle([lx, ly, lx + lw, ly + lh], radius=14, fill=panel, outline=acc, width=3)
    rows = ["09:30  Standup", "18:00  Gym", "Review the new homepage", "Water the plants"]
    for k, row in enumerate(rows):
        d.text((lx + 40, ly + 60 + k * 62), "\uf096  " + row, font=font(28), fill=fg)
    # A phone on the right.
    px, py, pw, ph = 1440, 200, 300, 560
    d.rounded_rectangle([px, py, px + pw, py + ph], radius=36, fill=panel, outline=acc, width=3)
    for k, row in enumerate(["Standup", "Gym", "Review the…", "Water the…"]):
        d.text((px + 34, py + 80 + k * 70), "\uf096 " + row, font=font(26), fill=fg)
    # The folder between them, locked.
    fx, fy = W / 2, 440
    d.rounded_rectangle([fx - 90, fy - 50, fx + 90, fy + 70], radius=10, fill=rgb(pal["lighter_background"]), outline=fg, width=3)
    d.rectangle([fx - 90, fy - 70, fx - 20, fy - 50], fill=rgb(pal["lighter_background"]), outline=fg, width=3)
    # A padlock on the folder.
    d.arc([fx - 22, fy - 30, fx + 22, fy + 14], 180, 360, fill=acc, width=6)
    d.rounded_rectangle([fx - 32, fy - 8, fx + 32, fy + 42], radius=6, fill=acc)
    d.text((fx, fy + 120), "your sync folder", font=font(26), fill=fg, anchor="mm")
    # Changes travelling both ways.
    for k in range(5):
        p = (t * 0.6 + k / 5) % 1
        x1 = lx + lw + 20 + (fx - 110 - lx - lw - 20) * p
        d.ellipse([x1 - 7, fy - 7, x1 + 7, fy + 7], fill=acc)
        x2 = fx + 110 + (px - 20 - fx - 110) * ((1 - p))
        d.ellipse([x2 - 7, fy + 25, x2 + 7, fy + 39], fill=rgb(pal["green"]))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("frames")
    ap.add_argument("out")
    ap.add_argument("--fps", type=int, default=30)
    ap.add_argument("--width", type=int, default=1920)
    args = ap.parse_args()
    frames = [json.loads(line) for line in open(args.frames)]
    film = Film(frames, args.fps)
    build(film)
    out_w = args.width - args.width % 2
    out_h = round(out_w * H / W) // 2 * 2
    ext = os.path.splitext(args.out)[1]
    if ext == ".gif":
        cmd = ["ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{out_w}x{out_h}", "-r", str(args.fps), "-i", "-",
               "-vf", "split[a][b];[a]palettegen=max_colors=128:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle", args.out]
    else:
        cmd = ["ffmpeg", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{out_w}x{out_h}", "-r", str(args.fps), "-i", "-",
               "-c:v", "libx264", "-preset", "slow", "-crf", "20", "-pix_fmt", "yuv420p", "-movflags", "+faststart", args.out]
    enc = subprocess.Popen(cmd, stdin=subprocess.PIPE)
    n = 0
    for duration, draw in film.shots:
        count = round(duration * args.fps)
        for k in range(count):
            img = Image.new("RGBA", (W, H), (0, 0, 0, 255))
            draw(img, k / args.fps)
            frame = img.convert("RGB")
            if (out_w, out_h) != (W, H):
                frame = frame.resize((out_w, out_h), Image.Resampling.LANCZOS)
            enc.stdin.write(frame.tobytes())
            n += 1
        print(f"  {n} frames", file=sys.stderr, flush=True)
    enc.stdin.close()
    sys.exit(enc.wait())


if __name__ == "__main__":
    main()
