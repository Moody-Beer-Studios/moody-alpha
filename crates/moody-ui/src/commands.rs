//! What the window itself can do, next to the session's actions: the transport and the
//! view. Together with the actions these are everything a key can be bound
//! to and everything the palette lists.

use crate::app::App;
use crate::settings::{self, SETTINGS};
use moody_core::{Args, Param};
use serde_json::Value;

pub(crate) struct Command {
    pub id: &'static str,
    pub title: &'static str,
    /// Other words to find it under, separated by commas.
    pub also: &'static str,
    pub params: &'static [Param],
    /// Whether the palette lists it. Not what only works while a key is held.
    pub listed: bool,
}

const fn command(id: &'static str, title: &'static str, also: &'static str) -> Command {
    Command { id, title, also, params: &[], listed: true }
}

/// Moves the playhead for as long as its key is held.
pub(crate) const GLIDE: &str = "cursor.glide";
const GLIDE_PARAMS: &[Param] = &[Param::num("speed", "Screen widths per second; negative is earlier", None)];

/// Steps the playhead by the snap grid or by a point of the screen, the range following
/// it with `extend` (REAPER's arrows).
pub(crate) const STEP: &str = "cursor.step";
const STEP_PARAMS: &[Param] = &[
    Param::num("steps", "How many; negative is earlier", Some(1.0)),
    Param::text("by", "grid (the snap grid as the zoom has it) or pixel", Some("grid")),
    Param::flag("extend", "The range grows or shrinks with the playhead, from where it stood", Some(false)),
];
/// The selection to the item or automation point beside it (the arrows); with nothing
/// selected, ← and → step the playhead.
pub(crate) const SELECT_STEP: &str = "select.step";
const SELECT_STEP_PARAMS: &[Param] = &[
    Param::text("to", "left, right (along the row), up or down (the nearest row with an item)", Some("right")),
    Param::flag("add", "The one beside is added to the selection; with nothing selected, the range grows", Some(false)),
];
/// Sets the selected automation points' value, as typing in a row's head does: the first
/// selected point of each row to it, the others by the same difference.
pub(crate) const SET_POINT_VALUES: &str = "automation.set_selected_values";
const SET_POINT_VALUES_PARAMS: &[Param] = &[Param::text(
    "value",
    "The first selected point's value, in the parameter's unit (-3 dB, L20, 50); the others move by the same difference",
    None,
)];
/// Goes to a section once the one playing ends (REAPER's smooth seek).
pub(crate) const QUEUE: &str = "section.queue";
const QUEUE_PARAMS: &[Param] = &[Param::num("n", "Which, counted from 1 at the start of the song", None)];
/// Zooms the timeline to fit a stretch of time.
pub(crate) const ZOOM_TO: &str = "view.zoom_to";
const ZOOM_TO_PARAMS: &[Param] =
    &[Param::text("to", "song, range, items (again goes back) or selection (the range, else the items)", Some("song"))];
/// Sets the heights of the tracks to one of a few presets.
pub(crate) const TRACK_HEIGHTS: &str = "view.track_heights";
const TRACK_HEIGHTS_PARAMS: &[Param] = &[Param::text(
    "to",
    "small (every track as low as it goes), tall (each fills the lanes) or focus (the selected \
     tall, the rest small); the same again goes back",
    Some("small"),
)];
/// Scrolls the timeline by tenths of the view.
pub(crate) const SCROLL: &str = "view.scroll";
const SCROLL_PARAMS: &[Param] = &[
    Param::num("x", "Tenths of the width; negative is earlier", Some(0.0)),
    Param::num("y", "Tenths of the height; negative is up", Some(0.0)),
];
/// Moves the range, or one of its ends, by the grid.
pub(crate) const NUDGE: &str = "range.nudge";
const RANGE_NUDGE_PARAMS: &[Param] =
    &[Param::num("steps", "Grid lines; negative is earlier", Some(1.0)), Param::text("edge", "both, start or end", Some("both"))];
const TO_ITEM_PARAMS: &[Param] = &[Param::flag("end", "Its end; off, its start", Some(false))];
const ZOOM_PITCH_PARAMS: &[Param] = &[Param::num("by", "Steps of a quarter; negative is lower", Some(1.0))];
/// Sets the selected items' gain from their loudest sample.
pub(crate) const NORMALISE: &str = "item.normalise";
const NORMALISE_PARAMS: &[Param] =
    &[Param::flag("each", "Each item to 0 dB for itself; off, all by the same, the loudest to 0 dB", Some(true))];
/// The playhead to where the audio crosses zero.
pub(crate) const NEXT_ZERO: &str = "cursor.next_zero";
pub(crate) const PREVIOUS_ZERO: &str = "cursor.previous_zero";
/// Scrolls the timeline so the playhead is in sight.
pub(crate) const TO_CURSOR: &str = "view.to_cursor";

/// What only the simulated device offers (`MOODY_DEVICE=sim`): taking it away and giving
/// it back, to try a lost device by hand (E-7).
const SIM: [&str; 3] = ["sim.unplug", "sim.unplug_input", "sim.plug"];

/// Opens the editor window of the plug-in in an fx slot: from the slot itself (a double
/// click, its panel, its context menu), which names it, so the palette does not list it.
pub(crate) const OPEN_EDITOR: &str = "fx.open_editor";
const LEARN_PARAMS: &[Param] = &[
    Param::text("fx", "A pedal board's id", None),
    Param::text("key", "Its value that the next controller or note to come in plays", None),
];
const OPEN_EDITOR_PARAMS: &[Param] = &[Param::text("fx", "The fx slot whose plug-in's editor opens", None)];

/// The item's menu shows the Properties window; the key shows it and closes it again.
const PROPERTIES_PARAMS: &[Param] = &[Param::flag("open", "Show it, and leave it open when it is", Some(false))];

/// Which strips the mixer has: the palette offers the two (`App::choices`).
pub(crate) const MIXER_SHOWS: &str = "view.mixer_shows";
const MIXER_SHOWS_PARAMS: &[Param] = &[Param::text(
    "what",
    "\"shown\": the tracks the timeline shows; \"path\": the selected tracks and what they go through",
    None,
)];

/// The mixer or the Editor: the palette offers the two (`App::choices`).
const LANE_PARAMS: &[Param] = &[Param::text("lane", "\"sections\", \"signature\", \"key\" or \"tempo\"", None)];
const PANEL_PARAMS: &[Param] = &[Param::text("panel", "\"mixer\" or \"editor\"", None)];

/// A layout by its name (`layouts.rs`); the palette offers them.
const LAYOUT_PARAMS: &[Param] = &[Param::text("layout", "A layout, by its name", None)];
const SAVE_LAYOUT_PARAMS: &[Param] = &[Param::text("name", "The layout's name: one of that name is replaced", None)];

/// The path of the tracks selected, as a line of a track's and a strip's menu.
pub(crate) const SHOW_PATH: &str = "view.show_path";
const SELECT_ITEMS_PARAMS: &[Param] = &[Param::text("source", "The file, by its id; empty is the selected item's", None)];

