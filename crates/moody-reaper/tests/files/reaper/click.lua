-- Builds click.rpp through REAPER's API: click sources over a tempo map with a gradual change,
-- odd metres and metronome patterns of the time signature markers' own.
-- Run: REAPER -nosplash -newinst -new click.lua (writes click.rpp beside this script, then quits).
-- The patterns, `MULT` and a source's own pattern have no call of the API: they are set in the
-- state chunks, which REAPER reads back and writes again when it saves.
local dir = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local name = "click"
reaper.Main_SaveProjectEx(0, dir .. "/" .. name .. ".rpp", 0)
reaper.GetSetProjectInfo(0, "PROJECT_SRATE", 48000, true)
reaper.GetSetProjectInfo(0, "PROJECT_SRATE_USE", 1, true)

-- (proj, index -1 = new, time -1 = by measure, measure (0 = bar 1), beat, bpm, num, denom, gradual)
reaper.SetTempoTimeSigMarker(0, -1, 0, -1, -1, 120, 4, 4, false)
reaper.SetTempoTimeSigMarker(0, -1, -1, 2, 0, 120, 0, 0, true) -- bar 3: gradual into bar 5
reaper.SetTempoTimeSigMarker(0, -1, -1, 4, 0, 90, 7, 8, false) -- bar 5: 90, 7/8
reaper.SetTempoTimeSigMarker(0, -1, -1, 6, 0, 90, 6, 8, false) -- bar 7: 6/8
reaper.SetTempoTimeSigMarker(0, -1, -1, 8, 0, 100, 4, 4, false) -- bar 9: 100, 4/4
reaper.SetTempoTimeSigMarker(0, -1, -1, 10, 0, 100, 3, 4, false) -- bar 11: 3/4
reaper.UpdateTimeline()

-- The pattern each signature marker gets, in order (nil: the one REAPER wrote, not its own).
-- Characters other than A to D are tried to learn which REAPER takes as a rest.
local patterns = { nil, "ACBABDB", "A.B-CB", "ABCB", "ABx" }
local master = reaper.GetMasterTrack(0)
local env = reaper.GetTrackEnvelopeByName(master, "Tempo map")
local _, chunk = reaper.GetEnvelopeStateChunk(env, "", false)
local k = 0
chunk = chunk:gsub("PT ([^\n]*)", function(rest)
  local t = {}
  for w in rest:gmatch("%S+") do t[#t + 1] = w end
  if #t < 4 or t[4] == "0" then return nil end
  k = k + 1
  local p = patterns[k]
  if not p then return nil end
  return string.format('PT %s %s %s %s 0 9 0 "" 0 0 0 %s', t[1], t[2], t[3], t[4], p)
end)
reaper.SetEnvelopeStateChunk(env, chunk, false)
reaper.UpdateTimeline()

reaper.InsertTrackAtIndex(0, false)
local tr = reaper.GetTrack(0, 0)
reaper.GetSetMediaTrackInfo_String(tr, "P_NAME", "Click", true)
local function bar(n) return reaper.TimeMap2_beatsToTime(0, 0, n) end
local function click(s, e)
  reaper.SetOnlyTrackSelected(tr)
  reaper.GetSet_LoopTimeRange(true, false, s, e, false)
  reaper.Main_OnCommand(40013, 0) -- Insert click source
  return reaper.GetTrackMediaItem(tr, reaper.CountTrackMediaItems(tr) - 1)
end
local function edit(it, from, to)
  local _, c = reaper.GetItemStateChunk(it, "", false)
  c = c:gsub(from, to)
  reaper.SetItemStateChunk(it, c, false)
end

-- 1: from the start into the 7/8, with a pattern of the source's own.
edit(click(0, bar(4) + 0.5), "PATTERNSTR %S+", "PATTERNSTR ABAB")
-- 2: from the middle of a 7/8 bar to the 4/4.
click(bar(5) + 0.4, bar(8))
-- 3: four clicks to the beat.
edit(click(bar(8), bar(10)), "MULT %S+", "MULT 4")
-- 4: the 3/4, moved half a beat after it was made (its offset stays).
local it = click(bar(10), bar(12))
reaper.SetMediaItemInfo_Value(it, "D_POSITION", bar(10) + 0.3)
-- 5: a tempo and a signature of its own.
edit(click(bar(13), bar(15)), "AUTO %S+ %S+", "AUTO 0 0")
local _, c5 = reaper.GetItemStateChunk(reaper.GetTrackMediaItem(tr, 4), "", false)
c5 = c5:gsub("BPM %S+", "BPM 150"):gsub("BPI %S+ %S+", "BPI 3 4")
reaper.SetItemStateChunk(reaper.GetTrackMediaItem(tr, 4), c5, false)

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
reaper.defer(function() reaper.Main_OnCommand(40004, 0) end)
