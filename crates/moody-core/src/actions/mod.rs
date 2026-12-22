//! The action registry (A-1): every operation a user can perform, with an id, a title,
//! the contexts it applies in and typed arguments. Key bindings, the palette, macros and
//! scripts all go through these.

use crate::Error;
use crate::args::{Args, Param};
use crate::crossfade::{MAX_PARAM, settle};
use crate::session::{Placed, Session, Txn};
use crate::takes::{fade_bend, fade_of, fade_shape};
mod click;
mod items;
mod sections;
mod tracks;
mod view;

pub(crate) use items::source_secs;
pub use sections::retime;
pub(crate) use tracks::{each_track, new_track_slot, toggle_tracks};

// Used across the subjects.
use items::each_item;
pub(crate) use items::lands as split_lands;
use sections::{bar_and_beat, section_target};
use tracks::{parse_colour, step_track};

use moody_model::{
    BarClick, ClickPattern, ClickSound, Colour, Content, Input, Item, ItemId, LaneId, MAX_CLICK_PITCH, MAX_SUBDIVISION,
    MIN_ITEM_LEN, Op, Parent, Section, SectionId, Signature, TempoMap, TempoPoint, Timebase, Track, TrackId, TrackProps,
    TrackSlot,
};

/// Where an action makes sense. Key bindings are resolved per context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Global,
    Timeline,
    /// The lower zone's MIDI editor, while the last press was in it (DESIGN §10).
    MidiEditor,
}

#[derive(Clone, Copy)]
pub enum Run {
    /// Changes the document or the view inside a transaction: one undo step.
    Edit(fn(&mut Txn, &Args) -> Result<(), Error>),
    /// Works on the session itself (undo, redo) and makes no undo step of its own.
    Direct(fn(&mut Session, &Args) -> Result<(), Error>),
}

#[derive(Clone, Copy)]
pub struct ActionDef {
    /// Stable, used in key maps and scripts: `"item.split_at_cursor"`.
    pub id: &'static str,
    /// Shown in the palette and as the undo step's name.
    pub title: &'static str,
    /// Other words someone might look for it under, separated by commas: "new track,
    /// create". The palette matches on these too.
    pub also: &'static str,
    pub contexts: &'static [Context],
    pub params: &'static [Param],
    pub enabled: fn(&Session) -> bool,
    pub run: Run,
}

pub(crate) const GLOBAL: &[Context] = &[Context::Global];
pub(crate) const TIMELINE: &[Context] = &[Context::Timeline];

pub(crate) const fn edit(
    id: &'static str,
    title: &'static str,
    contexts: &'static [Context],
    params: &'static [Param],
    enabled: fn(&Session) -> bool,
    run: fn(&mut Txn, &Args) -> Result<(), Error>,
) -> ActionDef {
    ActionDef { id, title, also: "", contexts, params, enabled, run: Run::Edit(run) }
}

pub fn standard() -> Vec<ActionDef> {
    let mut actions: Vec<ActionDef> = MODULES.iter().flat_map(|(defs, _)| defs()).collect();
    for action in &mut actions {
        let also = ALSO.iter().chain(MODULES.iter().flat_map(|(_, also)| also.iter())).find(|(id, _)| *id == action.id);
        action.also = also.map_or("", |(_, words)| words);
    }
    actions
}

