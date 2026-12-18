#!/usr/bin/env python3
"""The clicks of a Reaper project's click sources, as REAPER renders them and as Moody plays
what `moody import-reaper` made of them, side by side.

    tools/reaper_click.py PROJECT.rpp [path to the REAPER binary]

Writes a copy of the project that holds only the tracks with a `<SOURCE CLICK` (no media, no
effects, no sends, the master plain and nothing muted or soloed), renders it with REAPER from
the command line (nothing plays) and with Moody, finds each click in both and prints them:
when it starts, its pitch and its peak. The summary says how far apart the two are at most;
`target/tmp/click/<name>.txt` keeps the whole list, `<name>.onsets.txt` REAPER's clicks alone.
"""

import math
import os
import re
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from reaper_null import REAPER as DEFAULT_REAPER, ROOT, read  # noqa: E402

REAPER = sys.argv[2] if len(sys.argv) > 2 else DEFAULT_REAPER


def chunks(lines):
    """(start, end) of each top-level chunk of the project, by line, end inclusive."""
    out, depth, start = [], 0, 0
    for i, line in enumerate(lines):
        s = line.strip()
        if s.startswith("<"):
            depth += 1
            if depth == 2:
                start = i
        elif s == ">":
            if depth == 2:
                out.append((start, i))
            depth -= 1
    return out


def strip(text, name):
    lines = text.split("\n")
    keep, drop = [], set()
    for a, b in chunks(lines):
        head = lines[a].strip()
        body = "\n".join(lines[a : b + 1])
        if head.startswith("<TRACK") and "<SOURCE CLICK" not in body:
            drop.update(range(a, b + 1))
        elif head.startswith(("<MASTERFXLIST", "<RENDER_CFG", "<MASTERPLAYSPEEDENV", "<MASTERVOLENV", "<MASTERPANENV")):
            drop.update(range(a, b + 1))
    depth, inner = 0, None
    for i, line in enumerate(lines):
        if i in drop:
            continue
        s = line.strip()
        key = s.split(" ")[0]
        if depth == 1 and key in ("RENDER_FILE", "RENDER_PATTERN", "RENDER_FMT", "RENDER_RANGE", "RENDER_NORMALIZE", "RENDER_TRIM",
                                  "RENDER_STEMS", "RENDER_DITHER", "MASTER_VOLUME", "MASTERMUTESOLO"):
            continue
        # The effects, envelopes and sends of a click track go: only its items stay.
        if depth == 2 and inner is None and s.startswith(("<FXCHAIN", "<VOLENV", "<PANENV", "<MUTEENV", "<VOLENV2", "<PANENV2")):
            inner = depth
        if s.startswith("<"):
            depth += 1
        elif s == ">":
            depth -= 1
            if inner is not None and depth == inner:
                inner = None
                continue
        if inner is not None:
            continue
        if depth == 2 and key in ("MUTESOLO", "AUXRECV", "HWOUT"):
            if key == "MUTESOLO":
                keep.append(re.sub(r"MUTESOLO.*", "MUTESOLO 0 0 0", line))
            continue
        keep.append(line)
        if depth == 1 and s.startswith("<REAPER_PROJECT"):
            ind = "  "
            keep += [f'{ind}RENDER_FILE ""', f'{ind}RENDER_PATTERN "{name}.render"', f"{ind}RENDER_FMT 0 2 48000",
                     f"{ind}RENDER_RANGE 1 0 0 0 1000", f"{ind}RENDER_DITHER 0", f"{ind}<RENDER_CFG", f"{ind}  ZXZhdyAAAQ==",
                     f"{ind}>", f"{ind}MASTER_VOLUME 1 0 -1 -1 1"]
    return "\n".join(keep)


