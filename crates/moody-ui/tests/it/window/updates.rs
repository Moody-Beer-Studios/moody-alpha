//! New versions of Moody (`#updates`): the first start's question, the status line's icon and
//! its card while a version waits, What's changed, Settings › Updates and the About window's
//! notes. No look reaches GitHub and nothing is installed: the rig gives stand-ins, and a
//! version that waits is one the test writes into the updater's state.

use super::*;
use moody_ui::{UpdateButton, Updates};
use moody_update::{Found, Install, Place, Ready, State as Kept, Version};
use std::path::{Path, PathBuf};

fn latest(_: &Path, _: &Install) -> Result<Found, String> {
    Ok(Found::Latest)
}

fn handed(_: &Path, _: &Path, _: &Place, _: bool) -> Result<(), String> {
    Ok(())
}

fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

/// The updater's folder of `test`, empty.
fn folder(test: &str) -> PathBuf {
    let dir = Rig::home(test).join("Update");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn updates(dir: &Path, had: Option<&str>) -> Updates {
    Updates {
        dir: dir.to_owned(),
        install: Install::Can(Place::Linux(dir.join("local"))),
        running: v("0.1.0-alpha.1"),
        had: had.map(v),
        look: latest,
        hand_over: handed,
    }
}

/// A window whose updates find `9.0.0` downloaded and waiting, with `settings`.
fn waiting(test: &str, settings: &str) -> Rig {
    let dir = folder(test);
    let file = dir.join("downloads").join("moody-9.0.0-linux-x86_64.tar.gz");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"signed").unwrap();
    let ready = Ready {
        version: v("9.0.0"),
        file,
        notes: "### New\n\n- A softer piano. See [the keys](docs/keys.html).\n".into(),
        page: "https://github.com/Moody-Beer-Studios/moody/releases/tag/v9.0.0".into(),
    };
    Kept { ready: Some(ready), ..Default::default() }.save(&dir).unwrap();
    let mut rig = Rig::open_with_files(test, vec![], None, Some(settings));
    rig.app.set_updates(Some(updates(&dir, None)));
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    rig
}

fn said(rig: &Rig, text: &str) -> bool {
    rig.texts().iter().any(|(_, t)| t == text)
}

fn button(rig: &Rig, which: UpdateButton) -> egui::Pos2 {
    let cards = rig.app.update_cards();
    let news = rig.app.news_layout().map(|n| n.buttons.clone()).unwrap_or_default();
    let all = cards.buttons.iter().chain(news.iter());
    all.filter(|(_, b)| *b == which).map(|(r, _)| r.center()).next().unwrap_or_else(|| panic!("no {which:?} in sight"))
}

#[test]
fn the_first_start_asks_once_and_keep_moody_up_to_date_looks_once_a_day() {
    let dir = folder("updates-ask");
    let mut rig = Rig::new("updates-ask");
    rig.app.set_updates(Some(updates(&dir, None)));
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    assert!(said(&rig, "New versions of Moody"));
    let (frame, _, keep) = rig.app.update_cards().ask.expect("the card is up");
    // The window works around it: a press in the timeline is the timeline's.
    assert!(!frame.contains(rig.at(1.0, 0, 0.5)));
    rig.click(keep.center(), NONE);
    assert_eq!(rig.app.message(), "Moody looks for a new version once a day");
    rig.frame(vec![], NONE);
    assert!(rig.app.update_cards().ask.is_none());
    assert!(!said(&rig, "New versions of Moody"));
    let settings = std::fs::read_to_string(Rig::home("updates-ask").join("settings.toml")).unwrap();
    assert!(settings.contains("updates = \"daily\""), "{settings}");
    // Looked at once, as it is a day since never: the stand-in finds nothing newer.
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    rig.frame(vec![], NONE);
    while rig.app.update_looking() {
        assert!(Instant::now() < deadline, "the look never ended");
        rig.frame(vec![], NONE);
    }
    assert!(rig.app.layout().status_piece("update").is_none());
}

#[test]
fn not_now_never_looks() {
    let dir = folder("updates-not-now");
    let mut rig = Rig::new("updates-not-now");
    rig.app.set_updates(Some(updates(&dir, None)));
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    let (_, not_now, _) = rig.app.update_cards().ask.expect("the card is up");
    rig.click(not_now.center(), NONE);
    rig.frame(vec![], NONE);
    assert!(rig.app.update_cards().ask.is_none());
    assert!(!rig.app.update_looking());
    let settings = std::fs::read_to_string(Rig::home("updates-not-now").join("settings.toml")).unwrap();
    assert!(settings.contains("updates = \"never\""), "{settings}");
}

#[test]
fn a_version_that_waits_is_an_icon_whose_card_restarts_into_it() {
    let mut rig = waiting("updates-restart", "updates = \"never\"\n");
    let icon = rig.app.layout().status_piece("update").expect("the icon is on the status line");
    assert!(rig.status().is_empty() || !rig.status().iter().any(|s| s.contains("9.0.0")), "an icon, no words");
    rig.click(icon.center(), NONE);
    assert!(said(&rig, "Moody 9.0.0 is ready"));
    // A second click folds it; Escape does too.
    rig.click(icon.center(), NONE);
    assert!(rig.app.update_cards().card.is_none());
    rig.click(icon.center(), NONE);
    rig.key(Key::Escape, NONE);
    rig.frame(vec![], NONE);
    assert!(rig.app.update_cards().card.is_none());
    rig.click(icon.center(), NONE);
    let restart = button(&rig, UpdateButton::Restart);
    rig.click(restart, NONE);
    assert_eq!(rig.app.update_handed(), Some(true));
}

