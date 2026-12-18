-- Builds items.rpp through REAPER's API: item and take fields, each set to a value of its own.
-- Run: REAPER -nosplash -newinst -new items.lua (writes items.rpp beside this script, then quits).
local dir = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local name = "items"
local function col(r, g, b) return reaper.ColorToNative(r, g, b) | 0x1000000 end
-- Saved first so the project has its folder: media is then given and stored relative to it.
reaper.Main_SaveProjectEx(0, dir .. "/" .. name .. ".rpp", 0)
reaper.GetSetProjectInfo(0, "PROJECT_SRATE", 48000, true)
reaper.GetSetProjectInfo(0, "PROJECT_SRATE_USE", 1, true)

local stereo = "Audio/sine440-stereo.wav"
local mono = "Audio/sine660-mono.wav"

reaper.InsertTrackAtIndex(0, false)
local tr = reaper.GetTrack(0, 0)
reaper.GetSetMediaTrackInfo_String(tr, "P_NAME", "Items", true)
reaper.SetMediaTrackInfo_Value(tr, "I_CUSTOMCOLOR", col(255, 0, 0))

local function item(pos, len, file, takename)
  local it = reaper.AddMediaItemToTrack(tr)
  reaper.SetMediaItemInfo_Value(it, "D_POSITION", pos)
  reaper.SetMediaItemInfo_Value(it, "D_LENGTH", len)
  local tk = reaper.AddTakeToMediaItem(it)
  reaper.SetMediaItemTake_Source(tk, reaper.PCM_Source_CreateFromFile(file))
  reaper.GetSetMediaItemTakeInfo_String(tk, "P_NAME", takename, true)
  return it, tk
end

-- A: volumes, pan, fades, start offset, colour.
local a, ta = item(2.0, 0.6, stereo, "A gains fades offset")
reaper.SetMediaItemInfo_Value(a, "D_VOL", 0.5)
reaper.SetMediaItemTakeInfo_Value(ta, "D_VOL", 0.25)
reaper.SetMediaItemTakeInfo_Value(ta, "D_PAN", -0.3)
reaper.SetMediaItemTakeInfo_Value(ta, "D_STARTOFFS", 0.25)
reaper.SetMediaItemInfo_Value(a, "D_FADEINLEN", 0.1)
reaper.SetMediaItemInfo_Value(a, "C_FADEINSHAPE", 2)
reaper.SetMediaItemInfo_Value(a, "D_FADEINDIR", 0.4)
reaper.SetMediaItemInfo_Value(a, "D_FADEOUTLEN", 0.2)
reaper.SetMediaItemInfo_Value(a, "C_FADEOUTSHAPE", 5)
reaper.SetMediaItemInfo_Value(a, "I_CUSTOMCOLOR", col(10, 200, 30))

-- B: muted.
local b = item(3.0, 1.0, stereo, "B muted")
reaper.SetMediaItemInfo_Value(b, "B_MUTE", 1)

-- C: two takes, the second (mono 660 Hz) active.
local c = item(4.5, 1.0, stereo, "C take 1")
local tc2 = reaper.AddTakeToMediaItem(c)
reaper.SetMediaItemTake_Source(tc2, reaper.PCM_Source_CreateFromFile(mono))
reaper.GetSetMediaItemTakeInfo_String(tc2, "P_NAME", "C take 2 active", true)
reaper.SetActiveTake(tc2)

-- D: reversed (action 41051 on the selected item).
local d = item(6.0, 0.75, mono, "D reversed")
reaper.SelectAllMediaItems(0, false)
reaper.SetMediaItemSelected(d, true)
reaper.Main_OnCommand(41051, 0)
reaper.SetMediaItemSelected(d, false)

-- E: playrate 1.5 without preserving pitch.
local e, te = item(7.25, 0.5, stereo, "E rate 1.5")
reaper.SetMediaItemTakeInfo_Value(te, "D_PLAYRATE", 1.5)
reaper.SetMediaItemTakeInfo_Value(te, "B_PPITCH", 0)

-- F: pitch +3 semitones.
local f, tf = item(8.25, 0.8, mono, "F pitch +3")
reaper.SetMediaItemTakeInfo_Value(tf, "D_PITCH", 3)

reaper.UpdateArrange()
reaper.GetSetProjectInfo_String(0, "RENDER_FILE", "", true) -- the project folder
reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", name .. ".render", true)
reaper.GetSetProjectInfo_String(0, "RENDER_FORMAT", "ZXZhdyAAAQ==", true) -- WAV, 32-bit float
reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
reaper.GetSetProjectInfo(0, "RENDER_CHANNELS", 2, true)
reaper.GetSetProjectInfo(0, "RENDER_SETTINGS", 0, true) -- the master mix
reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 1, true) -- the entire project
reaper.GetSetProjectInfo(0, "RENDER_DITHER", 0, true)
reaper.Main_SaveProjectEx(0, dir .. "/" .. name .. ".rpp", 0)
-- Quit once the script has returned (quitting from inside it leaves REAPER running).
reaper.defer(function() reaper.Main_OnCommand(40004, 0) end)
