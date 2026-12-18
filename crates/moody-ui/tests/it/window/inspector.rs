//! The inspector in the left zone: the selected track's chain (the design page's `plugins`
//! and `hiding`).

use crate::rig::*;
use eframe::egui::{self, Key, vec2};
use serde_json::json;

fn layout(rig: &Rig) -> moody_ui::InspectorLayout {
    rig.app.inspector_layout().expect("the inspector is open")
}

#[test]
fn the_inspector_shows_the_selected_tracks_chain_and_follows_the_selection() {
    let mut rig = Rig::with_tracks("inspector", &["vocal", "keys"]);
    let ids = rig.track_ids();
    rig.on_track(0, "fx.add", json!({ "kind": "compressor" }));
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    rig.select_no_tracks();
    rig.frame(vec![], NONE);
    assert!(rig.app.inspector_layout().is_none(), "closed by default");
    let lanes = rig.app.layout().lanes;

    // I opens it, beside the headers: the lanes give way, the headers keep their width.
    let header_w = rig.head(0).rect.width();
    rig.key(Key::I, NONE);
    let open = layout(&rig);
    assert_eq!(open.track, None);
    assert_eq!(rig.texts_in(open.rect), ["Select a track to see its routing, instrument, fx and sends here."]);
    assert!(rig.head(0).rect.left() >= open.rect.right(), "the headers lie right of it");
    assert_eq!(rig.head(0).rect.width(), header_w);
    assert!(rig.app.layout().lanes.width() < lanes.width());

    // A click on a header shows that track's chain.
    rig.click(rig.head(0).name.center(), NONE);
    let shown = layout(&rig);
    assert_eq!(shown.track, Some(ids[0]));
    let chain: Vec<_> = rig.tracks()[0].props.fx.iter().map(|slot| slot.id).collect();
    assert_eq!(shown.fx.iter().map(|row| row.fx).collect::<Vec<_>>(), chain);
    assert_eq!(shown.instrument, None, "a built-in is no instrument");
    let texts = rig.texts_in(shown.rect);
    for line in ["inspector-vocal", "audio", "FX", "Compressor", "EQ", "built-in", "Add fx", "palette"] {
        assert!(texts.iter().any(|t| t == line), "{line}: {texts:?}");
    }
    assert!(!texts.iter().any(|t| t == "INSTRUMENT"), "no instrument, no part for it: {texts:?}");

    // It follows the selection: the keys' chain is empty but for Add fx.
    rig.click(rig.head(1).name.center(), NONE);
    let keys = layout(&rig);
    assert_eq!((keys.track, keys.fx.len()), (Some(ids[1]), 0));
    assert!(rig.texts_in(keys.rect).iter().any(|t| t == "inspector-keys"));
    assert!(!rig.texts_in(keys.rect).iter().any(|t| t == "Compressor"));

    // Several selected: the first of them in the order of the tracks, as the design's mock does.
    rig.click(rig.head(0).name.center(), CMD);
    assert_eq!(rig.selected_tracks(), 2);
    assert_eq!(layout(&rig).track, Some(ids[0]));

    // I again closes it, and the lanes have their room back.
    rig.key(Key::I, NONE);
    assert!(rig.app.inspector_layout().is_none());
    assert_eq!(rig.app.layout().lanes.width(), lanes.width());
    // So does its button in the top bar, which opens it too.
    rig.click(rig.app.layout().inspector_button.center(), NONE);
    assert!(rig.app.inspector_layout().is_some());
    rig.click(rig.app.layout().inspector_button.center(), NONE);
    assert!(rig.app.inspector_layout().is_none());
}

#[test]
fn the_inspectors_dot_bypasses_its_name_opens_the_window_and_add_fx_adds_to_its_track() {
    let mut rig = Rig::with_tracks("inspector-lines", &["vocal", "keys"]);
    let ids = rig.track_ids();
    rig.on_track(0, "fx.add", json!({ "kind": "compressor" }));
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    rig.key(Key::I, NONE);
    let fx = |rig: &Rig, n: usize| rig.tracks()[0].props.fx[n].clone();

    // The dot bypasses, as one undo step, and the inspector stays as it was.
    let lines = layout(&rig);
    rig.click(lines.fx[0].dot.center(), NONE);
    assert!(fx(&rig, 0).bypass && !fx(&rig, 1).bypass);
    assert_eq!(layout(&rig), lines);
    rig.key(Key::Z, CMD);
    assert!(!fx(&rig, 0).bypass);
    rig.key(Key::Z, CMD | SHIFT);
    assert!(fx(&rig, 0).bypass);
    rig.key(Key::Z, CMD);

    // The name opens the fx's window; the inspector stays.
    rig.click(lines.fx[1].rect.center(), NONE);
    assert_eq!(rig.app.fx_windows(), [fx(&rig, 1).id]);
    assert_eq!(layout(&rig).track, Some(ids[0]));

    // Add fx asks in the palette and adds to the inspected track.
    rig.click(layout(&rig).add.unwrap().center(), NONE);
    rig.text("Reverb");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tracks()[0].props.fx.len(), 3);
    assert_eq!(rig.tracks()[1].props.fx.len(), 0);
    assert_eq!(layout(&rig).fx.len(), 3);

    // A press on the title does nothing, and selects nothing.
    rig.click(layout(&rig).title.center(), NONE);
    assert_eq!(rig.selected_track_ids(), [ids[0]]);
}

