//! The menu bar's model (A-10) and the context menus (A-11).

use super::*;

// ---- the menu bar's model (A-10) ------------------------------------------------------

#[test]
fn every_action_and_command_is_in_exactly_one_menu() {
    let mut rig = Rig::new("menus-all");
    let menus = rig.app.menus();
    assert!(menus.iter().all(|menu| menu.title != "More"), "something is in no menu: {:?}", menus.last());
    let in_menus: Vec<&str> = menus
        .iter()
        .flat_map(|menu| menu.lines())
        .filter_map(|item| match item {
            moody_ui::MenuItem::Action { id, .. } => Some(*id),
            _ => None,
        })
        .collect();
    let mut once = in_menus.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), in_menus.len(), "an id is in two menus");
    // What the palette lists, but for the settings, and the palette itself.
    rig.key(Key::K, CMD);
    let mut listed: Vec<&str> = rig.app.palette().unwrap().into_iter().filter(|id| !id.starts_with("setting.")).collect();
    listed.push("palette.open");
    // What works on one fx or send is reached from it, in the mixer, and not from a menu.
    assert!(moody_ui::IN_PLACE.iter().all(|id| listed.contains(id) && !once.contains(id)));
    listed.retain(|id| !moody_ui::IN_PLACE.contains(id));
    listed.sort_unstable();
    assert_eq!(once, listed);
    assert!(
        rig.app.session().actions().iter().all(|action| once.contains(&action.id) || moody_ui::IN_PLACE.contains(&action.id))
    );
    // No menu is empty, and a separator is never first, last or doubled.
    for menu in &menus {
        assert!(!menu.items.is_empty() && menu.items.first() != Some(&moody_ui::MenuItem::Separator), "{}", menu.title);
        assert!(menu.items.last() != Some(&moody_ui::MenuItem::Separator), "{}", menu.title);
        assert!(!menu.items.windows(2).any(|w| w[0] == w[1] && w[0] == moody_ui::MenuItem::Separator), "{}", menu.title);
    }
}

#[test]
fn a_menu_line_says_its_key_whether_it_applies_and_whether_it_asks_for_arguments() {
    let rig = Rig::new("menus-lines");
    let find = |id: &str| {
        rig.app.menus().into_iter().flat_map(|m| m.lines().into_iter().cloned().collect::<Vec<_>>()).find_map(|item| match item {
            moody_ui::MenuItem::Action { id: found, title, shortcut, enabled } if found == id => Some((title, shortcut, enabled)),
            _ => None,
        })
    };
    let (title, shortcut, enabled) = find("edit.undo").unwrap();
    assert_eq!((title.as_str(), shortcut, enabled), ("Undo", rig.app.shortcut("edit.undo"), true));
    assert!(shortcut_of_undo_is_a_key(&rig));
    // Nothing is selected: deleting items has nothing to work on.
    assert!(!find("item.delete").unwrap().2);
    assert!(!find("edit.redo").unwrap().2);
    // An action with an argument that has no default asks for it.
    assert_eq!(find("tempo.set").unwrap().0, "Set tempo…");
    assert_eq!(find("project.save").unwrap().0, "Save");
    assert_ne!(find("item.duplicate").unwrap().0, find("item.duplicate_to").unwrap().0);
}

#[test]
fn choosing_a_menu_line_does_what_its_key_does() {
    let mut keyed = Rig::new("menus-run-key");
    let mut menued = Rig::new("menus-run-menu");
    for rig in [&mut keyed, &mut menued] {
        rig.click(rig.at(2.0, 0, 0.6), NONE);
        assert_eq!(rig.selected(), 1);
    }
    keyed.key(Key::Backspace, NONE);
    menued.app.run_menu("item.delete");
    menued.frame(vec![], NONE);
    assert_eq!((keyed.items(0).len(), keyed.items(1).len()), (menued.items(0).len(), menued.items(1).len()));
    assert_eq!(menued.items(0).len(), 0);
    assert_eq!(keyed.undo_title(), menued.undo_title());
    assert_eq!(menued.undo_title(), Some("Delete items".into()));
    // The line that needs arguments opens the palette on them, as the palette does.
    menued.app.run_menu("tempo.set");
    menued.frame(vec![], NONE);
    assert!(menued.app.palette().is_some());
    assert_eq!(menued.app.palette_rows().len(), 4, "the fields of Set tempo");
}

