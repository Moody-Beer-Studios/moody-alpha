//! The chip in a track's header and the list of its fx (the design page's `plugins`).

use crate::rig::*;
use eframe::egui::{Key, vec2};
use serde_json::json;

#[test]
fn the_headers_chip_counts_the_fx_and_its_list_bypasses_them_opens_their_windows_and_adds_one() {
    let mut rig = Rig::with_tracks("fx-list", &["vocal", "keys"]);
    let ids = rig.track_ids();
    let chip = |rig: &Rig, row: usize| rig.head(row).fx.expect("the header has no fx button");
    // The button is a drawing of a rack, a bar lit for each fx: its tip says the count.
    let says = |rig: &mut Rig, row: usize, tip: &str| {
        let texts = rig.tip_at(chip(rig, row).center());
        assert!(texts.iter().any(|t| t == tip), "{tip:?}: {texts:?}");
    };
    says(&mut rig, 0, "No fx: add one");
    rig.on_track(0, "fx.add", json!({ "kind": "compressor" }));
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    says(&mut rig, 0, "2 fx: open the chain");
    says(&mut rig, 1, "No fx: add one");
    let fx = |rig: &Rig, n: usize| rig.tracks()[0].props.fx[n].clone();

    // The chip of a track that is not selected selects it and opens its list: empty, but for Add fx.
    rig.click(chip(&rig, 1).center(), NONE);
    assert_eq!(rig.selected_track_ids(), [ids[1]]);
    let list = rig.app.fx_list_layout().expect("the list is open");
    assert_eq!((list.track, list.rows.len()), (Some(ids[1]), 0));
    let mut texts = rig.texts_in(list.rect);
    texts.sort();
    assert_eq!(texts, ["+", "Add fx", "fx-list-keys · fx", "palette"]);
    assert!(list.rect.top() > chip(&rig, 1).bottom(), "it hangs under the chip");
    // The chip again closes it.
    rig.click(chip(&rig, 1).center(), NONE);
    assert!(rig.app.fx_list_layout().is_none());

    // The vocal's: a line for each fx.
    rig.click(chip(&rig, 0).center(), NONE);
    let list = rig.app.fx_list_layout().unwrap();
    assert_eq!(list.rows.iter().map(|row| row.fx).collect::<Vec<_>>(), [fx(&rig, 0).id, fx(&rig, 1).id]);
    // What is under the list is drawn too, and covered: only the list's own lines are asked for.
    let texts = rig.texts_in(list.rect);
    for line in ["fx-list-vocal · fx", "Compressor", "EQ", "built-in", "Add fx", "palette"] {
        assert!(texts.iter().any(|t| t == line), "{line}: {texts:?}");
    }
    rig.look_at("list", list.rect.union(rig.head(0).rect).expand(6.0));
    // The dot bypasses, as one edit, and the list stays.
    rig.click(list.rows[0].dot.center(), NONE);
    assert!(fx(&rig, 0).bypass && !fx(&rig, 1).bypass);
    assert!(rig.app.fx_list_layout().is_some());
    rig.key(Key::Z, CMD);
    assert!(!fx(&rig, 0).bypass);
    // The name opens the fx's window, and the list is gone.
    rig.click(list.rows[1].rect.center(), NONE);
    assert_eq!(rig.app.fx_windows(), [fx(&rig, 1).id]);
    assert!(rig.app.fx_list_layout().is_none());

    // Escape closes it; so does a press beside it, which goes on to what it lands on.
    rig.click(chip(&rig, 0).center(), NONE);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.fx_list_layout().is_none());
    assert_eq!(rig.selected_track_ids(), [ids[0]], "Escape closed the list and nothing more");
    rig.click(chip(&rig, 0).center(), NONE);
    // Left of the list, which hangs over most of the next header.
    let beside = rig.head(1).rect.left_center() + vec2(5.0, 0.0);
    assert!(!rig.app.fx_list_layout().unwrap().rect.contains(beside));
    rig.click(beside, NONE);
    assert!(rig.app.fx_list_layout().is_none());
    assert_eq!(rig.selected_track_ids(), [ids[1]]);

    // Add fx asks in the palette and adds to that track's chain, whatever is selected.
    rig.click(chip(&rig, 0).center(), CMD);
    assert!(rig.app.fx_list_layout().is_none(), "with ⌘ the chip only selects");
    rig.click(chip(&rig, 0).center(), NONE);
    let list = rig.app.fx_list_layout().unwrap();
    rig.click(list.add.unwrap().center(), NONE);
    assert!(rig.app.fx_list_layout().is_none());
    rig.text("Reverb");
    rig.key(Key::Enter, NONE);
    assert_eq!(rig.tracks()[0].props.fx.len(), 3);
    says(&mut rig, 0, "3 fx: open the chain");
    assert_eq!(rig.tracks()[1].props.fx.len(), 0);
}