#[test]
fn the_inspector_stays_beside_the_timeline_with_the_mixer_open_and_is_kept_with_the_view() {
    let mut rig = Rig::with_tracks("inspector-mixer", &["vocal"]);
    rig.wait(1.5);
    let store = rig.app.store().expect("the project is kept").clone();
    for _ in 0..20 {
        rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    }
    rig.key(Key::I, NONE);
    rig.open_mixer();
    let zone = layout(&rig);
    let window = rig.app.layout();
    let lower = rig.app.lower_zone().expect("the mixer is docked");
    assert!(zone.rect.bottom() <= lower.top() + 0.5, "it ends above the mixer: {:?} {lower:?}", zone.rect);
    assert!(lower.left() <= window.headers[0].rect.left() - zone.rect.width(), "the mixer keeps the window's width: {lower:?}");
    assert!(window.headers[0].rect.left() >= zone.rect.right());

    // Twenty fx are more than the zone has room for: the wheel scrolls them into sight.
    assert!(zone.height > zone.rect.height());
    let last = |rig: &Rig| *layout(rig).fx.last().map(|row| &row.rect).unwrap();
    assert!(last(&rig).bottom() > zone.rect.bottom());
    let at = zone.rect.center();
    rig.move_to(at, NONE);
    let event = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -2000.0),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.frame(vec![egui::Event::PointerMoved(at), event], NONE);
    assert!(layout(&rig).add.unwrap().bottom() <= zone.rect.bottom());
    assert!(last(&rig).top() >= zone.rect.top());

    // Kept with the view: the project opens with it open.
    rig.wait(1.5);
    drop(rig);
    let reopened = Rig::open("inspector-mixer", vec![store.dir().to_path_buf()]);
    assert!(reopened.app.inspector_layout().is_some());
}

#[test]
fn the_cross_at_the_end_of_an_inspectors_line_removes_that_fx_as_one_undo_step() {
    let mut rig = Rig::with_tracks("inspector-remove", &["vocal"]);
    rig.on_track(0, "fx.add", json!({ "kind": "compressor" }));
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    rig.key(Key::I, NONE);
    let chain = |rig: &Rig| rig.tracks()[0].props.fx.iter().map(|slot| slot.id).collect::<Vec<_>>();
    let before = chain(&rig);
    let lines = layout(&rig);
    rig.move_to(lines.fx[1].rect.center(), NONE);
    rig.look_at("cross", lines.fx[0].rect.union(lines.add.unwrap()).expand(8.0));

    rig.click(lines.fx[1].remove.center(), NONE);
    assert_eq!(chain(&rig), [before[0]]);
    assert_eq!(layout(&rig).fx.len(), 1);
    assert!(rig.app.fx_windows().is_empty(), "no window opened");
    rig.key(Key::Z, CMD);
    assert_eq!(chain(&rig), before);
}

#[test]
fn a_right_click_on_an_inspectors_line_opens_that_fxs_menu_and_the_inspector_stays() {
    let mut rig = Rig::with_tracks("inspector-menu", &["vocal"]);
    rig.on_track(0, "fx.add", json!({ "kind": "compressor" }));
    rig.key(Key::I, NONE);
    let lines = layout(&rig);
    rig.right_click(lines.fx[0].rect.center(), NONE);
    assert_eq!(rig.menu_ids(), ["fx.open_window", "fx.replace", "fx.toggle_bypass", "fx.remove"]);
    rig.choose("Open its window");
    assert_eq!(rig.app.fx_windows(), [rig.tracks()[0].props.fx[0].id]);
    assert!(rig.app.inspector_layout().is_some());
    // The line Add fx has no menu.
    rig.right_click(lines.add.unwrap().center(), NONE);
    assert!(rig.app.context_menu().is_none());
}