#[test]
fn full_screen_is_in_the_view_menu_with_the_system_s_key_and_asks_the_window_to_enter_and_leave() {
    let mut rig = Rig::new("menus-full-screen");
    let view = rig.app.menus().into_iter().find(|m| m.title == "View").unwrap();
    assert!(view.lines().into_iter().any(|i| matches!(i, moody_ui::MenuItem::Action { id: "view.toggle_full_screen", .. })));
    assert_eq!(rig.app.shortcut("view.toggle_full_screen"), Some(if cfg!(target_os = "macos") { "⌃⌘F" } else { "F11" }.into()));
    let asked = |rig: &Rig| -> Vec<bool> {
        let commands = rig.output.viewport_output.values().flat_map(|v| v.commands.iter());
        commands.filter_map(|c| if let egui::ViewportCommand::Fullscreen(to) = c { Some(*to) } else { None }).collect()
    };
    rig.frame(vec![], NONE);
    assert!(asked(&rig).is_empty(), "nothing is asked of the window unasked");
    // The rig's window is not in full screen, so the line enters it; once only.
    rig.app.run_menu("view.toggle_full_screen");
    rig.frame(vec![], NONE);
    assert_eq!(asked(&rig), [true]);
    rig.frame(vec![], NONE);
    assert!(asked(&rig).is_empty());
    assert_eq!(rig.undo_title(), Some("Import audio".into()), "it is no edit of the project");
}

#[test]
fn settings_is_in_the_application_s_own_menu_and_help_comes_last_with_the_palette() {
    let mut rig = Rig::new("menus-settings-help");
    let menus = rig.app.menus();
    let lines = |title: &str| -> Vec<(&str, Option<String>)> {
        let menu = menus.iter().find(|menu| menu.title == title).unwrap_or_else(|| panic!("there is no {title} menu"));
        let lines = menu.lines().into_iter().filter_map(|item| match item {
            moody_ui::MenuItem::Action { id, shortcut, .. } => Some((*id, shortcut.clone())),
            _ => None,
        });
        lines.collect()
    };
    // On macOS these go in the menu named after the application: About Moody in place of
    // the system's, Settings… under it (A-14).
    assert_eq!(lines(moody_ui::APP), [("about.open", None), ("settings.open", Some(keys("⌘,")))]);
    assert_eq!(menus.last().map(|menu| menu.title), Some(moody_ui::HELP));
    let help: Vec<&str> = lines(moody_ui::HELP).into_iter().map(|(id, _)| id).collect();
    assert_eq!(
        help,
        [
            "palette.open",
            "settings.open_file",
            "keymap.open_file",
            "keymap.from_reaper",
            "keymap.save_reaper_script",
            "updates.news",
            "updates.check",
            "feedback.open",
            "logs.show"
        ]
    );
    // The rig keeps no log: the line says so rather than showing nothing.
    rig.app.run_menu("logs.show");
    assert_eq!(rig.app.message(), "no log is kept in this run");
    assert!(rig.app.revealed().is_empty());
    // Chosen there, it opens the window; chosen again, the window stays as it is.
    rig.app.run_menu("settings.open");
    rig.frame(vec![], NONE);
    rig.text("snap");
    rig.app.run_menu("settings.open");
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.settings_field(), Some(("snap", false)));
}

// ---- context menus (A-11) -------------------------------------------------------------

#[test]
fn a_right_click_on_an_unselected_item_selects_it_and_opens_the_item_menu() {
    let mut rig = Rig::new("context-item");
    assert!(rig.app.context_menu().is_none());
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    assert_eq!(rig.selected_items(), [rig.items(1)[0].id].into());
    let ids = rig.menu_ids();
    assert!(ids.contains(&"item.delete") && ids.contains(&"item.split_at_cursor"), "{ids:?}");
    assert!(!ids.contains(&"track.rename"));
    // Titles on the left, keys on the right, and "…" where an argument is wanted.
    let menu = rig.app.context_menu_rect().unwrap();
    let texts = rig.texts_in(menu);
    assert!(texts.contains(&"Delete items".to_string()) && texts.contains(&"Gain and fades".to_string()), "{texts:?}");
    assert!(!texts.contains(&"Set fade in…".to_string()), "a submenu's lines show only when it opens: {texts:?}");
    assert_eq!(rig.undo_title(), Some("Import audio".into()), "opening a menu is no edit");
}

