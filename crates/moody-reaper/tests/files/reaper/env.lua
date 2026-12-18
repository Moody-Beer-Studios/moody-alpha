-- Builds env.rpp through REAPER's API: volume, pan and mute envelopes, a point of every shape.
-- Run: REAPER -nosplash -newinst -new env.lua (writes env.rpp beside this script, then quits).
local dir = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local name = "env"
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

local function show(tr, cmd, label)
  reaper.SetOnlyTrackSelected(tr)
  reaper.Main_OnCommand(cmd, 0)
  return reaper.GetTrackEnvelopeByName(tr, label)
end
-- Points of every shape: 0 linear, 1 square, 2 slow start/end, 3 fast start, 4 fast end, 5 bezier.
local log = io.open((os.getenv("TMPDIR") or "/tmp/") .. name .. ".log", "w") -- what REAPER made of it, for checking
-- The scaling is the envelope's VOLTYPE line (1 = fader); no API call sets it, so it is set in
-- the envelope's chunk. New volume envelopes take theirs from a preference.
local function scaling(env, fader)
  local _, chunk = reaper.GetEnvelopeStateChunk(env, "", false)
  chunk = chunk:gsub("\nVOLTYPE %d+", "")
  if fader then chunk = chunk:gsub("\nACT", "\nVOLTYPE 1\nACT", 1) end
  reaper.SetEnvelopeStateChunk(env, chunk, false)
end
local function points(env, values, tension)
  local mode = reaper.GetEnvelopeScalingMode(env)
  log:write("scaling mode ", mode, "\n")
  for i, v in ipairs(values) do
    local shape = (i - 1) % 6
    local scaled = reaper.ScaleToEnvelopeMode(mode, v)
    log:write("  ", v, " -> ", scaled, "\n")
    reaper.InsertEnvelopePoint(env, (i - 1) * 0.5, scaled, shape, shape == 5 and tension or 0, false, true)
  end
  reaper.Envelope_SortPoints(env)
end

local amp = track(0, "Volume in amplitude scaling")
item(amp, 0, 4, stereo, "amp")
local e = show(amp, 40406, "Volume") -- Track: Toggle track volume envelope visible
scaling(e, false)
e = reaper.GetTrackEnvelopeByName(amp, "Volume")
points(e, { 1, 0.5, 0.25, 1.5, 0.125, 0.75, 1 }, 0.6)

local fader = track(1, "Volume in fader scaling")
item(fader, 0, 4, stereo, "fader")
e = show(fader, 40406, "Volume")
scaling(e, true)
e = reaper.GetTrackEnvelopeByName(fader, "Volume")
points(e, { 1, 0.5, 0.25, 1.5, 0.125, 0.75, 1 }, -0.35)

local pm = track(2, "Pan and mute")
item(pm, 0, 4, stereo, "pan mute")
e = show(pm, 40407, "Pan") -- Track: Toggle track pan envelope visible
points(e, { 0, -1, 0.5, -0.25, 1, 0.8, 0 }, 0.9)
e = show(pm, 40867, "Mute") -- Track: Toggle track mute envelope visible
reaper.InsertEnvelopePoint(e, 0, 1, 1, 0, false, true)
reaper.InsertEnvelopePoint(e, 1.25, 0, 1, 0, false, true)
reaper.InsertEnvelopePoint(e, 2.75, 1, 1, 0, false, true)
reaper.Envelope_SortPoints(e)
reaper.SetOnlyTrackSelected(amp)
reaper.SetTrackSelected(amp, false)
log:close()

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