#[test]
fn an_inspectors_line_is_dragged_up_the_chain_and_a_click_still_opens_its_window() {
    let mut rig = Rig::with_tracks("inspector-drag", &["vocal"]);
    for kind in ["compressor", "eq", "reverb"] {
        rig.on_track(0, "fx.add", json!({ "kind": kind }));
    }
    rig.key(Key::I, NONE);
    let chain = |rig: &Rig| rig.tracks()[0].props.fx.iter().map(|slot| slot.id).collect::<Vec<_>>();
    let [a, b, c] = chain(&rig)[..] else { panic!() };
    let lines = layout(&rig);
    rig.press(lines.fx[2].rect.center(), NONE);
    rig.move_to(lines.fx[0].rect.center() - vec2(0.0, 6.0), NONE);
    rig.look_at("held", lines.fx[0].rect.union(lines.add.unwrap()).expand(8.0));
    rig.release(lines.fx[0].rect.center() - vec2(0.0, 6.0), NONE);
    assert_eq!(chain(&rig), [c, a, b]);
    assert!(rig.app.fx_windows().is_empty());
    rig.click(layout(&rig).fx[0].rect.center(), NONE);
    assert_eq!(rig.app.fx_windows(), [c]);
}

#[test]
fn the_inspector_shows_routing_and_sends_and_their_lines_ask_remove_and_add() {
    let mut rig = Rig::with_tracks("inspector-sends", &["vocal", "verb", "delay"]);
    let ids = rig.track_ids();
    rig.on_track(0, "send.add", json!({ "to": ids[1].to_string() }));
    rig.key(Key::I, NONE);
    let shown = layout(&rig);
    let sections: Vec<_> = shown.headings.iter().map(|(s, _)| *s).collect();
    use moody_ui::Section::*;
    assert_eq!(sections, [Routing, Fx, Sends], "no instrument, no part for it");
    let texts = rig.texts_in(shown.rect);
    for line in ["ROUTING", "In", "in 1", "Out", "Master", "SENDS", "inspector-sends-verb", "0.0 dB", "Add send"] {
        assert!(texts.iter().any(|t| t == line), "{line}: {texts:?}");
    }
    assert_eq!(shown.sends.len(), 1);

    // The send's line asks for its level in the palette.
    rig.click(shown.sends[0].rect.center(), NONE);
    rig.text("-6");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tracks()[0].props.sends[0].gain_db, -6.0);
    assert!(
        rig.texts_in(layout(&rig).rect).iter().any(|t| t == "-6.0 dB" || t == "−6.0 dB"),
        "{:?}",
        rig.texts_in(layout(&rig).rect)
    );

    // A right click opens the send's menu, as on a strip.
    rig.right_click(layout(&rig).sends[0].rect.center(), NONE);
    assert_eq!(rig.menu_ids(), ["send.toggle_pre", "send.toggle_mute", "send.remove"]);
    rig.choose("Take send before or after the fader");
    assert!(rig.tracks()[0].props.sends[0].pre);

    // Add send asks where to, from the track shown.
    rig.click(layout(&rig).add_send.unwrap().center(), NONE);
    let choices = rig.app.palette_choices().expect("the palette asks where to");
    assert!(!choices.iter().any(|c| c == "inspector-sends-vocal"), "not to itself: {choices:?}");
    rig.text("delay");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tracks()[0].props.sends.len(), 2);
    assert_eq!(layout(&rig).sends.len(), 2);

    // The cross removes that send alone, as one undo step.
    let first = layout(&rig).sends[0].clone();
    rig.move_to(first.rect.center(), NONE);
    rig.click(first.remove.center(), NONE);
    assert_eq!(rig.tracks()[0].props.sends.iter().map(|s| s.to).collect::<Vec<_>>(), [ids[2]]);
    rig.key(Key::Z, CMD);
    assert_eq!(rig.tracks()[0].props.sends.len(), 2);

    // Out asks where the track goes, of that track.
    rig.click(layout(&rig).output.unwrap().center(), NONE);
    assert!(rig.app.palette_choices().is_some(), "the palette asks where it goes");
    rig.key(Key::Escape, NONE);
    // In opens the menu of inputs beside the line.
    let input = layout(&rig).input.unwrap();
    rig.click(input.center(), NONE);
    let menu = rig.app.input_menu();
    assert!(!menu.is_empty(), "the input menu is open");
    assert!(menu[0].left() >= layout(&rig).rect.right(), "beside the inspector: {:?}", menu[0]);
    rig.look("input-menu");
    // After its first line, No input.
    rig.click(menu[2].center(), NONE);
    assert_eq!(rig.tracks()[0].props.input.map(|i| i.first), Some(2));
}