#[test]
fn the_cross_at_the_end_of_a_line_in_the_headers_list_removes_that_fx_and_the_list_stays() {
    let mut rig = Rig::with_tracks("fx-list-remove", &["vocal"]);
    rig.on_track(0, "fx.add", json!({ "kind": "compressor" }));
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    let chain = |rig: &Rig| rig.tracks()[0].props.fx.iter().map(|slot| slot.id).collect::<Vec<_>>();
    let before = chain(&rig);
    rig.click(rig.head(0).fx.unwrap().center(), NONE);
    let list = rig.app.fx_list_layout().unwrap();
    // The cross sits at the end of the line, after its tag.
    let row = &list.rows[0];
    assert!(row.rect.contains_rect(row.remove) && row.remove.center().x > row.rect.center().x);
    let tag = rig.texts_in(row.rect).into_iter().find(|t| t == "built-in");
    assert!(tag.is_some());
    rig.move_to(row.rect.center(), NONE);
    rig.look_at("cross", list.rect.expand(6.0));

    rig.click(row.remove.center(), NONE);
    assert_eq!(chain(&rig), [before[1]]);
    let list = rig.app.fx_list_layout().expect("the list stays open");
    assert_eq!(list.rows.len(), 1);
    // The button's tip stays away while its list is open (it would lie over the list).
    let tip = rig.tip_at(rig.head(0).fx.unwrap().center());
    assert!(!tip.iter().any(|t| t.ends_with("open the chain")), "{tip:?}");
    rig.move_to(list.rect.center(), NONE);
    // One undo step brings it back.
    rig.key(Key::Z, CMD);
    assert_eq!(chain(&rig), before);
}

#[test]
fn a_right_click_on_a_line_of_the_headers_list_opens_that_fxs_menu_as_in_the_mixer() {
    let mut rig = Rig::with_tracks("fx-list-menu", &["vocal"]);
    rig.on_track(0, "fx.add", json!({ "kind": "compressor" }));
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    let second = rig.tracks()[0].props.fx[1].id;
    rig.click(rig.head(0).fx.unwrap().center(), NONE);
    let row = rig.app.fx_list_layout().unwrap().rows[1].rect;
    rig.right_click(row.center(), NONE);
    assert_eq!(rig.menu_ids(), ["fx.open_window", "fx.replace", "fx.toggle_bypass", "fx.remove"]);
    assert!(rig.app.fx_list_layout().is_none(), "the list makes way for the menu");
    rig.look_at("menu", rig.app.context_menu_rect().unwrap().union(rig.head(0).rect).expand(6.0));
    rig.choose("Bypass fx or turn it back on");
    assert!(rig.tracks()[0].props.fx[1].bypass);
    rig.click(rig.head(0).fx.unwrap().center(), NONE);
    rig.right_click(row.center(), NONE);
    rig.choose("Remove fx");
    assert_eq!(rig.tracks()[0].props.fx.iter().map(|s| s.id).filter(|id| *id == second).count(), 0);
}