#[test]
fn a_right_click_on_one_of_two_selected_items_keeps_both() {
    let mut rig = Rig::new("context-keep");
    rig.click(rig.at(2.0, 0, 0.6), NONE);
    rig.wait(1.0);
    rig.click(rig.at(2.0, 1, 0.6), SHIFT);
    assert_eq!(rig.selected(), 2);
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    assert_eq!(rig.selected(), 2);
    assert!(rig.app.context_menu().is_some());
}

#[test]
fn choosing_delete_in_the_item_menu_deletes_as_one_undo_step_and_closes_the_menu() {
    let mut rig = Rig::new("context-delete");
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    rig.wait(1.0);
    rig.choose("Delete items");
    assert!(rig.app.context_menu().is_none());
    assert_eq!((rig.items(0).len(), rig.items(1).len()), (1, 0));
    assert_eq!(rig.undo_title(), Some("Delete items".into()));
    rig.key(Key::Z, CMD);
    assert_eq!(rig.items(1).len(), 1);
    assert_eq!(rig.undo_title(), Some("Import audio".into()), "one step");
}

#[test]
fn escape_and_a_click_outside_close_the_menu_and_nothing_underneath_reacts() {
    let mut rig = Rig::new("context-close");
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    let (revision, selected) = (rig.app.session().revision(), rig.selected_items());
    // Keys do not run their actions while it is open.
    rig.key(Key::Space, NONE);
    assert!(!rig.app.playing() && rig.app.context_menu().is_some());
    rig.key(Key::Escape, NONE);
    assert!(rig.app.context_menu().is_none());
    assert_eq!((rig.app.session().revision(), rig.selected_items()), (revision, selected.clone()));

    // A click outside closes it, and does not also select what is under it.
    rig.wait(1.0);
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    rig.wait(1.0);
    rig.click(rig.at(2.0, 0, 0.6), NONE);
    assert!(rig.app.context_menu().is_none());
    assert_eq!(rig.selected_items(), selected, "the click only closed the menu");
    // The next click is an ordinary one again.
    rig.wait(1.0);
    rig.click(rig.at(2.0, 0, 0.6), NONE);
    assert_eq!(rig.selected_items(), [rig.items(0)[0].id].into());
}

#[test]
fn a_greyed_line_does_nothing_and_leaves_the_menu_open() {
    let mut rig = Rig::new("context-disabled");
    // Away from the empty space's playhead, nothing is selected: select-none has nothing
    // to do, and with no range the range cannot be cleared.
    rig.right_click(rig.at(8.0, 0, 0.6), NONE);
    let lines = rig.app.context_menu().unwrap();
    let off = lines.iter().find_map(|line| match line {
        moody_ui::MenuItem::Action { id: "range.clear", title, enabled: false, .. } => Some(title.clone()),
        _ => None,
    });
    let title = off.expect("Clear time range is greyed out without a range");
    let revision = rig.app.session().revision();
    rig.wait(1.0);
    rig.choose(&title);
    assert!(rig.app.context_menu().is_some(), "a greyed line keeps the menu open");
    assert_eq!(rig.app.session().revision(), revision);
    assert!(rig.app.message().is_empty());
}

#[test]
fn every_kind_of_thing_has_a_menu_of_its_own() {
    // A track header.
    let mut rig = Rig::new("context-kinds");
    rig.right_click(rig.header(1, 0.5), NONE);
    assert_eq!(rig.selected_track_ids(), [rig.track_ids()[1]]);
    let header = rig.menu_ids();
    assert!(header.contains(&"track.rename") && header.contains(&"track.delete") && !header.contains(&"item.delete"));
    rig.key(Key::Escape, NONE);

    // The ruler puts the playhead there, and leaves the range alone.
    rig.wait(1.0);
    let ruler = pos2(rig.at(3.0, 0, 0.0).x, rig.app.layout().ruler.center().y);
    rig.right_click(ruler, CMD);
    assert!((rig.cursor() - 3.0).abs() < 1e-3, "{}", rig.cursor());
    assert_eq!(range(&rig), None);
    let ids = rig.menu_ids();
    assert!(ids.contains(&"range.toggle") && ids.contains(&"marker.add") && !ids.contains(&"track.rename"));
    rig.key(Key::Escape, NONE);

    // The empty part of a lane: the playhead goes there and the selection ends.
    rig.wait(1.0);
    rig.click(rig.at(2.0, 0, 0.6), NONE);
    rig.wait(1.0);
    rig.right_click(rig.at(6.0, 0, 0.6), CMD);
    assert!((rig.cursor() - 6.0).abs() < 1e-3, "{}", rig.cursor());
    assert_eq!(rig.selected(), 0);
    let ids = rig.menu_ids();
    assert!(ids.contains(&"select.all_items") && ids.contains(&"track.add") && !ids.contains(&"item.delete"));
    rig.key(Key::Escape, NONE);
    assert_eq!(rig.undo_title(), Some("Import audio".into()));
}

