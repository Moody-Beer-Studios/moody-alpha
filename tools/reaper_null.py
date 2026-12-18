#!/usr/bin/env python3
"""Null tests of the Reaper importer: REAPER's render of a project against Moody's render
of what `moody import-reaper` made of it, a quarter second at a time.

    tools/reaper_null.py PROJECT.rpp [path to the REAPER binary]

Copies the project's folder to a temporary one, renders it with REAPER from the command
line (no window is used and nothing plays), imports and renders it with Moody, and prints
the level of each stretch and of the difference. A stretch that came across cancels to far
below -100 dB; one that the import's report names does not.

Found on the fixtures (2026-11-29, REAPER 7.86): `items` and `mix` cancel to -157 dB or
lower wherever the report names nothing (takes, reversed items, volumes, pans, mutes,
solos, phase, folders, sends); the item with a take pan, the pitched item and the send with
a pan do not. Since 2026-11-30 the 1.5x item and the track with no master send cancel too
(a play rate is a warp; a track that goes nowhere is muted); `song` is in the fixtures'
README.
"""

import math
import os
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
REAPER = sys.argv[2] if len(sys.argv) > 2 else "/Applications/REAPER.app/Contents/MacOS/REAPER"


def read(path):
    """The channels of a 32-bit float WAV."""
    b = open(path, "rb").read()
    i, fmt, data = 12, None, b""
    while i < len(b):
        cid, n = b[i : i + 4], struct.unpack("<I", b[i + 4 : i + 8])[0]
        d = b[i + 8 : i + 8 + n]
        if cid == b"fmt ":
            tag, ch, rate, _, _, bits = struct.unpack("<HHIIHH", d[:16])
            fmt = (tag, ch, rate, bits)
        if cid == b"data":
            data = d
        i += 8 + n + (n & 1)
    tag, ch, rate, bits = fmt
    assert bits == 32 and tag in (3, 0xFFFE), f"{path}: not 32-bit float"
    s = struct.unpack(f"<{len(data) // 4}f", data)
    return rate, [s[c::ch] for c in range(ch)]


def db(power):
    return 10 * math.log10(power + 1e-30)


def main():
    rpp = os.path.abspath(sys.argv[1])
    name = os.path.splitext(os.path.basename(rpp))[0]
    work = tempfile.mkdtemp(prefix="reaper-null-")
    shutil.copytree(os.path.dirname(rpp), os.path.join(work, "rpp"))
    copy = os.path.join(work, "rpp", os.path.basename(rpp))
    # The fixtures render to `<name>.render.wav` beside themselves.
    subprocess.run([REAPER, "-nosplash", "-newinst", "-renderproject", copy], check=True)
    theirs = os.path.join(work, "rpp", f"{name}.render.wav")
    moody = os.path.join(ROOT, "target", "debug", "moody")
    subprocess.run(["cargo", "build", "-q", "-p", "moody"], cwd=ROOT, check=True)
    subprocess.run([moody, "import-reaper", copy], check=True)
    project = os.path.join(work, "rpp", name)
    subprocess.run([moody, "render", project, "--format", "wav", "--bits", "32", "--rate", "48000", "--tail", "0"], check=True)
    ours = os.path.join(project, "Renders", f"{name} - Master - Song.wav")
    rate, a = read(theirs)
    _, b = read(ours)
    n, step = min(len(a[0]), len(b[0])), rate // 4
    print(f"{'from':>7}  {'REAPER':>8}  {'difference':>10}")
    for s in range(0, n, step):
        e = min(n, s + step)
        ref = sum(a[c][k] ** 2 for c in range(2) for k in range(s, e)) / (2 * (e - s))
        dif = sum((a[c][k] - b[c][k]) ** 2 for c in range(2) for k in range(s, e)) / (2 * (e - s))
        if ref > 1e-12 or dif > 1e-12:
            print(f"{s / rate:6.2f}s  {db(ref):6.1f} dB  {db(dif):8.1f} dB")


if __name__ == "__main__":
    main()