/// Every subject's actions in the order the palette lists them, each with the other names
/// it keeps beside them (most are in `ALSO` here). A new module of actions is a line here.
#[allow(clippy::type_complexity)]
const MODULES: &[(fn() -> Vec<ActionDef>, &[(&str, &str)])] = &[
    (view::actions, &[]),
    (sections::actions, &[]),
    (items::actions, &[]),
    (tracks::actions, &[]),
    (click::actions, &[]),
    (crate::takes::actions, &[]),
    (crate::crossfade::actions, &[]),
    (crate::mix::actions, &[]),
    (crate::replace::actions, crate::replace::ALSO),
    (crate::board::actions, &[]),
    (crate::drums::actions, crate::drums::ALSO),
    (crate::presets::actions, crate::presets::ALSO),
    (crate::automation::actions, &[]),
    (crate::ripple::actions, crate::ripple::ALSO),
    (crate::visibility::actions, &[]),
    (crate::arrangements::actions, crate::arrangements::ALSO),
    (crate::transients::actions, &[]),
    (crate::levels::actions, &[]),
    (crate::silence::actions, crate::silence::ALSO),
    (crate::reverse::actions, &[]),
    (crate::groups::actions, crate::groups::ALSO),
    (crate::midi::actions, crate::midi::ALSO),
    (crate::follow::actions, crate::follow::ALSO),
    (crate::item_controls::actions, crate::item_controls::ALSO),
    (crate::warp::actions, crate::warp::ALSO),
    (crate::gain::actions, crate::gain::ALSO),
    (crate::pitch::actions, crate::pitch::ALSO),
    (crate::quantize::actions, crate::quantize::ALSO),
    (crate::align::actions, crate::align::ALSO),
    (crate::free::actions, crate::free::ALSO),
    (crate::controllers::actions, crate::controllers::ALSO),
    (crate::comments::actions, crate::comments::ALSO),
];

// What the actions of every subject take.
const RANGE: &[Param] = &[
    Param::num("start", "Where the range starts, seconds", None),
    Param::num("end", "Where the range ends, seconds; after the start", None),
];
const STEPS: &[Param] = &[Param::num("steps", "How many steps to take back, the last first", None)];
const GO_TO_STEP: &[Param] =
    &[Param::num("step", "How many steps of the history to leave done, the oldest first; 0 is the start", None)];
