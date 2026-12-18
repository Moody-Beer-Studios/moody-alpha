-- Builds meta.rpp through REAPER's API: a MIDI take with events that are not channel
-- messages, which REAPER keeps as `<X delta …>` chunks of base64: a track name (a meta
-- event, as a MIDI file made into a take has) and two system exclusive messages, the
-- second between a note's start and end.
-- Run: REAPER -nosplash -newinst -new meta.lua (writes meta.rpp beside this script, then quits).
local dir = debug.getinfo(1, "S").source:match("^@(.*)/[^/]*$")
local name = "meta"
-- Saved first so the project has its folder.
reaper.Main_SaveProjectEx(0, dir .. "/" .. name .. ".rpp", 0)
reaper.InsertTrackAtIndex(0, false)
local tr = reaper.GetTrack(0, 0)
reaper.GetSetMediaTrackInfo_String(tr, "P_NAME", "Meta", true)
local it = reaper.CreateNewMIDIItemInProj(tr, 0, 2, false)
local tk = reaper.GetActiveTake(it)
reaper.GetSetMediaItemTakeInfo_String(tk, "P_NAME", "Sysex", true)
-- A quarter note at 960 ticks per quarter.
reaper.MIDI_InsertNote(tk, false, false, 0, 960, 0, 60, 100, true)
reaper.MIDI_InsertTextSysexEvt(tk, false, false, 0, 3, "Name", true)
-- REAPER adds the F0 and F7 itself.
reaper.MIDI_InsertTextSysexEvt(tk, false, false, 0, -1, "\x7E\x7F\x09\x01", true)
reaper.MIDI_InsertTextSysexEvt(tk, false, false, 480, -1, "\x43\x10\x4C\x00\x00\x7E\x00", true)
reaper.MIDI_Sort(tk)
reaper.Main_SaveProjectEx(0, dir .. "/" .. name .. ".rpp", 0)
-- Quit once the script has returned (quitting from inside it leaves REAPER running).
reaper.defer(function() reaper.Main_OnCommand(40004, 0) end)