/// The render preset a render command works with: one of the project's, the global ones or
/// the built-in "Master" and "Stems".
const PRESET_PARAMS: &[Param] = &[Param::text("preset", "The render preset, by name", None)];
const SAVE_PRESET_PARAMS: &[Param] =
    &[Param::text("name", "The preset's name", None), Param::flag("global", "For every project, not only this one", Some(false))];

/// Where an export of MIDI goes: a folder; left out, the system's chooser asks (in the render
/// folder without a window's chooser).
const EXPORT_MIDI_PARAMS: &[Param] = &[Param::text("folder", "The folder the .mid files go into", Some(""))];

/// "Import…": what to import, else the chooser asks; where; and the answer to a MIDI
/// file's own tempo map, which is asked otherwise.
const IMPORT_PARAMS: &[Param] = &[
    Param::text("paths", "The audio and MIDI files to import, a path a line", Some("")),
    Param::num("at", "Where, in seconds: else the playhead", Some(f64::NAN)),
    Param::text("track", "The track's id, or \"none\" for new tracks: else the selected track", Some("")),
    Param::text(
        "tempo",
        "How a MIDI file goes in: \"project\" (on the project's tempo, over what is there), \"file\" (its tempo map \
         overwrites the project's), \"insert\" (as new time, whole bars) or \"insert-exact\"; else it is asked",
        Some(""),
    ),
];

/// A track preset to keep the first selected track's set-up as, or one to remove.
const SAVE_TRACK_PRESET_PARAMS: &[Param] = &[Param::text("name", "The preset's name: one of that name is replaced", None)];
const TRACK_PRESET_PARAMS: &[Param] = &[Param::text("preset", "A track preset, by its name", None)];

/// Shows a rendered file in the Finder: from its line in the Render panel, which names it.
const REVEAL_PARAMS: &[Param] = &[Param::text("path", "The rendered file", None)];

/// The audio devices and their settings, chosen in the Audio panel or by name.
const DEVICE_PARAMS: &[Param] = &[Param::text("device", "A device by its name, or \"default\" for the system's", None)];
const RATE_PARAMS: &[Param] = &[Param::text("rate", "Hz, such as 48000, or \"own\" for the device's own", None)];
const BUFFER_PARAMS: &[Param] = &[Param::text("frames", "Frames, such as 256, or \"own\" for the device's own", None)];
/// How playback renders ahead (ARCHITECTURE §7).
const AHEAD_PARAMS: &[Param] =
    &[Param::text("ms", "Milliseconds ahead: 50, 100 or 200; \"off\" for none, or \"default\" for Moody's own", None)];
const STOP_PARAMS: &[Param] = &[Param::text("mode", "\"at_once\" (the tails rendered ahead cut) or \"ring_out\"", None)];
/// The assistant's connections: those that change one change the one Settings shows, or
/// the one named.
const ONE: Param = Param::text("connection", "A connection by its name, or none for the one Settings shows", Some(""));
const NEW_PARAMS: &[Param] = &[Param::text("at", "A known place (Ollama, LM Studio, Anthropic, OpenRouter…), or \"own\"", None)];
const CONNECTION_PARAMS: &[Param] = &[Param::text("connection", "A connection by its name", None)];
const RENAME_PARAMS: &[Param] = &[Param::text("name", "Its new name", None), ONE];
const FORMAT_PARAMS: &[Param] = &[Param::text("format", "openai (OpenAI-compatible) or anthropic", None), ONE];
const ADDRESS_PARAMS: &[Param] =
    &[Param::text("address", "Where /chat/completions follows (OpenAI-compatible), or the host (Anthropic)", None), ONE];
const MODEL_PARAMS: &[Param] = &[Param::text("model", "The model, as the service lists it", None), ONE];
const KEY_PARAMS: &[Param] = &[Param::text("key", "The key, kept in the system's keychain; empty takes it away", None), ONE];
/// The Editor's grid (`editor/grid.rs`): a value, and how each step is divided.
const GRID_PARAMS: &[Param] =
    &[Param::text("value", "\"auto\" to follow the zoom, or 1/1, 1/2, 1/4, 1/8, 1/16, 1/32, 1/64", None)];
const DIVISION_PARAMS: &[Param] =
    &[Param::text("division", "straight, dotted, triplets, quintuplets, septuplets, or n:m (n in the time of m)", None)];
const TUPLET_PARAMS: &[Param] =
    &[Param::text("tuplet", "n for n in the time of the power of two below it (5, 7, 11), or n:m (7:8)", None)];
const CHANNEL_PARAMS: &[Param] = &[Param::text("channel", "\"all\", or a channel 1 to 16", None)];
const ROW: Param = Param::text("row", "The row by its pitch: 36, or a note such as C1", None);
const MOVE_ROW_PARAMS: &[Param] = &[ROW, Param::num("to", "Its place from the top, counted from 0", None)];
const RENAME_ROW_PARAMS: &[Param] = &[ROW, Param::text("name", "What it plays; empty types it in place", Some(""))];
const SET_PITCH_PARAMS: &[Param] = &[Param::text("pitch", "The pitch it is now: 36, or a note such as C1", None), ROW];
const ADD_ROW_PARAMS: &[Param] = &[
    Param::text("pitch", "Its pitch: 36, or a note such as C1", None),
    Param::text("name", "What it plays; empty names it by its note and types it in place", Some("")),
    Param::text("below", "The row it goes under, by its pitch; empty is the end", Some("")),
];
const ROW_PARAMS: &[Param] = &[ROW];
const TRACKPAD_LAYOUT_PARAMS: &[Param] =
    &[Param::text("layout", "Drums: 3c (3 columns), 2x3, 2x4 or 3x4; notes: strip, octaves, fourths or chords", Some("2x4"))];
const TRACKPAD_OCTAVE_PARAMS: &[Param] = &[Param::num("by", "Octaves up, or down (negative)", Some(1.0))];
const TRACKPAD_HELD_PARAMS: &[Param] = &[Param::text("held", "sustain, repeat or arpeggio", Some("sustain"))];
const TRACKPAD_MOVES_PARAMS: &[Param] = &[Param::text("moves", "off, mod_wheel, brightness or bend", Some("mod_wheel"))];
const TRACKPAD_PAD_PARAMS: &[Param] = &[
    Param::num("pad", "The pad, counted from 1 along the row nearest you", None),
    Param::text("drum", "The row it plays, by its name or its pitch; empty plays nothing", Some("")),
];
const MAP_NAME_PARAMS: &[Param] = &[Param::text("name", "The map's name", None)];
const EDITOR_LANE_PARAMS: &[Param] = &[
    Param::text("shows", "velocity, cc0 to cc127 (or a controller's name: Mod wheel), bend, pressure or program", None),
    Param::num("lane", "The lane, counted from 1 at the top; 0 is the last", Some(1.0)),
];
const EDITOR_ADD_LANE_PARAMS: &[Param] = &[
    Param::text("shows", "What it shows; empty is a controller of the item's that no lane shows, else the mod wheel", Some("")),
    Param::num("lane", "The lane it goes below, counted from 1 at the top; 0 is the last", Some(0.0)),
];
const EDITOR_REMOVE_LANE_PARAMS: &[Param] =
    &[Param::num("lane", "The lane, counted from 1 at the top; 0 is the last", Some(0.0))];
