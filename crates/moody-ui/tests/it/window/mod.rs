//! Drives the real window code with a simulated pointer and keyboard. No window is
//! opened and no audio device is used; what is checked is that gestures turn into the
//! right actions and that the frame draws.
//!
//! One module per subject, with the helpers they share here.

use eframe::egui::{self, Event, Key, Modifiers, pos2, vec2};
use moody_model::{FadeShape, Item, ItemId, Parent, TrackId};
use moody_ui::{App, Options};
use std::time::Instant;

use crate::rig::*;

mod about;
mod arrangements;
mod assistant;
mod automation;
mod board;
mod comments;
mod editing;
mod flatten;
mod free;
mod fxlist;
mod groups;
mod headers;
mod history;
mod inspector;
mod iolist;
mod items;
mod lanes;
mod layouts;
mod menus;
pub mod midi_takes;
mod mixer;
mod moving;
mod palette;
mod panels;
mod pencil;
mod pinned;
mod pointer;
mod presets;
mod project;
mod properties;
mod ranges;
mod reaper;
mod reports;
mod reverse;
mod rows;
mod scenarios;
mod seams;
mod settings;
mod status;
mod stretch;
mod takes;
mod tasks;
mod templates;
mod topbar;
mod tracklist;
mod tracks;
pub(crate) mod transients;
mod transport;
mod updates;
mod view;
mod visibility;

fn shortcut_of_undo_is_a_key(rig: &Rig) -> bool {
    rig.app.shortcut("edit.undo").is_some_and(|key| !key.is_empty())
}

/// A signature of 3/4 at bar 3 and a tempo of 60 at bar 5, so that both lanes have something.
/// At 60 points a second, bar 3 begins at 240 points and bar 5 at 420.
fn with_signature_and_tempo(test: &str) -> Rig {
    let mut rig = Rig::new(test);
    let signature = serde_json::json!({ "beats_per_bar": 3, "beat_unit": 4, "at_bar": 3 });
    rig.app.session_mut().run("tempo.set_signature", signature).unwrap();
    rig.app.session_mut().run("tempo.set", serde_json::json!({ "bpm": 60.0, "at_bar": 5 })).unwrap();
    rig.wait(1.0);
    rig
}

fn within(got: f32, want: f32, by: f32) -> bool {
    (got - want).abs() <= by
}

// ---- for a lost device (E-7), in `transport` ---------------------------------------------

const WAITING: &str = "no audio output — waiting for a device";

const NO_INPUT: &str = "no audio input — waiting for it";

/// Lets the loader finish what a recording left it.
fn settle(rig: &mut Rig) {
    let deadline = Instant::now() + std::time::Duration::from_secs(10);
    while rig.app.loading() > 0 && Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
        rig.frame(vec![], NONE);
    }
    rig.frame(vec![], NONE);
}

// ---- for input monitoring (R-8), in `transport` -----------------------------------------

/// The loudest sample of interleaved stereo, and whether any stretch of it is silent.
fn loudest(heard: &[f32]) -> f32 {
    heard.iter().fold(0.0f32, |m, s| m.max(s.abs()))
}

fn monitored(test: &str, settings: &str) -> Rig {
    let drive = Some(moody_engine::Drive::Stepped);
    let mut rig = Rig::open_on(test, vec![flat(&format!("{test}.wav"), 0.1)], None, Some(settings), drive);
    rig.arm(0, 1);
    monitor(&mut rig, 0);
    rig.wait(0.1);
    rig
}

/// Switches the monitor of track `row`, which is armed, with the button of its header.
fn monitor(rig: &mut Rig, row: usize) {
    let button = rig.head(row).monitor.expect("an armed track has its monitor button");
    rig.click(button.center(), NONE);
}