const UNDO_ALONE: &[Param] = &[
    Param::num("step", "Which step of the history, counted from 1 at the oldest", None),
    Param::flag("later", "Take back with it the later steps that changed the same things", Some(false)),
];
const SECONDS: &[Param] = &[Param::num("seconds", "Distance in seconds; negative is earlier", None)];
const DB: &[Param] = &[Param::num("db", "Level in decibels", None)];
const PAN: &[Param] = &[Param::num("pan", "-1 is hard left, 0 the middle, 1 hard right", None)];
const NAME: &[Param] = &[Param::text("name", "The new name", None)];
const BARS: &[Param] = &[
    Param::num("bars", "Bars to move; negative is earlier", None),
    Param::num("grace", "Moving back, how many seconds past a bar line still count as on it", Some(0.0)),
];
const AT: &[Param] = &[Param::num("seconds", "Position on the timeline", None)];
const NTH: &[Param] = &[Param::num("n", "Which, counted from 1 at the start of the song", None)];
const SHIFT_RANGE: &[Param] = &[
    Param::num("lengths", "By its own length, so many times; negative is earlier", Some(0.0)),
    Param::num("seconds", "And by so many seconds", Some(0.0)),
];
const ADD: &[Param] = &[Param::flag("add", "Keep the tracks selected so far", Some(false))];
const FADE: &[Param] = &[
    Param::num("seconds", "Fade length", None),
    Param::text(
        "shape",
        "\"logarithmic\", \"equal_power\", \"linear\", \"s_curve\" or one of Reaper's (\"reaper_linear\", \"reaper_fast_start\", \"reaper_slow_start\", \"reaper_s_curve\", \"reaper_steep\", \"reaper_equal_power\"); empty keeps the one it has, or takes logarithmic for a fade that had no length",
        Some(""),
    ),
    Param::num(
        "bend",
        "How the curve bends, -1 to 1: positive rises sooner, negative later; absent keeps the bend it has",
        Some(f64::NAN),
    ),
];
const TRACK_NAME: &[Param] = &[Param::text("name", "Name; empty numbers the track", Some(""))];
const FOLLOW: Param = Param::flag("automation", "The automation of the track goes with items moved along it", Some(true));
const MOVE: &[Param] = &[
    Param::num("seconds", "Distance in seconds; negative is earlier", Some(0.0)),
    Param::num("tracks", "Tracks down; negative is up", Some(0.0)),
    MAX_PARAM,
    FOLLOW,
];
// A copy leaves what it lands on as it is: the originals are never cut back.
const COPY: &[Param] = &[
    Param::num("seconds", "Distance in seconds; negative is earlier", Some(0.0)),
    Param::num("tracks", "Tracks down; negative is up", Some(0.0)),
    FOLLOW,
];
const DUPLICATE: &[Param] = &[FOLLOW];
const COLOUR: &[Param] = &[Param::text("colour", "A colour as #rrggbb, or none for the automatic one", None)];
const PLACES: &[Param] = &[Param::num("by", "Places to move; negative is up", None)];
const PARENT: &[Param] = &[Param::text("parent", "The folder's track id", None)];
const MOVE_TO: &[Param] = &[
    Param::text("parent", "The folder's track id; empty is the top level", Some("")),
    Param::num("index", "Place among its tracks once the moved ones are out; negative is last", Some(-1.0)),
];
const TRACK_OPT: &[Param] = &[Param::text("track", "A track's id; empty is the selected tracks", Some(""))];
const TRIM: &[Param] = &[
    Param::num("start", "Seconds to move the start; negative extends", Some(0.0)),
    Param::num("end", "Seconds to move the end; positive extends", Some(0.0)),
    MAX_PARAM,
];
const CROSSFADE: &[Param] = &[MAX_PARAM];
const ARM: &[Param] = &[Param::text("track", "A track's id; empty is the selected tracks", Some(""))];
const INPUT: &[Param] = &[
    Param::num("first", "The first device input to record, counted from 1", None),
    Param::num("count", "How many inputs: 1 is mono, 2 is stereo", Some(1.0)),
];
const CURSOR_BAR: &str = "Bar, counted from 1 as on the ruler; 0 is the bar of the cursor";
const AT_BAR: &[Param] = &[Param::num("at_bar", CURSOR_BAR, Some(0.0))];
const TO_BAR: &[Param] = &[Param::text("bar", "A bar counted from 1 as on the ruler, or bar.beat: 17, 17.3", None)];
const TEMPO: &[Param] = &[
    Param::num("bpm", "Quarter notes per minute", None),
    Param::num("at_bar", CURSOR_BAR, Some(0.0)),
    Param::flag("ramp", "Change evenly from here to the next tempo, rather than at once", Some(false)),
    Param::flag(
        "per_second",
        "With ramp: evenly per second (a straight line against time, as in Reaper), not per beat",
        Some(false),
    ),
];
const SIGNATURE: &[Param] = &[
    Param::num("beats_per_bar", "Beats in a bar: the upper number", None),
    Param::num("beat_unit", "The note that is one beat: the lower number", None),
    Param::num("at_bar", CURSOR_BAR, Some(0.0)),
];
const MOVE_SIGNATURE: &[Param] = &[
    Param::num("from_bar", "The bar the signature is at, counted from 1", None),
    Param::num("to_bar", "The bar it goes to, counted from 1", None),
];
const MOVE_POINT: &[Param] = &[
    Param::num("from_bar", "The bar the tempo point is at, counted from 1", None),
    Param::num("to_bar", "The bar it goes to, counted from 1; the first point stays at bar 1", None),
    Param::num("bpm", "Quarter notes per minute it has afterwards", None),
];
const TIMEBASE: &[Param] = &[Param::text("timebase", "\"musical\" keeps items at their beat, \"absolute\" at their time", None)];
const CLICK_BARS: &[Param] = &[Param::num("bars", "Length in bars", Some(8.0))];
const PATTERN: &[Param] = &[
    Param::num("subdivision", "Clicks per beat: 1 on the beat, 2 for eighths in 4/4", Some(1.0)),
    Param::text("sound", "\"beep\", \"block\" or \"rim\"", Some("beep")),
    Param::text("accents", "Levels from 0 to 1 of the clicks in a bar, by commas; empty for the default", Some("")),
    Param::text("pitches", PITCHES, Some("")),
];
const PITCHES: &str =
    "Semitones from the sound's own pitch, -12 to 12, of the clicks in a bar, by commas; - for none, empty for those they have";
