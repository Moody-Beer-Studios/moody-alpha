#!/usr/bin/env python3
"""Measures Reaper's fade curves and checks Moody's formulas for them.

Reaper does not publish its fade curves, so this renders them: a project of items on a
steady signal, one for every shape and a spread of curvatures, rendered by Reaper from
the command line (no window is used and nothing plays). The formulas below, which are
those of `FadeShape::reaper` in moody-model, are then compared with the render.

    tools/reaper_fades.py [path to the REAPER binary]

What it found (Reaper 7.85), about an item's `FADEIN a len b c d e f` line: the first
number is the shape and the sixth the curvature, -1 to 1; the others do not change the
render. A fade-out is the fade-in mirrored in time with the curvature negated. Shapes 3
and 4 are shape 0: the menu's "steep" starts are shape 0 with a curvature of -1 and 1.
"""

import math
import os
import subprocess
import sys
import tempfile
import wave

REAPER = (
    sys.argv[1]
    if len(sys.argv) > 1
    else "/Applications/REAPER.app/Contents/MacOS/REAPER"
)
RATE = 48000
SHAPES = range(8)
CURVES = [-1, -0.75, -0.5, -0.25, 0, 0.25, 0.5, 0.75, 1]
# Every item: a second of fade-in, half a second held, a second of fade-out, then a gap.
SPACING, HELD, OUT = 3.0, 1.25, 1.5


def lerp(a, b, t):
    return a + (b - a) * t


def slid(x, k):
    """Time along a quadratic Bezier from (0,0) to (1,1) by way of (.5+k, .5-k)."""
    if abs(k) < 1e-12:
        return x
    b = 1 + 2 * k
    s = (b - math.sqrt(b * b - 8 * k * x)) / (4 * k)
    return s - 2 * k * s * (1 - s)


def equal(x):
    pi = math.pi
    return pi / 2 * x + (4 - 1.25 * pi) * x**2 - (4 - pi) * x**3 + (1 - pi / 4) * x**4


def fade_in(shape, c, x):
    quartic = x**4
    if shape in (0, 3, 4):
        return lerp(x, quartic if c > 0 else 1 - (1 - x) ** 4, abs(c))
    if shape == 1:
        return lerp(
            1 - (1 - x) ** 2, quartic if c > 0 else math.sqrt(1 - (1 - x) ** 8), abs(c)
        )
    if shape == 2:
        return lerp(x, x * x if c > 0 else 1 - (1 - x) ** 2, abs(c))
    if shape == 5:
        u = slid(x, 0.25 * c)
        return u * u * (3 - 2 * u)
    if shape == 6:
        u = slid(x, 0.3125 * c)
        return 0.5 * (2 * u) ** 4 if u < 0.5 else 1 - 0.5 * (2 * (1 - u)) ** 4
    if c >= 0:
        return lerp(equal(x), quartic, c)
    return math.sqrt(max(0.0, 1 - lerp(equal(1 - x), (1 - x) ** 4, -c) ** 2))


def fade_out(shape, c, x):
    return fade_in(shape, -c, 1 - x)


def project(folder):
    with wave.open(f"{folder}/dc.wav", "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(3)
        w.setframerate(RATE)
        w.writeframes(
            int(0.5 * (2**23 - 1)).to_bytes(3, "little", signed=True) * (RATE * 3)
        )
    items = []
    for n, (shape, c) in enumerate((s, c) for s in SHAPES for c in CURVES):
        items.append(
            f"""    <ITEM
      POSITION {SPACING * n}
      LENGTH 2.5
      LOOP 0
      FADEIN {shape} 1 0 {shape} 0 {c} {c}
      FADEOUT {shape} 1 0 {shape} 0 {c} {c}
      <SOURCE WAVE
        FILE "{folder}/dc.wav"
      >
    >"""
        )
    with open(f"{folder}/fades.rpp", "w") as f:
        f.write(
            f"""<REAPER_PROJECT 0.1 "7.0" 0
  RENDER_FILE "{folder}/out.wav"
  RENDER_PATTERN ""
  RENDER_FMT 0 1 {RATE}
  RENDER_RANGE 1 0 0 18 1000
  RENDER_RESAMPLE 3 0 1
  RENDER_ADDTOPROJ 0
  RENDER_STEMS 0
  RENDER_DITHER 0
  SAMPLERATE {RATE} 1 0
  <RENDER_CFG
    ZXZhdxgAAQ==
  >
  TEMPO 120 4 4
  <TRACK
    NAME dc
    VOLPAN 1 0 -1 -1 1
    NCHAN 2
{chr(10).join(items)}
  >
>
"""
        )


def main():
    if not os.path.exists(REAPER):
        sys.exit(f"there is no Reaper at {REAPER}")
    with tempfile.TemporaryDirectory() as folder:
        project(folder)
        subprocess.run(
            [REAPER, "-nosplash", "-newinst", "-renderproject", f"{folder}/fades.rpp"],
            capture_output=True,
            check=True,
        )
        with wave.open(f"{folder}/out.wav") as w:
            width, raw = w.getsampwidth(), w.readframes(w.getnframes())

    def at(seconds):
        i = round(seconds * RATE) * width
        return int.from_bytes(raw[i : i + width], "little", signed=True) / 2 ** (
            8 * width - 1
        )

    xs = [i / 200 for i in range(1, 200)]
    worst = 0.0
    print(
        "the largest difference between the formula and the render, by shape and curvature"
    )
    print("     " + " ".join(f"{c:7}" for c in CURVES))
    for shape in SHAPES:
        row = []
        for c in CURVES:
            start = SPACING * (shape * len(CURVES) + CURVES.index(c))
            held = at(start + HELD)
            rise = max(abs(fade_in(shape, c, x) - at(start + x) / held) for x in xs)
            fall = max(
                abs(fade_out(shape, c, x) - at(start + OUT + x) / held) for x in xs
            )
            row.append(max(rise, fall))
        worst = max(worst, *row)
        print(f"{shape:3}  " + " ".join(f"{e:7.1e}" for e in row))
    # One step of a 24-bit sample at half scale is 2.4e-7.
    sys.exit(0 if worst < 1e-6 else "the formulas no longer match this Reaper")


if __name__ == "__main__":
    main()