const MONITOR_LEVEL_PARAMS: &[Param] = &[Param::num("db", "The monitor level in decibels, apart from the master's fader", None)];

const fn with(id: &'static str, title: &'static str, also: &'static str, params: &'static [Param]) -> Command {
    Command { id, title, also, params, listed: true }
}
/// Where to look for the missing files: a folder, or one of them, whose folder is then
/// looked through for the rest (S-7).
const RELINK_PARAMS: &[Param] = &[
    Param::text("path", "A missing file, or a folder to look for the missing files in", None),
    Param::text("source", "The missing source a chosen file is for; empty goes by its name", Some("")),
];

const FIND_PARAMS: &[Param] = &[Param::text(
    "where",
    "Empty or \"near\" looks near the project, \"everywhere\" in the system's index of files, or a folder to look in",
    Some(""),
)];
const FIND_FILE_PARAMS: &[Param] =
    &[Param::text("source", "The missing source to look for; empty is the selected item's", Some(""))];
const RELINK_FOUND_PARAMS: &[Param] = &[
    Param::text("source", "The missing source to relink; empty relinks every one that was found", Some("")),
    Param::text("file", "Which of the files found for it; empty takes the first", Some("")),
];

/// The monitor fx (X-8): Moody's own, by name, and one of the chain by its id.
const MONITOR_ADD_PARAMS: &[Param] = &[Param::text("kind", "One of Moody's own fx, such as \"eq\"", None)];
const MONITOR_FX_PARAMS: &[Param] = &[Param::text("fx", "A monitor fx's id", None)];

/// How far the editor's arrow keys move notes: steps of its grid, or bars.
const NUDGE_PARAMS: &[Param] = &[
    Param::num("steps", "Steps of the editor's grid; negative is earlier", Some(0.0)),
    Param::num("bars", "Bars; negative is earlier", Some(0.0)),
    Param::num("fine", "Fine steps, a 128th note each; negative is earlier", Some(0.0)),
];

/// The track a freeze command works on (T-7).
const TRACK_PARAMS: &[Param] = &[Param::text("track", "A track's id; empty is the selected tracks", Some(""))];
/// An instrument for a track whose MIDI is silent; the palette lists the instruments.
const GIVE_INSTRUMENT_PARAMS: &[Param] = &[
    Param::text("track", "A track's id; empty is the selected tracks", Some("")),
    Param::text("kind", "The instrument, as `fx.add` names it", None),
];

/// A project's folder or document; without it the system's chooser asks (S-9).
/// What REAPER's script wrote (`reaper/export-keys.lua`), and where that script goes.
const FROM_REAPER_PARAMS: &[Param] =
    &[Param::text("path", "The file REAPER's script wrote: else the one on the Desktop", Some(""))];
const SAVE_SCRIPT_PARAMS: &[Param] = &[Param::text("folder", "The folder the script goes into: else the Desktop", Some(""))];

const OPEN_PARAMS: &[Param] =
    &[Param::text("path", "A project's folder or its document, or a REAPER project (.rpp): else it is chosen", Some(""))];
/// A recent project; without it the palette lists them (S-12).
const RECENT_PARAMS: &[Param] = &[Param::text("path", "A recent project's folder: else they are listed", Some(""))];
/// A new project from a template (`#templates`): what is not given is asked.
const NEW_PROJECT_PARAMS: &[Param] = &[
    Param::text("template", "The template to start from, by name, or - for an empty idea: else it is asked", Some("")),
    Param::text(
        "tracks",
        "The template's tracks to start with: ids by commas, all, or - for none: else they are ticked",
        Some(""),
    ),
    Param::text("song", "Whether the template's song comes too: yes or no", Some("yes")),
];
const SAVE_TEMPLATE_PARAMS: &[Param] = &[
    Param::text("name", "What the template is called: else it is asked", Some("")),
    Param::text("song", "Whether it keeps the song (tempo, signature, key, sections): yes or no, else it is asked", Some("")),
    Param::text("items", "Whether it keeps the items with their recordings: yes or no, else it is asked", Some("")),
    Param::flag("replace", "Whether a template of that name is replaced", Some(false)),
];
const TEMPLATE_NAME_PARAMS: &[Param] = &[Param::text("name", "The template, by name", None)];
const IMPORT_TRACKS_PARAMS: &[Param] = &[
    Param::text("from", "A template by name, or a project's folder: else they are listed", Some("")),
    Param::text("tracks", "Its tracks to import: ids by commas, or - for none: else they are ticked", Some("")),
    Param::text("items", "Whether their items come too: yes or no", Some("no")),
    Param::text("song", "Whether its song takes the place of this one's: yes or no", Some("no")),
];
/// Where an idea is to be kept; without it the system's chooser asks (S-11).
const SAVE_PARAMS: &[Param] =
    &[Param::text("path", "For an idea, the folder to keep it in, which it is named after: else it is asked", Some(""))];

const SAVE_AS_PARAMS: &[Param] = &[Param::text("path", "The new project's folder, which it is named after", None)];

/// Offered only while the project is read-only because another Moody has it open.
pub(crate) const OPEN_COPY: &str = "project.open_copy";