#[test]
fn a_right_click_on_a_take_or_a_lanes_header_opens_its_menu() {
    let mut rig = Rig::new("context-take");
    rig.record(0, 1.0, 3.0);
    let take = rig.tracks()[0].lanes[1].items[0].id;
    rig.click(rig.at(8.0, 0, 0.5), NONE);
    // In the track's own row: the piece that plays there, as an item.
    rig.right_click(rig.at(2.0, 0, 0.6), NONE);
    assert_eq!(rig.selected_items(), [take].into());
    assert!(rig.menu_ids().contains(&"item.toggle_mute"));
    rig.key(Key::Escape, NONE);

    // An item in a lane row and a lane's header have their own.
    rig.wait(1.0);
    rig.right_click(rig.on_lane(2.0, 0, 0.5), NONE);
    assert_eq!(rig.menu_ids()[..2], ["item.split_at_cursor", "item.toggle_mute"]);
    assert_eq!(rig.selected_items(), [rig.tracks()[0].lanes[0].items[1].id].into(), "the muted piece under the take");
    rig.key(Key::Escape, NONE);
    let header = rig.take_head(1).center();
    rig.wait(1.0);
    rig.right_click(header, NONE);
    let ids = rig.menu_ids();
    assert!(ids.contains(&"lane.audition") && ids.contains(&"lane.rename") && ids.contains(&"lanes.clean_up"), "{ids:?}");
    // Choosing "Hear lane alone" runs at once: the lane is known.
    rig.wait(1.0);
    rig.choose("Hear lane alone");
    assert_eq!(rig.app.session().view().audition, Some(rig.tracks()[0].lanes[1].id));
    assert!(rig.app.palette().is_none());
}

#[test]
fn a_right_click_on_a_section_picks_it_and_its_lines_know_which() {
    let mut rig = Rig::with_section("context-section");
    let id = rig.sections()[0].id;
    rig.right_click(rig.in_sections(5.0), NONE);
    let ids = rig.menu_ids();
    assert!(ids.contains(&"section.remove") && ids.contains(&"section.rename"), "{ids:?}");
    let texts = rig.texts_in(rig.app.context_menu_rect().unwrap());
    assert!(texts.contains(&"Remove section".to_string()) && texts.contains(&"Rename section…".to_string()), "{texts:?}");
    rig.wait(1.0);
    rig.choose("Remove section");
    assert!(rig.sections().iter().all(|s| s.id != id));
    // The empty Sections lane and the Tempo lane have theirs.
    rig.wait(1.0);
    rig.right_click(rig.in_sections(9.0), NONE);
    assert!(rig.menu_ids().contains(&"section.add"));
    rig.key(Key::Escape, NONE);
    rig.wait(1.0);
    rig.right_click(rig.in_tempo(300.0), NONE);
    assert!(rig.menu_ids().contains(&"tempo.set"));
}

#[test]
fn a_right_click_on_a_tempo_point_names_its_bar() {
    let mut rig = Rig::with_tempo_point("context-tempo");
    rig.right_click(rig.in_tempo(4.0 * 60.0 + 8.0), NONE);
    let ids = rig.menu_ids();
    assert!(ids.contains(&"tempo.remove_point"), "{ids:?}");
    rig.wait(1.0);
    rig.choose("Remove tempo change");
    assert_eq!(rig.points(), [(1, 120.0, false)]);
}

