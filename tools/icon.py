#!/usr/bin/env python3
"""Draws Moody's icon and writes every file the packages and the window take from it.

    tools/icon.py

A moon made of waveform bars, each cut where the shadow starts: the lit crescent in the
interface's amber, warming to coral at the foot, the shadowed part faint, on the dark
theme's ground. One drawing, in units
of a 1024 canvas, written as SVG and rasterised here so that no SVG renderer is needed:

    packaging/moody.svg             Linux's scalable icon, and the source to look at
    packaging/wordmark.svg          "moody" in the lettering that goes with it
    packaging/logo/*.svg            the moon alone, and with the wordmark, for dark and light grounds
    packaging/icon/moody-<n>.png    16 to 1024 pixels
    packaging/macos/Moody.icns      the app bundle's (iconutil, so macOS only)
    packaging/windows/moody.ico     the installer's and its shortcuts'
    crates/moody-ui/src/icon.png    the window's, 256 pixels

It needs numpy. Run it again after changing the drawing and commit what it writes.
"""

import os
import shutil
import struct
import subprocess
import tempfile
import zlib

import numpy as np

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))

# The body, on Apple's grid for macOS 11 and later: 824 of 1024, 100 in from each side.
BODY = (100.0, 100.0, 924.0, 924.0)
CORNER = 185.0
GROUND_TOP, GROUND_FOOT = "#262a3a", "#121319"
EDGE = "#ffffff"  # a faint rim along the top, so the body holds on a dark Dock

# The moon: a disc of bars, each a chord of it, lit outside a shadow disc to the upper right.
MOON = (512.0, 517.0, 295.0)  # centre x, y, radius
# The shadow disc, in the moon's radii: its centre's offset and its own radius.
SHADOW_AT = (128 / 272, -76 / 272, 248 / 272)
LIT_TOP, LIT_FOOT = "#f7c25a", "#f0876a"  # the accent, then the first track colour
DARK = "#343849"

# Fewer, wider bars where the pixels are few, so that they stay bars and not a grey:
# (up to this many pixels, this many bars). At 16 a solid disc: bars there are mush. From
# 33 up the logo's eleven: fifteen read as too fine a pattern for an icon.
BARS = [(16, 0), (32, 9), (None, 11)]
BAR_FILL = 0.70  # of the pitch
LEAST_BAR = 0.16  # of the radius: the edge bars stay dots, not slivers
# False: each bar runs whole through the shadow's edge, which colours it pixel by pixel.
# True: bars are cut where the shadow starts, each piece rounded, as far apart as the bars.
CUT = True
# "moon": one gradient over the whole disc; "piece": each lit piece fades on its own.
GRADIENT = "moon"


def shadow():
    cx, cy, r = MOON
    dx, dy, sr = SHADOW_AT
    return (cx + dx * r, cy + dy * r, sr * r)


def bars(size, n=None):
    if n is None:
        n = next(count for most, count in BARS if most is None or size <= most)
    if n == 0:
        return []
    cx, cy, r = MOON
    pitch = 2 * r / n
    out = []
    for i in range(n):
        x = cx - r + pitch * (i + 0.5)
        half = max((r * r - (x - cx) ** 2) ** 0.5, r * LEAST_BAR)
        out.append((x, cy - half, cy + half, pitch * BAR_FILL / 2))
    return out


def rgb(hex_colour):
    return np.array([int(hex_colour[i : i + 2], 16) / 255 for i in (1, 3, 5)])


def pieces(size, n=None):
    """The bars as (x, top, foot, half width, lit): lit is None while bars are not cut."""
    if not CUT:
        return [(x, top, foot, w, None) for x, top, foot, w in bars(size, n)]
    sx, sy, sr = shadow()
    out = []
    for x, top, foot, w in bars(size, n):
        # Cut at the shadow's edge, then pieces too short to be a dot joined to the piece
        # beside them: left out, they would leave a hole in the moon's outline.
        h = max(sr * sr - (x - sx) ** 2, 0) ** 0.5
        edges = [top] + [min(max(e, top), foot) for e in (sy - h, sy + h)] + [foot]
        spans = join(
            [
                [a, b, lit]
                for a, b, lit in zip(edges, edges[1:], (True, False, True))
                if b > a
            ]
        )
        while len(spans) > 1 and min(b - a for a, b, _ in spans) < 2 * w + gap(w):
            i = min(range(len(spans)), key=lambda k: spans[k][1] - spans[k][0])
            j = (
                i - 1
                if i == len(spans) - 1
                or (
                    i > 0
                    and spans[i - 1][1] - spans[i - 1][0]
                    > spans[i + 1][1] - spans[i + 1][0]
                )
                else i + 1
            )
            a, b = min(spans[i][0], spans[j][0]), max(spans[i][1], spans[j][1])
            spans[min(i, j)] = [a, b, spans[j][2]]
            del spans[max(i, j)]
            spans = join(spans)
        # Each cut opens by the gap between bars, half from each side, so every gap is one width.
        for k, (a, b, lit) in enumerate(spans):
            a += gap(w) / 2 if k > 0 else 0
            b -= gap(w) / 2 if k < len(spans) - 1 else 0
            out.append((x, a, b, w, lit))
    return out


