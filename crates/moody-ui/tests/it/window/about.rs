//! The About window: Moody's version and the notices of the components it is built on,
//! filtered by typing.

use super::*;
use moody_ui::{AboutLayout, notices};

fn layout(rig: &Rig) -> &AboutLayout {
    rig.app.about_layout().expect("the About window is open")
}

/// The name of the component the window shows.
fn chosen(rig: &Rig) -> String {
    let n = layout(rig).chosen.expect("a component is shown");
    notices().components[n].name.clone()
}

fn open(test: &str) -> Rig {
    let mut rig = Rig::new(test);
    rig.app.run_menu("about.open");
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    rig
}

fn wheel(rig: &mut Rig, at: egui::Pos2, by: f32) {
    rig.move_to(at, NONE);
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, -by),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    rig.frame(vec![wheel], NONE);
    rig.frame(vec![], NONE);
}

#[test]
fn the_notices_have_a_licence_text_for_every_component_under_a_licence_moody_can_ship() {
    let all = notices();
    assert!(all.components.len() > 200, "the notices list {} components", all.components.len());
    for name in ["egui", "cpal", "midir", "vst3", "clap-sys", "serde"] {
        assert!(all.components.iter().any(|c| c.name == name), "{name} is not in the notices");
    }
    // deny.toml's list: a closed-source Moody could ship all of them.
    let allowed = [
        "MIT",
        "MIT-0",
        "Apache-2.0",
        "Apache-2.0 WITH LLVM-exception",
        "BSD-1-Clause",
        "BSD-2-Clause",
        "BSD-3-Clause",
        "0BSD",
        "ISC",
        "Zlib",
        "BSL-1.0",
        "Unicode-3.0",
        "Unlicense",
        "CC0-1.0",
        "OFL-1.1",
        "Ubuntu-font-1.0",
    ];
    for component in &all.components {
        assert!(!component.licences.is_empty(), "{} has no licence text", component.name);
        for n in &component.licences {
            let licence = &all.licences[*n];
            assert!(allowed.contains(&licence.id.as_str()), "{} is taken under {}", component.name, licence.id);
            assert!(licence.text.len() > 100, "{}'s {} text is {:?}", component.name, licence.id, licence.text);
        }
    }
    // A component published under two is taken under the first that tools/about.toml lists.
    let midir = all.components.iter().find(|c| c.name == "rtrb").unwrap();
    assert_eq!((midir.expression.as_str(), all.taken(midir).as_str()), ("MIT OR Apache-2.0", "MIT"));
}

#[test]
fn about_moody_lists_every_component_and_typing_filters_them_by_name_or_licence() {
    let mut rig = open("about-filter");
    let all = notices().components.len();
    let said = rig.texts_in(layout(&rig).frame);
    for text in
        ["About Moody", env!("CARGO_PKG_VERSION"), &format!("{all} components"), "Filter by name or licence", "What's changed"]
    {
        assert!(said.iter().any(|s| s == text), "{text} is not drawn: {said:?}");
    }
    assert_eq!(layout(&rig).found.len(), all);
    // The first is shown, with its licence's text.
    assert_eq!(layout(&rig).chosen, Some(0));
    rig.look_at("open", layout(&rig).frame.expand(4.0));

    rig.text("midir");
    rig.frame(vec![], NONE);
    assert_eq!(chosen(&rig), "midir");
    let said = rig.texts_in(layout(&rig).frame);
    assert!(said.iter().any(|s| s == &format!("1 of {all} components")), "{said:?}");
    assert!(said.iter().any(|s| s == "Under MIT"), "{said:?}");
    let text = rig.texts_in(layout(&rig).text).join("\n");
    assert!(text.contains("Permission is hereby granted"), "the licence is not shown: {text}");
    rig.look_at("midir", layout(&rig).frame.expand(4.0));

    // A licence's name finds what is taken under it; every word must be found.
    for _ in 0.."midir".len() {
        rig.key(Key::Backspace, NONE);
    }
    rig.text("zlib");
    rig.frame(vec![], NONE);
    let found = layout(&rig).found.clone();
    assert!(!found.is_empty() && found.len() < all, "zlib finds {} of {all}", found.len());
    let names: Vec<&str> = found.iter().map(|n| notices().components[*n].name.as_str()).collect();
    assert!(names.contains(&"foldhash"), "{names:?}");
    rig.text(" nothing-is-called-this");
    rig.frame(vec![], NONE);
    assert!(layout(&rig).found.is_empty());
    assert_eq!(layout(&rig).chosen, None);
    let said = rig.texts_in(layout(&rig).frame);
    assert!(said.iter().any(|s| s.starts_with("Nothing is called")), "{said:?}");
}

#[test]
fn the_arrows_and_a_click_choose_a_component_and_the_wheel_scrolls_its_text() {
    let mut rig = open("about-choose");
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::ArrowDown, NONE);
    rig.frame(vec![], NONE);
    assert_eq!(layout(&rig).chosen, Some(2));
    rig.key(Key::ArrowUp, NONE);
    rig.frame(vec![], NONE);
    assert_eq!(layout(&rig).chosen, Some(1));
    // A click on a line shows it.
    let (rect, n) = layout(&rig).rows[4];
    rig.click(rect.center(), NONE);
    rig.frame(vec![], NONE);
    assert_eq!(layout(&rig).chosen, Some(n));

    // Apache's text is long: the wheel over it scrolls it, and over the column the column.
    rig.text("hound");
    rig.frame(vec![], NONE);
    assert_eq!(chosen(&rig), "hound");
    let (scroll, most) = layout(&rig).text_scroll;
    assert!(scroll == 0.0 && most > 200.0, "the text scrolls {scroll} of {most}");
    let text = layout(&rig).text;
    wheel(&mut rig, text.center(), 120.0);
    assert_eq!(layout(&rig).text_scroll.0, 120.0);
    rig.key(Key::PageDown, NONE);
    rig.frame(vec![], NONE);
    assert!(layout(&rig).text_scroll.0 > 120.0 + text.height() * 0.5);
    rig.look_at("scrolled", layout(&rig).frame.expand(4.0));
    // Another component's text starts from its top.
    for _ in 0.."hound".len() {
        rig.key(Key::Backspace, NONE);
    }
    rig.frame(vec![], NONE);
    let list = layout(&rig).list;
    let first = layout(&rig).rows[0].0;
    wheel(&mut rig, list.center(), 200.0);
    assert!(layout(&rig).rows[0].0.top() < first.top() || layout(&rig).rows[0].1 != 0, "the column did not scroll");
}

#[test]
fn escape_or_a_click_beside_closes_the_about_window_and_the_palette_finds_it() {
    let mut rig = open("about-close");
    rig.key(Key::Escape, NONE);
    assert!(rig.app.about_layout().is_none());
    rig.app.run_menu("about.open");
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    let frame = layout(&rig).frame;
    rig.click(pos2(frame.left() - 8.0, frame.center().y), NONE);
    rig.frame(vec![], NONE);
    assert!(rig.app.about_layout().is_none());
    // The palette has it, and opening the palette or the settings closes it.
    rig.key(Key::K, CMD);
    rig.text("licences");
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.palette().unwrap().first(), Some(&"about.open"));
    rig.key(Key::Enter, NONE);
    rig.frame(vec![], NONE);
    assert!(rig.app.about_layout().is_some());
    rig.app.run_menu("settings.open");
    rig.frame(vec![], NONE);
    assert!(rig.app.about_layout().is_none());
}