#[test]
fn a_ctrl_click_opens_the_menu_when_let_go_and_a_ctrl_drag_still_slips() {
    let mut rig = Rig::new("context-ctrl");
    let at = rig.at(2.0, 1, 0.6);
    let revision = rig.app.session().revision();
    rig.press(at, CTRL);
    assert!(rig.app.context_menu().is_none(), "not before the button is let go");
    rig.release(at, CTRL);
    assert!(rig.app.context_menu().is_some());
    assert_eq!(rig.selected_items(), [rig.items(1)[0].id].into());
    assert_eq!(rig.app.session().revision(), revision, "no edit, no preview");
    assert!(!rig.app.session().previewing());
    assert_eq!(rig.undo_title(), Some("Import audio".into()));
    rig.key(Key::Escape, NONE);

    // A ⌃-click on a header opens its menu and keeps the selection of headers.
    rig.wait(1.0);
    rig.click(rig.header(0, 0.5), SHIFT);
    rig.wait(1.0);
    rig.click(rig.header(1, 0.5), SHIFT);
    assert_eq!(rig.selected_tracks(), 2);
    rig.wait(1.0);
    rig.click(rig.header(1, 0.5), CTRL);
    assert_eq!(rig.selected_tracks(), 2);
    assert!(rig.menu_ids().contains(&"track.rename"));
    rig.key(Key::Escape, NONE);

    // Dragging with ⌃ slips the content, as before, and opens no menu. The item is cut
    // short first, so that there is audio to slip.
    let id = rig.items(1)[0].id;
    let session = rig.app.session_mut();
    session.view_mut().selection.items = [id].into();
    session.run("item.trim_by", serde_json::json!({ "end": -1.0 })).unwrap();
    rig.wait(1.0);
    let before = rig.items(1)[0].clone();
    rig.drag(at, at - vec2(60.0, 0.0), CTRL);
    assert!(rig.app.context_menu().is_none());
    let after = rig.items(1)[0].clone();
    assert_eq!((after.start, after.len), (before.start, before.len));
    assert!(after.offset() != before.offset(), "the content slipped");
    assert_eq!(rig.undo_title(), Some("Slip item contents".into()));
}

#[test]
fn a_ctrl_click_on_a_headers_button_opens_the_menu_and_does_not_press_the_button() {
    let mut rig = Rig::new("context-ctrl-button");
    let [mute, solo] = rig.head(1).buttons;
    let state = |rig: &Rig| (rig.tracks()[1].props.mute, rig.tracks()[1].props.solo);
    let undo = rig.undo_title();
    for button in [mute, solo] {
        rig.click(button.center(), CTRL);
        assert!(rig.menu_ids().contains(&"track.rename"), "the header's menu");
        assert_eq!(state(&rig), (false, false));
        rig.key(Key::Escape, NONE);
        rig.wait(1.0);
        // As a right click, which never pressed it.
        rig.right_click(button.center(), NONE);
        assert!(rig.menu_ids().contains(&"track.rename"));
        assert_eq!(state(&rig), (false, false));
        rig.key(Key::Escape, NONE);
        rig.wait(1.0);
    }
    assert_eq!(rig.undo_title(), undo, "nothing to undo");
    // The menu is that of the track pointed at, which it selects, as a right click does.
    assert_eq!(rig.app.session().view().selection.tracks, [rig.tracks()[1].id].into());
    // A plain click still presses it.
    rig.click(mute.center(), NONE);
    assert_eq!(state(&rig), (true, false));
}

#[test]
fn a_menu_near_the_bottom_right_corner_stays_inside_the_window() {
    let mut rig = Rig::new("context-corner");
    // Empty space in the lanes, at the very corner of the window.
    let corner = rig.app.layout().lanes.max - vec2(4.0, 4.0);
    rig.right_click(corner, NONE);
    let menu = rig.app.context_menu_rect().expect("a menu opens in the corner");
    let window = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1440.0, 900.0));
    assert!(window.contains_rect(menu), "{menu:?}");
    assert!(menu.right() <= corner.x + 0.5 && menu.bottom() <= corner.y + 0.5, "it hangs up and to the left");
    let texts = rig.texts_in(menu);
    assert!(!texts.is_empty());
    for (rect, text) in rig.texts().into_iter().filter(|(r, _)| menu.intersects(*r)) {
        assert!(menu.contains_rect(rect.shrink(0.5)), "{text:?} sticks out of the menu: {rect:?}");
    }
    // And near the top left it hangs down and to the right of the pointer: the ruler's,
    // which is shorter than the window under it (a header's is not).
    rig.key(Key::Escape, NONE);
    rig.wait(1.0);
    let ruler = rig.app.layout().ruler;
    let at = pos2(ruler.left() + 40.0, ruler.center().y);
    rig.right_click(at, NONE);
    let menu = rig.app.context_menu_rect().unwrap();
    assert!(menu.left() >= at.x - 0.5 && menu.top() >= at.y - 0.5 && window.contains_rect(menu));
}

