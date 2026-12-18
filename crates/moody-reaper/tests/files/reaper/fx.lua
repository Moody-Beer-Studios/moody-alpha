-- Builds fx.rpp through REAPER's API: ReaEQ, ReaComp, a JS effect, a VST3 and a CLAP plug-in, one bypassed, an FX envelope.
-- Run: REAPER -nosplash -newinst -new fx.lua (writes fx.rpp beside this script, then quits).
local dir = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local name = "fx"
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
local log = io.open((os.getenv("TMPDIR") or "/tmp/") .. name .. ".log", "w") -- what REAPER made of it, for checking
local tr = track(0, "Effects")
item(tr, 0, 1, stereo, "fx")
local function add(fx)
  local i = reaper.TrackFX_AddByName(tr, fx, false, -1)
  local _, n = reaper.TrackFX_GetFXName(tr, i, "")
  log:write(fx, " -> ", i, " ", n, " params ", reaper.TrackFX_GetNumParams(tr, i), "\n")
  return i
end
local eq = add("ReaEQ")
local comp = add("ReaComp")
local js = add("JS:delay/delay")
local vst3 = add("VST3:Surge XT Effects (Surge Synth Team)")
local clap = add("CLAP:Surge XT Effects (Surge Synth Team)")
-- Parameters away from their defaults (normalised 0 to 1).
reaper.TrackFX_SetParamNormalized(tr, eq, 1, 0.3)
reaper.TrackFX_SetParamNormalized(tr, comp, 0, 0.42)
reaper.TrackFX_SetParam(tr, js, 0, 250)
reaper.TrackFX_SetEnabled(tr, comp, false) -- ReaComp bypassed
for p = 0, 3 do
  local _, pn = reaper.TrackFX_GetParamName(tr, vst3, p, "")
  log:write("vst3 param ", p, " ", pn, "\n")
end
-- An envelope on the VST3's parameter 1.
local env = reaper.GetFXEnvelope(tr, vst3, 1, true)
reaper.InsertEnvelopePoint(env, 0, 0.2, 0, 0, false, true)
reaper.InsertEnvelopePoint(env, 0.5, 0.9, 2, 0, false, true)
reaper.InsertEnvelopePoint(env, 1, 0.35, 0, 0, false, true)
reaper.Envelope_SortPoints(env)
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