def join(spans):
    """Two neighbouring pieces of one colour are one piece."""
    out = []
    for a, b, lit in spans:
        if out and out[-1][2] == lit:
            out[-1][1] = b
        else:
            out.append([a, b, lit])
    return out


def gap(w):
    """The clear space between two bars, for bars of half width w."""
    return 2 * w * (1 / BAR_FILL - 1)


# --- the SVG -------------------------------------------------------------------------------


def svg():
    x0, y0, x1, y1 = BODY
    cx, cy, r = MOON
    sx, sy, sr = shadow()

    def rect(x, top, foot, w, fill=""):
        return f'<rect x="{x - w:.1f}" y="{top:.1f}" width="{2 * w:.1f}" height="{foot - top:.1f}" rx="{w:.1f}"{fill}/>'

    bar_rects = "\n".join(
        "    " + rect(x, top, foot, w) for x, top, foot, w in bars(1024)
    )
    lit_fill = ' fill="url(#piece)"' if GRADIENT == "piece" else ' fill="url(#lit)"'
    cut_rects = "\n".join(
        "  " + rect(x, top, foot, w, lit_fill if lit else f' fill="{DARK}"')
        for x, top, foot, w, lit in pieces(1024)
    )
    if not CUT:
        moon = f"""  <use href="#bars" width="1024" height="1024" fill="{DARK}" clip-path="url(#shade)"/>
  <use href="#bars" width="1024" height="1024" fill="url(#lit)" mask="url(#unlit)"/>"""
    else:
        moon = cut_rects
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">
  <!-- Written by tools/icon.py: change the drawing there, not here. -->
  <defs>
    <linearGradient id="ground" x1="0" y1="{y0}" x2="0" y2="{y1}" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="{GROUND_TOP}"/><stop offset="1" stop-color="{GROUND_FOOT}"/>
    </linearGradient>
    <linearGradient id="lit" x1="0" y1="{cy - r}" x2="0" y2="{cy + r}" gradientUnits="userSpaceOnUse">
      <stop offset="0.15" stop-color="{LIT_TOP}"/><stop offset="1" stop-color="{LIT_FOOT}"/>
    </linearGradient>
    <linearGradient id="piece" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="{LIT_TOP}"/><stop offset="1" stop-color="{LIT_FOOT}"/>
    </linearGradient>
    <linearGradient id="rim" x1="0" y1="{y0}" x2="0" y2="{y0 + 120}" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="{EDGE}" stop-opacity="0.14"/><stop offset="1" stop-color="{EDGE}" stop-opacity="0"/>
    </linearGradient>
    <filter id="shadow" x="-10%" y="-10%" width="120%" height="125%">
      <feDropShadow dx="0" dy="10" stdDeviation="12" flood-color="#000" flood-opacity="0.35"/>
    </filter>
    <mask id="unlit"><rect width="1024" height="1024" fill="#fff"/><circle cx="{sx}" cy="{sy}" r="{sr}" fill="#000"/></mask>
    <clipPath id="shade"><circle cx="{sx}" cy="{sy}" r="{sr}"/></clipPath>
    <symbol id="bars" viewBox="0 0 1024 1024">
{bar_rects}
    </symbol>
  </defs>
  <rect x="{x0}" y="{y0}" width="{x1 - x0}" height="{y1 - y0}" rx="{CORNER}" fill="url(#ground)" filter="url(#shadow)"/>
  <rect x="{x0 + 2}" y="{y0 + 2}" width="{x1 - x0 - 4}" height="{y1 - y0 - 4}" rx="{CORNER - 2}" fill="none"
        stroke="url(#rim)" stroke-width="4"/>
{moon}
</svg>
"""


# --- the wordmark --------------------------------------------------------------------------
# "moody" drawn, not typeset: one stroke weight, round ends like the icon's bars, circles for
# bowls. Units are the x-height's hundredths, measured between stroke centres.

WORD_STROKE = 26
XH, ASCENDER, DESCENDER = 100, 72, 66
SPACE = {
    ("stem", "round"): 26,
    ("round", "round"): 20,
    ("round", "stem"): 26,
    ("stem", "stem"): 34,
}


def wordmark_path():
    def m(x):
        r = 31
        return (
            f"M{x} {XH}V{r}A{r} {r} 0 0 1 {x + 2 * r} {r}V{XH}M{x + 2 * r} {r}A{r} {r} 0 0 1 {x + 4 * r} {r}V{XH}",
            x + 4 * r,
        )

    def o(x):
        return f"M{x} {XH / 2:g}a50 50 0 1 0 100 0a50 50 0 1 0 -100 0", x + 100

    def d(x):
        bowl, right = o(x)
        return f"{bowl}M{right} {-ASCENDER}V{XH}", right

    def y(x):
        r, hook = 46, 40
        return (
            f"M{x} 0V{XH - r}A{r} {r} 0 0 0 {x + 2 * r} {XH - r}M{x + 2 * r} 0V{XH + DESCENDER - hook}"
            f"A{hook} {hook} 0 0 1 {x + 2 * r - hook} {XH + DESCENDER}H{x + 18}",
            x + 2 * r,
        )

    # Each letter with the kind of side it shows its neighbours on the left and the right.
    letters = [
        (m, "stem", "stem"),
        (o, "round", "round"),
        (o, "round", "round"),
        (d, "round", "stem"),
        (y, "stem", "stem"),
    ]
    x, parts, before = 0, [], None
    for draw, left, right in letters:
        if before:
            x += SPACE[(before, left)] + WORD_STROKE
        part, x = draw(x)
        parts.append(part)
        before = right
    return "".join(parts), x


def wordmark_svg():
    path, width = wordmark_path()
    pad = WORD_STROKE / 2
    top, height = -ASCENDER - pad, ASCENDER + XH + DESCENDER + 2 * pad
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="{-pad:g} {top:g} {width + 2 * pad:g} {height:g}">
  <!-- Written by tools/icon.py. The stroke takes the colour of the text around it. -->
  <path d="{path}" fill="none" stroke="currentColor" stroke-width="{WORD_STROKE}" stroke-linecap="round" stroke-linejoin="round"/>
</svg>
"""


