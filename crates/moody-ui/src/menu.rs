//! The menu bar's model (A-10): every action and window command under the menu of what it
//! works on, with its key, and whether it applies right now. Plain data, so a menu bar of
//! any kind can be hung on it; choosing an item is `App::run_menu`, which does what the
//! palette does.

use crate::app::App;
use crate::commands::{COMMANDS, Entry};
use crate::settings;
use serde_json::Value;

/// A menu of the menu bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub title: &'static str,
    pub items: Vec<MenuItem>,
}

/// A line of a menu.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuItem {
    /// `title` ends in "…" when choosing it asks for arguments first.
    Action {
        id: &'static str,
        title: String,
        shortcut: Option<String>,
        enabled: bool,
    },
    /// A line that opens more lines beside it. One level deep: its lines hold no submenu.
    Sub {
        title: &'static str,
        items: Vec<MenuItem>,
    },
    Separator,
}

impl MenuItem {
    /// The lines of `items`, those of a submenu in place of the line that opens it.
    pub fn flat(items: &[MenuItem]) -> Vec<&MenuItem> {
        items
            .iter()
            .flat_map(|item| match item {
                MenuItem::Sub { items, .. } => Self::flat(items),
                item => vec![item],
            })
            .collect()
    }
}

impl Menu {
    /// Its lines and those of its submenus, in the order they read.
    pub fn lines(&self) -> Vec<&MenuItem> {
        MenuItem::flat(&self.items)
    }
}

/// The lines of `ids`, a list with `-` for a separator and `›Title … ‹` for a submenu, made
/// by `line` (none for an id that is not offered). A submenu with no line is left out, and
/// separators are never first, last or doubled. In a submenu a title loses the prefix its
/// submenu says ("Drum map: rename" is "Rename" under Drum map).
pub(crate) fn tree(ids: &[&'static str], line: &mut dyn FnMut(&'static str) -> Vec<MenuItem>) -> Vec<MenuItem> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < ids.len() {
        let id = ids[at];
        at += 1;
        if id == "-" {
            out.push(MenuItem::Separator);
        } else if let Some(title) = id.strip_prefix(SUB) {
            let end = ids[at..].iter().position(|id| *id == END).map_or(ids.len(), |n| at + n);
            let mut items = tree(&ids[at..end], line);
            for item in &mut items {
                if let MenuItem::Action { title, .. } = item
                    && let Some((_, rest)) = title.split_once(": ")
                {
                    let mut chars = rest.chars();
                    *title = chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default();
                }
            }
            if items.iter().any(|item| matches!(item, MenuItem::Action { .. })) {
                out.push(MenuItem::Sub { title, items });
            }
            at = end + 1;
        } else {
            out.extend(line(id));
        }
    }
    tidy(&mut out);
    out
}

/// No separator first, last or after another.
fn tidy(items: &mut Vec<MenuItem>) {
    let mut kept: Vec<MenuItem> = Vec::with_capacity(items.len());
    for item in items.drain(..) {
        let sep = item == MenuItem::Separator;
        if sep && kept.last().is_none_or(|last| *last == MenuItem::Separator) {
            continue;
        }
        kept.push(item);
    }
    while kept.last() == Some(&MenuItem::Separator) {
        kept.pop();
    }
    *items = kept;
}

/// The menu whose lines belong to the application itself.
pub const APP: &str = "Moody";
/// The menu that helps to find things.
pub const HELP: &str = "Help";