#[test]
fn a_line_of_the_headers_list_is_dragged_to_another_place_in_the_chain() {
    let mut rig = Rig::with_tracks("fx-list-drag", &["vocal"]);
    for kind in ["compressor", "eq", "reverb"] {
        rig.on_track(0, "fx.add", json!({ "kind": kind }));
    }
    let chain = |rig: &Rig| rig.tracks()[0].props.fx.iter().map(|slot| slot.id).collect::<Vec<_>>();
    let [a, b, c] = chain(&rig)[..] else { panic!() };
    rig.click(rig.head(0).fx.unwrap().center(), NONE);
    let rows = rig.app.fx_list_layout().unwrap().rows;
    // Held over the gap after the last line, the gap is marked; let go, the first goes last.
    rig.press(rows[0].rect.center(), NONE);
    rig.move_to(rows[1].rect.center(), NONE);
    rig.move_to(rows[2].rect.center() + vec2(0.0, 8.0), NONE);
    rig.look_at("held", rig.app.fx_list_layout().unwrap().rect.expand(6.0));
    rig.release(rows[2].rect.center() + vec2(0.0, 8.0), NONE);
    assert_eq!(chain(&rig), [b, c, a]);
    assert!(rig.app.fx_list_layout().is_some(), "the list stays open");
    assert!(rig.app.fx_windows().is_empty(), "a drag opens no window");
    rig.key(Key::Z, CMD);
    assert_eq!(chain(&rig), [a, b, c]);
    // Let go in its own gap, nothing moves and nothing is added to undo.
    let undo = rig.undo_title();
    rig.drag(rows[1].rect.center(), rows[1].rect.center() + vec2(30.0, 2.0), NONE);
    assert_eq!((chain(&rig), rig.undo_title()), (vec![a, b, c], undo));
    // Escape while dragging closes the list and moves nothing.
    rig.press(rows[2].rect.center(), NONE);
    rig.move_to(rows[0].rect.center(), NONE);
    rig.key(Key::Escape, NONE);
    rig.release(rows[0].rect.center(), NONE);
    assert_eq!(chain(&rig), [a, b, c]);
    assert!(rig.app.fx_list_layout().is_none());
}

#[test]
fn the_headers_fx_list_has_the_chain_alone_and_a_tracks_sends_are_in_its_io_list() {
    let mut rig = Rig::with_tracks("fx-list-sends", &["vocal", "verb"]);
    let ids = rig.track_ids();
    rig.on_track(0, "send.add", json!({ "to": ids[1].to_string() }));
    let before = {
        rig.on_track(1, "fx.add", json!({ "kind": "eq" }));
        rig.click(rig.head(1).fx.unwrap().center(), NONE);
        let rect = rig.app.fx_list_layout().unwrap().rect;
        rig.key(Key::Escape, NONE);
        rect.height()
    };
    // The track that sends: its list is no longer than that of one with as many fx and no send.
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    rig.click(rig.head(0).fx.expect("the header has no fx button").center(), NONE);
    let list = rig.app.fx_list_layout().unwrap();
    assert_eq!(list.rect.height(), before);
    let texts = rig.texts_in(list.rect);
    assert!(!texts.iter().any(|t| t == "Sends" || t.ends_with(" dB")), "{texts:?}");
    rig.look_at("no-sends", list.rect.expand(4.0));
    rig.key(Key::Escape, NONE);
    // The io list has it.
    rig.click(rig.head(0).io.expect("the header has no io button").center(), NONE);
    assert_eq!(rig.app.io_list_layout().unwrap().sends.len(), 1);
}

