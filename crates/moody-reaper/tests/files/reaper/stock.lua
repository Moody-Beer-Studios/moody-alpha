-- Builds stock.rpp through REAPER's API: Reaper's own effects with parameters away from their
-- defaults, and stock.txt, what REAPER shows for each parameter set, for the import's tests.
-- Run: REAPER -nosplash -newinst -new stock.lua (writes stock.rpp and stock.txt beside it, then quits).
local dir = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local name = "stock"
reaper.Main_SaveProjectEx(0, dir .. "/" .. name .. ".rpp", 0)
reaper.SetCurrentBPM(0, 100, false)
local shown = io.open(dir .. "/" .. name .. ".txt", "w")

reaper.InsertTrackAtIndex(0, false)
local tr = reaper.GetTrack(0, 0)
reaper.GetSetMediaTrackInfo_String(tr, "P_NAME", "Stock", true)

-- Each effect with parameters set by their normalised value, and what REAPER shows for them.
local function fx(effect, params)
  local i = reaper.TrackFX_AddByName(tr, effect, false, -1)
  for _, p in ipairs(params) do
    reaper.TrackFX_SetParamNormalized(tr, i, p[1], p[2])
  end
  for _, p in ipairs(params) do
    local _, pn = reaper.TrackFX_GetParamName(tr, i, p[1], "")
    local _, v = reaper.TrackFX_GetFormattedParamValue(tr, i, p[1], "")
    shown:write(effect, "\t", pn, "\t", v, "\n")
  end
  return i
end

-- Threshold, ratio, attack, release, detector high-pass, knee, auto make-up.
fx("ReaComp", { { 0, 0.3 }, { 1, 0.05 }, { 2, 0.04 }, { 3, 0.05 }, { 7, 0.01 }, { 14, 0.25 }, { 15, 1 } })
-- Threshold, attack, release, hold, key low-pass and high-pass, noise level, hysteresis.
fx("ReaGate", { { 0, 0.1 }, { 1, 0.01 }, { 2, 0.03 }, { 4, 0.1 }, { 5, 0.5 }, { 6, 0.01 }, { 11, 0.02 }, { 12, 0.35 } })
-- Threshold, ceiling, release.
fx("ReaLimit", { { 0, 0.75 }, { 1, 0.95 }, { 2, 0.25 } })
-- The low shelf's gain, band 2's frequency, gain and bandwidth.
local eq = fx("ReaEQ", { { 1, 0.6 }, { 3, 0.4 }, { 4, 0.35 }, { 5, 0.3 } })
reaper.TrackFX_SetNamedConfigParm(tr, eq, "BANDENABLED3", "0") -- the high shelf, counted from 0
-- Wet, dry, the tap's length in eighth notes, feedback, low-pass, high-pass.
fx("ReaDelay", { { 0, 0.3 }, { 1, 0.4 }, { 4, 3 / 256 }, { 5, 0.3 }, { 6, 0.4 }, { 7, 0.01 } })
-- Wet, dry, room size, dampening, width, delay, low-pass, high-pass.
fx("ReaVerbate", { { 0, 0.4 }, { 1, 0.45 }, { 2, 0.6 }, { 3, 0.3 }, { 4, 0.8 }, { 5, 0.1 }, { 6, 0.5 }, { 7, 0.01 } })
shown:close()
reaper.Main_SaveProjectEx(0, dir .. "/" .. name .. ".rpp", 0)
-- Quit once the script has returned (quitting from inside it leaves REAPER running).
reaper.defer(function() reaper.Main_OnCommand(40004, 0) end)