/// The menus, and in each the groups of ids between separators, in the order they read.
/// Everything the palette lists but a setting must be here once (a test checks it); what
/// is not ends up in a menu of its own at the end, so it is never out of reach.
///
/// `"›Title"` opens a submenu of that title, one level deep, and `"‹"` ends it; inside one,
/// `"-"` is a separator. `SETS` and `ARRANGEMENTS` stand for the lines by name.
const MENUS: &[(&str, &[&[&str]])] = &[
    (
        "File",
        &[
            &["project.new", "project.open", "project.open_recent"],
            &[
                "›Templates",
                "project.save_template",
                "project.open_template",
                "project.remove_template",
                "-",
                "project.reveal_templates",
                "‹",
            ],
            &["project.save", "project.save_as", "project.save_version", "project.open_copy"],
            &["project.import"],
            &[
                "render.panel",
                "›Render",
                "render.master",
                "render.selected_stems",
                "render.preset",
                "render.start",
                "render.cancel",
                "-",
                "render.load_preset",
                "render.save_preset",
                "‹",
                "›Export MIDI",
                "render.midi_selected",
                "render.midi_project",
                "‹",
            ],
            &[
                "media.panel",
                "›Missing files",
                "media.find",
                "media.choose_find",
                "media.relink_found",
                "-",
                "media.choose",
                "media.relink",
                "media.cancel",
                "‹",
                "media.collect",
                crate::properties::SELECT_ITEMS,
                crate::properties::REVEAL,
            ],
            &["project.set_rate", "project.keep_history"],
            &["drum_maps.open_file"],
        ],
    ),
    (
        "Edit",
        &[
            &["edit.undo", "edit.redo", "edit.undo_steps", "edit.go_to_step", "edit.undo_alone", crate::historywindow::TOGGLE],
            &["select.all_items", "select.none", crate::commands::SELECT_STEP],
            &["snap.toggle"],
            &["range.set", "range.clear", "range.toggle", "range.from_selection", "range.from_section"],
            &["range.start_here", "range.end_here", "range.shift", crate::commands::NUDGE],
            &["range.cut", "range.copy", "range.paste", "range.delete_time", "range.insert_silence", "range.duplicate"],
        ],
    ),
    // Whole items, as the timeline shows them; what is inside one is the Editor's menu.
    (
        "Item",
        &[
            &["item.split_at_cursor", "item.split_at", "item.split_at_range", "item.glue"],
            &["item.remove_silence", "track.remove_silence"],
            &["item.duplicate", "item.duplicate_to"],
            &[
                "›Move and trim",
                "item.move_by",
                "item.trim_by",
                "item.trim_start_to_cursor",
                "item.trim_end_to_cursor",
                "item.slip_by",
                "‹",
                "›Gain and fades",
                "item.set_gain",
                "item.adjust_gain",
                crate::commands::NORMALISE,
                "item.set_gains",
                "item.even_out_levels",
                "-",
                "item.set_fade_in",
                "item.set_fade_out",
                "‹",
                "›Crossfades",
                "item.crossfade",
                "crossfade.set_length",
                "crossfade.set_shape",
                "crossfade.set",
                "‹",
                "›Transients",
                "transients.toggle",
                "item.set_transient_sensitivity",
                "-",
                "item.split_at_transients",
                "item.quantize_transients",
                "item.align_to_track",
                "item.slice_to_pads",
                "-",
                "cursor.next_transient",
                "cursor.previous_transient",
                "‹",
                "›Stretch and warp",
                "item.set_stretch",
                "item.toggle_varispeed",
                "-",
                "item.stretch_as_general",
                "item.stretch_as_voice",
                "item.stretch_as_chords",
                "-",
                "item.adjust_rate",
                "item.adjust_pitch",
                "item.set_pitch",
                "item.stretch_to",
                "-",
                "item.add_warp_marker",
                "item.move_warp_marker",
                "item.remove_warp_marker",
                "item.clear_warp",
                "‹",
            ],
            &["item.toggle_mute", "item.toggle_reverse", "item.rename", "item.set_timebase", crate::properties::PROPERTIES],
            &["item.render_in_place", "inplace.cancel"],
            &["item.add_midi"],
            &["item.delete"],
        ],
    ),
    // What is inside the item the Editor shows: MIDI (M5) and its controllers, and in an
    // audio item the gain line and the sung notes (16a).
    (
        "Editor",
        &[
            &["editor.select_all", crate::editor::INVERT, "editor.select_next", "editor.select_previous"],
            &["editor.nudge", "editor.quantize", crate::editor::INSERT_NOTE, crate::editor::TOGGLE_STEP],
            &[
                "›Trackpad",
                crate::editor::TRACKPAD_VIEW,
                crate::editor::TRACKPAD_PLAY,
                crate::editor::TRACKPAD_SET_PADS,
                crate::editor::TRACKPAD_LAYOUT,
                crate::editor::TRACKPAD_SET_PAD,
                crate::editor::TRACKPAD_OCTAVE,
                crate::editor::TRACKPAD_HELD,
                crate::editor::TRACKPAD_MOVES,
                "‹",
            ],
            &[crate::editor::TO_ITEM, crate::editor::ZOOM_PITCH, crate::editor::NEXT_ITEM, crate::editor::PREVIOUS_ITEM],
            &[
                "›Notes",
                "note.add",
                "note.add_many",
                "note.step",
                "note.select",
                "-",
                "note.cut",
                "note.copy",
                "note.paste",
                "note.duplicate",
                "note.duplicate_to",
                "note.delete",
                "‹",
                "›Change notes",
                "note.move",
                "note.resize",
                "note.stretch",
                "note.strum",
                "note.quantize",
                "note.transpose",
                "-",
                "note.split",
                "note.glue",
                "note.toggle_mute",
                "-",
                "note.set_channel",
                "‹",
                "›Velocity",
                "note.set_velocity",
                "note.adjust_velocity",
                "note.level_velocity",
                "note.tilt_velocity",
                "‹",
                "›Controller events",
                "control.add",
                "control.draw",
                "control.select",
                "control.delete",
                "control.move",
                "control.set_value",
                "-",
                "control.cut",
                "control.copy",
                "control.paste",
                "-",
                "control.to_automation",
                "‹",
            ],
            &[
                "›Grid",
                crate::editor::GRID,
                crate::editor::DIVISION,
                crate::editor::TUPLET,
                "‹",
                "›Channel",
                crate::editor::CHANNEL,
                crate::editor::NEXT_CHANNEL,
                crate::editor::PREVIOUS_CHANNEL,
                "-",
                crate::editor::FAINT,
                "‹",
                "›Lanes",
                crate::editor::LANE,
                crate::editor::ADD_LANE,
                crate::editor::REMOVE_LANE,
                crate::editor::RENAME_LANE,
                "‹",
                "›Drum map",
                crate::editor::MOVE_ROW,
                crate::editor::RENAME_ROW,
                crate::editor::SET_PITCH,
                crate::editor::ADD_ROW,
                crate::editor::REMOVE_ROW,
                "-",
                crate::editor::MAP_COPY,
                crate::editor::MAP_FROM_NOTES,
                crate::editor::MAP_RENAME,
                crate::editor::MAP_DELETE,
                "‹",
            ],
            &[
                "›Gain line",
                "item.add_gain_point",
                "item.move_gain_point",
                "item.remove_gain_point",
                "item.set_gain_line",
                "item.clear_gain_line",
                "item.even_out_words",
                "-",
                "item.raise_gain_over",
                "item.reset_gain_over",
                "item.mute_gain_over",
                "‹",
                "›Sung notes",
                "pitch.set_notes",
                "pitch.shift_notes",
                "pitch.shift_formants",
                "pitch.move_notes",
                "pitch.adjust_ends",
                "pitch.as_sung",
                "pitch.correct",
                "-",
                "pitch.split_note",
                "pitch.join_notes",
                "pitch.move_cut",
                "pitch.stretch_note",
                "-",
                "editor.vibrato",
                "editor.ends",
                "‹",
                "›Drums that follow",
                "follow.new",
                "follow.set_source",
                "-",
                "follow.set_point",
                "follow.shift_points",
                "follow.set_tightness",
                "follow.set_piece",
                "follow.set_fills",
                "follow.set_swing",
                "-",
                "follow.another_take",
                "follow.keep_notes",
                "‹",
            ],
        ],
    ),
    (
        "Track",
        &[
            &["track.add", "track.add_instrument", "›Tracks from…", "track.add_from_preset", "track.import", "‹"],
            &["track.select_previous", "track.select_next"],
            &["track.rename", "track.set_colour", "track.set_gain", "track.set_pan"],
            &[
                "track.toggle_mute",
                "track.toggle_solo",
                "track.solo_alone",
                "track.toggle_arm",
                "track.toggle_phase",
                "track.unmute_all",
                "track.unsolo_all",
            ],
            &[
                "›Inputs and outputs",
                "track.set_input",
                "track.set_no_input",
                "track.toggle_monitor",
                "track.set_midi_input",
                "track.set_drum_map",
                "track.set_pads",
                "-",
                "track.set_output",
                "track.set_format",
                "track.set_midi_output",
                "track.set_device_map",
                "track.name_controller",
                "‹",
                "›Fx and plug-ins",
                "fx.add",
                "fx.toggle_chain_bypass",
                crate::midi::GIVE_INSTRUMENT,
                "send.add",
                "master.set_gain",
                "track.adjust_gain",
                "-",
                "track.open_instrument",
                crate::midi::HIDE_SILENT,
                crate::mixer::TOGGLE_WINDOWS,
                "fx.close_editors",
                "-",
                "plugins.rescan",
                "‹",
                "›Freeze",
                "track.freeze",
                "track.unfreeze",
                "track.toggle_freeze",
                "freeze.cancel",
                "‹",
                "›Presets",
                "track.save_preset",
                "track.apply_preset",
                "track.remove_preset",
                "‹",
                "›Folders",
                "track.move",
                "track.move_into",
                "track.move_out",
                "track.move_to",
                "-",
                "track.toggle_folded",
                "track.toggle_edit_as_one",
                "‹",
                "›Edit groups",
                "group.toggle",
                "group.remove_tracks",
                "group.rename",
                "group.toggle_suspended",
                "‹",
            ],
            &["track.duplicate", "track.duplicate_empty"],
            &["track.delete"],
        ],
    ),
    (
        "Takes",
        &[
            &["track.toggle_open", "lanes.toggle", "lanes.toggle_all"],
            &["lane.rename", "lane.move", "lane.move_item", "lane.copy_item", "lane.audition"],
            &["lanes.activate", "lanes.choose", "lanes.move_cut", "lanes.set_cut_fade"],
            &["item.flatten", "lanes.clean_up"],
        ],
    ),
    (
        "Automation",
        &[
            &["automation.toggle"],
            &["automation.add", "automation.set_mode"],
            &["automation.clear_range", "automation.move_range"],
            &[crate::commands::SET_POINT_VALUES],
        ],
    ),
    (
        "Song",
        &[
            &[
                "›Tempo",
                "tempo.set",
                "tempo.tap",
                "tempo.move_point",
                "tempo.remove_point",
                "-",
                "tempo.fit_to_take",
                "tempo.fit_to_take_half",
                "tempo.fit_to_take_double",
                "tempo.fit_to_take_steady",
                "tempo.fit_to_take_later",
                "‹",
                "›Time signature",
                "tempo.set_signature",
                "tempo.move_signature",
                "tempo.remove_signature",
                "‹",
                "›Key",
                "key.set",
                "key.move",
                "key.remove",
                "‹",
            ],
            &[
                "section.add",
                "marker.add",
                "cursor.next_section",
                "cursor.previous_section",
                crate::commands::QUEUE,
                "›Section",
                "section.rename",
                "section.set_colour",
                "section.move",
                "section.resize",
                "section.remove",
                "-",
                "section.move_to",
                "section.move_earlier",
                "section.move_later",
                "section.duplicate",
                "section.delete_time",
                "‹",
            ],
            // Other orders to play the sections in (O-3); the arrangements follow, each by name.
            &[
                "arrangement.panel",
                "›Arrangement",
                "arrangement.choose",
                "arrangement.show",
                crate::arrangements::NEXT,
                crate::arrangements::PREVIOUS,
                "arrangement.new",
                "arrangement.duplicate",
                "arrangement.rename",
                "arrangement.delete",
                "-",
                "arrangement.add_entry",
                "arrangement.remove_entry",
                "arrangement.move_entry",
                "arrangement.set_repeats",
                "arrangement.apply",
                "-",
                ARRANGEMENTS,
                "‹",
            ],
            &[
                "click.toggle",
                "›Click",
                "click.add_region",
                "click.set_pattern",
                "-",
                "click.panel",
                "click.set_bar",
                "click.spread_bar",
                "click.reset_pitches",
                "click.reset_bar",
                "‹",
            ],
            // Conversations on the song's things and its time (O-1).
            &[
                "comment.add",
                "›Comments",
                "comment.reply",
                "comment.edit",
                "comment.resolve",
                "comment.reopen",
                "comment.delete",
                "-",
                "comment.next",
                "comment.previous",
                "‹",
            ],
            &[
                "›Assistant",
                "assistant.panel",
                "-",
                "assistant.new",
                "assistant.show",
                "assistant.use",
                "assistant.rename",
                "assistant.set_format",
                "assistant.set_address",
                "assistant.set_model",
                "assistant.test",
                "assistant.remove",
                "‹",
            ],
        ],
    ),
    (
        "Transport",
        &[
            &[
                "transport.toggle_play",
                "transport.toggle_record",
                "transport.stop_and_return",
                "transport.toggle_loop",
                crate::topbar::PRE_ROLL,
            ],
            &["transport.capture"],
            &[
                "›Move cursor",
                "cursor.set",
                "cursor.to_bar",
                "cursor.move_by",
                "cursor.move_by_bars",
                crate::commands::STEP,
                "cursor.to_range_start",
                "cursor.to_end",
                "cursor.to_section",
                "cursor.next_edge",
                "cursor.previous_edge",
                crate::commands::NEXT_ZERO,
                crate::commands::PREVIOUS_ZERO,
                "‹",
            ],
            &[
                "audio.panel",
                "›Audio device",
                "audio.choose_output",
                "audio.choose_input",
                "audio.set_rate",
                "audio.set_buffer",
                "-",
                "audio.render_ahead",
                "audio.when_stopped",
                "-",
                "audio.measure_latency",
                "‹",
                "›Monitors",
                "monitor.toggle_dim",
                "monitor.toggle_mono",
                "monitor.toggle_swap",
                "monitor.toggle_mute",
                "monitor.set_level",
                "-",
                "monitor.add_fx",
                "monitor.remove_fx",
                "monitor.toggle_fx_bypass",
                "‹",
            ],
            // Only on the simulated device.
            &["›Simulated device", "sim.unplug", "sim.unplug_input", "sim.plug", "‹"],
        ],
    ),
    (
        "View",
        &[
            &["view.toggle_mixer", "view.toggle_editor", crate::commands::MIXER_SHOWS, crate::commands::SHOW_PATH],
            &[crate::inspector::COMMAND, crate::tracklist::COMMAND, crate::commentlist::WINDOW],
            &[
                "›Layout",
                crate::layouts::CHOOSE,
                crate::layouts::UPDATE,
                crate::layouts::SAVE,
                crate::layouts::DELETE,
                crate::layouts::RESTORE,
                "‹",
                "›Panels",
                crate::panelwindow::UNDOCK,
                crate::panelwindow::DOCK,
                "‹",
                "›Global lanes",
                crate::lanes::TOGGLE_LANE,
                crate::lanes::TOGGLE_ALL,
                "‹",
                crate::commentlist::TOGGLE,
            ],
            &[
                "view.zoom_in",
                "view.zoom_out",
                "view.zoom_tracks_in",
                "view.zoom_tracks_out",
                crate::commands::TO_CURSOR,
                crate::commands::ZOOM_TO,
                crate::commands::TRACK_HEIGHTS,
                crate::commands::SCROLL,
            ],
            // Which tracks are shown (T-10, T-8); the sets follow, each by name.
            &[
                "›Tracks shown",
                "track.hide",
                "track.show",
                "track.show_only",
                "track.show_all",
                "track.toggle_hidden",
                "‹",
                "›Visibility sets",
                "set.save",
                "set.recall",
                "set.update",
                "set.rename",
                "set.delete",
                "-",
                SETS,
                "‹",
            ],
            &["theme.toggle", "view.toggle_full_screen"],
        ],
    ),
    // The macros of the user's file follow the line that opens it.
    ("Macros", &[&["macros.open_file"]]),
    // On macOS its lines go into the application's own menu: About Moody in place of the
    // system's own panel, then Settings… where it belongs (A-14).
    (APP, &[&["about.open"], &["settings.open"]]),
    // The system puts its search of all menus at the top of this one (A-14).
    (
        HELP,
        &[
            &["palette.open"],
            &["settings.open_file", "keymap.open_file"],
            &[crate::reaper::FROM_REAPER, crate::reaper::SAVE_SCRIPT],
            &[crate::updates::NEWS, crate::updates::CHECK],
            &[crate::feedback::OPEN, crate::about::SHOW_LOGS, crate::reports::SEND, crate::reports::DISCARD],
        ],
    ),
];