pub(crate) const COMMANDS: &[Command] = &[
    command("transport.toggle_play", "Play or stop", "start, pause, playback"),
    command("transport.toggle_record", "Record or stop recording", "rec, capture, take"),
    command("transport.capture", "Capture what was played", "capture, retrieve, wasn't recording, last minutes, buffer, take"),
    command("transport.stop_and_return", "Stop the other way from Space", "return, go back, stop, stay"),
    command("transport.toggle_loop", "Loop the range or the song", "repeat, cycle, loop playback"),
    command(crate::topbar::PRE_ROLL, "Pre-roll on or off", "count in, lead in, bars before recording, preroll"),
    Command {
        id: crate::templates::NEW,
        title: "New project",
        also: "new idea, start, fresh, blank, empty, song, template, start from a template",
        params: NEW_PROJECT_PARAMS,
        listed: true,
    },
    Command {
        id: crate::templates::SAVE,
        title: "Save as template…",
        also: "template, set-up, keep as a start, start songs from, band template",
        params: SAVE_TEMPLATE_PARAMS,
        listed: true,
    },
    Command {
        id: crate::templates::OPEN,
        title: "Open a template…",
        also: "edit template, change template, templates",
        params: TEMPLATE_NAME_PARAMS,
        listed: true,
    },
    Command {
        id: crate::templates::REMOVE,
        title: "Remove a template…",
        also: "delete template, templates, trash",
        params: TEMPLATE_NAME_PARAMS,
        listed: true,
    },
    command(crate::templates::REVEAL, "Show the templates in the Finder", "templates folder, reveal, where are templates"),
    Command {
        id: crate::templates::IMPORT,
        title: "Import tracks…",
        also: "tracks from a template, tracks from a project, bring tracks, template, copy tracks between projects, song from",
        params: IMPORT_TRACKS_PARAMS,
        listed: true,
    },
    Command {
        id: "project.open",
        title: "Open…",
        also: "open project, load, song, folder, reaper, rpp, convert",
        params: OPEN_PARAMS,
        listed: true,
    },
    Command {
        id: "project.open_recent",
        title: "Open recent…",
        also: "recent projects, last, songs, ideas, switch, reopen",
        params: RECENT_PARAMS,
        listed: true,
    },
    Command {
        id: "project.save",
        title: "Save",
        also: "write, store, keep idea, place, save as, move",
        params: SAVE_PARAMS,
        listed: true,
    },
    Command {
        id: "project.save_as",
        title: "Save as…",
        also: "copy project, duplicate song, save copy, new folder, branch",
        params: SAVE_AS_PARAMS,
        listed: true,
    },
    command("project.save_version", "Save a new version", "increment, version, numbered copy, save as next, backup, v2"),
    Command {
        id: "project.import",
        title: "Import…",
        also: "add, open, audio file, wav, midi file, .mid, smf, at the playhead, insert time, insert song, setlist",
        params: IMPORT_PARAMS,
        listed: true,
    },
    command(OPEN_COPY, "Open a copy", "locked, read-only, duplicate, save as, another moody"),
    command("view.toggle_mixer", "Show or hide the mixer", "mixer, console, faders, strips, channels, lower zone"),
    Command {
        id: crate::properties::PROPERTIES,
        title: "Properties…",
        also: "info, item info, inspect, get info, file, which file, details, about the item",
        params: PROPERTIES_PARAMS,
        listed: true,
    },
    Command {
        id: MIXER_SHOWS,
        title: "Mixer shows",
        also: "path, single, signal path, strips, shown tracks, what the selection goes through, bus, folder, sends",
        params: MIXER_SHOWS_PARAMS,
        listed: true,
    },
    command(SHOW_PATH, "Show its path in the mixer", "signal path, where it goes, bus, folder, sends, strips, routing"),
    command(
        crate::inspector::COMMAND,
        "Show or hide the inspector",
        "left zone, selected track, fx chain, instrument, bypass, plug-ins, track's fx",
    ),
    command(
        crate::tracklist::COMMAND,
        "Show or hide the track list",
        "left zone, hidden tracks, show tracks, hide tracks, visibility, eye, sets, track visibility, tree",
    ),
    Command {
        id: crate::lanes::TOGGLE_LANE,
        title: "Show or hide a global lane",
        also: "sections, comments, signature, key, tempo, global lanes, global tracks, ruler lanes, hide lane, show lane, metre, time signature",
        params: LANE_PARAMS,
        listed: true,
    },
    command(
        crate::lanes::TOGGLE_ALL,
        "Hide or show the global lanes",
        "all global lanes, global tracks, sections, signature, key, tempo, ruler lanes, more room",
    ),
    command(
        crate::commentlist::WINDOW,
        "Show or hide the comments",
        "comments window, list of comments, notes, remarks, feedback, review, conversations, open comments, resolved",
    ),
    command(
        crate::commentlist::TOGGLE,
        "Show or hide the pins of comments",
        "hide comments, show comments, pins, comments lane, clean view, presentation, recording",
    ),
    command("view.toggle_editor", "Show or hide the editor", "piano roll, drum grid, midi editor, notes, edit notes, lower zone"),
    Command {
        id: crate::layouts::CHOOSE,
        title: "Layout",
        also: "workspace, screenset, window set, what is open, record, edit, mix, two screens",
        params: LAYOUT_PARAMS,
        listed: true,
    },
    command(crate::layouts::UPDATE, "Update the layout", "keep what is open, workspace, screenset, layout changed"),
    Command {
        id: crate::layouts::SAVE,
        title: "Save layout as",
        also: "new layout, workspace, screenset, keep what is open",
        params: SAVE_LAYOUT_PARAMS,
        listed: true,
    },
    Command {
        id: crate::layouts::DELETE,
        title: "Delete a layout",
        also: "remove layout, workspace, screenset",
        params: LAYOUT_PARAMS,
        listed: true,
    },
    command(
        crate::layouts::RESTORE,
        "Put back the built-in layouts",
        "restore layouts, reset layouts, record, edit, mix, workspace, screenset, defaults",
    ),
    Command {
        id: crate::panelwindow::UNDOCK,
        title: "Panel in a window of its own",
        also: "detach, undock, float, pop out, second screen, mixer window, editor window, tear off",
        params: PANEL_PARAMS,
        listed: true,
    },
    Command {
        id: crate::panelwindow::DOCK,
        title: "Panel back into the main window",
        also: "attach, dock, lower zone, mixer, editor, one window",
        params: PANEL_PARAMS,
        listed: true,
    },
    command("view.toggle_full_screen", "Enter or leave full screen", "fullscreen, whole screen, maximise, green button, window"),
    command("editor.select_all", "Select every note in the editor", "all notes, select all, midi"),
    command("editor.select_next", "Select the next note", "following note, step through notes, midi"),
    command("editor.select_previous", "Select the previous note", "note before, step through notes, midi"),
    with("editor.nudge", "Nudge notes by the editor's grid", "move notes, arrow keys, shift notes, midi", NUDGE_PARAMS),
    command("editor.quantize", "Quantize to the editor's grid", "snap notes, timing, quantise, midi"),
    command(crate::editor::INSERT_NOTE, "Insert a note at the playhead", "add note, insert note at edit cursor, midi, i"),
    command(crate::editor::INVERT, "Invert the selection of notes", "select the others, invert selection, midi"),
    with(
        crate::editor::TO_ITEM,
        "Go to the start or end of the Editor's item",
        "home, end, item start, item end, midi",
        TO_ITEM_PARAMS,
    ),
    with(
        crate::editor::ZOOM_PITCH,
        "Zoom the Editor's rows",
        "zoom vertically, taller keys, page up, page down, midi",
        ZOOM_PITCH_PARAMS,
    ),
    command(crate::editor::NEXT_ITEM, "Edit the next MIDI item on the track", "next midi item, activate next item, midi"),
    command(
        crate::editor::PREVIOUS_ITEM,
        "Edit the previous MIDI item on the track",
        "previous midi item, activate previous item, midi",
    ),
    command(
        crate::editor::TOGGLE_STEP,
        "Step input on or off",
        "step entry, step record, write notes one at a time, midi keyboard, chord, rest, tie",
    ),
    command(
        crate::editor::TRACKPAD_VIEW,
        "Play on the trackpad",
        "trackpad drums, pads, finger drumming, beat, drum grid, trackpad notes, play in key, scale, chords, figure, \
         piano roll, show or hide the trackpad view",
    ),
    command(crate::editor::TRACKPAD_PLAY, "Trackpad: fingers play", "trackpad drums, pads, finger drumming, play the pads"),
    command(
        crate::editor::TRACKPAD_SET_PADS,
        "Trackpad: set pads",
        "trackpad drums, give the trackpad back, choose a pad's drum",
    ),
    with(
        crate::editor::TRACKPAD_LAYOUT,
        "Trackpad: pads",
        "trackpad drums, layout, columns, 2x4, 3x4, cut into pads",
        TRACKPAD_LAYOUT_PARAMS,
    ),
    with(
        crate::editor::TRACKPAD_OCTAVE,
        "Trackpad: notes an octave up or down",
        "trackpad notes, octave, range, higher, lower, transpose the pads",
        TRACKPAD_OCTAVE_PARAMS,
    ),
    with(
        crate::editor::TRACKPAD_HELD,
        "Trackpad: what a held finger does",
        "trackpad notes, sustain, repeat, arpeggio, arpeggiator, rhythm, hold",
        TRACKPAD_HELD_PARAMS,
    ),
    with(
        crate::editor::TRACKPAD_MOVES,
        "Trackpad: what moving a held finger sends",
        "trackpad notes, mod wheel, modulation, brightness, cc74, pitch bend, expression",
        TRACKPAD_MOVES_PARAMS,
    ),
    with(
        crate::editor::TRACKPAD_SET_PAD,
        "Trackpad: set a pad's drum",
        "trackpad drums, pad plays, kit piece",
        TRACKPAD_PAD_PARAMS,
    ),
    with(
        crate::editor::GRID,
        "Editor grid",
        "snap, note value, follows the zoom, auto, quantize grid, midi, piano roll, drum grid",
        GRID_PARAMS,
    ),
    with(
        crate::editor::DIVISION,
        "Editor grid: straight, dotted or a tuplet",
        "triplets, quintuplets, septuplets, dotted, straight, swing, shuffle, midi",
        DIVISION_PARAMS,
    ),
    with(
        crate::editor::TUPLET,
        "Editor grid: other tuplet…",
        "tuplet, n in the time of m, 7:8, quintuplets, septuplets, odd grid, midi",
        TUPLET_PARAMS,
    ),
    with(
        crate::editor::CHANNEL,
        "Editor: show one MIDI channel, or all",
        "midi channel, channel filter, voice, part, multitimbral, ghost notes, midi",
        CHANNEL_PARAMS,
    ),
    with(crate::editor::MOVE_ROW, "Drum map: move a row", "reorder drums, drum order, kit, rows, drum grid", MOVE_ROW_PARAMS),
    with(crate::editor::RENAME_ROW, "Drum map: rename a row", "drum name, kit piece, label drum, drum grid", RENAME_ROW_PARAMS),
    with(crate::editor::SET_PITCH, "Drum map: change a row's pitch", "note number, remap drum, kit, drum grid", SET_PITCH_PARAMS),
    with(crate::editor::ADD_ROW, "Drum map: add a row", "new drum, kit piece, drum grid", ADD_ROW_PARAMS),
    with(crate::editor::REMOVE_ROW, "Drum map: remove a row", "delete drum, drum grid, kit", ROW_PARAMS),
    with(crate::editor::MAP_COPY, "Drum map: new map from this one", "copy drum map, duplicate kit, drum grid", MAP_NAME_PARAMS),
    with(
        crate::editor::MAP_FROM_NOTES,
        "Drum map: new map from the notes in this item",
        "kit from notes, drum map from pitches, drum grid",
        MAP_NAME_PARAMS,
    ),
    with(crate::editor::MAP_RENAME, "Drum map: rename", "name drum map, kit name, drum grid", MAP_NAME_PARAMS),
    command(crate::editor::MAP_DELETE, "Drum map: delete", "remove drum map, kit, drum grid"),
    command(crate::editor::NEXT_CHANNEL, "Editor: next channel", "midi channel, following channel, midi"),
    command(crate::editor::PREVIOUS_CHANNEL, "Editor: previous channel", "midi channel, channel before, midi"),
    command(
        crate::editor::FAINT,
        "Editor: show the other channels faintly, or not",
        "ghost notes, other channels, hide channels, midi",
    ),
    with(
        crate::editor::LANE,
        "Editor lane: velocity, a CC, the bend or the pressure",
        "controller lane, cc, mod wheel, sustain, pedal, pitch bend, aftertouch, pressure, expression, velocity lane, midi",
        EDITOR_LANE_PARAMS,
    ),
    with(
        crate::editor::ADD_LANE,
        "Editor: add a lane below",
        "controller lane, another lane, cc lane, more lanes, midi",
        EDITOR_ADD_LANE_PARAMS,
    ),
    with(
        crate::editor::RENAME_LANE,
        "Editor: rename a controller lane",
        "controller name, cc name, name lane, cutoff, midi",
        EDITOR_REMOVE_LANE_PARAMS,
    ),
    with(
        crate::editor::REMOVE_LANE,
        "Editor: remove a lane",
        "controller lane, close lane, hide lane, fewer lanes, midi",
        EDITOR_REMOVE_LANE_PARAMS,
    ),
    command(
        "editor.vibrato",
        "Set the vibrato of sung notes to the Editor's amount",
        "calm vibrato, wavering, pitch view, melodyne, variaudio",
    ),
    command(
        "editor.ends",
        "Set the ends of sung notes to the Editor's amount",
        "scoop, fall, pitch transition, pitch view, melodyne",
    ),
    command("render.panel", "Render…", "export, bounce, mixdown, stems, files, render panel, lower zone"),
    command("render.start", "Render the ticked files", "export, bounce, go, render matrix"),
    command("render.master", "Render master", "export, bounce, mixdown, master, wav, flac"),
    command("render.selected_stems", "Render stems of selected tracks", "export, bounce, stems, tracks"),
    Command {
        id: "render.preset",
        title: "Render with preset",
        also: "export, bounce, preset",
        params: PRESET_PARAMS,
        listed: true,
    },
    Command {
        id: "render.load_preset",
        title: "Load render preset",
        also: "render settings, preset",
        params: PRESET_PARAMS,
        listed: true,
    },
    Command {
        id: "render.save_preset",
        title: "Save render preset as",
        also: "render settings, preset, keep",
        params: SAVE_PRESET_PARAMS,
        listed: true,
    },
    command("render.cancel", "Cancel the render", "stop, abort, render"),
    Command {
        id: "render.midi_selected",
        title: "Export MIDI of the selected tracks…",
        also: "export, save, smf, .mid, midi file, standard midi file, notes, track",
        params: EXPORT_MIDI_PARAMS,
        listed: true,
    },
    Command {
        id: "render.midi_project",
        title: "Export MIDI of the project…",
        also: "export, save, smf, .mid, midi file, standard midi file, notes, song, all tracks",
        params: EXPORT_MIDI_PARAMS,
        listed: true,
    },
    with(
        "track.save_preset",
        "Save track preset",
        "track template, channel strip, keep set-up, fx chain, amp, save as preset",
        SAVE_TRACK_PRESET_PARAMS,
    ),
    with("track.remove_preset", "Remove track preset", "delete track preset, track template", TRACK_PRESET_PARAMS),
    command("click.panel", "Edit the click per bar", "metronome, click pattern, accents, silent beats, per bar, lower zone"),
    command(
        crate::historywindow::TOGGLE,
        "Undo history",
        "history window, undo list, go back to, all steps, revert to, jump to step",
    ),
    command("arrangement.panel", "Arrangements", "song structure, setlist, arranger, chain, order of sections, lower zone"),
    command(
        crate::arrangements::NEXT,
        "Next entry of the arrangement, at the bar line",
        "skip, step, jump ahead, next section, live, setlist",
    ),
    command(
        crate::arrangements::PREVIOUS,
        "Previous entry of the arrangement, at the bar line",
        "back, step, jump back, previous section, again, live, setlist",
    ),
    command("media.panel", "Media files", "missing, offline, moved, audio files, relink, collect, sources, lower zone"),
    with(
        "media.find",
        "Find missing files",
        "missing, offline, moved, look for, search, locate, near the project, everywhere, spotlight",
        FIND_PARAMS,
    ),
    command("media.choose_find", "Find missing files in a folder…", "missing, offline, moved, look for, search, browse, folder"),
    with(
        crate::mediapanel::FIND_FILE,
        "Find this file…",
        "missing, offline, moved, look for, search, locate, this item's file",
        FIND_FILE_PARAMS,
    ),
    with(
        "media.relink_found",
        "Relink the missing files found",
        "missing, offline, found, use, relink all, accept",
        RELINK_FOUND_PARAMS,
    ),
    command("media.choose", "Relink missing files…", "missing, offline, moved, find, locate, browse, folder"),
    Command {
        id: "media.relink",
        title: "Relink missing files from a place",
        also: "missing, offline, moved, find, locate, folder, path",
        params: RELINK_PARAMS,
        listed: true,
    },
    with(
        crate::properties::SELECT_ITEMS,
        "Select the items that play a file",
        "used by, where is it used, same file, same source, items of a file, media",
        SELECT_ITEMS_PARAMS,
    ),
    with(
        crate::properties::REVEAL,
        "Show a file in the Finder",
        "reveal, finder, folder, where is the file, open the folder, media",
        SELECT_ITEMS_PARAMS,
    ),
    command("media.collect", "Collect media into the project", "consolidate, copy, gather, share, external, audio files"),
    command("media.cancel", "Cancel the relink or collect", "stop, abort, media"),
    with(
        "monitor.add_fx",
        "Add a monitor fx",
        "headphone correction, reference, monitor eq, monitor chain, monitor fx",
        MONITOR_ADD_PARAMS,
    ),
    with("monitor.remove_fx", "Remove a monitor fx", "monitor chain, monitor fx, delete", MONITOR_FX_PARAMS),
    with(
        "monitor.toggle_fx_bypass",
        "Bypass a monitor fx or turn it back on",
        "monitor chain, monitor fx, off, on",
        MONITOR_FX_PARAMS,
    ),
    with(
        "track.open_instrument",
        "Open the instrument's window",
        "plug-in editor, instrument editor, synth, drums, sampler, vst, clap, gui",
        TRACK_PARAMS,
    ),
    with(
        crate::midi::GIVE_INSTRUMENT,
        "Give tracks an instrument",
        "silent midi, no instrument, missing instrument, synth, sampler, kontakt, vsti",
        GIVE_INSTRUMENT_PARAMS,
    ),
    command(
        crate::midi::HIDE_SILENT,
        "Hide the silent MIDI warning",
        "no instrument, dismiss, status line, message, silent midi, quiet",
    ),
    with("track.freeze", "Freeze tracks", "freeze, render fx, unload plug-ins, cpu, bounce in place", TRACK_PARAMS),
    with("track.toggle_freeze", "Freeze or unfreeze tracks", "freeze, unfreeze, thaw, cpu", TRACK_PARAMS),
    with("freeze.cancel", "Cancel freezing", "stop, abort, freeze", TRACK_PARAMS),
    command(
        "item.render_in_place",
        "Render items in place",
        "bounce in place, print fx, render fx, reverb tail, to a take, glue fx",
    ),
    command("tempo.tap", "Tap tempo", "tap, bpm, beat, tempo by hand, count in"),
    command("inplace.cancel", "Cancel rendering in place", "stop, abort, render in place, bounce, flatten"),
    command(
        "item.flatten",
        "Flatten items",
        "flatten comp, one item, consolidate, bounce, merge takes, glue to a file, join midi, print edits",
    ),
    command("view.zoom_in", "Zoom in", "closer, bigger, magnify"),
    command("view.zoom_out", "Zoom out", "wider, smaller, overview"),
    command("view.zoom_tracks_in", "Make tracks taller", "zoom tracks in, track height, bigger"),
    command("view.zoom_tracks_out", "Make tracks lower", "zoom tracks out, track height, smaller"),
    Command {
        id: STEP,
        title: "Step the playhead",
        also: "arrow, left, right, nudge playhead, grid step, pixel, extend range, time selection",
        params: STEP_PARAMS,
        listed: true,
    },
    Command {
        id: SELECT_STEP,
        title: "Select the item beside",
        also: "arrow, next item, previous item, item above, item below, navigate items, automation point, envelope point",
        params: SELECT_STEP_PARAMS,
        listed: true,
    },
    Command {
        id: SET_POINT_VALUES,
        title: "Set the value of the selected points…",
        also: "type automation value, envelope point value, set point, automation level, numeric entry",
        params: SET_POINT_VALUES_PARAMS,
        listed: true,
    },
    Command {
        id: QUEUE,
        title: "Go to section number after this one",
        also: "smooth seek, queue section, region after current, jump at end, live, rehearsal",
        params: QUEUE_PARAMS,
        listed: true,
    },
    Command {
        id: ZOOM_TO,
        title: "Zoom to fit",
        also: "zoom out project, whole song, zoom time selection, zoom to selected items, fit, overview",
        params: ZOOM_TO_PARAMS,
        listed: true,
    },
    Command {
        id: TRACK_HEIGHTS,
        title: "Set track heights",
        also: "minimize all tracks, track zoom minimum, maximum height, expand selected, collapse, track height preset",
        params: TRACK_HEIGHTS_PARAMS,
        listed: true,
    },
    Command {
        id: SCROLL,
        title: "Scroll the view",
        also: "scroll left, scroll right, scroll up, scroll down, pan view",
        params: SCROLL_PARAMS,
        listed: true,
    },
    Command {
        id: NUDGE,
        title: "Nudge the range",
        also: "time selection nudge, move range by grid, nudge edge, loop points, range start, range end",
        params: RANGE_NUDGE_PARAMS,
        listed: true,
    },
    Command {
        id: NORMALISE,
        title: "Normalise items",
        also: "normalize, peak, loudest, 0 dB, maximise, gain to full scale",
        params: NORMALISE_PARAMS,
        listed: true,
    },
    command(NEXT_ZERO, "Move cursor to next zero crossing", "zero crossing, z, click free edit point"),
    command(PREVIOUS_ZERO, "Move cursor to previous zero crossing", "zero crossing, shift z, click free edit point"),
    command(TO_CURSOR, "Show the playhead", "scroll to playhead, go to play cursor, find playhead, reveal, centre view"),
    command("audio.measure_latency", "Measure round-trip latency", "delay, calibrate, compensation, loopback"),
    command(
        "audio.panel",
        "Audio devices…",
        "audio settings, interface, output device, input device, sample rate, buffer size, preferences, load, xruns",
    ),
    with(
        "audio.choose_output",
        "Choose the output device",
        "interface, speakers, headphones, sound card, playback",
        DEVICE_PARAMS,
    ),
    with("audio.choose_input", "Choose the input device", "interface, microphone, recording, sound card", DEVICE_PARAMS),
    with("audio.set_rate", "Set the sample rate", "sample rate, khz, 44.1, 48, 96, audio settings", RATE_PARAMS),
    with("audio.set_buffer", "Set the buffer size", "latency, buffer, frames, audio settings, dropouts", BUFFER_PARAMS),
    with(
        "audio.render_ahead",
        "Set how far ahead playback renders",
        "anticipative, anticipation, render ahead, cpu, load, dropouts, horizon, audio settings",
        AHEAD_PARAMS,
    ),
    with(
        "audio.when_stopped",
        "Choose what a stop does to effects",
        "stop, tails, reverb, delay, ring out, render ahead, audio settings",
        STOP_PARAMS,
    ),
    command(
        "assistant.panel",
        "Assistant connections…",
        "model, ai, llm, ollama, lm studio, anthropic, claude, openai, openrouter, key, settings",
    ),
    with("assistant.new", "New assistant connection", "model, ai, llm, ollama, anthropic, claude, openai, server", NEW_PARAMS),
    with("assistant.show", "Show an assistant connection", "model, ai, settings", CONNECTION_PARAMS),
    with("assistant.use", "Use an assistant connection", "model, ai, @moody, which model", CONNECTION_PARAMS),
    with("assistant.rename", "Rename the assistant connection", "model, ai, name", RENAME_PARAMS),
    with("assistant.set_format", "Set the assistant connection's format", "openai, anthropic, api", FORMAT_PARAMS),
    with("assistant.set_address", "Set the assistant connection's address", "url, host, server, endpoint", ADDRESS_PARAMS),
    with("assistant.set_model", "Choose the assistant connection's model", "model, ai, llm", MODEL_PARAMS),
    Command {
        id: "assistant.set_key",
        title: "Set the assistant connection's key",
        also: "api key, token",
        params: KEY_PARAMS,
        listed: false,
    },
    command("assistant.test", "Test the assistant connection", "model, ai, models, check, reach"),
    command("assistant.remove", "Remove the assistant connection", "model, ai, delete"),
    command("monitor.toggle_dim", "Dim the monitors or bring them back", "monitor section, quieter, talkback, dim"),
    command("monitor.toggle_mono", "Listen in mono or stereo", "monitor section, mono check, sum, phase check"),
    command("monitor.toggle_swap", "Swap left and right in the monitors", "monitor section, reverse stereo, flip channels"),
    command("monitor.toggle_mute", "Mute the monitors or unmute them", "monitor section, cut, silence speakers"),
    with("monitor.set_level", "Set the monitor level", "monitor section, volume, speakers, headphones", MONITOR_LEVEL_PARAMS),
    command("settings.open", "Settings…", "preferences, options, configuration, settings window"),
    command(
        "about.open",
        "About Moody",
        "version, licences, licenses, credits, open source, third-party, notices, components, crates, libraries",
    ),
    command(
        crate::about::SHOW_LOGS,
        "Show Moody's logs",
        "log, logs, log file, crash, bug, problem, diagnostics, debug, what went wrong, report",
    ),
    command(crate::feedback::OPEN, "Send feedback…", "bug, idea, problem, report, suggestion, tell, contact, makers, tester"),
    command(crate::reports::SEND, "Send the crash report", "crash, bug, sentry, report, quit unexpectedly, problem"),
    command(crate::reports::DISCARD, "Discard the crash report", "crash, bug, sentry, report, throw away, delete"),
    command(crate::updates::NEWS, "What's changed", "release notes, changelog, new version, update, news, what's new"),
    command(crate::updates::CHECK, "Look for a new version of Moody", "update, upgrade, new version, check for updates"),
    command("keymap.open_file", "Edit key bindings", "shortcuts, keymap, keyboard, hotkeys"),
    with(
        crate::reaper::FROM_REAPER,
        "Bring keys over from REAPER…",
        "reaper, shortcuts, keymap, key map, switch, migrate, import keys, reaper-kb",
        FROM_REAPER_PARAMS,
    ),
    with(
        crate::reaper::SAVE_SCRIPT,
        "Save the REAPER script that lists its keys",
        "reaper, export keys, reascript, lua",
        SAVE_SCRIPT_PARAMS,
    ),
    command("macros.open_file", "Edit macros", "macro, macros file, steps, sequence, automate, batch"),
    command("drum_maps.open_file", "Edit drum maps", "drum map, drum grid, kit, note names, rows, drums"),
    command("settings.open_file", "Edit settings", "preferences, options, configuration, settings file"),
    command("theme.toggle", "Switch between dark and light theme", "dark mode, light mode, appearance, colours"),
    command("snap.toggle", "Turn snap on or off", "grid, magnet, snapping, quantise drags"),
    command("plugins.rescan", "Rescan plug-ins", "clap, plugins, effects, scan, refresh, install"),
    command("fx.close_editors", "Close plug-in windows", "editors, plug-in windows, fx windows, built-ins, gui, hide"),
    command(SIM[0], "Simulate: unplug the device", "lost device, disconnect, pull the plug, test"),
    command(SIM[1], "Simulate: unplug the input", "lost input, disconnect, microphone, test"),
    command(SIM[2], "Simulate: plug the device back in", "reconnect, device back, test"),
    Command { id: "palette.open", title: "Command palette", also: "", params: &[], listed: false },
    Command { id: GLIDE, title: "Glide the playhead", also: "", params: GLIDE_PARAMS, listed: false },
    Command { id: crate::mixer::OPEN_WINDOW, title: "Open its window", also: "", params: OPEN_EDITOR_PARAMS, listed: false },
    Command { id: crate::mixer::LEARN, title: "Control by MIDI", also: "", params: LEARN_PARAMS, listed: false },
    command(
        crate::mixer::TOGGLE_WINDOWS,
        "Show or hide the selected tracks' fx windows",
        "plug-in windows, instrument, editors, built-ins, eq window, open all, close all",
    ),
    Command { id: OPEN_EDITOR, title: "Open plug-in editor", also: "", params: OPEN_EDITOR_PARAMS, listed: false },
    Command {
        id: "render.reveal",
        title: "Show the rendered file in the Finder",
        also: "",
        params: REVEAL_PARAMS,
        listed: false,
    },
];

