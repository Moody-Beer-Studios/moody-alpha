#!/usr/bin/env python3
"""Measures how Reaper's gradual tempo changes run, and checks Moody's law for them.

A click-source item is rendered across a tempo ramp (from the command line: no window is
used and nothing plays) and the times of the clicks are read from the render. They are
compared with a tempo that changes evenly per second, T = T0 + a*t, which is what
`TempoPoint::per_second` is in moody-model.

    tools/reaper_tempo.py [path to the REAPER binary]

What it found (Reaper 7.85): the tempo between two points of the tempo envelope is a
straight line against time, not against beats. A `PT seconds bpm shape` line with shape 0
ramps to the next point, with shape 1 it holds.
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
# (seconds, bpm, ramps to the next), and how long to render.
CASES = [
    ([(0, 60, True), (8, 180, False)], 14),
    ([(0, 60, False), (4, 120, True), (10, 60, False)], 16),
    ([(0, 140, True), (5, 70, True), (9, 200, False)], 12),
]


def beat_times(points, secs):
    """Where the beats fall, the tempo being a straight line against time on a ramp."""
    out, beats, n = [], 0.0, 0
    for i, (t0, bpm, ramp) in enumerate(points):
        t1, end = (
            (points[i + 1][0], points[i + 1][1]) if i + 1 < len(points) else (secs, bpm)
        )
        a = (end - bpm) / (t1 - t0) if ramp else 0.0
        span = (bpm * (t1 - t0) + a * (t1 - t0) ** 2 / 2) / 60
        while n < beats + span - 1e-9:
            b = n - beats
            s = 120 * b / (bpm + math.sqrt(bpm * bpm + 120 * a * b)) if b > 0 else 0.0
            out.append(t0 + s)
            n += 1
        beats += span
    return out


def render(folder, points, secs):
    lines = "\n".join(f"    PT {t} {bpm} {0 if ramp else 1}" for t, bpm, ramp in points)
    with open(f"{folder}/tempo.rpp", "w") as f:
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
  TEMPO {points[0][1]} 4 4
  <TEMPOENVEX
    ACT 1 -1
    VIS 1 0 1
    LANEHEIGHT 0 0
    ARM 0
    DEFSHAPE 1 -1 -1
{lines}
  >
  <TRACK
    NAME click
    NCHAN 2
    <ITEM
      POSITION 0
      LENGTH {secs}
      LOOP 0
      <SOURCE CLICK
        AUTO 1 0
      >
    >
  >
>
"""
        )
    subprocess.run(
        [REAPER, "-nosplash", "-newinst", "-renderproject", f"{folder}/tempo.rpp"],
        capture_output=True,
        check=True,
    )
    with wave.open(f"{folder}/out.wav") as w:
        width, raw = w.getsampwidth(), w.readframes(w.getnframes())
    clicks, quiet = [], RATE
    for i in range(len(raw) // width):
        if abs(
            int.from_bytes(raw[i * width : (i + 1) * width], "little", signed=True)
        ) > 0.01 * 2 ** (8 * width - 1):
            if quiet > RATE // 50:
                clicks.append(i / RATE)
            quiet = 0
        else:
            quiet += 1
    return clicks


def main():
    if not os.path.exists(REAPER):
        sys.exit(f"there is no Reaper at {REAPER}")
    worst = 0.0
    for points, secs in CASES:
        with tempfile.TemporaryDirectory() as folder:
            clicks = render(folder, points, secs)
        want = [t for t in beat_times(points, secs) if t < secs - 0.05]
        if len(clicks) != len(want):
            sys.exit(
                f"{points}: {len(clicks)} clicks rendered, {len(want)} beats expected"
            )
        off = max(abs(a - b) for a, b in zip(clicks, want))
        worst = max(worst, off)
        print(
            f"{points}: {len(clicks)} beats, the furthest {off * 1000:.3f} ms from where a ramp per second puts it"
        )
    # A click is found to the sample or two.
    sys.exit(0 if worst < 0.0005 else "Reaper's ramps no longer run evenly per second")


if __name__ == "__main__":
    main()
