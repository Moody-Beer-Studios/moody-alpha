-- Builds lanes.rpp through REAPER's API: a track in fixed item lanes, three lanes and a comp lane made from parts of two.
-- Run: REAPER -nosplash -newinst -new lanes.lua (writes lanes.rpp beside this script, then quits).
local dir = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local name = "lanes"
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
-- Two items side by side, each with three takes (told apart by their gain); the first plays its
-- second take, the second its third. Exploding the takes to fixed lanes with comp areas from the
-- active takes (action 42636) gives three lanes and a comp lane made of parts of lanes 2 and 3.
local tr = track(0, "Lanes")
local gains = { 1, 0.5, 0.25 }
local items = {}
for n, pos in ipairs({ 0, 1.5 }) do
  local it = reaper.AddMediaItemToTrack(tr)
  reaper.SetMediaItemInfo_Value(it, "D_POSITION", pos)
  reaper.SetMediaItemInfo_Value(it, "D_LENGTH", 1.5)
  for t = 1, 3 do
    local tk = reaper.AddTakeToMediaItem(it)
    reaper.SetMediaItemTake_Source(tk, reaper.PCM_Source_CreateFromFile(t == 2 and mono or stereo))
    reaper.GetSetMediaItemTakeInfo_String(tk, "P_NAME", "item " .. n .. " take " .. t, true)
    reaper.SetMediaItemTakeInfo_Value(tk, "D_VOL", gains[t])
  end
  reaper.SetActiveTake(reaper.GetTake(it, n))
  items[n] = it
end
reaper.SetOnlyTrackSelected(tr)
reaper.SelectAllMediaItems(0, false)
for _, it in ipairs(items) do reaper.SetMediaItemSelected(it, true) end
reaper.Main_OnCommand(42636, 0) -- Take: Explode takes on selected tracks to fixed lanes and add comp areas from active takes
log:write("free mode ", reaper.GetMediaTrackInfo_Value(tr, "I_FREEMODE"), " lanes ",
  reaper.GetMediaTrackInfo_Value(tr, "I_NUMFIXEDLANES"), " items ", reaper.CountTrackMediaItems(tr), "\n")
for i = 0, reaper.CountTrackMediaItems(tr) - 1 do
  local it = reaper.GetTrackMediaItem(tr, i)
  local _, nm = reaper.GetSetMediaItemTakeInfo_String(reaper.GetActiveTake(it), "P_NAME", "", false)
  log:write(nm, " lane ", reaper.GetMediaItemInfo_Value(it, "I_FIXEDLANE"), " pos ",
    reaper.GetMediaItemInfo_Value(it, "D_POSITION"), " len ", reaper.GetMediaItemInfo_Value(it, "D_LENGTH"), "\n")
end
reaper.SelectAllMediaItems(0, false)
reaper.SetTrackSelected(tr, false)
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
