#!/usr/bin/env python3
"""Measures what Reaper makes of the tempo map of MIDI files.

Each `.mid` of a folder is inserted at the start of an empty project of its own in Reaper
(`InsertMedia`, a new project tab each), by a ReaScript given on the command line; the
script asks Reaper for its tempo markers and for every bar (`TimeMap_GetMeasureInfo`) and
saves the project beside the output. A Reaper window opens; nothing plays.

    tools/reaper_midi_tempo.py <folder of .mid files> [output folder] [REAPER binary]

Reaper asks about each file with more than a tempo and a signature at its start ("MIDI
File Import", with "Import MIDI tempo map to project tempo map at 1.1.00" ticked): press
OK each time, by hand. No script can: the dialog blocks the ReaScript, and no preference
was found that answers it. Reaper is ended from here when the script is done, so that it
does not ask to save.

Printed per file: the markers (seconds, bar, beat in the bar, bpm, signature, ramp), the
`PT` lines of the saved project's `TEMPOENVEX`, and the bars at which the length or the
signature changes (bar number from 1, start in seconds and in quarter notes, length in
quarter notes, signature).

What it found (Reaper 7.85), which `file_tempo` in `moody-ui/src/midifile.rs` follows:
- A signature always starts a bar, and no bar is cut short: one that stands inside a bar
  of the file goes to the nearest bar line of the bars so far (half a bar goes on to the
  next), and replaces a signature already there. No marker has the "partial measure"
  flag; a 2/8 a beat late became two bars of 2/8.
- The tempo of a signature's marker moves with it. A tempo without a signature stays at
  its time in seconds, as the file's own tempo map has it, which after a moved tempo is
  no longer its beat: the file's events are then off their time until the next moved
  marker brings them back (0.18 s in one of the files measured, 0.27 s in another).
  Moody does not copy this: its tempo changes stay on the file's ticks.
- A tempo without a signature never starts a bar: one restated early in a file (the end
  of the pickup of the program that wrote it) is a marker that changes nothing.
- A file with only a tempo and a signature at its start is not asked about, and its
  tempo is not taken: the project stays at 120.
"""

import os
import subprocess
import sys
import tempfile
import time

LUA = r"""
local out = io.open([[%(out)s/measured.txt]], "w")
local function measure(path, name)
  reaper.Main_OnCommand(40859, 0) -- New project tab: never asks to save
  reaper.SetEditCurPos(0, false, false)
  reaper.InsertMedia(path, 1)
  out:write("FILE " .. name .. "\n")
  local n = reaper.CountTempoTimeSigMarkers(0)
  for i = 0, n - 1 do
    local _, t, bar, beat, bpm, num, den, ramp = reaper.GetTempoTimeSigMarker(0, i)
    out:write(string.format("M %%.6f %%d %%.4f %%.4f %%d/%%d %%s\n", t, bar + 1, beat, bpm, num, den, tostring(ramp)))
  end
  local len = reaper.GetProjectLength(0)
  local bar, last = 0, ""
  while true do
    local t, q0, q1, num, den, bpm = reaper.TimeMap_GetMeasureInfo(0, bar)
    if t > len + 1e-9 then break end
    local shape = string.format("%%.6f %%d/%%d", q1 - q0, num, den)
    if shape ~= last then
      out:write(string.format("B %%d %%.6f %%.6f %%s\n", bar + 1, t, q0, shape))
      last = shape
    end
    bar = bar + 1
  end
  out:write(string.format("END %%d bars %%.6f s\n", bar, len))
  reaper.Main_SaveProjectEx(0, [[%(out)s/]] .. name .. ".rpp", 0)
end
%(calls)s
out:write("DONE\n")
out:close()
"""


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    folder = os.path.abspath(sys.argv[1])
    out = os.path.abspath(sys.argv[2]) if len(sys.argv) > 2 else tempfile.mkdtemp()
    reaper = (
        sys.argv[3]
        if len(sys.argv) > 3
        else "/Applications/REAPER.app/Contents/MacOS/REAPER"
    )
    if not os.path.exists(reaper):
        sys.exit(f"there is no Reaper at {reaper}")
    files = sorted(f for f in os.listdir(folder) if f.lower().endswith(".mid"))
    if not files:
        sys.exit(f"there are no .mid files in {folder}")
    os.makedirs(out, exist_ok=True)
    calls = "\n".join(
        f"measure([[{folder}/{f}]], [[{os.path.splitext(f)[0]}]])" for f in files
    )
    script = f"{out}/measure.lua"
    with open(script, "w") as f:
        f.write(LUA % {"out": out, "calls": calls})
    done = f"{out}/measured.txt"
    if os.path.exists(done):
        os.remove(done)
    # Ended from here, not by the script: quitting would ask to save every tab.
    run = subprocess.Popen(
        [reaper, "-newinst", "-new", "-nosplash", script],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        for _ in range(600):
            time.sleep(1)
            if os.path.exists(done) and "DONE" in open(done).read():
                break
        else:
            sys.exit("Reaper did not finish: is a MIDI File Import dialog waiting?")
    finally:
        run.kill()
    with open(f"{out}/measured.txt") as f:
        for line in f:
            print(line.rstrip())
            if line.startswith("END"):
                name = last[5:].strip()
                with open(f"{out}/{name}.rpp") as rpp:
                    inside = False
                    for row in rpp:
                        inside = inside or "<TEMPOENVEX" in row
                        if inside and row.strip().startswith("PT "):
                            print("  " + row.strip())
                        if inside and row.strip() == ">":
                            break
            if line.startswith("FILE"):
                last = line


if __name__ == "__main__":
    main()