def onsets(path):
    """(seconds, Hz, peak) of each click: a sound after at least 20 ms of near silence."""
    rate, ch = read(path)
    x = [sum(c[i] for c in ch) / len(ch) for i in range(len(ch[0]))]
    thr, gap = 1e-4, int(0.02 * rate)
    out, quiet = [], gap
    for i, v in enumerate(x):
        if abs(v) > thr:
            if quiet >= gap:
                k = i
                while k > 0 and i - k < int(0.003 * rate) and abs(x[k - 1]) > 1e-7:
                    k -= 1
                w = x[k : k + int(0.004 * rate)]
                crossings = sum(1 for a, b in zip(w, w[1:]) if (a < 0) != (b < 0))
                peak = max(abs(v) for v in x[k : k + int(0.015 * rate)])
                out.append((k, crossings / 2 / 0.004, peak))
            quiet = 0
        else:
            quiet += 1
    return rate, out


def db(a):
    return 20 * math.log10(a + 1e-30)


def main():
    rpp = os.path.abspath(sys.argv[1])
    name = os.path.splitext(os.path.basename(rpp))[0]
    work = tempfile.mkdtemp(prefix="reaper-click-")
    copy = os.path.join(work, f"{name}.rpp")
    with open(rpp, encoding="utf-8", errors="surrogateescape") as f:
        text = f.read()
    with open(copy, "w", encoding="utf-8", errors="surrogateescape") as f:
        f.write(strip(text, name))
    subprocess.run([REAPER, "-nosplash", "-newinst", "-renderproject", copy], check=True)
    theirs = os.path.join(work, f"{name}.render.wav")
    moody = os.path.join(ROOT, "target", "debug", "moody")
    subprocess.run(["cargo", "build", "-q", "-p", "moody"], cwd=ROOT, check=True)
    subprocess.run([moody, "import-reaper", copy], check=True)
    project = os.path.join(work, name)
    subprocess.run([moody, "render", project, "--format", "wav", "--bits", "32", "--rate", "48000", "--tail", "0"], check=True)
    ours = os.path.join(project, "Renders", f"{name} - Master - Song.wav")
    rate, a = onsets(theirs)
    _, b = onsets(ours)
    out = os.path.join(ROOT, "target", "tmp", "click")
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, f"{name}.onsets.txt"), "w") as f:
        f.write(f"# REAPER's clicks of {name}.rpp: sample at {rate} Hz, seconds, Hz, peak dB\n")
        for s, hz, p in a:
            f.write(f"{s} {s / rate:.6f} {hz:.0f} {db(p):.1f}\n")
    lines, worst, missing = [], 0, 0
    used = set()
    for s, hz, p in a:
        j = min(range(len(b)), key=lambda j: abs(b[j][0] - s)) if b else None
        if j is None or abs(b[j][0] - s) > rate * 0.01:
            missing += 1
            lines.append(f"{s / rate:10.6f}  {hz:5.0f} Hz {db(p):6.1f} dB   | none in Moody")
            continue
        used.add(j)
        d = b[j][0] - s
        worst = max(worst, abs(d))
        lines.append(f"{s / rate:10.6f}  {hz:5.0f} Hz {db(p):6.1f} dB   | {d:+4d} samples  {b[j][1]:5.0f} Hz {db(b[j][2]):6.1f} dB")
    for j, (s, hz, p) in enumerate(b):
        if j not in used:
            lines.append(f"{s / rate:10.6f}  only in Moody: {hz:5.0f} Hz {db(p):6.1f} dB")
    lines.sort()
    summary = (f"{name}: REAPER {len(a)} clicks, Moody {len(b)}; {missing} of REAPER's not in Moody, "
               f"{len(b) - len(used)} only in Moody; at most {worst} samples apart ({worst / rate * 1000:.3f} ms)")
    with open(os.path.join(out, f"{name}.txt"), "w") as f:
        f.write(summary + "\n" + "\n".join(lines) + "\n")
    print(summary)
    print(f"Lists in {out}; the renders in {work}")


if __name__ == "__main__":
    main()
