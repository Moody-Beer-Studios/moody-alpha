-- Moody: writes every shortcut and mouse modifier this REAPER has, factory ones and your
-- own, to "REAPER keys for Moody.txt" on the Desktop, for Moody's Settings → Keys →
-- From REAPER… to read. It changes nothing in REAPER.
--
-- In REAPER: Actions → Show action list → New action… → Load ReaScript…, pick this file,
-- then Run. (Or drag the file onto REAPER's window.)

local SECTIONS = {
  { 0, "Main" },
  { 100, "Main (alt recording)" },
  { 32060, "MIDI Editor" },
  { 32061, "MIDI Event List Editor" },
  { 32062, "MIDI Inline Editor" },
  { 32063, "Media Explorer" },
}

-- The contexts of Preferences → Mouse modifiers, as reaper-mouse.ini names them. A name
-- this REAPER does not know gives nothing.
local CONTEXTS = {
  "MM_CTX_ARRANGE_MMOUSE", "MM_CTX_ARRANGE_MMOUSE_CLK", "MM_CTX_ARRANGE_RMOUSE",
  "MM_CTX_TRACK", "MM_CTX_TRACK_CLK", "MM_CTX_MCP", "MM_CTX_MCP_CLK",
  "MM_CTX_ITEM", "MM_CTX_ITEM_CLK", "MM_CTX_ITEM_DBLCLK",
  "MM_CTX_ITEMLOWER", "MM_CTX_ITEMLOWER_CLK", "MM_CTX_ITEMLOWER_DBLCLK",
  "MM_CTX_ITEMEDGE", "MM_CTX_ITEMEDGE_DBLCLK",
  "MM_CTX_ITEMFADE", "MM_CTX_ITEMFADE_CLK", "MM_CTX_ITEMFADE_DBLCLK",
  "MM_CTX_CROSSFADE", "MM_CTX_CROSSFADE_CLK", "MM_CTX_CROSSFADE_DBLCLK",
  "MM_CTX_ITEMSTRETCHMARKER", "MM_CTX_ITEMSTRETCHMARKER_CLK", "MM_CTX_ITEMSTRETCHMARKER_DBLCLK",
  "MM_CTX_ITEMSTRETCHMARKERRATE",
  "MM_CTX_ENVSEG", "MM_CTX_ENVSEG_DBLCLK", "MM_CTX_ENVPT", "MM_CTX_ENVPT_DBLCLK",
  "MM_CTX_ENVLANE", "MM_CTX_ENVLANE_DBLCLK", "MM_CTX_ENVCP_DBLCLK",
  "MM_CTX_AUTOMATIONITEM", "MM_CTX_AUTOMATIONITEM_CLK", "MM_CTX_AUTOMATIONITEM_DBLCLK",
  "MM_CTX_AUTOMATIONITEMEDGE",
  "MM_CTX_RULER", "MM_CTX_RULER_CLK", "MM_CTX_RULER_DBLCLK",
  "MM_CTX_MARKERLANES", "MM_CTX_MARKERLANES_DBLCLK",
  "MM_CTX_MARKER_REGIONEDGE", "MM_CTX_REGION", "MM_CTX_REGION_CLK", "MM_CTX_REGION_DBLCLK",
  "MM_CTX_TEMPOMARKER", "MM_CTX_TEMPOMARKER_DBLCLK",
  "MM_CTX_RAZOREDIT_AREA", "MM_CTX_RAZOREDIT_EDGE", "MM_CTX_RAZOREDIT_ENVELOPE",
  "MM_CTX_TRACK_RAZOR",
  "MM_CTX_MIDI_NOTE", "MM_CTX_MIDI_NOTE_CLK", "MM_CTX_MIDI_NOTE_DBLCLK",
  "MM_CTX_MIDI_NOTEEDGE", "MM_CTX_MIDI_NOTEEDGE_DBLCLK",
  "MM_CTX_MIDI_PIANOROLL", "MM_CTX_MIDI_PIANOROLL_CLK", "MM_CTX_MIDI_PIANOROLL_DBLCLK",
  "MM_CTX_MIDI_CCEVT", "MM_CTX_MIDI_CCEVT_DBLCLK", "MM_CTX_MIDI_CCLANE", "MM_CTX_MIDI_CCLANE_CLK",
  "MM_CTX_MIDI_CCLANE_DBLCLK", "MM_CTX_MIDI_CCSEG", "MM_CTX_MIDI_CCSEG_DBLCLK",
  "MM_CTX_MIDI_RULER", "MM_CTX_MIDI_RULER_CLK", "MM_CTX_MIDI_RULER_DBLCLK",
  "MM_CTX_MIDI_MARKERLANES", "MM_CTX_MIDI_ENDPTR", "MM_CTX_MIDI_RMOUSE", "MM_CTX_CURSORHANDLE",
}

local function clean(text)
  return (tostring(text or ""):gsub("[\t\r\n]", " "))
end

local out = {
  "moody-reaper-keys\t1",
  "reaper\t" .. reaper.GetAppVersion(),
}

for _, s in ipairs(SECTIONS) do
  local id, name = s[1], s[2]
  local section = reaper.SectionFromUniqueID(id)
  if section then
    out[#out + 1] = "section\t" .. id .. "\t" .. name
    local i = 0
    while true do
      local cmd, title = reaper.kbd_enumerateActions(section, i)
      if not cmd or cmd <= 0 then break end
      local count = reaper.CountActionShortcuts(section, cmd)
      if count > 0 then
        local named = reaper.ReverseNamedCommandLookup(cmd)
        local command = named and named ~= "" and ("_" .. named) or tostring(cmd)
        for n = 0, count - 1 do
          local ok, desc = reaper.GetActionShortcutDesc(section, cmd, n)
          if ok and desc ~= "" then
            out[#out + 1] = table.concat({ "key", id, command, clean(desc), clean(title) }, "\t")
          end
        end
      end
      i = i + 1
    end
  end
end

for _, context in ipairs(CONTEXTS) do
  for flags = 0, 15 do
    local action = reaper.GetMouseModifier(context, flags)
    if action and action ~= "" and action ~= "-1" then
      out[#out + 1] = table.concat({ "mouse", context, flags, clean(action) }, "\t")
    end
  end
end

-- What your own custom actions are made of, so that one whose steps Moody has can come over.
local kb = io.open(reaper.GetResourcePath() .. "/reaper-kb.ini", "r")
if kb then
  for line in kb:lines() do
    if line:match("^ACT ") then out[#out + 1] = "act\t" .. clean(line) end
  end
  kb:close()
end

local home = os.getenv("HOME") or os.getenv("USERPROFILE") or reaper.GetResourcePath()
-- MOODY_REAPER_OUT names another file and quits REAPER after: how Moody's own check runs it,
-- in an instance of its own. Quitting forgets the last project, so not on your own setup.
local quiet = os.getenv("MOODY_REAPER_OUT")
local path = quiet or (home .. "/Desktop/REAPER keys for Moody.txt")
local file = io.open(path, "w")
if not file then
  path = reaper.GetResourcePath() .. "/REAPER keys for Moody.txt"
  file = io.open(path, "w")
end
file:write(table.concat(out, "\n"), "\n")
file:close()
if quiet then
  reaper.Main_OnCommand(40004, 0) -- File: Quit REAPER
else
  reaper.ShowMessageBox("Written to\n" .. path .. "\n\nIn Moody: Settings → Keys → From REAPER…", "Keys for Moody", 0)
end
