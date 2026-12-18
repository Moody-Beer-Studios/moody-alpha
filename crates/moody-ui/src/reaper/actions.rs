//! REAPER's actions that have a Moody action, by REAPER's command id. The title is REAPER's
//! own, as its action list shows it: what the import report names and what the test holds
//! against a dump of REAPER's factory keys. A line whose Moody action does only part of
//! REAPER's says how in `note`.

/// REAPER's sections, by the ids its files and API use.
pub(crate) const MAIN: u32 = 0;
pub(crate) const MIDI_EDITOR: u32 = 32060;

pub(crate) struct Same {
    pub section: u32,
    pub command: &'static str,
    pub title: &'static str,
    pub action: &'static str,
    /// The action's arguments, as JSON; "" is none.
    pub args: &'static str,
    /// Where Moody's action differs from REAPER's, for the report.
    pub note: &'static str,
}

const fn main(command: &'static str, title: &'static str, action: &'static str) -> Same {
    Same { section: MAIN, command, title, action, args: "", note: "" }
}

const fn midi(command: &'static str, title: &'static str, action: &'static str) -> Same {
    Same { section: MIDI_EDITOR, command, title, action, args: "", note: "" }
}

impl Same {
    const fn with(self, args: &'static str) -> Self {
        Same { args, ..self }
    }

    const fn but(self, note: &'static str) -> Self {
        Same { note, ..self }
    }
}

/// REAPER numbers markers as they were made; Moody counts its sections from the start.
const NOTE_GRID: &str = "Moody nudges by a line of the grid";
const NOTE_N: &str = "Moody counts sections and markers from the start of the song";