#[test]
fn the_arrow_keys_and_return_work_the_menu() {
    let mut rig = Rig::new("context-keys");
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    // Up from nothing reaches the last line, Delete items; Down and Up move between lines.
    rig.key(Key::ArrowUp, NONE);
    rig.key(Key::ArrowUp, NONE);
    rig.key(Key::ArrowDown, NONE);
    assert!(rig.app.context_menu().is_some());
    rig.key(Key::Enter, NONE);
    assert!(rig.app.context_menu().is_none());
    assert_eq!(rig.items(1).len(), 0);
    assert_eq!(rig.undo_title(), Some("Delete items".into()));
}

#[test]
fn no_menu_is_longer_than_a_screen_and_its_submenus_are_one_level_deep() {
    let rig = Rig::new("menus-lengths");
    let count = |items: &[moody_ui::MenuItem]| items.iter().filter(|i| **i != moody_ui::MenuItem::Separator).count();
    let titles = |items: &[moody_ui::MenuItem]| -> Vec<String> {
        items
            .iter()
            .filter_map(|i| match i {
                moody_ui::MenuItem::Action { title, .. } => Some(title.clone()),
                moody_ui::MenuItem::Sub { title, .. } => Some(title.to_string()),
                _ => None,
            })
            .collect()
    };
    let menus = rig.app.menus();
    for menu in &menus {
        assert!(count(&menu.items) <= 25, "{} has {} lines", menu.title, count(&menu.items));
        let mut seen = titles(&menu.items);
        for item in &menu.items {
            let moody_ui::MenuItem::Sub { title, items } = item else { continue };
            assert!((1..=13).contains(&count(items)), "{} › {title} has {} lines", menu.title, count(items));
            assert!(
                items.iter().all(|i| !matches!(i, moody_ui::MenuItem::Sub { .. })),
                "{} › {title} holds a submenu",
                menu.title
            );
            assert!(
                items.first() != Some(&moody_ui::MenuItem::Separator) && items.last() != Some(&moody_ui::MenuItem::Separator)
            );
            seen.extend(titles(items).into_iter().map(|t| format!("{title} › {t}")));
        }
        let all = seen.len();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), all, "two lines of {} read the same", menu.title);
        assert!(seen.iter().all(|t| !t.ends_with("……")), "{seen:?}");
    }
    // What is inside the item the Editor shows is the Editor's, not Item's.
    let ids = |title: &str| -> Vec<&str> {
        let menu = menus.iter().find(|m| m.title == title).unwrap();
        menu.lines()
            .into_iter()
            .filter_map(|i| if let moody_ui::MenuItem::Action { id, .. } = i { Some(*id) } else { None })
            .collect()
    };
    assert!(ids("Editor").contains(&"note.transpose") && ids("Editor").contains(&"pitch.correct"));
    assert!(!ids("Item").contains(&"note.transpose") && ids("Item").contains(&"item.split_at_cursor"));
    // Inside a submenu a line loses the prefix the submenu says.
    let editor = menus.iter().find(|m| m.title == "Editor").unwrap();
    let drum_map = editor.items.iter().find_map(|i| match i {
        moody_ui::MenuItem::Sub { title: "Drum map", items } => Some(titles(items)),
        _ => None,
    });
    assert!(drum_map.unwrap().contains(&"Rename…".to_string()));
}

#[test]
fn resting_on_a_line_with_a_submenu_opens_it_beside_the_menu_and_its_line_runs() {
    let mut rig = Rig::new("context-sub-rest");
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    assert!(rig.app.context_submenu().is_none());
    let line = rig.menu_row("Transients");
    rig.move_to(line, NONE);
    rig.wait(0.05);
    assert!(rig.app.context_submenu().is_none(), "not before the pointer has rested");
    rig.wait(0.2);
    let sub = rig.app.context_submenu_rect().expect("the submenu opens after resting");
    let menu = rig.app.context_menu_rect().unwrap();
    assert!(sub.left() > menu.center().x && (sub.top() - (line.y - 12.0 - 4.0)).abs() < 1.0, "{sub:?} beside {menu:?}");
    let texts = rig.texts_in(sub);
    assert!(texts.contains(&"Split items at transients".to_string()), "{texts:?}");
    // Resting on another line closes it.
    rig.move_to(rig.menu_row("Mute or unmute items"), NONE);
    rig.wait(0.2);
    assert!(rig.app.context_submenu().is_none());
    // Choosing a line of it runs it on the item, and closes the menu.
    rig.choose("Show or hide transients");
    assert!(rig.app.context_menu().is_none());
    assert_eq!(rig.texts().iter().filter(|(_, t)| t == "Split items at transients").count(), 0);
}