/// Whether holding the key down runs the command again and again.
pub(crate) fn repeats(id: &str) -> bool {
    id.starts_with("cursor.") || id == SELECT_STEP || id.starts_with("view.zoom") || id == "edit.undo" || id == "edit.redo"
}

/// A line of the palette.
#[derive(Clone, Copy)]
pub(crate) struct Entry {
    pub id: &'static str,
    pub title: &'static str,
    pub also: &'static str,
    pub params: &'static [Param],
    /// Whether it has something to work on right now.
    pub enabled: bool,
    /// The other name a search found it under, when it was not its title.
    pub via: Option<&'static str>,
}

impl App {
    /// Whether the window offers `command` now: the simulated device's own only on it, and
    /// a copy only of a project that is read-only.
    pub(crate) fn offers(&self, command: &Command) -> bool {
        let reports = [crate::reports::SEND, crate::reports::DISCARD];
        (!SIM.contains(&command.id) || self.engine.simulating())
            && (command.id != OPEN_COPY || self.read_only().is_some())
            // Only while a crash report waits.
            && (!reports.contains(&command.id) || self.waiting.any())
    }

    /// The parameters of a command or action, or None if there is none of that name.
    pub(crate) fn params_of(&self, id: &str) -> Option<&'static [Param]> {
        let command = COMMANDS.iter().find(|c| c.id == id).map(|c| c.params);
        let setting = || settings::by_id(id).map(|s| s.params);
        let macro_ = || self.macros.list.get(id).map(|_| -> &'static [Param] { &[] });
        command.or_else(setting).or_else(|| self.session.action(id).map(|a| a.params)).or_else(macro_)
    }