pub(crate) const SAME: &[Same] = &[
    // Transport.
    main("40044", "Transport: Play/stop", "transport.toggle_play"),
    main("40073", "Transport: Play/pause", "transport.toggle_play").but("Moody stops; where it stops is Space's setting"),
    main("1007", "Transport: Play", "transport.toggle_play").but("Moody's key also stops"),
    main("1013", "Transport: Record", "transport.toggle_record"),
    main("1068", "Transport: Toggle repeat", "transport.toggle_loop"),
    main("1134", "Transport: Tap tempo", "tempo.tap"),
    main("40042", "Transport: Go to start of project", "cursor.set").with(r#"{"seconds":0}"#),
    main("40084", "Transport: Rewind a little bit", "cursor.move_by").with(r#"{"seconds":-1}"#).but("Moody goes back a second"),
    main("40085", "Transport: Fast forward a little bit", "cursor.move_by")
        .with(r#"{"seconds":1}"#)
        .but("Moody goes on a second"),
    main("40043", "Transport: Go to end of project", "cursor.to_end"),
    // Moving the cursor about.
    main("40104", "View: Move cursor left one pixel", "cursor.step").with(r#"{"steps":-1,"by":"pixel"}"#),
    main("40105", "View: Move cursor right one pixel", "cursor.step").with(r#"{"steps":1,"by":"pixel"}"#),
    main("40646", "View: Move cursor left to grid division", "cursor.step").with(r#"{"steps":-1}"#),
    main("40647", "View: Move cursor right to grid division", "cursor.step").with(r#"{"steps":1}"#),
    main("40102", "Time selection: Move cursor left, creating time selection", "cursor.step")
        .with(r#"{"steps":-1,"extend":true}"#)
        .but("Moody steps by the grid"),
    main("40103", "Time selection: Move cursor right, creating time selection", "cursor.step")
        .with(r#"{"steps":1,"extend":true}"#)
        .but("Moody steps by the grid"),
    main("40318", "Item navigation: Move cursor left to edge of item", "cursor.previous_edge"),
    main("40319", "Item navigation: Move cursor right to edge of item", "cursor.next_edge"),
    main("40150", "View: Go to play cursor/position", "view.to_cursor"),
    main("40031", "View: Zoom time selection", "view.zoom_to").with(r#"{"to":"range"}"#),
    main("40295", "View: Zoom out project", "view.zoom_to").with(r#"{"to":"song"}"#),
    main("41622", "View: Toggle zoom to selected items", "view.zoom_to").with(r#"{"to":"items"}"#),
    main("40110", "View: Toggle track zoom to minimum height", "view.track_heights").with(r#"{"to":"small"}"#),
    main("40727", "View: Minimize all tracks", "view.track_heights").with(r#"{"to":"small"}"#),
    main("40113", "View: Toggle track zoom to maximum height (limit to 100% of arrange view)", "view.track_heights")
        .with(r#"{"to":"tall"}"#),
    main("40723", "View: Expand selected track height, minimize others", "view.track_heights").with(r#"{"to":"focus"}"#),
    main("40069", "View: Jump (go) to time window", "cursor.to_bar").but("Moody asks for a bar, not a time"),
    main("40151", "View: Go to edit cursor", "view.to_cursor").but("Moody's playhead is its edit cursor"),
    main("40222", "Loop points: Set start point", "range.start_here"),
    main("40223", "Loop points: Set end point", "range.end_here"),
    main("40037", "Time selection: Shift left (by time selection length)", "range.shift").with(r#"{"lengths":-1}"#),
    main("40061", "Item: Split items at time selection or razor edit", "item.split_at_range"),
    main("40797", "Item properties: Increase item rate by ~6% (one semitone), clear 'preserve pitch'", "item.adjust_rate")
        .with(r#"{"semitones":1}"#),
    main("40798", "Item properties: Decrease item rate by ~6% (one semitone), clear 'preserve pitch'", "item.adjust_rate")
        .with(r#"{"semitones":-1}"#),
    main("40799", "Item properties: Increase item rate by ~0.6% (10 cents), clear 'preserve pitch'", "item.adjust_rate")
        .with(r#"{"semitones":0.1}"#),
    main("40800", "Item properties: Decrease item rate by ~0.6% (10 cents), clear 'preserve pitch'", "item.adjust_rate")
        .with(r#"{"semitones":-0.1}"#),
    main("40204", "Item properties: Pitch item up one semitone", "item.adjust_pitch").with(r#"{"semitones":1}"#),
    main("40205", "Item properties: Pitch item down one semitone", "item.adjust_pitch").with(r#"{"semitones":-1}"#),
    main("40206", "Item properties: Pitch item up one cent", "item.adjust_pitch").with(r#"{"semitones":0.01}"#),
    main("40207", "Item properties: Pitch item down one cent", "item.adjust_pitch").with(r#"{"semitones":-0.01}"#),
    midi("40051", "Edit: Insert note at edit cursor", "editor.insert_note"),
    midi("40501", "Invert selection", "editor.invert_selection"),
    midi("40036", "View: Go to start of file", "editor.to_item"),
    midi("40037", "View: Go to end of file", "editor.to_item").with(r#"{"end":true}"#),
    midi("40111", "View: Zoom in vertically", "editor.zoom_pitch"),
    midi("40112", "View: Zoom out vertically", "editor.zoom_pitch").with(r#"{"by":-1}"#),
    midi("40500", "Activate next visible MIDI item", "editor.next_item").but("Moody steps along the item's own track"),
    midi("40636", "Activate previous visible MIDI item", "editor.previous_item").but("Moody steps along the item's own track"),
    main("40022", "File: Save project as...", "project.save_as"),
    main("41895", "File: Save new version of project (automatically increment project name)", "project.save_version"),
    main("41842", "Item: Add stretch marker at cursor", "item.add_warp_marker"),
    main("40131", "Take: Crop to active take in items", "lanes.clean_up").but("Moody keeps what plays on the selected tracks"),
    main("40115", "Track: Nudge track volume up", "track.adjust_gain").with(r#"{"db":1}"#),
    main("40116", "Track: Nudge track volume down", "track.adjust_gain").with(r#"{"db":-1}"#),
    main("40108", "Item properties: Normalize items (each item separately) to +0dB peak", "item.normalise"),
    main("40254", "Item properties: Normalize items (to loudest item) to +0dB peak", "item.normalise").with(r#"{"each":false}"#),
    main("40039", "Time selection: Nudge left", "range.nudge").with(r#"{"steps":-1}"#).but(NOTE_GRID),
    main("40040", "Time selection: Nudge right", "range.nudge").but(NOTE_GRID),
    main("40320", "Time selection: Nudge left edge left", "range.nudge").with(r#"{"steps":-1,"edge":"start"}"#).but(NOTE_GRID),
    main("40321", "Time selection: Nudge left edge right", "range.nudge").with(r#"{"edge":"start"}"#).but(NOTE_GRID),
    main("40322", "Time selection: Nudge right edge left", "range.nudge").with(r#"{"steps":-1,"edge":"end"}"#).but(NOTE_GRID),
    main("40323", "Time selection: Nudge right edge right", "range.nudge").with(r#"{"edge":"end"}"#).but(NOTE_GRID),
    main("40138", "View: Scroll view up", "view.scroll").with(r#"{"y":-1}"#),
    main("40139", "View: Scroll view down", "view.scroll").with(r#"{"y":1}"#),
    main("40140", "View: Scroll view left", "view.scroll").with(r#"{"x":-1}"#),
    main("40141", "View: Scroll view right", "view.scroll").with(r#"{"x":1}"#),
    main("40790", "Move edit cursor to previous zero crossing in items", "cursor.previous_zero"),
    main("40791", "Move edit cursor to next zero crossing in items", "cursor.next_zero"),
    main("40038", "Time selection: Shift right (by time selection length)", "range.shift").with(r#"{"lengths":1}"#),
    main("40287", "Track: Go to next track (leaving other tracks selected)", "track.select_next").with(r#"{"add":true}"#),
    main("40288", "Track: Go to previous track (leaving other tracks selected)", "track.select_previous").with(r#"{"add":true}"#),
    // The project.
    main("40023", "File: New project", "project.new"),
    main("40025", "File: Open project", "project.open"),
    main("40026", "File: Save project", "project.save"),
    main("40015", "File: Render project to disk...", "render.panel"),
    main("40018", "Insert/import media files...", "project.import"),
    main("40016", "Options: Preferences...", "settings.open"),
    main("40605", "Show action list", "palette.open"),
    main("40029", "Edit: Undo", "edit.undo"),
    main("40030", "Edit: Redo", "edit.redo"),
    // Clipboard: REAPER's work on items or on the time selection; Moody's keys on the range.
    main("40057", "Edit: Copy items/tracks/envelope points (depending on focus) ignoring time selection", "range.copy")
        .but("Moody copies the range"),
    main(
        "41383",
        "Edit: Copy items/tracks/envelope points (depending on focus) within time selection, if any (smart copy)",
        "range.copy",
    ),
    main("40059", "Edit: Cut items/tracks/envelope points (depending on focus) ignoring time selection", "range.cut")
        .but("Moody cuts the range"),
    main(
        "41384",
        "Edit: Cut items/tracks/envelope points (depending on focus) within time selection, if any (smart cut)",
        "range.cut",
    ),
    main("40058", "Item: Paste items/tracks", "range.paste"),
    main("42398", "Item: Paste items/tracks", "range.paste"),
    // Tracks.
    main("40001", "Track: Insert new track", "track.add"),
    main("40702", "Track: Insert new track at end of track list", "track.add").but("Moody adds it after the selected track"),
    main("40062", "Track: Duplicate tracks", "track.duplicate"),
    main("40005", "Track: Remove tracks", "track.delete"),
    main("40285", "Track: Go to next track", "track.select_next"),
    main("40286", "Track: Go to previous track", "track.select_previous"),
    main("6", "Track: Toggle mute for selected tracks", "track.toggle_mute"),
    main("7", "Track: Toggle solo for selected tracks", "track.toggle_solo"),
    main("9", "Track: Toggle record arm for selected tracks", "track.toggle_arm"),
    main("40339", "Track: Unmute all tracks", "track.unmute_all"),
    main("40340", "Track: Unsolo all tracks", "track.unsolo_all"),
    main("40282", "Track: Invert track polarity/phase", "track.toggle_phase"),
    // Items.
    main("40757", "Item: Split items at edit cursor (no change selection)", "item.split_at_cursor"),
    main("40012", "Item: Split items at edit or play cursor (select right)", "item.split_at_cursor"),
    main("40186", "Item: Split items at edit or play cursor (ignore grouping, select right)", "item.split_at_cursor"),
    main("40196", "Item: Split items at play cursor (select right)", "item.split_at_cursor"),
    main("40759", "Item: Split items at edit or play cursor (select right)", "item.split_at_cursor"),
    main("40758", "Item: Split items at edit or play cursor (select left)", "item.split_at_cursor"),
    main("40006", "Item: Remove items", "item.delete"),
    main("40697", "Remove items/tracks/envelope points (depending on focus)", "item.delete").but("Moody deletes items only"),
    main("41295", "Item: Duplicate items", "item.duplicate"),
    main("40362", "Item: Glue items", "item.glue"),
    main("42432", "Item: Glue items within time selection", "item.glue").but("Moody glues the selected items whole"),
    main("41059", "Item: Crossfade any overlapping items", "item.crossfade"),
    main("40175", "Item properties: Toggle mute", "item.toggle_mute"),
    main("40183", "Item properties: Toggle items/tracks mute (depending on focus)", "item.toggle_mute")
        .but("Moody mutes items only"),
    main("41051", "Item properties: Toggle take reverse", "item.toggle_reverse"),
    main("40511", "Item: Trim items left of cursor", "item.trim_start_to_cursor"),
    main("40512", "Item: Trim items right of cursor", "item.trim_end_to_cursor"),
    main("40182", "Item: Select all items", "select.all_items"),
    main("40035", "Select all items/tracks/envelope points (depending on focus)", "select.all_items")
        .but("Moody selects items only"),
    main("40289", "Item: Unselect (clear selection of) all items", "select.none"),
    main("40375", "Item navigation: Move cursor to next transient in items", "cursor.next_transient"),
    main("40376", "Item navigation: Move cursor to previous transient in items", "cursor.previous_transient"),
    // Time selection.
    main("40200", "Time selection: Insert empty space at time selection (moving later items)", "range.insert_silence"),
    main("40201", "Time selection: Remove contents of time selection (moving later items)", "range.delete_time"),
    main("41296", "Item: Duplicate selected area of items", "range.duplicate"),
    main("40307", "Item: Cut selected area of items", "range.cut"),
    main("40635", "Time selection: Remove (unselect) time selection", "range.clear"),
    main("40020", "Time selection: Remove (unselect) time selection and loop points", "range.clear"),
    main("40290", "Time selection: Set time selection to items", "range.from_selection"),
    main("40630", "Go to start of time selection", "cursor.to_range_start"),
    // Markers, which are sections in Moody.
    main("40157", "Markers: Insert marker at current position", "marker.add"),
    main("40171", "Markers: Insert and/or edit marker at current position", "marker.add"),
    main("40174", "Markers: Insert region from time selection", "section.add"),
    main("40173", "Markers: Go to next marker/project end", "cursor.next_section"),
    main("40172", "Markers: Go to previous marker/project start", "cursor.previous_section"),
    // The number keys, which Moody leaves free.
    main("40161", "Markers: Go to marker 01", "cursor.to_section").with(r#"{"n":1}"#).but(NOTE_N),
    main("40162", "Markers: Go to marker 02", "cursor.to_section").with(r#"{"n":2}"#).but(NOTE_N),
    main("40163", "Markers: Go to marker 03", "cursor.to_section").with(r#"{"n":3}"#).but(NOTE_N),
    main("40164", "Markers: Go to marker 04", "cursor.to_section").with(r#"{"n":4}"#).but(NOTE_N),
    main("40165", "Markers: Go to marker 05", "cursor.to_section").with(r#"{"n":5}"#).but(NOTE_N),
    main("40166", "Markers: Go to marker 06", "cursor.to_section").with(r#"{"n":6}"#).but(NOTE_N),
    main("40167", "Markers: Go to marker 07", "cursor.to_section").with(r#"{"n":7}"#).but(NOTE_N),
    main("40168", "Markers: Go to marker 08", "cursor.to_section").with(r#"{"n":8}"#).but(NOTE_N),
    main("40169", "Markers: Go to marker 09", "cursor.to_section").with(r#"{"n":9}"#).but(NOTE_N),
    main("40160", "Markers: Go to marker 10", "cursor.to_section").with(r#"{"n":10}"#).but(NOTE_N),
    main("41761", "Regions: Go to region 01 after current region finishes playing (smooth seek)", "section.queue")
        .with(r#"{"n":1}"#)
        .but(NOTE_N),
    main("41762", "Regions: Go to region 02 after current region finishes playing (smooth seek)", "section.queue")
        .with(r#"{"n":2}"#)
        .but(NOTE_N),
    main("41763", "Regions: Go to region 03 after current region finishes playing (smooth seek)", "section.queue")
        .with(r#"{"n":3}"#)
        .but(NOTE_N),
    main("41764", "Regions: Go to region 04 after current region finishes playing (smooth seek)", "section.queue")
        .with(r#"{"n":4}"#)
        .but(NOTE_N),
    main("41765", "Regions: Go to region 05 after current region finishes playing (smooth seek)", "section.queue")
        .with(r#"{"n":5}"#)
        .but(NOTE_N),
    main("41766", "Regions: Go to region 06 after current region finishes playing (smooth seek)", "section.queue")
        .with(r#"{"n":6}"#)
        .but(NOTE_N),
    main("41767", "Regions: Go to region 07 after current region finishes playing (smooth seek)", "section.queue")
        .with(r#"{"n":7}"#)
        .but(NOTE_N),
    main("41768", "Regions: Go to region 08 after current region finishes playing (smooth seek)", "section.queue")
        .with(r#"{"n":8}"#)
        .but(NOTE_N),
    main("41769", "Regions: Go to region 09 after current region finishes playing (smooth seek)", "section.queue")
        .with(r#"{"n":9}"#)
        .but(NOTE_N),
    main("41770", "Regions: Go to region 10 after current region finishes playing (smooth seek)", "section.queue")
        .with(r#"{"n":10}"#)
        .but(NOTE_N),
    main("41040", "Move edit cursor to start of next measure", "cursor.move_by_bars").with(r#"{"bars":1}"#),
    main("41041", "Move edit cursor to start of current/previous measure", "cursor.move_by_bars").with(r#"{"bars":-1}"#),
    main("41042", "Move edit cursor forward one measure", "cursor.move_by_bars").with(r#"{"bars":1}"#),
    main("41043", "Move edit cursor back one measure", "cursor.move_by_bars").with(r#"{"bars":-1}"#),
    // The view.
    main("40078", "View: Toggle mixer visible", "view.toggle_mixer"),
    main("40435", "Options: Show all takes (when room)", "lanes.toggle_all").but("Moody shows or hides the take lanes"),
    main("40153", "Item: Open in built-in MIDI editor (set default behavior in preferences)", "view.toggle_editor"),
    main("1012", "View: Zoom in horizontal", "view.zoom_in"),
    main("1011", "View: Zoom out horizontal", "view.zoom_out"),
    main("40111", "View: Zoom in vertical", "view.zoom_tracks_in"),
    main("40112", "View: Zoom out vertical", "view.zoom_tracks_out"),
    main("40346", "Toggle fullscreen", "view.toggle_full_screen"),
    // Screensets: a track view is a visibility set, a window set one of the layouts.
    main("40444", "Screenset: Load track view #01", "set.recall").with(r#"{"set":"1"}"#),
    main("40445", "Screenset: Load track view #02", "set.recall").with(r#"{"set":"2"}"#),
    main("40446", "Screenset: Load track view #03", "set.recall").with(r#"{"set":"3"}"#),
    main("40454", "Screenset: Load window set #01", "view.layout").with(r#"{"layout":"Record"}"#).but("Moody's layout Record"),
    main("40455", "Screenset: Load window set #02", "view.layout").with(r#"{"layout":"Edit"}"#).but("Moody's layout Edit"),
    main("40456", "Screenset: Load window set #03", "view.layout").with(r#"{"layout":"Mix"}"#).but("Moody's layout Mix"),
    // Options.
    main("1157", "Options: Toggle snapping", "snap.toggle"),
    main("40364", "Options: Toggle metronome", "click.toggle"),
    // The MIDI editor.
    midi("40016", "Transport: Play/stop", "transport.toggle_play"),
    midi("40017", "Transport: Play/pause", "transport.toggle_play"),
    midi("1139", "Transport: Toggle repeat", "transport.toggle_loop"),
    midi("1005", "File: Save file (MIDI file mode only) or project (in-project MIDI mode)", "project.save"),
    midi("40420", "Show action list", "palette.open"),
    midi("1014", "View: Toggle snap to grid", "snap.toggle"),
    midi("1012", "View: Zoom in horizontally", "view.zoom_in"),
    midi("1011", "View: Zoom out horizontally", "view.zoom_out"),
    midi("40013", "Edit: Undo", "edit.undo"),
    midi("40014", "Edit: Redo", "edit.redo"),
    midi("40010", "Edit: Copy", "note.copy"),
    midi("40011", "Edit: Paste", "note.paste"),
    midi("40012", "Edit: Cut", "note.cut"),
    midi("40733", "Edit: Copy events within time selection, if any (smart copy)", "note.copy"),
    midi("40734", "Edit: Cut events within time selection, if any (smart cut)", "note.cut"),
    midi("40882", "Edit: Duplicate events", "note.duplicate"),
    midi("40667", "Edit: Delete events", "note.delete"),
    midi("40002", "Edit: Delete notes", "note.delete"),
    midi("40006", "Edit: Select all events", "editor.select_all"),
    midi("40003", "Edit: Select all notes", "editor.select_all"),
    midi("40177", "Edit: Move notes up one semitone", "note.move").with(r#"{"pitch":1}"#),
    midi("40178", "Edit: Move notes down one semitone", "note.move").with(r#"{"pitch":-1}"#),
    midi("40179", "Edit: Move notes up one octave", "note.move").with(r#"{"pitch":12}"#),
    midi("40180", "Edit: Move notes down one octave", "note.move").with(r#"{"pitch":-12}"#),
    midi("41026", "Edit: Move notes up one semitone ignoring scale/key", "note.move").with(r#"{"pitch":1}"#),
    midi("41027", "Edit: Move notes down one semitone ignoring scale/key", "note.move").with(r#"{"pitch":-1}"#),
    midi("40183", "Edit: Move notes left one grid unit", "editor.nudge").with(r#"{"steps":-1}"#),
    midi("40184", "Edit: Move notes right one grid unit", "editor.nudge").with(r#"{"steps":1}"#),
    midi("40462", "Edit: Note velocity +01", "note.adjust_velocity").with(r#"{"by":1}"#),
    midi("40463", "Edit: Note velocity -01", "note.adjust_velocity").with(r#"{"by":-1}"#),
    midi("40464", "Edit: Note velocity +10", "note.adjust_velocity").with(r#"{"by":10}"#),
    midi("40465", "Edit: Note velocity -10", "note.adjust_velocity").with(r#"{"by":-10}"#),
    midi("40469", "Quantize notes position to grid", "editor.quantize"),
    midi("40009", "Quantize...", "editor.quantize").but("Moody quantizes at once, to the editor's grid"),
    midi("40055", "Edit: Mute events (toggle)", "note.toggle_mute"),
    midi("40046", "Edit: Split notes", "note.split"),
    midi("40456", "Edit: Join notes", "note.glue"),
    midi("40217", "Channel: Show all channels", "editor.channel").with(r#"{"channel":"all"}"#),
    midi("40218", "Channel: Show only channel 01", "editor.channel").with(r#"{"channel":"1"}"#),
    midi("40219", "Channel: Show only channel 02", "editor.channel").with(r#"{"channel":"2"}"#),
    midi("40220", "Channel: Show only channel 03", "editor.channel").with(r#"{"channel":"3"}"#),
    midi("40221", "Channel: Show only channel 04", "editor.channel").with(r#"{"channel":"4"}"#),
    midi("40222", "Channel: Show only channel 05", "editor.channel").with(r#"{"channel":"5"}"#),
    midi("40223", "Channel: Show only channel 06", "editor.channel").with(r#"{"channel":"6"}"#),
    midi("40224", "Channel: Show only channel 07", "editor.channel").with(r#"{"channel":"7"}"#),
    midi("40225", "Channel: Show only channel 08", "editor.channel").with(r#"{"channel":"8"}"#),
    midi("40226", "Channel: Show only channel 09", "editor.channel").with(r#"{"channel":"9"}"#),
    midi("40227", "Channel: Show only channel 10", "editor.channel").with(r#"{"channel":"10"}"#),
    midi("40413", "Navigate: Select next note", "editor.select_next"),
    midi("40414", "Navigate: Select previous note", "editor.select_previous"),
];

/// The line for `command` of `section`, if Moody has the action.
pub(crate) fn same(section: u32, command: &str) -> Option<&'static Same> {
    SAME.iter().find(|same| same.section == section && same.command == command)
}