#[test]
fn whats_new_shows_the_versions_notes_with_restart_and_install() {
    let mut rig = waiting("updates-news-ahead", "updates = \"never\"\n");
    let icon = rig.app.layout().status_piece("update").unwrap();
    rig.click(icon.center(), NONE);
    let news = button(&rig, UpdateButton::News);
    rig.click(news, NONE);
    rig.frame(vec![], NONE);
    let layout = rig.app.news_layout().expect("What's changed is open").clone();
    assert_eq!(layout.foot, "Not installed yet: Moody 0.1.0-alpha.1 is running");
    assert!(said(&rig, "Moody 9.0.0"));
    assert!(said(&rig, "NEW"));
    assert!(said(&rig, "Restart and install"));
    let (link, url) = layout.links.first().expect("the link is in sight").clone();
    assert_eq!(url, "https://moody-beer-studios.github.io/docs/keys.html");
    rig.click(link.center(), NONE);
    assert_eq!(rig.app.links_opened(), [url.as_str()]);
    let later = button(&rig, UpdateButton::Later);
    rig.click(later, NONE);
    rig.frame(vec![], NONE);
    assert!(rig.app.news_layout().is_none());
    assert_eq!(rig.app.update_handed(), None);
}

#[test]
fn skip_this_version_forgets_it_and_the_icon_goes() {
    let mut rig = waiting("updates-skip", "updates = \"never\"\n");
    let icon = rig.app.layout().status_piece("update").unwrap();
    rig.click(icon.center(), NONE);
    let skip = button(&rig, UpdateButton::Skip);
    rig.click(skip, NONE);
    rig.frame(vec![], NONE);
    assert!(rig.app.layout().status_piece("update").is_none());
    let kept = Kept::load(&Rig::home("updates-skip").join("Update"));
    assert_eq!(kept.skip, Some(v("9.0.0")));
    assert!(kept.ready.is_none());
}

#[test]
fn quitting_installs_the_waiting_version_unless_the_person_said_only_when_i_say() {
    let mut rig = waiting("updates-quit", "updates = \"never\"\n");
    rig.app.quitting();
    assert_eq!(rig.app.update_handed(), Some(false));
    let mut rig = waiting("updates-quit-ask", "updates = \"never\"\nupdate_install = \"ask\"\n");
    rig.app.quitting();
    assert_eq!(rig.app.update_handed(), None);
}

#[test]
fn the_first_start_after_an_update_shows_whats_changed_since_the_version_before() {
    let dir = folder("updates-after");
    let mut rig = Rig::open_with_files("updates-after", vec![], None, Some("updates = \"never\"\n"));
    rig.app.set_updates(Some(updates(&dir, Some("0.0.1"))));
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    let layout = rig.app.news_layout().expect("What's changed opened by itself").clone();
    assert_eq!(layout.foot, "Help › What's changed shows this again");
    assert!(said(&rig, "Moody 0.1.0-alpha.1"));
    rig.key(Key::Escape, NONE);
    assert!(rig.app.news_layout().is_none());
    // Not with After an update: Don't show.
    let mut rig = Rig::open_with_files("updates-after", vec![], None, Some("updates = \"never\"\nupdate_notes = \"hide\"\n"));
    rig.app.set_updates(Some(updates(&dir, Some("0.0.1"))));
    rig.frame(vec![], NONE);
    assert!(rig.app.news_layout().is_none());
    // Help has it.
    rig.app.run_menu("updates.news");
    rig.frame(vec![], NONE);
    assert!(rig.app.news_layout().is_some());
}

#[test]
fn settings_updates_says_the_version_then_the_settings_then_the_last_look() {
    let dir = folder("updates-settings");
    let mut rig = Rig::open_with_files("updates-settings", vec![], None, Some("updates = \"never\"\n"));
    rig.app.set_updates(Some(updates(&dir, None)));
    rig.app.run_menu("settings.open");
    rig.frame(vec![], NONE);
    rig.settings_show("Updates");
    let found: Vec<&str> = rig.app.settings_layout().unwrap().found.iter().map(|(_, id)| *id).collect();
    assert_eq!(found, ["updates.version", "updates", "update_install", "update_notes", "updates.last"]);
    assert_eq!(rig.settings_row("updates.version").value, "Moody 0.1.0-alpha.1");
    assert_eq!(rig.settings_row("updates.last").value, "Never");
    let look = rig.settings_row("updates.last").control;
    rig.click(look.center(), NONE);
    assert!(rig.app.update_looking() || rig.app.message().contains("newest"), "{}", rig.app.message());
}

#[test]
fn the_about_window_shows_every_versions_notes_over_the_components() {
    let mut rig = Rig::new("updates-about");
    rig.app.run_menu("about.open");
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    let layout = rig.app.about_layout().unwrap().clone();
    assert!(layout.news.bottom() <= layout.filter.top(), "the filter is under What's changed");
    assert!(layout.filter.bottom() <= layout.list.top(), "and over the components");
    rig.click(layout.news.center(), NONE);
    rig.frame(vec![], NONE);
    assert!(rig.app.about_layout().unwrap().news_shown);
    assert!(said(&rig, &format!("Moody {}", moody_update::running())), "the running version's come first");
    // The first version's are the last, below what fits.
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -100_000.0),
        modifiers: NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    let text = rig.app.about_layout().unwrap().text.center();
    rig.frame(vec![egui::Event::PointerMoved(text), wheel], NONE);
    rig.wait(0.5);
    assert!(said(&rig, "Moody 0.1.0-alpha.1"));
    // Typing filters the components and shows the first found.
    rig.text("serde");
    rig.frame(vec![], NONE);
    assert!(!rig.app.about_layout().unwrap().news_shown);
}