# --- the logo ------------------------------------------------------------------------------
# The moon without the icon's body, for everything that is not the app itself. Fewer, wider
# bars than the icon's, near the wordmark's stroke, so that the two read as one weight.

LOGO_BARS = 11
# The shadowed pieces' colour on each ground: the icon's own on dark, a light grey on light.
LOGO_SHADE = {"dark": DARK, "light": "#c1c1c0"}
LOGO_INK = {"dark": "#e9eaf1", "light": "#1b1d25"}
LOGO_MOON = 2.8  # the moon's width in a lockup, in x-heights
LOGO_GAP = 0.5  # between the moon and the word, in x-heights


def logo_moon(ground):
    """The moon's shapes, in the icon's 1024 canvas; it needs the "lit" gradient in scope."""
    return "".join(
        f'<rect x="{x - w:.1f}" y="{t:.1f}" width="{2 * w:.1f}" height="{f - t:.1f}" rx="{w:.1f}" '
        f'fill="{"url(#lit)" if lit else LOGO_SHADE[ground]}"/>'
        for x, t, f, w, lit in pieces(1024, LOGO_BARS)
    )


def logo_gradient():
    cy, r = MOON[1], MOON[2]
    return (
        f'<linearGradient id="lit" x1="0" y1="{cy - r:g}" x2="0" y2="{cy + r:g}" gradientUnits="userSpaceOnUse">'
        f'<stop offset="0.15" stop-color="{LIT_TOP}"/><stop offset="1" stop-color="{LIT_FOOT}"/></linearGradient>'
    )


def logo_svg(ground):
    cx, cy, r = MOON
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="{cx - r:g} {cy - r:g} {2 * r:g} {2 * r:g}">
  <!-- Written by tools/icon.py: the moon for {ground} grounds. -->
  <defs>{logo_gradient()}</defs>
  {logo_moon(ground)}