/// Where the visibility sets and the arrangements go in `MENUS`, each by name.
const SETS: &str = "@sets";
const ARRANGEMENTS: &str = "@arrangements";
/// What opens and ends a submenu in `MENUS` and in the context menus' lists.
pub(crate) const SUB: char = '›';
pub(crate) const END: &str = "‹";

/// Actions that work on one fx or send, named by its id: they are reached from the thing
/// itself, a mixer strip and its context menu (A-11), which give the id, and from the
/// palette. A line of the menu bar has no such target, so they are not in it; they count
/// as placed, so that "More" stays for what has no home.
pub const IN_PLACE: &[&str] = &[
    // An offline item's file: its menu and its File block.
    crate::mediapanel::FIND_FILE,
    "fx.remove",
    "fx.replace",
    "fx.move",
    "fx.copy",
    "fx.toggle_bypass",
    "fx.set_param",
    "fx.set_params",
    "fx.set_file",
    // A pedal board's graph, named by the board's id: reached from the board's window.
    "board.add_node",
    "board.remove_node",
    "board.move_node",
    "board.connect",
    "board.disconnect",
    "board.wire",
    "board.unwire",
    "board.connect_midi",
    "board.disconnect_midi",
    "board.toggle_node",
    "board.toggle_exposed",
    "board.rename_exposed",
    "board.tie_midi",
    "board.untie_midi",
    "board.set_midi_range",
    // A drum machine's pads, named by its id: reached from its face and a pad's menu.
    "drums.set_pad_sound",
    "drums.rename_pad",
    "drums.set_pad_key",
    "drums.set_pad_choke",
    "drums.clear_pad",
    "drums.fill_pads",
    "drums.pad_to_track",
    "drums.pad_to_kit",
    "drums.set_kit",
    "send.remove",
    "send.set_level",
    "send.toggle_pre",
    "send.toggle_mute",
    // An automation lane, named by its id, and its points: reached from the lane itself,
    // its context menu and the palette.
    "automation.remove",
    "automation.rename",
    "automation.toggle_bypass",
    "automation.hide",
    "automation.show",
    "automation.set_target",
    "automation.to_items",
    "automation.add_point",
    "automation.set_point",
    "automation.move_points",
    "automation.set_bend",
    "automation.lift_points",
    "automation.shape_points",
    "automation.set_values",
    "automation.delete_points",
    "automation.write",
    // What a press and a swipe over M, S and R set, named by their tracks: reached from
    // the buttons and the palette; the menus have the toggles.
    "track.set_mute",
    "track.set_solo",
    "track.set_arm",
    "track.set_monitor",
];