#[test]
fn over_the_headers_list_the_pointer_has_its_own_shape_not_that_of_what_is_under_it() {
    let mut rig = Rig::with_tracks("fx-list-shape", &["vocal", "keys", "bass"]);
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    rig.on_track(0, "fx.add", json!({ "kind": "compressor" }));
    // The edge between two headers: the shape that drags a track's height.
    let edge = eframe::egui::pos2(rig.head(0).rect.center().x, rig.head(0).rect.bottom());
    rig.move_to(edge, NONE);
    let under = rig.pointer_shape();
    assert_ne!(under, eframe::egui::CursorIcon::Default, "the edge has a shape of its own");

    rig.click(rig.head(0).fx.unwrap().center(), NONE);
    let list = rig.app.fx_list_layout().unwrap();
    assert!(list.rect.contains(edge), "the list lies over the edge: {:?} {edge:?}", list.rect);
    rig.move_to(edge, NONE);
    assert_eq!(rig.pointer_shape(), eframe::egui::CursorIcon::Default);
    // Closed again, the edge has its shape back.
    rig.key(Key::Escape, NONE);
    rig.move_to(edge + vec2(1.0, 0.0), NONE);
    assert_eq!(rig.pointer_shape(), under);
}

#[test]
fn a_double_click_on_a_line_whose_second_press_comes_with_the_first_release_opens_the_window_once() {
    use eframe::egui::{Event, PointerButton};
    // Where frames come slowly, egui hands a frame several of the pointer's events at once.
    for (n, slow) in ["release and press", "press and release"].into_iter().enumerate() {
        let mut rig = Rig::with_tracks(&format!("fx-list-double-{n}"), &["vocal"]);
        rig.on_track(0, "fx.add", json!({ "kind": "compressor" }));
        let fx = rig.tracks()[0].props.fx[0].id;
        rig.click(rig.head(0).fx.unwrap().center(), NONE);
        let pos = rig.app.fx_list_layout().unwrap().rows[0].rect.center();
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
        rig.move_to(pos, NONE);
        if n == 0 {
            rig.press(pos, NONE);
            rig.frame(vec![button(false), button(true)], NONE);
        } else {
            rig.frame(vec![button(true), button(false)], NONE);
            rig.frame(vec![button(true)], NONE);
        }
        rig.release(pos, NONE);
        assert_eq!(rig.app.fx_windows(), [fx], "{slow}");
        assert!(rig.app.fx_list_layout().is_none(), "{slow}");
    }
}

#[test]
fn the_switch_at_the_top_of_the_headers_list_bypasses_the_whole_chain_and_the_list_stays() {
    let mut rig = Rig::with_tracks("fx-list-chain", &["vocal", "bass"]);
    rig.on_track(0, "fx.add", json!({ "kind": "compressor" }));
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    // An empty chain has no switch.
    rig.click(rig.head(1).fx.unwrap().center(), NONE);
    assert!(rig.app.fx_list_layout().unwrap().chain.is_none());
    rig.click(rig.head(0).fx.unwrap().center(), NONE);
    let list = rig.app.fx_list_layout().unwrap();
    let switch = list.chain.expect("a chain has its switch");
    assert!(list.heading.contains_rect(switch) && rig.texts_in(switch) == ["chain on"], "{:?}", rig.texts_in(switch));
    rig.click(switch.center(), NONE);
    assert!(rig.tracks()[0].props.fx_bypass);
    assert!(rig.tracks()[0].props.fx.iter().all(|slot| !slot.bypass), "each fx keeps its own switch");
    let list = rig.app.fx_list_layout().expect("the list stays open");
    assert_eq!(rig.texts_in(list.chain.unwrap()), ["all bypassed"]);
    rig.look_at("bypassed", list.rect.union(rig.head(0).rect).expand(6.0));
    rig.key(Key::Z, CMD);
    assert!(!rig.tracks()[0].props.fx_bypass, "one undo step");
    // The dot of the header and the list's switch are the same switch.
    rig.click(rig.app.fx_list_layout().unwrap().chain.unwrap().center(), NONE);
    rig.key(Key::Escape, NONE);
    rig.click(rig.head(0).fx_dot.unwrap().center(), NONE);
    assert!(!rig.tracks()[0].props.fx_bypass);
}