</svg>
"""


def lockup_svg(ground):
    """The moon and the wordmark in a row, in the wordmark's units (x-height 100)."""
    cx, cy, r = MOON
    path, width = wordmark_path()
    pad = WORD_STROKE / 2
    moon = LOGO_MOON * XH
    k = moon / (2 * r)
    # The moon's middle on the middle of the x-height.
    mx, my = -moon - LOGO_GAP * XH - pad, XH / 2 - moon / 2
    left, top = mx, min(my, -ASCENDER - pad)
    bottom = max(my + moon, XH + DESCENDER + pad)
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="{left:g} {top:g} {width + pad - left:g} {bottom - top:g}">
  <!-- Written by tools/icon.py: the moon and the wordmark for {ground} grounds. -->
  <defs>{logo_gradient()}</defs>
  <g transform="translate({mx - (cx - r) * k:.2f} {my - (cy - r) * k:.2f}) scale({k:.5f})">{logo_moon(ground)}</g>
  <path d="{path}" fill="none" stroke="{LOGO_INK[ground]}" stroke-width="{WORD_STROKE}" stroke-linecap="round" stroke-linejoin="round"/>
</svg>
"""


# --- rasterising ---------------------------------------------------------------------------
# Each shape is a signed distance in canvas units; its cover of a pixel is the distance
# measured in pixels, clamped, which anti-aliases every edge by exactly one pixel.


def rounded_box(px, py, box, radius):
    x0, y0, x1, y1 = box
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    hx, hy = (x1 - x0) / 2 - radius, (y1 - y0) / 2 - radius
    qx, qy = np.abs(px - cx) - hx, np.abs(py - cy) - hy
    outside = np.hypot(np.maximum(qx, 0), np.maximum(qy, 0))
    return outside + np.minimum(np.maximum(qx, qy), 0) - radius


def disc(px, py, c):
    return np.hypot(px - c[0], py - c[1]) - c[2]


def render(size):
    scale = size / 1024
    centres = (np.arange(size) + 0.5) / scale
    px, py = np.meshgrid(centres, centres)

    def cover(distance):
        return np.clip(0.5 - distance * scale, 0, 1)

    def over(rgb_, alpha, colour, a):
        a = a[..., None]
        out_a = a + alpha * (1 - a)
        mixed = colour * a + rgb_ * alpha * (1 - a)
        return np.where(out_a > 0, mixed / np.maximum(out_a, 1e-9), 0), out_a

    colour = np.zeros((size, size, 3))
    alpha = np.zeros((size, size, 1))

    # The drop shadow: the body's distance, offset and softened instead of blurred. Below
    # 64 pixels it is only a grey frame.
    body_d = rounded_box(px, py - 10, BODY, CORNER)
    shade = 0.35 * np.clip(1 - (body_d + 4) / 30, 0, 1) ** 2 * (size >= 64)
    colour, alpha = over(colour, alpha, np.zeros(3), shade)

    body = cover(rounded_box(px, py, BODY, CORNER))
    t = np.clip((py - BODY[1]) / (BODY[3] - BODY[1]), 0, 1)[..., None]
    ground = rgb(GROUND_TOP) * (1 - t) + rgb(GROUND_FOOT) * t
    colour, alpha = over(colour, alpha, ground, body)

    # The rim: a band inside the top edge, fading out downwards.
    inner = rounded_box(
        px, py, tuple(v + s for v, s in zip(BODY, (4, 4, -4, -4))), CORNER - 4
    )
    band = cover(rounded_box(px, py, BODY, CORNER)) * (1 - cover(inner))
    fade = 0.14 * np.clip(1 - (py - BODY[1]) / 120, 0, 1)
    colour, alpha = over(colour, alpha, rgb(EDGE), band * fade * (size >= 64))

    cy, r = MOON[1], MOON[2]
    if CUT and bars(size):
        # Cut bars: each piece a capsule of one colour; no two overlap.
        for x, top, foot, w, piece_lit in pieces(size):
            ink = cover(rounded_box(px, py, (x - w, top, x + w, foot), w))
            if not piece_lit:
                paint = rgb(DARK)
            else:
                if GRADIENT == "piece":
                    s = np.clip((py - top) / (foot - top), 0, 1)[..., None]
                else:
                    s = (
                        np.clip((py - (cy - r)) / (2 * r) - 0.15, 0, 1)[..., None]
                        / 0.85
                    )
                paint = rgb(LIT_TOP) * (1 - s) + rgb(LIT_FOOT) * s
            colour, alpha = over(colour, alpha, paint, ink)
        return np.concatenate([colour, alpha], axis=2)

    # The bars, each a capsule; one pixel lies in at most one.
    bar_d = np.full((size, size), np.inf) if bars(size) else disc(px, py, MOON)
    for x, top, foot, w in bars(size):
        bar_d = np.minimum(bar_d, rounded_box(px, py, (x - w, top, x + w, foot), w))
    ink = cover(bar_d)
    lit = 1 - cover(disc(px, py, shadow()))
    s = np.clip((py - (cy - r)) / (2 * r) - 0.15, 0, 1)[..., None] / 0.85
    warm = rgb(LIT_TOP) * (1 - s) + rgb(LIT_FOOT) * s
    paint = warm * lit[..., None] + rgb(DARK) * (1 - lit[..., None])
    colour, alpha = over(colour, alpha, paint, ink)

    return np.concatenate([colour, alpha], axis=2)


def png(image):
    size = image.shape[0]
    straight = np.round(np.clip(image, 0, 1) * 255).astype(np.uint8)
    raw = b"".join(b"\x00" + straight[y].tobytes() for y in range(size))

    def chunk(kind, data):
        return (
            struct.pack(">I", len(data))
            + kind
            + data
            + struct.pack(">I", zlib.crc32(kind + data))
        )

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def ico(pngs):
    """An .ico of PNG images, which Windows Vista and later read at every size."""
    head = struct.pack("<HHH", 0, 1, len(pngs))
    offset = 6 + 16 * len(pngs)
    entries, data = b"", b""
    for size, blob in pngs:
        entries += struct.pack(
            "<BBBBHHII",
            size % 256,
            size % 256,
            0,
            0,
            1,
            32,
            len(blob),
            offset + len(data),
        )
        data += blob
    return head + entries + data


def icns(pngs):
    """An .icns of PNG images, for where there is no iconutil."""
    kinds = [
        (b"icp4", 16), (b"icp5", 32), (b"ic11", 32), (b"ic12", 64), (b"ic07", 128),
        (b"ic13", 256), (b"ic08", 256), (b"ic14", 512), (b"ic09", 512), (b"ic10", 1024),
    ]  # fmt: skip
    body = b"".join(kind + struct.pack(">I", 8 + len(pngs[n])) + pngs[n] for kind, n in kinds)
    return b"icns" + struct.pack(">I", 8 + len(body)) + body


def write(path, data):
    path = os.path.join(ROOT, path)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w" if isinstance(data, str) else "wb") as f:
        f.write(data)
    print(os.path.relpath(path, ROOT))


def main():
    write("packaging/moody.svg", svg())
    write("packaging/wordmark.svg", wordmark_svg())
    for ground in ("dark", "light"):
        write(f"packaging/logo/moon-{ground}.svg", logo_svg(ground))
        write(f"packaging/logo/lockup-{ground}.svg", lockup_svg(ground))
    sizes = [16, 32, 48, 64, 128, 256, 512, 1024]
    pngs = {n: png(render(n)) for n in sizes}
    for n in sizes:
        write(f"packaging/icon/moody-{n}.png", pngs[n])
    write("crates/moody-ui/src/icon.png", pngs[256])
    write(
        "packaging/windows/moody.ico",
        ico([(n, pngs[n]) for n in (16, 32, 48, 64, 128, 256)]),
    )

    if shutil.which("iconutil") is None:
        # Off macOS the PNG-only form, which macOS reads from 10.7 on; iconutil adds ARGB at 16 and 32.
        write("packaging/macos/Moody.icns", icns(pngs))
        return
    with tempfile.TemporaryDirectory() as tmp:
        iconset = os.path.join(tmp, "Moody.iconset")
        os.mkdir(iconset)
        for n in (16, 32, 128, 256, 512):
            for factor, suffix in ((1, ""), (2, "@2x")):
                with open(
                    os.path.join(iconset, f"icon_{n}x{n}{suffix}.png"), "wb"
                ) as f:
                    f.write(pngs[n * factor])
        out = os.path.join(ROOT, "packaging/macos/Moody.icns")
        subprocess.run(["iconutil", "-c", "icns", "-o", out, iconset], check=True)
        print(os.path.relpath(out, ROOT))


if __name__ == "__main__":
    main()