const CLICK_BAR: &[Param] = &[
    Param::num("at_bar", CURSOR_BAR, Some(0.0)),
    Param::num("subdivision", "Clicks per beat in this bar; 0 keeps what it has", Some(0.0)),
    Param::text("levels", "Levels from 0 (silent) to 1 (accent) of its clicks, by commas; empty for the default", Some("")),
    Param::text("pitches", PITCHES, Some("")),
];
const SECTION: &[Param] = &[Param::text("id", "A section's id; empty is the one under the cursor", Some(""))];
const SECTION_NAME: &[Param] = &[
    Param::text("id", "A section's id; empty is the one under the cursor", Some("")),
    Param::text("name", "The new name", None),
];
const SECTION_COLOUR: &[Param] = &[
    Param::text("id", "A section's id; empty is the one under the cursor", Some("")),
    Param::text("colour", "A colour as #rrggbb, or none for the automatic one", None),
];
const PROJECT_RATE: &[Param] =
    &[Param::text("rate", "Hz or kHz: 48000, 44.1; \"files\" is the rate most of the project's audio files have", None)];
const KEEP_HISTORY: &[Param] =
    &[Param::text("steps", "How many undo steps are kept with the project; \"off\" keeps none, \"default\" 2 000", None)];
const SECTION_ADD: &[Param] = &[
    Param::text("name", "Name; empty numbers the section", Some("")),
    Param::num("at_bar", CURSOR_BAR, Some(0.0)),
    Param::num(
        "bars",
        "Length in bars; 0 runs to the next edge of a section, or 8 bars, or over the range if one is set",
        Some(0.0),
    ),
    Param::text("colour", "A colour as #rrggbb; empty is the automatic one", Some("")),
];
const MARKER_ADD: &[Param] = &[Param::text("name", "Name; empty numbers the marker", Some(""))];
const SECTION_MOVE: &[Param] = &[Param::text("id", "The section", None), Param::num("start", "Where it starts, seconds", None)];
const SECTION_RESIZE: &[Param] = &[
    Param::text("id", "The section", None),
    Param::num("start", "Where it starts, seconds", None),
    Param::num("len", "How long it is, seconds", None),
];

