-- Builds song.rpp through REAPER's API: what a band's real song held that the other projects
-- did not. Stretch markers and play rates, a track with no name, an effect on a take, a
-- frozen folder (whose tracks REAPER no longer sends to it) and a frozen track.
-- Run: REAPER -nosplash -newinst -new song.lua (writes song.rpp beside this script, then quits).
local dir = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local name = "song"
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

-- The pitch follows the speed throughout, so that REAPER resamples as Moody does and the
-- renders can cancel.
local st = track(0, "Stretched")
-- A: stretch markers at rate 1, 0.3 s into the take playing 0.4 s of the file, 0.6 s 0.62.
local a, ta = item(st, 1.0, 0.8, mono, "A markers")
reaper.SetMediaItemTakeInfo_Value(ta, "B_PPITCH", 0)
reaper.SetTakeStretchMarker(ta, -1, 0.3, 0.4)
reaper.SetTakeStretchMarker(ta, -1, 0.6, 0.62)
-- B: the same at rate 1.25, which tells whether a marker's place is in the take's time.
local b, tb = item(st, 2.5, 0.6, mono, "B markers rate 1.25")
reaper.SetMediaItemTakeInfo_Value(tb, "B_PPITCH", 0)
reaper.SetMediaItemTakeInfo_Value(tb, "D_PLAYRATE", 1.25)
reaper.SetTakeStretchMarker(tb, -1, 0.2, 0.3)
reaper.SetTakeStretchMarker(tb, -1, 0.5, 0.55)
-- C: rate 0.8, no markers, from 0.1 s into the file.
local c, tc = item(st, 4.0, 0.6, mono, "C rate 0.8")
reaper.SetMediaItemTakeInfo_Value(tc, "B_PPITCH", 0)
reaper.SetMediaItemTakeInfo_Value(tc, "D_PLAYRATE", 0.8)
reaper.SetMediaItemTakeInfo_Value(tc, "D_STARTOFFS", 0.1)

-- A track with no name, with an effect on its item's take.
local un = track(1, "")
local _, tu = item(un, 5.0, 0.5, stereo, "Take fx")
reaper.TakeFX_AddByName(tu, "ReaEQ", -1)

-- A folder with a track in it, frozen (action 41223, to stereo).
local folder = track(2, "Frozen folder")
local inside = track(3, "Inside")
reaper.SetMediaTrackInfo_Value(folder, "I_FOLDERDEPTH", 1)
reaper.SetMediaTrackInfo_Value(inside, "I_FOLDERDEPTH", -1)
item(inside, 6.0, 0.5, mono, "Inside")
reaper.SetOnlyTrackSelected(folder)
reaper.Main_OnCommand(41223, 0)
-- REAPER renders it to its default media folder: moved beside the other media.
local frozen = reaper.GetActiveTake(reaper.GetTrackMediaItem(folder, 0))
local made = reaper.GetMediaSourceFileName(reaper.GetMediaItemTake_Source(frozen))
local kept = dir .. "/Audio/frozen-folder.wav"
os.remove(kept)
os.rename(made, kept)
reaper.SetMediaItemTake_Source(frozen, reaper.PCM_Source_CreateFromFile("Audio/frozen-folder.wav"))

-- A track with an item and an effect, frozen: its render starts with the item, not the song.
local ft = track(4, "Frozen track")
item(ft, 7.0, 0.5, stereo, "Kept")
reaper.TrackFX_AddByName(ft, "ReaEQ", false, -1)
reaper.SetOnlyTrackSelected(ft)
reaper.Main_OnCommand(41223, 0)
frozen = reaper.GetActiveTake(reaper.GetTrackMediaItem(ft, 0))
made = reaper.GetMediaSourceFileName(reaper.GetMediaItemTake_Source(frozen))
kept = dir .. "/Audio/frozen-track.wav"
os.remove(kept)
os.rename(made, kept)
reaper.SetMediaItemTake_Source(frozen, reaper.PCM_Source_CreateFromFile("Audio/frozen-track.wav"))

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