#[test]
fn the_arrow_keys_open_and_close_a_submenu_and_escape_closes_it_before_the_menu() {
    let mut rig = Rig::new("context-sub-keys");
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    // The pointer lights the line, without resting there long enough to open it.
    rig.move_to(rig.menu_row("Gain and fades"), NONE);
    assert!(rig.app.context_submenu().is_none());
    rig.key(Key::ArrowRight, NONE);
    let sub = rig.app.context_submenu().expect("→ opens the submenu");
    assert!(sub.iter().any(|i| matches!(i, moody_ui::MenuItem::Action { id: "item.set_fade_in", .. })));
    rig.key(Key::ArrowLeft, NONE);
    assert!(rig.app.context_submenu().is_none() && rig.app.context_menu().is_some(), "← closes the submenu alone");
    rig.key(Key::Enter, NONE);
    assert!(rig.app.context_submenu().is_some(), "Return opens it too");
    rig.key(Key::Escape, NONE);
    assert!(rig.app.context_submenu().is_none() && rig.app.context_menu().is_some(), "Escape closes the submenu first");
    // Stretch's: → lights its first line, Down the second, Varispeed, and Return runs it.
    rig.move_to(rig.menu_row("Stretch"), NONE);
    rig.key(Key::ArrowRight, NONE);
    rig.key(Key::ArrowDown, NONE);
    rig.key(Key::Enter, NONE);
    assert!(rig.app.context_menu().is_none());
    assert_ne!(rig.undo_title(), Some("Import audio".into()), "Varispeed ran");
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.context_menu().is_none(), "with no submenu open Escape closes the menu");
}

#[test]
fn a_ctrl_press_let_go_under_the_palette_opens_no_menu_at_the_next_click_there() {
    let mut rig = Rig::new("context-ctrl-stale");
    let at = rig.at(2.0, 1, 0.6);
    rig.press(at, CTRL);
    // The palette opens while the button is down, and is over the timeline when let go.
    rig.app.run_menu("palette.open");
    rig.frame(vec![], CTRL);
    rig.release(at, CTRL);
    assert!(rig.app.palette().is_some());
    assert!(rig.app.context_menu().is_none());
    // A plain click there closes the palette, and is not a ⌃-click.
    rig.wait(1.0);
    rig.click(at, NONE);
    assert!(rig.app.palette().is_none());
    assert!(rig.app.context_menu().is_none(), "a plain click opened {:?}", rig.app.context_menu());
}

/// The top lines of the open context menu: an action's id, or a submenu's title.
fn top_lines(rig: &Rig) -> Vec<String> {
    let lines = rig.app.context_menu().expect("a menu is open");
    let top = |line: &moody_ui::MenuItem| match line {
        moody_ui::MenuItem::Action { id, .. } => Some(id.to_string()),
        moody_ui::MenuItem::Sub { title, .. } => Some(format!("›{title}")),
        _ => None,
    };
    lines.iter().filter_map(top).collect()
}

#[test]
fn a_strips_and_a_takes_menus_have_the_submenus_of_the_headers_and_the_items() {
    let mut rig = Rig::new("context-strip-take");
    rig.open_mixer();
    rig.right_click(rig.strip(1).name.center(), NONE);
    let strip = top_lines(&rig);
    // As the header's: the name first, freeze one line, the presets a submenu.
    assert_eq!(strip[..2], ["track.rename", "track.set_colour"]);
    assert!(strip.contains(&"track.toggle_freeze".into()) && strip.contains(&"›Presets".into()), "{strip:?}");
    assert!(!rig.menu_ids().contains(&"track.freeze") && !rig.menu_ids().contains(&"track.unfreeze"));
    rig.key(Key::Escape, NONE);
    rig.key(Key::Num1, CMD);

    rig.record(0, 1.0, 3.0);
    rig.wait(1.0);
    rig.right_click(rig.on_lane(2.0, 0, 0.5), NONE);
    let take = top_lines(&rig);
    assert!(take.contains(&"›Gain and fades".into()) && !take.contains(&"item.set_fade_in".into()), "{take:?}");
    rig.choose("Set fade in…");
    assert!(rig.app.context_menu().is_none());
}

// ---- typing filters an open menu (#menufilter) --------------------------------------------