    /// Whether `id` exists and takes `args` as all it is given.
    pub(crate) fn check(&self, id: &str, args: &Value) -> Result<(), String> {
        self.check_with(id, args, false)
    }

    /// What a line of the keymap file must pass: as `check`, but it may leave out what the
    /// action needs, which its key then asks for.
    pub(crate) fn check_bound(&self, id: &str, args: &Value) -> Result<(), String> {
        self.check_with(id, args, true)
    }

    fn check_with(&self, id: &str, args: &Value, asks: bool) -> Result<(), String> {
        let params = self.params_of(id).ok_or_else(|| format!("there is no action \"{id}\""))?;
        let given: Vec<Param> =
            params.iter().filter(|p| !asks || p.default.is_some() || args.get(p.name).is_some()).copied().collect();
        Args::parse(&given, args)?;
        match (settings::by_id(id), args.get("value")) {
            (Some(setting), Some(value)) => {
                let typed = value.as_str().map_or_else(|| value.to_string(), str::to_string);
                setting.parse(&typed).map(|_| ())
            }
            _ => Ok(()),
        }
    }

    /// Everything the palette can run.
    pub(crate) fn entries(&self) -> Vec<Entry> {
        let commands = COMMANDS.iter().filter(|c| c.listed && self.offers(c));
        let commands =
            commands.map(|c| Entry { id: c.id, title: c.title, also: c.also, params: c.params, enabled: true, via: None });
        let actions = self.session.actions().iter();
        let actions = actions.map(|a| Entry {
            id: a.id,
            title: a.title,
            also: a.also,
            params: a.params,
            enabled: (a.enabled)(&self.session),
            via: None,
        });
        let settings =
            SETTINGS.iter().map(|s| Entry { id: s.id, title: s.label, also: "", params: s.params, enabled: true, via: None });
        commands
            .chain(actions)
            .chain(self.macro_entries())
            .chain(self.set_entries())
            .chain(self.arrangement_entries())
            .chain(settings)
            .collect()
    }
}