/// The other names of the actions (see `ActionDef::also`), kept together so that they
/// read as one vocabulary.
const ALSO: &[(&str, &str)] = &[
    ("edit.undo", "revert, step back"),
    ("edit.undo_steps", "undo history, go back, revert several"),
    ("edit.go_to_step", "undo history, jump to step, go back to, revert to, history window"),
    ("edit.undo_alone", "selective undo, take back one step, revert one change, undo that only"),
    ("edit.redo", "step forward, again"),
    ("cursor.set", "go to time, jump to time, playhead, position, seconds"),
    ("cursor.to_bar", "go to, goto, go to bar, jump to, locate, playhead, position, beat"),
    ("cursor.move_by", "nudge playhead, seek"),
    ("cursor.to_end", "end of project, end of song, go to end, playhead, last item"),
    ("cursor.to_section", "go to marker, marker number, numbered marker, section number, jump"),
    ("cursor.next_edge", "next item edge, item start, item end, jump, playhead"),
    ("cursor.previous_edge", "previous item edge, item start, item end, jump, playhead"),
    ("range.start_here", "loop start, set loop in, in point, time selection start, punch in"),
    ("range.end_here", "loop end, set loop out, out point, time selection end, punch out"),
    ("range.shift", "move range, next take, shift time selection, nudge range, loop next"),
    ("cursor.move_by_bars", "playhead, next bar, previous bar, jump"),
    ("cursor.to_range_start", "playhead, go to range, selection start, punch in"),
    ("range.set", "time selection, loop region, punch region"),
    ("range.clear", "remove range, deselect range, no range"),
    ("range.toggle", "disable range, deactivate, bypass, hide range"),
    ("range.from_selection", "time selection, loop items, punch items"),
    ("range.from_section", "region, selected region, loop section, loop region, time selection"),
    ("select.all_items", "everything"),
    ("select.none", "deselect, clear selection, unselect"),
    ("track.select_next", "track below, down, move selection, add track to selection, extend"),
    ("track.select_previous", "track above, up, move selection, add track to selection, extend"),
    ("section.add", "verse, chorus, intro, part, region, arrangement, structure"),
    ("marker.add", "locator, flag, cue, bookmark, memo"),
    ("section.rename", "name, label, title, verse, chorus"),
    ("section.set_colour", "color, paint, tint, hue"),
    ("section.remove", "delete section, delete marker, erase"),
    ("section.move", "shift section, nudge section, marker"),
    ("section.resize", "lengthen, shorten, crop section"),
    ("cursor.next_section", "next marker, jump, playhead, verse, chorus"),
    ("cursor.previous_section", "previous marker, jump, playhead, verse, chorus"),
    ("item.split_at_cursor", "cut, slice, razor"),
    ("item.split_at_range", "cut at time selection, razor edit, cut out, isolate, slice at range"),
    ("item.split_at", "cut, slice"),
    ("item.delete", "remove, erase, clear"),
    ("item.move_by", "nudge, shift"),
    ("item.duplicate", "copy, clone, repeat"),
    ("item.duplicate_to", "copy to, alt drag, clone to"),
    ("item.glue", "join, merge, heal"),
    ("item.trim_start_to_cursor", "crop, cut the start"),
    ("item.trim_end_to_cursor", "crop, cut the end"),
    ("item.trim_by", "crop, resize, shorten, lengthen"),
    ("item.slip_by", "slide audio, offset"),
    ("item.set_gain", "volume, level, loudness"),
    ("item.adjust_gain", "volume, level, louder, quieter"),
    ("item.set_fade_in", "ramp up, fade shape, fade curve, bend, logarithmic, equal power, linear, s-curve, ease"),
    ("item.set_fade_out", "ramp down, fade shape, fade curve, bend, logarithmic, equal power, linear, s-curve, ease"),
    ("item.toggle_mute", "silence, disable, enable"),
    ("item.rename", "name, label, title"),
    ("item.set_timebase", "musical, absolute, follow tempo, lock to time"),
    ("project.keep_history", "undo history, save history, history size, steps kept, project settings"),
    ("project.set_rate", "sample rate, khz, 44.1, 48, 96, project settings, render rate"),
    ("tempo.set", "bpm, speed, tempo change, ramp, accelerando, ritardando"),
    ("tempo.remove_point", "delete tempo change, bpm"),
    ("tempo.move_point", "drag tempo change, shift tempo change, bpm"),
    ("tempo.set_signature", "meter, time signature, bar length, 3/4, 6/8"),
    ("tempo.remove_signature", "delete signature, meter"),
    ("tempo.move_signature", "drag signature, meter, shift bar"),
    ("track.add", "new track, create track, insert track"),
    ("track.delete", "remove track"),
    ("track.rename", "name, label, title"),
    ("track.set_colour", "color, paint, tint, hue"),
    ("track.duplicate", "copy track, clone track"),
    ("track.duplicate_empty", "copy track settings, clone track, template, without items"),
    ("track.move", "reorder, up, down, shift track, arrange"),
    ("track.move_into", "folder, group, bus, nest, child, submix"),
    ("track.move_out", "folder, ungroup, unnest, parent, bus"),
    ("track.move_to", "reorder, drag, folder, nest, arrange"),
    ("track.toggle_folded", "folder, collapse, expand, disclose, hide children, group"),
    ("track.set_gain", "volume, level, fader"),
    ("track.adjust_gain", "nudge volume, louder, quieter, volume up, volume down, fader step"),
    ("track.set_pan", "balance, panorama, left, right, stereo position"),
    ("track.toggle_mute", "silence"),
    ("track.toggle_solo", "isolate, listen alone"),
    ("track.solo_alone", "exclusive solo, only this track, listen alone"),
    ("track.unmute_all", "clear mutes, reset mute"),
    ("track.unsolo_all", "clear solos, reset solo"),
    ("track.set_input", "source, channel, record from"),
    ("track.set_no_input", "none, nothing to record, fx return, bus, never record, no arm, remove input"),
    ("track.set_output", "hardware output, route, destination, headphones, cue, monitor mix, outputs 3-4"),
    ("track.set_format", "mono, stereo, channels, channel format, sum to mono, width"),
    ("track.toggle_arm", "record enable, rec"),
    ("track.toggle_monitor", "input monitoring, hear input, listen to input, software monitoring, thru"),
    ("click.toggle", "metronome, click track, tick, beat"),
    ("click.add_region", "metronome, click track, tick"),
    ("click.set_pattern", "metronome, subdivision, accents, click sound, eighths, pitch"),
    ("click.set_bar", "metronome, per bar, accents, silent beats, subdivision, fill, click pattern, pitch, tune, melody"),
    ("click.reset_pitches", "metronome, per bar, tuning, own pitch, default, clear"),
    ("click.spread_bar", "metronome, whole region, copy bar, same click, everywhere, click pattern"),
    ("click.reset_bar", "metronome, per bar, click pattern, default, clear"),
    ("item.crossfade", "blend, overlap, join smoothly, fade between, dissolve"),
    ("crossfade.set_length", "crossfade length, overlap length, blend length"),
    ("crossfade.set_shape", "equal power, linear, logarithmic, crossfade curve, fade curve"),
    ("crossfade.set", "move crossfade, crossfade edges, slide crossfade"),
    ("lanes.activate", "swipe, comp, choose take, pick take, best take, play lane"),
    ("lanes.choose", "click take, choose take, pick take, play take, unmute take, glue take"),
    ("lanes.move_cut", "comp edge, cut position, slide cut, comp boundary, trim both"),
    ("lanes.set_cut_fade", "crossfade length, crossfade at cut, comp crossfade"),
    ("lanes.clean_up", "delete unused takes, remove muted items, tidy lanes, consolidate lanes, flatten lanes"),
    ("lane.move_item", "move take, drag take, take to lane, new lane, take to new lane"),
    ("lane.copy_item", "copy take, duplicate take, take to lane"),
    ("lane.rename", "name take, label take, name lane, title"),
    ("lane.move", "reorder lanes, reorder takes, lane up, lane down"),
    ("lane.audition", "solo take, listen to take, preview take, audition take, hear lane alone"),
    ("lanes.toggle", "show takes, hide takes, take lanes, playlists"),
    ("track.toggle_open", "open, close, fold, unfold, collapse, expand, show takes, hide takes, take lanes, folder"),
    ("lanes.toggle_all", "show all takes, hide all takes, take lanes, playlists"),
    ("track.toggle_phase", "phase, polarity, invert, flip, ø"),
    ("track.unfreeze", "thaw, unfreeze, frozen, plug-ins back, live, freeze"),
    ("fx.add", "effect, plugin, insert, processor, utility, gain, width, mono"),
    ("fx.remove", "delete effect, delete plugin, remove insert"),
    ("fx.move", "reorder effects, drag plugin, effect order, move insert"),
    ("fx.copy", "duplicate effect, duplicate plugin, copy insert, same settings on another track"),
    ("fx.toggle_bypass", "disable effect, enable effect, bypass plugin, off"),
    ("fx.toggle_chain_bypass", "bypass all effects, all fx off, disable chain, chain on, dry, hear without plugins"),
    ("fx.set_param", "parameter, knob, effect setting, plugin setting, automate"),
    ("send.add", "aux, bus, effect return, reverb send, route"),
    ("send.remove", "delete send, delete aux, unroute"),
    ("send.set_level", "send volume, aux level, send gain"),
    ("send.toggle_pre", "pre-fader, post-fader, pre fader, post fader, headphone mix"),
    ("send.toggle_mute", "silence send, disable send, enable send"),
    ("master.set_gain", "master volume, master fader, output level, main out"),
    ("automation.toggle", "show automation, hide automation, envelopes, lanes, a"),
    ("automation.hide", "hide automation lane, hide envelope, hide row, close lane"),
    ("automation.show", "show hidden automation, show all lanes, unhide envelope, bring back rows"),
    ("automation.set_target", "change parameter, automate another parameter, retarget lane, move lane to parameter"),
    ("automation.toggle_bypass", "disable automation lane, enable envelope, automation off for one parameter, ignore lane"),
    ("automation.add", "automate, envelope, new automation lane, volume automation, pan automation, parameter"),
    ("automation.remove", "delete automation lane, delete envelope"),
    ("automation.set_mode", "read, touch, latch, off, write automation, automation mode"),
    ("automation.add_point", "envelope point, breakpoint, node"),
    ("automation.set_point", "move envelope point, drag breakpoint"),
    ("automation.move_points", "move envelope points, shift breakpoints"),
    ("automation.lift_points", "lift envelope segment, raise a stretch, move line up, offset breakpoints"),
    ("automation.shape_points", "tilt envelope, scale envelope, compress envelope, squeeze, expand, ramp"),
    ("automation.set_values", "type envelope value, exact value, set breakpoint value, info line"),
    ("automation.set_bend", "curve, envelope shape, tension, fast start, fast end, slow start, slow end, bezier, swell"),
    ("automation.delete_points", "remove envelope points, erase breakpoints"),
    ("automation.write", "draw automation, record automation, envelope"),
    ("automation.clear_range", "erase automation, delete envelope points in range"),
    ("automation.move_range", "shift automation, move envelope, range"),
    ("track.hide", "conceal, declutter, unclutter, visibility"),
    ("track.show", "unhide, reveal, bring back, hidden tracks, visibility"),
    ("track.toggle_hidden", "conceal, unhide, reveal, eye, hide master, hide monitor, visibility"),
    ("track.show_only", "focus, hide others, hide the rest, visibility"),
    ("track.show_all", "unhide all, reveal, hidden tracks, visibility"),
    ("set.save", "visibility set, screenset, track view, store view, layout"),
    ("set.recall", "visibility set, screenset, track view, switch, layout"),
    ("set.update", "visibility set, screenset, overwrite, store"),
    ("set.rename", "visibility set, screenset"),
    ("set.delete", "visibility set, screenset, remove"),
    ("transients.toggle", "show transients, hide transients, hits, onsets, markers, tab"),
    ("item.set_transient_sensitivity", "transient threshold, onset sensitivity, detection, hits"),
    ("item.split_at_transients", "slice at hits, cut at onsets, chop drums, beat detective, transient split"),
    ("cursor.next_transient", "tab, next hit, next onset, jump"),
    ("cursor.previous_transient", "shift tab, previous hit, previous onset, jump"),
    ("item.even_out_levels", "level match, normalize, normalise, loudness, balance, gain match, vocals"),
    ("item.even_out_words", "level the words, vocal rider, clip gain, even out syllables, consistent level, dialogue"),
    ("item.toggle_reverse", "reverse, backwards, flip, reversed reverb, swell"),
];

