-- Builds tempo.rpp through REAPER's API: a tempo map (a gradual change, odd metres), markers and regions.
-- Run: REAPER -nosplash -newinst -new tempo.lua (writes tempo.rpp beside this script, then quits).
local dir = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local name = "tempo"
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

-- (proj, index -1 = new, time -1 = by measure, measure (0 = bar 1), beat, bpm, num, denom, gradual)
reaper.SetTempoTimeSigMarker(0, -1, 0, -1, -1, 120, 4, 4, false)
reaper.SetTempoTimeSigMarker(0, -1, -1, 4, 0, 140, 0, 0, true) -- bar 5: 140, gradual into bar 9
reaper.SetTempoTimeSigMarker(0, -1, -1, 8, 0, 90, 7, 8, false) -- bar 9: 90, 7/8
reaper.SetTempoTimeSigMarker(0, -1, -1, 11, 0, 90, 6, 8, false) -- bar 12: 6/8
reaper.UpdateTimeline()

reaper.AddProjectMarker2(0, false, 0, 0, "Intro", 1, 0)
reaper.AddProjectMarker2(0, false, 7.3, 0, "Hit", 2, col(0, 128, 255))
reaper.AddProjectMarker2(0, true, 4, 20, "Verse", 3, 0)
reaper.AddProjectMarker2(0, true, 20, 26, "Chorus", 4, col(200, 50, 150))

-- A note on every beat through bar 14, on ReaSynth, so the render follows the tempo map.
local tr = track(0, "Beats")
reaper.TrackFX_AddByName(tr, "ReaSynth", false, -1)
local endtime = reaper.TimeMap2_beatsToTime(0, 0, 14)
local it = reaper.CreateNewMIDIItemInProj(tr, 0, endtime, false)
local tk = reaper.GetActiveTake(it)
local qn_end = reaper.TimeMap2_timeToQN(0, endtime)
for qn = 0, math.floor(qn_end) - 1 do
  local a = reaper.MIDI_GetPPQPosFromProjQN(tk, qn)
  local b = reaper.MIDI_GetPPQPosFromProjQN(tk, qn + 0.25)
  reaper.MIDI_InsertNote(tk, false, false, a, b, 0, 69, 100, true)
end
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