/// Whether every word of `query` (lower case) begins a word of `text`: how a setting's
/// one-line explanation is searched, since letters in order would match nearly any line.
pub(crate) fn words(query: &str, text: &str) -> Option<i32> {
    let text = text.to_lowercase();
    let found: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut asked = query.split_whitespace().peekable();
    asked.peek()?;
    asked
        .all(|word| found.iter().any(|w| w.starts_with(word)))
        .then(|| query.chars().filter(|c| !c.is_whitespace()).count() as i32 * 8)
}

/// How well `query` (lower case) matches `text`: its letters must appear in order. More
/// is better; None is no match.
pub(crate) fn fuzzy(query: &str, text: &str) -> Option<i32> {
    fuzzy_at(query, text).map(|(score, _)| score)
}

/// As `fuzzy`, with where in `text` (counted in chars) the letters were found.
pub(crate) fn fuzzy_at(query: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let starts_word = |i: usize| i == 0 || !text[i - 1].is_alphanumeric();
    // Letters are taken where they come first, or where they next begin a word ("sic"
    // for "Split items at cursor"); the better reading counts.
    let read = |initials: bool| {
        let (mut score, mut at, mut last, mut hits) = (0, 0, None, Vec::new());
        for letter in query.chars().filter(|c| !c.is_whitespace()) {
            let is = |i: &usize| text[*i] == letter;
            let initial = (at..text.len()).filter(|_| initials).find(|i| is(i) && starts_word(*i));
            let found = initial.or_else(|| (at..text.len()).find(is))?;
            let follows = last.is_some_and(|last| last + 1 == found);
            score += 10 + if starts_word(found) { 8 } else { 0 } + if follows { 6 } else { 0 } - (found - at).min(6) as i32;
            (at, last) = (found + 1, Some(found));
            hits.push(found);
        }
        // Of two that match as well, the shorter is the closer.
        Some((score - text.len() as i32 / 8, hits))
    };
    match (read(false), read(true)) {
        (Some(a), Some(b)) => Some(if b.0 > a.0 { b } else { a }),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_of_a_query_must_begin_a_word_of_the_line() {
        let line = "Seconds after the last change before the project is saved";
        assert!(words("last chan", line).is_some() && words("save", line).is_some());
        assert_eq!(words("sav proj x", line), None);
        assert_eq!(words("", line), None);
        assert_eq!(words("lst", line), None);
    }

    #[test]
    fn letters_in_order_match_and_words_count_for_more() {
        assert_eq!(fuzzy("xyz", "Split items at cursor"), None);
        assert!(fuzzy("spl", "Split items at cursor").is_some());
        // Initials count as much wherever the words are: s-i-c reads as Split Items Cursor.
        assert!(fuzzy("sic", "Split items at cursor") > fuzzy("sic", "Split it at once"));
        assert!(fuzzy("mute", "Mute tool") > fuzzy("mute", "Measure round-trip latency"));
        assert!(fuzzy("add track", "Add track") > fuzzy("add track", "Arm or disarm tracks"));
    }
}