pub(crate) fn always(_: &Session) -> bool {
    true
}

fn has_items(s: &Session) -> bool {
    !s.view().selection.items.is_empty()
}

/// Items are selected: what the actions that move, copy, cut or remove work on.
fn has_selection(s: &Session) -> bool {
    has_items(s)
}

fn has_range(s: &Session) -> bool {
    s.view().range.is_some()
}

fn has_any_range(s: &Session) -> bool {
    s.view().range.is_some() || s.view().range_off.is_some()
}

pub(crate) fn has_tracks(s: &Session) -> bool {
    !s.view().selection.tracks.is_empty()
}

/// The `at_bar` argument as a bar counted from 0: as given, or the cursor's bar.
pub(crate) fn bar_arg(t: &Txn, args: &Args) -> Result<u32, Error> {
    let bar = args.num("at_bar");
    if bar == 0.0 {
        Ok(t.project().props.tempo.bar_at_secs(t.view.cursor).max(0.0) as u32)
    } else if bar >= 1.0 && bar.fract() == 0.0 && bar <= u32::MAX as f64 {
        Ok(bar as u32 - 1)
    } else {
        Err(Error::Refused("bars are counted in whole numbers from 1".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_other_name_is_of_an_action_that_exists_and_is_given_once() {
        let ids: Vec<&str> = standard().iter().map(|a| a.id).collect();
        let mut named = std::collections::HashSet::new();
        for (id, _) in ALSO.iter().chain(MODULES.iter().flat_map(|(_, also)| also.iter())) {
            assert!(ids.contains(id), "other names for {id}, which is not an action");
            assert!(named.insert(*id), "{id} has other names in two places");
        }
        assert_eq!(ids.len(), ids.iter().collect::<std::collections::HashSet<_>>().len(), "an id is used twice");
    }
}