#[test]
fn a_heading_folds_its_part_for_every_track() {
    let mut rig = Rig::with_tracks("inspector-fold", &["vocal", "keys"]);
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    rig.key(Key::I, NONE);
    let fx = |l: &moody_ui::InspectorLayout| l.headings.iter().find(|(s, _)| *s == moody_ui::Section::Fx).unwrap().1;
    let open = layout(&rig);
    assert_eq!(open.fx.len(), 1);
    rig.click(fx(&open).center(), NONE);
    let folded = layout(&rig);
    assert!(folded.fx.is_empty() && folded.add.is_none() && folded.height < open.height);
    assert!(!rig.texts_in(folded.rect).iter().any(|t| t == "EQ"));
    assert!(folded.add_send.is_some(), "the other parts stay open");
    // Another track's Fx is folded too.
    rig.click(rig.head(1).name.center(), NONE);
    assert!(layout(&rig).add.is_none());
    rig.click(fx(&layout(&rig)).center(), NONE);
    assert!(layout(&rig).add.is_some());
}

#[test]
fn the_inspectors_swatch_opens_a_colour_picker_that_colours_the_selected_tracks_in_one_undo_step() {
    let mut rig = Rig::with_tracks("inspector-colour", &["vocal", "keys", "bass"]);
    rig.key(Key::I, NONE);
    rig.click(rig.head(0).name.center(), NONE);
    rig.click(rig.head(1).name.center(), CMD);
    let before: Vec<_> = rig.tracks().iter().map(|t| t.props.colour).collect();

    // The swatch before the name opens the picker under it; pressed again, it closes.
    let swatch = layout(&rig).swatch.expect("a track is shown");
    rig.click(swatch.center(), NONE);
    let picker = rig.app.colour_picker_layout().expect("the picker is open");
    assert!(picker.rect.top() > swatch.bottom());
    assert_eq!(picker.swatches.len(), 6 + 36, "the theme's six, then twelve hues in three shades");
    let texts = rig.texts_in(picker.rect);
    assert!(texts.contains(&"Colour of 2 tracks".to_string()) && texts.contains(&"Automatic".to_string()), "{texts:?}");
    rig.click(swatch.center(), NONE);
    assert!(rig.app.colour_picker_layout().is_none());

    // A colour pressed goes to both selected tracks as one step, and the picker closes.
    rig.click(swatch.center(), NONE);
    let (rect, colour) = rig.app.colour_picker_layout().unwrap().swatches[6 + 12 + 9];
    rig.click(rect.center(), NONE);
    assert!(rig.app.colour_picker_layout().is_none());
    let rgb = |n: usize| rig.tracks()[n].props.colour.map(|c| [c.0, c.1, c.2]);
    assert_eq!((rgb(0), rgb(1), rgb(2).is_some()), (Some(colour), Some(colour), before[2].is_some()));
    assert_eq!(rig.undo_title().as_deref(), Some("Set track colour"));
    rig.app.session_mut().undo();
    assert_eq!(rig.tracks().iter().map(|t| t.props.colour).collect::<Vec<_>>(), before);
    rig.app.session_mut().redo();

    // Escape closes it, and a press beside it closes it and goes on to what it lands on.
    rig.click(swatch.center(), NONE);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.colour_picker_layout().is_none());
    rig.click(swatch.center(), NONE);
    rig.click(rig.head(2).name.center(), NONE);
    assert!(rig.app.colour_picker_layout().is_none());
    assert_eq!(layout(&rig).track, Some(rig.track_ids()[2]));

    // Automatic gives a track back the theme's colour for its place.
    rig.click(rig.head(0).name.center(), NONE);
    rig.click(layout(&rig).swatch.unwrap().center(), NONE);
    rig.click(rig.app.colour_picker_layout().unwrap().automatic.center(), NONE);
    assert_eq!(rig.tracks()[0].props.colour, None);

    // A header's "Set track colour…" opens the same picker where its menu was.
    rig.right_click(rig.head(1).name.center(), NONE);
    rig.click(rig.menu_row("Set track colour…"), NONE);
    let picker = rig.app.colour_picker_layout().expect("the header's menu opens the picker");
    assert_eq!(picker.tracks, [rig.track_ids()[1]]);
    assert!(rig.app.palette().is_none(), "it asks for no text");
}