/// Tracks a, b, c, d, e with c and d put inside b, and b folded: shown are a, b and e.
fn folded_middle(test: &str) -> (Rig, Vec<TrackId>) {
    let mut rig = Rig::with_tracks(test, &["a", "b", "c", "d", "e"]);
    let ids = rig.track_ids();
    rig.drag(rig.header(2, 0.5), rig.header(1, 0.5), NONE);
    rig.drag(rig.header(3, 0.5), rig.header(1, 0.5), NONE);
    assert_eq!(rig.parent_of(ids[2]), Parent::Track(ids[1]));
    assert_eq!(rig.parent_of(ids[3]), Parent::Track(ids[1]));
    rig.click(rig.triangle(1), NONE);
    assert!(rig.app.session().view().folded.contains(&ids[1]));
    rig.wait(1.0);
    assert_eq!(rig.app.layout().rows.len(), 3, "a, b and e are shown");
    (rig, ids)
}

fn items_of(rig: &Rig, id: TrackId) -> usize {
    rig.app.session().project().track(id).unwrap().items().count()
}

/// Whether the File menu lists "Open a copy".
#[cfg(unix)]
fn in_file_menu(rig: &Rig) -> bool {
    let file = rig.app.menus().into_iter().find(|m| m.title == "File").unwrap();
    file.items.iter().any(|i| matches!(i, moody_ui::MenuItem::Action { id: "project.open_copy", .. }))
}

/// The point `secs` along lane row `lane` of the track on `row`, `part` of
/// the way down, when that track's takes are shown.
fn in_lane_of(rig: &Rig, secs: f64, row: usize, lane: usize, part: f32) -> egui::Pos2 {
    let l = rig.app.layout();
    let (top, h) = l.rows[row];
    pos2(rig.at(secs, row, 0.0).x, l.lanes.top() + top + h + (lane as f32 + part) * l.sub_h)
}

/// A window of two tracks, both with a take recorded over them from 1 to 3 s, and takes shown.
fn two_with_takes(test: &str) -> Rig {
    let mut rig = Rig::new(test);
    rig.record(0, 1.0, 3.0);
    rig.record(1, 1.0, 3.0);
    // A recording that adds a second lane shows the lanes.
    assert_eq!(rig.app.session().view().takes_shown.len(), 2);
    rig.wait(1.0);
    rig
}

// ---- for the mixer (X-1), in `mixer` -----------------------------------------------------

/// The fader of `strip` dragged `up` points, with `modifiers`.
fn drag_fader(rig: &mut Rig, strip: &moody_ui::StripLayout, db: f64, up: f32, modifiers: Modifiers) {
    let cap = rig.fader_cap(strip, db);
    rig.drag(cap, cap - vec2(0.0, up), modifiers);
}

/// How far a fader's cap travels from its foot to its top.
fn travel(strip: &moody_ui::StripLayout) -> f32 {
    let (foot, top) = strip.travel();
    foot - top
}

/// A rig whose first track has two utilities, with the mixer open.
fn two_utilities(test: &str) -> (Rig, moody_model::FxId, moody_model::FxId) {
    let mut rig = Rig::new(test);
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "utility" }));
    rig.on_track(0, "fx.add", serde_json::json!({ "kind": "utility" }));
    rig.open_mixer();
    let fx = &rig.tracks()[0].props.fx;
    let (a, b) = (fx[0].id, fx[1].id);
    (rig, a, b)
}

fn chain(rig: &Rig, row: usize) -> Vec<(moody_model::FxId, bool)> {
    rig.tracks()[row].props.fx.iter().map(|slot| (slot.id, slot.bypass)).collect()
}

fn param(rig: &Rig, name: &str) -> Option<f64> {
    let moody_model::FxKind::Builtin { params, .. } = &rig.tracks()[0].props.fx[0].kind else { panic!("not a built-in") };
    params.get(name).copied()
}

/// Whether the window holds a new idea as ⌘N and a start give it: no folder yet, and one
/// track, selected and armed, to record on.
pub fn a_new_idea(rig: &Rig) -> bool {
    let tracks: Vec<(&str, bool)> = rig.tracks().iter().map(|t| (t.props.name.as_str(), t.props.armed)).collect();
    rig.app.store().is_none() && tracks == [("Audio 1", true)] && rig.selected_track_ids() == rig.track_ids()
}