/// Titles that would read the same as another line of the menus.
const RETITLED: &[(&str, &str)] = &[
    ("item.duplicate_to", "Duplicate items to a place"),
    ("note.duplicate_to", "Duplicate notes to a place"),
    // Under Editor › Grid and Editor › Lanes.
    (crate::editor::GRID, "Grid"),
    (crate::editor::LANE, "What a lane shows: velocity, a CC, the bend or the pressure"),
];

impl App {
    /// The line of the palette for `id`, or the command that only keys and menus reach.
    pub(crate) fn entry_of(&self, id: &str) -> Option<Entry> {
        let listed = self.entries().into_iter().find(|entry| entry.id == id);
        listed.or_else(|| {
            let c = COMMANDS.iter().find(|c| c.id == id && c.id != crate::commands::GLIDE && self.offers(c))?;
            Some(Entry { id: c.id, title: c.title, also: c.also, params: c.params, enabled: true, via: None })
        })
    }

    /// The line of a menu that runs `entry` given `given`: its title says whether choosing
    /// it asks for more.
    pub(crate) fn menu_item(&self, entry: &Entry, given: &Value) -> MenuItem {
        let asks = entry.params.iter().any(|p| p.default.is_none() && given.get(p.name).is_none());
        let title = RETITLED.iter().find(|(id, _)| *id == entry.id).map_or(entry.title, |(_, title)| title);
        MenuItem::Action {
            id: entry.id,
            // A title that already ends in "…" says so itself.
            title: if asks && !title.ends_with('…') { format!("{title}…") } else { title.to_string() },
            shortcut: self.key_label(entry.id),
            enabled: entry.enabled,
        }
    }

