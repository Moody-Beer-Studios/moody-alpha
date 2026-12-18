-- Builds midi.rpp through REAPER's API: MIDI notes, CC, pitch bend, pressure and a program change, across a tempo change.
-- Run: REAPER -nosplash -newinst -new midi.lua (writes midi.rpp beside this script, then quits).
local dir = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local name = "midi"
local function col(r, g, b) return reaper.ColorToNative(r, g, b) | 0x1000000 end
local function db(x) return 10 ^ (x / 20) end
-- Saved first so the project has its folder: media is then given and stored relative to it.
reaper.Main_SaveProjectEx(0, dir .. "/" .. name .. ".rpp", 0)
reaper.GetSetProjectInfo(0, "PROJECT_SRATE", 48000, true)
reaper.GetSetProjectInfo(0, "PROJECT_SRATE_USE", 1, true)
local stereo = "Audio/sine440-stereo.wav"
local mono = "Audio/sine660-mono.wav"

local function track(i, label)
  reaper.InsertTrackAtIndex(i, false)
  local tr = reaper.GetTrack(0, i)
  reaper.GetSetMediaTrackInfo_String(tr, "P_NAME", label, true)
  return tr
end

local function item(tr, pos, len, file, takename)
  local it = reaper.AddMediaItemToTrack(tr)
  reaper.SetMediaItemInfo_Value(it, "D_POSITION", pos)
  reaper.SetMediaItemInfo_Value(it, "D_LENGTH", len)
  local tk = reaper.AddTakeToMediaItem(it)
  reaper.SetMediaItemTake_Source(tk, reaper.PCM_Source_CreateFromFile(file))
  reaper.GetSetMediaItemTakeInfo_String(tk, "P_NAME", takename, true)
  return it, tk
end

reaper.SetTempoTimeSigMarker(0, -1, 0, -1, -1, 120, 4, 4, false)
reaper.SetTempoTimeSigMarker(0, -1, -1, 2, 0, 90, 3, 4, false) -- bar 3: 90 bpm, 3/4
reaper.UpdateTimeline()

local tr = track(0, "MIDI")
reaper.TrackFX_AddByName(tr, "ReaSynth", false, -1)
-- From quarter note 1 to 15 (item and source in beats).
local it = reaper.CreateNewMIDIItemInProj(tr, 1, 15, true)
local tk = reaper.GetActiveTake(it)
local function ppq(qn) return reaper.MIDI_GetPPQPosFromProjQN(tk, qn) end
-- (sel, muted, start, end, channel 0-15, pitch, velocity, noSort)
reaper.MIDI_InsertNote(tk, false, false, ppq(1), ppq(2), 0, 60, 127, true)
reaper.MIDI_InsertNote(tk, false, false, ppq(2), ppq(2.5), 0, 64, 90, true)
reaper.MIDI_InsertNote(tk, false, false, ppq(2.5), ppq(2.75), 1, 67, 45, true)
reaper.MIDI_InsertNote(tk, true, false, ppq(3), ppq(10), 1, 48, 1, true) -- across the change, selected
reaper.MIDI_InsertNote(tk, false, true, ppq(7.5), ppq(8.125), 0, 72, 64, true) -- muted
reaper.MIDI_InsertNote(tk, false, false, ppq(11), ppq(14.5), 0, 55, 100, true)
-- CC 74 from 0 to 127 as a linear ramp of four points.
for i, v in ipairs({ 0, 40, 90, 127 }) do
  reaper.MIDI_InsertCC(tk, false, false, ppq(1 + (i - 1) * 2), 0xB0, 0, 74, v)
end
for i = 0, 2 do reaper.MIDI_SetCCShape(tk, i, 1, 0, true) end
-- Pitch bend (channel 2): down, up, centre (value = lsb + 128 * msb, 8192 is centre).
reaper.MIDI_InsertCC(tk, false, false, ppq(3), 0xE0, 1, 0, 32)
reaper.MIDI_InsertCC(tk, false, false, ppq(5), 0xE0, 1, 127, 127)
reaper.MIDI_InsertCC(tk, false, false, ppq(9), 0xE0, 1, 0, 64)
reaper.MIDI_InsertCC(tk, false, false, ppq(4), 0xD0, 0, 77, 0) -- channel pressure 77
reaper.MIDI_InsertCC(tk, false, false, ppq(1), 0xC0, 0, 5, 0) -- program change 5
reaper.MIDI_Sort(tk)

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