#[test]
fn a_header_button_whose_list_is_open_shows_no_tooltip_over_it() {
    let mut rig = Rig::with_tracks("fx-list-tip", &["vocal"]);
    rig.on_track(0, "fx.add", json!({ "kind": "eq" }));
    let fx = rig.head(0).fx.unwrap().center();
    let tip = "1 fx: open the chain";
    assert!(rig.tip_at(fx).iter().any(|t| t == tip), "the button at rest has its tip");
    rig.click(fx, NONE);
    assert!(rig.app.fx_list_layout().is_some());
    assert!(!rig.tip_at(fx).iter().any(|t| t == tip), "no tip over the open list");
    rig.look("open-no-tip");
    rig.key(Key::Escape, NONE);
    // The io button too.
    let io = rig.head(0).io.unwrap().center();
    assert!(rig.tip_at(io).iter().any(|t| t.starts_with("Io:")));
    rig.click(io, NONE);
    assert!(rig.app.io_list_layout().is_some());
    assert!(!rig.tip_at(io).iter().any(|t| t.starts_with("Io:")));
}

#[test]
fn replace_on_a_line_of_the_headers_list_turns_it_into_a_field_and_the_fx_chosen_takes_its_place() {
    let mut rig = Rig::with_tracks("fx-list-replace", &["vocal"]);
    for kind in ["compressor", "delay", "eq"] {
        rig.on_track(0, "fx.add", json!({ "kind": kind }));
    }
    let chain = |rig: &Rig| rig.tracks()[0].props.fx.clone();
    let delay = chain(&rig)[1].id;
    rig.on_track(0, "fx.toggle_bypass", json!({ "fx": delay.to_string() }));
    // The delay's window is open.
    rig.click(rig.head(0).fx.unwrap().center(), NONE);
    rig.click(rig.app.fx_list_layout().unwrap().rows[1].rect.center(), NONE);
    assert_eq!(rig.app.fx_windows(), [delay]);
    rig.click(rig.head(0).fx.unwrap().center(), NONE);
    let list = rig.app.fx_list_layout().unwrap();
    let row = list.rows[1].clone();
    // "replace" shows in the tag's place while the pointer is on the line, before the cross.
    rig.move_to(list.rows[0].rect.center(), NONE);
    assert!(!rig.texts_in(row.rect).iter().any(|t| t == "replace"));
    rig.move_to(row.rect.center(), NONE);
    assert!(rig.texts_in(row.rect).iter().any(|t| t == "replace"));
    assert!(row.replace.right() < row.remove.left() && row.rect.contains_rect(row.replace));

    // The line becomes the field, what it finds under it; Add fx makes way and the list stays.
    rig.click(row.replace.center(), NONE);
    let list = rig.app.fx_list_layout().expect("the list stays open");
    let field = list.replace.clone().expect("the line is a field");
    assert_eq!(field.field, row.rect);
    assert!(list.add.is_none() && list.rows.len() == 2);
    assert!(rig.texts_in(field.field).iter().any(|t| t == "Replace Delay with…"), "{:?}", rig.texts_in(field.field));
    assert_eq!(field.results.len(), 8);
    assert!(list.rows[1].rect.top() >= field.results[7].bottom(), "the EQ's line makes way");
    let (found, _) = rig.app.replace_list_found().unwrap();
    assert!(!found.iter().any(|t| t == "Piano"), "an fx is replaced by an fx: {found:?}");
    rig.text("tape");
    rig.look_at("field", rig.app.fx_list_layout().unwrap().rect.expand(6.0));
    let (found, selected) = rig.app.replace_list_found().unwrap();
    assert_eq!((found[selected].as_str(), selected), ("Tape echo", 0), "{found:?}");
    // Escape puts the line back; the list stays.
    rig.key(Key::Escape, NONE);
    assert!(rig.app.replace_list_open().is_none());
    let list = rig.app.fx_list_layout().expect("Escape let the field go, not the list");
    assert!(list.replace.is_none() && list.add.is_some());

    rig.move_to(list.rows[1].rect.center(), NONE);
    rig.click(list.rows[1].replace.center(), NONE);
    rig.text("tape");
    rig.key(Key::Enter, NONE);
    let after = chain(&rig);
    let names: Vec<_> = after.iter().map(|s| s.kind.key()).collect();
    assert_eq!(names, ["compressor", "tape", "eq"]);
    assert!(after[1].bypass, "it keeps the bypass");
    assert_eq!(rig.app.fx_windows(), [after[1].id], "the delay's window shows the tape");
    let list = rig.app.fx_list_layout().expect("the list stays open");
    assert!(list.replace.is_none() && list.rows.len() == 3);
    // One undo step brings the delay back.
    rig.key(Key::Z, CMD);
    assert_eq!(chain(&rig)[1].id, delay);
}