    /// The menu bar: every action and window command once, grouped by what it works on.
    /// Settings are not here; the files that hold them are.
    pub fn menus(&self) -> Vec<Menu> {
        let entries = self.entries();
        let find = |id: &str| entries.iter().copied().find(|e| e.id == id).or_else(|| self.entry_of(id));
        let (sets, arrangements) = (self.set_entries(), self.arrangement_entries());
        let mut placed: Vec<&str> = Vec::new();
        placed.extend(sets.iter().chain(&arrangements).map(|entry| entry.id));
        let mut menus = Vec::new();
        for (title, groups) in MENUS {
            let mut items = Vec::new();
            for group in *groups {
                let by_name = |list: &[Entry]| list.iter().map(|entry| self.menu_item(entry, &Value::Null)).collect();
                let lines = tree(group, &mut |id| match id {
                    SETS => by_name(&sets),
                    ARRANGEMENTS => by_name(&arrangements),
                    id => find(id).map(|entry| self.menu_item(&entry, &Value::Null)).into_iter().collect(),
                });
                placed.extend(group.iter());
                if !lines.is_empty() {
                    if !items.is_empty() {
                        items.push(MenuItem::Separator);
                    }
                    items.extend(lines);
                }
            }
            if *title == "Macros" {
                let macros = self.macro_entries();
                if !macros.is_empty() {
                    items.push(MenuItem::Separator);
                }
                items.extend(macros.iter().map(|entry| self.menu_item(entry, &Value::Null)));
                placed.extend(macros.iter().map(|entry| entry.id));
            }
            menus.push(Menu { title, items });
        }
        placed.extend(IN_PLACE);
        let left: Vec<MenuItem> = entries
            .iter()
            .filter(|e| settings::by_id(e.id).is_none() && !placed.contains(&e.id))
            .map(|e| self.menu_item(e, &Value::Null))
            .collect();
        if !left.is_empty() {
            menus.push(Menu { title: "More", items: left });
        }
        menus
    }

    /// Chooses `id` in a menu: what the palette does with it, so a line that needs
    /// arguments opens the palette on it, and one that is run is among the recent.
    pub fn run_menu(&mut self, id: &str) {
        self.run_menu_with(id, Value::Null);
    }

    /// As `run_menu`, with arguments the menu already knows.
    pub fn run_menu_with(&mut self, id: &str, given: Value) {
        let Some(entry) = self.entry_of(id) else { return };
        self.context = None;
        self.run_or_ask(entry, given);
    }
}