/// The titles of the lines the open menu shows, in order.
fn menu_titles(rig: &Rig) -> Vec<String> {
    let lines = rig.app.context_menu().expect("a menu");
    lines
        .iter()
        .filter_map(|line| if let moody_ui::MenuItem::Action { title, .. } = line { Some(title.clone()) } else { None })
        .collect()
}

#[test]
fn typing_in_an_open_menu_filters_it_and_finds_the_lines_of_its_submenus() {
    let mut rig = Rig::new("menu-filter");
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    let whole = rig.app.context_menu_rect().unwrap();
    rig.text("fade");
    // Best first: the fades of the submenu; a line whose letters only lie scattered comes after.
    assert_eq!(menu_titles(&rig)[..2], ["Set fade in…", "Set fade out…"], "{:?}", menu_titles(&rig));
    assert!(!menu_titles(&rig).contains(&"Delete items".to_string()));
    let menu = rig.app.context_menu_rect().unwrap();
    let texts = rig.texts_in(menu);
    assert!(texts.contains(&"fade".to_string()), "the filter shows what was typed: {texts:?}");
    assert!(texts.contains(&"Gain and fades › Set fade in…".to_string()), "a submenu's line says where it is: {texts:?}");
    assert!(!texts.contains(&"Delete items".to_string()));
    assert_eq!(menu.min, whole.min, "it keeps its top-left corner");
    assert!(menu.width() >= whole.width() && menu.height() < whole.height(), "only its foot moves: {whole:?} {menu:?}");
    rig.look_at("fade", menu.union(whole).expand(8.0));
    // Emptying the filter gives the whole menu back, where it was.
    for _ in 0..4 {
        rig.key(Key::Backspace, NONE);
    }
    assert!(rig.texts_in(whole).contains(&"Gain and fades".to_string()));
    assert_eq!(rig.app.context_menu_rect().unwrap(), whole);
}

#[test]
fn initials_find_a_line_as_in_the_palette_and_enter_runs_the_lit_one() {
    let mut rig = Rig::new("menu-filter-run");
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    let (revision, count) = (rig.app.session().revision(), rig.items(1).len());
    // S would split: in an open menu it is typed, and nothing else happens.
    rig.text("sic");
    assert_eq!((rig.app.session().revision(), rig.items(1).len()), (revision, count));
    // The cursor is not over the item, so the split is greyed: found, but last.
    assert_eq!(menu_titles(&rig).last().map(String::as_str), Some("Split items at cursor"), "{:?}", menu_titles(&rig));
    rig.key(Key::Backspace, ALT);
    rig.text("rip");
    assert_eq!(menu_titles(&rig).first().map(String::as_str), Some("Render items in place"), "initials: {:?}", menu_titles(&rig));
    rig.key(Key::Backspace, ALT);
    rig.text("mute");
    assert_eq!(menu_titles(&rig).first().map(String::as_str), Some("Mute or unmute items"));
    rig.key(Key::Enter, NONE);
    assert!(rig.app.context_menu().is_none());
    assert_eq!(rig.undo_title(), Some("Mute or unmute items".into()));
}

#[test]
fn escape_empties_the_filter_first_and_closes_the_menu_second() {
    let mut rig = Rig::new("menu-filter-escape");
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    let whole = menu_titles(&rig);
    // A space alone does not start a filter.
    rig.text(" ");
    assert_eq!(menu_titles(&rig), whole);
    rig.text("rev");
    assert_ne!(menu_titles(&rig), whole);
    rig.key(Key::Escape, NONE);
    assert_eq!(menu_titles(&rig), whole);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.context_menu().is_none());
}

#[test]
fn a_filter_that_finds_nothing_in_the_menu_carries_what_was_typed_to_the_palette() {
    let mut rig = Rig::new("menu-filter-palette");
    rig.right_click(rig.at(2.0, 1, 0.6), NONE);
    rig.text("loop");
    assert_eq!(menu_titles(&rig), ["Nothing in this menu matches", "Search every action for “loop”"]);
    rig.look_at("nothing", rig.app.context_menu_rect().unwrap().expand(8.0));
    rig.key(Key::Enter, NONE);
    assert!(rig.app.context_menu().is_none());
    assert_eq!(rig.app.palette_field(), Some(("loop", 4)));
    assert!(rig.app.palette().unwrap().contains(&"transport.toggle_loop"), "{:?}", rig.app.palette());
}