#[test]
fn an_instrument_is_offered_only_instruments_to_replace_it_and_a_click_on_one_replaces_it() {
    let mut rig = Rig::with_tracks("fx-list-replace-instrument", &["keys"]);
    rig.on_track(0, "fx.add", json!({ "kind": "piano" }));
    rig.click(rig.head(0).fx.unwrap().center(), NONE);
    let row = rig.app.fx_list_layout().unwrap().rows[0].clone();
    rig.move_to(row.rect.center(), NONE);
    rig.click(row.replace.center(), NONE);
    let (found, _) = rig.app.replace_list_found().expect("the field is open");
    assert!(found.iter().any(|t| t == "Drum machine") && !found.iter().any(|t| t == "EQ"), "{found:?}");
    rig.text("Drum machine");
    let results = rig.app.fx_list_layout().unwrap().replace.unwrap().results;
    rig.click(results[0].center(), NONE);
    assert_eq!(rig.tracks()[0].props.fx[0].kind.key(), "drums");
}

#[test]
fn the_name_in_a_built_in_windows_bar_opens_a_field_under_it_and_the_window_shows_the_fx_chosen() {
    let mut rig = Rig::with_tracks("fx-window-replace", &["vocal"]);
    rig.on_track(0, "fx.add", json!({ "kind": "delay" }));
    rig.click(rig.head(0).fx.unwrap().center(), NONE);
    rig.click(rig.app.fx_list_layout().unwrap().rows[0].rect.center(), NONE);
    let delay = rig.tracks()[0].props.fx[0].id;
    let window = rig.app.fx_window(delay).expect("its window is open");
    assert!(window.name.width() > 20.0 && window.name.left() > window.bypass.right() - 4.0);
    rig.click(window.name.center(), NONE);
    let list = rig.app.replace_window_layout().expect("the field hangs from the name");
    assert!(list.rect.top() >= window.name.bottom());
    let (found, selected) = rig.app.replace_list_found().unwrap();
    assert_ne!(found[selected], "Delay", "the one in place is not the one Enter takes");
    rig.key(Key::ArrowDown, NONE);
    assert_eq!(rig.app.replace_list_found().unwrap().1, selected + 1);
    rig.look_at("field", list.rect.union(window.rect).expand(6.0));
    // The name again lets it go.
    rig.click(window.name.center(), NONE);
    assert!(rig.app.replace_window_layout().is_none());
    rig.click(window.name.center(), NONE);
    rig.text("tape");
    rig.key(Key::Enter, NONE);
    let tape = rig.tracks()[0].props.fx[0].clone();
    assert_eq!(tape.kind.key(), "tape");
    assert_eq!(rig.app.fx_windows(), [tape.id]);
    assert!(rig.app.replace_window_layout().is_none());
    // A press beside the field lets it go.
    let window = rig.app.fx_window(tape.id).unwrap();
    rig.click(window.name.center(), NONE);
    rig.click(window.rect.center(), NONE);
    assert!(rig.app.replace_list_open().is_none());
}
