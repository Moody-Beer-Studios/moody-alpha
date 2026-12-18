-- Builds mix.rpp through REAPER's API: track mixer fields, folders, sends and the master, each set to a value of its own.
-- Run: REAPER -nosplash -newinst -new mix.lua (writes mix.rpp beside this script, then quits).
local dir = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local name = "mix"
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

-- Every track that sounds has its own stretch of time, so a render tells them apart.
-- Folder A is soloed and holds every sounding track but the buses and one soloed in place, so
-- the render records what a solo leaves audible (its children, the buses a child sends to).
local fa = track(0, "Folder A (soloed)")
reaper.SetMediaTrackInfo_Value(fa, "I_FOLDERDEPTH", 1)
reaper.SetMediaTrackInfo_Value(fa, "I_SOLO", 1)

local vol = track(1, "Vol -6 pan 0.4")
reaper.SetMediaTrackInfo_Value(vol, "D_VOL", db(-6))
reaper.SetMediaTrackInfo_Value(vol, "D_PAN", 0.4)
item(vol, 0, 1, stereo, "vol")

local mute = track(2, "Muted")
reaper.SetMediaTrackInfo_Value(mute, "B_MUTE", 1)
item(mute, 1.5, 1, stereo, "muted")

local phase = track(3, "Phase inverted")
reaper.SetMediaTrackInfo_Value(phase, "B_PHASE", 1)
item(phase, 3, 1, mono, "phase")

local armed = track(4, "Armed, input 3/4")
reaper.SetMediaTrackInfo_Value(armed, "I_RECARM", 1)
reaper.SetMediaTrackInfo_Value(armed, "I_RECINPUT", 1024 + 2) -- stereo (1024), from input 3 (index 2)

local src = track(5, "Sends, -1 dB")
item(src, 4.5, 1, mono, "sends")
reaper.SetMediaTrackInfo_Value(src, "D_VOL", db(-1))

local nomaster = track(6, "No master send")
reaper.SetMediaTrackInfo_Value(nomaster, "B_MAINSEND", 0)
item(nomaster, 6, 1, stereo, "no master")

local quad = track(7, "Four channels")
reaper.SetMediaTrackInfo_Value(quad, "I_NCHAN", 4)
item(quad, 7.5, 1, stereo, "quad")

local fb = track(8, "Folder B")
reaper.SetMediaTrackInfo_Value(fb, "I_FOLDERDEPTH", 1)
local inner = track(9, "Inner, closes both")
reaper.SetMediaTrackInfo_Value(inner, "I_FOLDERDEPTH", -2)
item(inner, 9, 1, mono, "inner")

local post = track(10, "Bus post-fader -3 dB")
local prefx = track(11, "Bus pre-fx -9 dB")
local prefader = track(12, "Bus pre-fader post-fx -12 dB, pan -0.7")
-- A solo silences tracks that only receive from a soloed one, so the buses defeat solo to be heard.
for _, bus in ipairs({ post, prefx, prefader }) do reaper.SetMediaTrackInfo_Value(bus, "B_SOLO_DEFEAT", 1) end
local s = reaper.CreateTrackSend(src, post)
reaper.SetTrackSendInfo_Value(src, 0, s, "D_VOL", db(-3))
reaper.SetTrackSendInfo_Value(src, 0, s, "I_SENDMODE", 0)
s = reaper.CreateTrackSend(src, prefx)
reaper.SetTrackSendInfo_Value(src, 0, s, "D_VOL", db(-9))
reaper.SetTrackSendInfo_Value(src, 0, s, "I_SENDMODE", 1)
s = reaper.CreateTrackSend(src, prefader)
reaper.SetTrackSendInfo_Value(src, 0, s, "D_VOL", db(-12))
reaper.SetTrackSendInfo_Value(src, 0, s, "D_PAN", -0.7)
reaper.SetTrackSendInfo_Value(src, 0, s, "I_SENDMODE", 3)

local solo2 = track(13, "Soloed in place")
reaper.SetMediaTrackInfo_Value(solo2, "I_SOLO", 2)
item(solo2, 10.5, 1, stereo, "solo")

reaper.SetMediaTrackInfo_Value(reaper.GetMasterTrack(0), "D_VOL", db(-2))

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
