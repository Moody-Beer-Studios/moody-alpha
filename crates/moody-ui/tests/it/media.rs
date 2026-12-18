//! Media that moved or went missing (S-7) and collecting it into the project (S-8): a
//! project opens with its missing files offline, drawn and listed so, and relinked from a
//! folder or a file dropped on the Media panel or named in the palette; Collect copies the
//! files from outside into `audio/`. Every file lives in Cargo's temp folder; no dialog
//! opens and no device either.

use crate::rig::*;
use eframe::egui::Rect;
use moody_ui::{How, MediaLayout, MediaState};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A 2 s mono file of a tone at `hz` in `dir`: files of other tones have other contents.
fn tone(dir: &Path, name: &str, hz: f32, secs: f32) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    let frames = (48_000.0 * secs) as usize;
    let samples: Vec<f32> =
        (0..frames).flat_map(|i| [(i as f32 * hz * std::f32::consts::TAU / 48_000.0).sin() * 0.5; 2]).collect();
    moody_engine::save_wav(&path, 48_000, &samples).unwrap();
    path
}

impl Rig {
    /// A saved project of two tracks, "kick" and "snare", whose files are outside it, in
    /// `<test>/outside`. Returns it and its document.
    fn outside(test: &str) -> (Rig, PathBuf) {
        let dir = scratch(test);
        let files = vec![tone(&dir.join("outside"), "kick.wav", 220.0, 2.0), tone(&dir.join("outside"), "snare.wav", 330.0, 2.0)];
        let mut rig = Rig::open(test, files);
        rig.app.write();
        let document = rig.app.store().unwrap().document();
        (rig, document)
    }

    fn media(&self) -> MediaLayout {
        self.app.media_layout().expect("the Media panel is not shown")
    }

    /// Frames until no relink or collect runs.
    fn media_done(&mut self) {
        let deadline = Instant::now() + HUNG;
        while self.app.media_busy() {
            assert!(Instant::now() < deadline, "the media job never ended");
            std::thread::sleep(Duration::from_millis(2));
            self.frame(vec![], NONE);
        }
        self.settle();
    }

    fn paths(&self) -> Vec<String> {
        self.app.session().project().sources.iter().map(|s| s.path.clone()).collect()
    }
}

#[test]
fn moved_files_open_offline_drawn_and_listed_so_and_a_folder_dropped_on_the_list_relinks_them() {
    let test = "media-moved";
    let (rig, document) = Rig::outside(test);
    drop(rig);
    let moved = scratch_keep(test).join("moved");
    // The files go one folder deeper, under the same names.
    let deeper = moved.join("Sessions").join("Night Bus");
    std::fs::create_dir_all(&deeper).unwrap();
    for name in ["kick.wav", "snare.wav"] {
        std::fs::rename(scratch_keep(test).join("outside").join(name), deeper.join(name)).unwrap();
    }
    let mut rig = Rig::reopen(&format!("{test}-reopened"), &document);
    assert_eq!(rig.app.offline().len(), 2);
    assert!(rig.app.message().starts_with("2 audio files are offline"), "{}", rig.app.message());
    // The items say so, and are not drawn as silence.
    let said = rig.texts_in(rig.item_rect(0, 0));
    assert!(said.iter().any(|t| t == "kick · offline"), "{said:?}");
    // Media files is a window: it does not open by itself. The status line says how many
    // are offline, and a click there opens it.
    assert!(!rig.app.media_shown());
    let piece = rig.app.layout().status_piece("offline").expect("the status line says files are offline");
    assert_eq!(rig.texts_in(piece), ["2 offline"]);
    rig.click(piece.center(), NONE);
    assert!(rig.app.media_shown());
    assert_eq!(rig.app.layout().status_piece("offline"), None, "said in the window while it is open");
    let list = rig.texts_in(rig.media().list);
    assert!(list.iter().filter(|t| t.contains("offline: not found")).count() == 2, "{list:?}");

    rig.drop_file(&moved, rig.media().list.center());
    rig.media_done();
    assert!(rig.app.offline().is_empty(), "both found one folder down");
    let want: Vec<String> = ["kick.wav", "snare.wav"].iter().map(|n| deeper.join(n).to_string_lossy().into_owned()).collect();
    assert_eq!(rig.paths(), want);
    assert_eq!(rig.undo_title().as_deref(), Some("Relink media"));
    assert_eq!(rig.app.message(), "Relinked 2 files · 2 outside the project: Collect into project copies them in");
    assert_eq!(rig.tracks().len(), 2, "the folder was not imported as a track");
    let list = rig.texts_in(rig.media().list);
    assert!(list.iter().any(|t| t.contains("relinked: same file")), "{list:?}");
    assert!(!rig.texts_in(rig.item_rect(0, 0)).iter().any(|t| t.contains("offline")));
    rig.app.session_mut().undo();
    assert!(rig.paths()[0].contains("outside"), "one undo step points the project back");
}

/// The test's scratch folder as it is, without emptying it.
fn scratch_keep(test: &str) -> PathBuf {
    moody_core::canonical(&Path::new(env!("CARGO_TARGET_TMPDIR")).join(test)).unwrap()
}

#[test]
fn a_renamed_file_is_found_by_its_content_and_a_file_of_its_name_but_another_length_is_not_taken() {
    let test = "media-renamed";
    let (rig, document) = Rig::outside(test);
    drop(rig);
    let place = scratch_keep(test).join("place");
    std::fs::create_dir_all(&place).unwrap();
    let outside = scratch_keep(test).join("outside");
    std::fs::rename(outside.join("kick.wav"), place.join("Kick final.wav")).unwrap();
    std::fs::rename(outside.join("snare.wav"), place.join("snare.wav")).unwrap();
    // Another kick.wav, shorter: not the one the project recorded.
    tone(&place, "kick.wav", 220.0, 1.0);
    let mut rig = Rig::reopen(&format!("{test}-reopened"), &document);
    assert_eq!(rig.app.offline().len(), 2);
    rig.palette("Relink missing files from a place", &[&place.to_string_lossy()]);
    rig.media_done();
    assert!(rig.app.offline().is_empty(), "{}", rig.app.message());
    assert_eq!(rig.paths()[0], place.join("Kick final.wav").to_string_lossy());
    let rows = rig.app.media_rows();
    assert_eq!(rows.iter().map(|r| r.found).collect::<Vec<_>>(), [Some(How::Renamed), Some(How::Same)]);
}

#[test]
fn a_file_chosen_for_a_missing_line_relinks_it_and_one_of_another_length_is_refused() {
    let test = "media-chosen";
    let (rig, document) = Rig::outside(test);
    drop(rig);
    let outside = scratch_keep(test).join("outside");
    let elsewhere = scratch_keep(test).join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::rename(outside.join("kick.wav"), elsewhere.join("bounce.wav")).unwrap();
    std::fs::remove_file(outside.join("snare.wav")).unwrap();
    let short = tone(&elsewhere, "short.wav", 330.0, 1.5);
    let mut rig = Rig::reopen(&format!("{test}-reopened"), &document);
    let ids: Vec<_> = rig.app.session().project().sources.iter().map(|s| s.id).collect();
    rig.app.run_menu("media.panel");
    rig.frame(vec![], NONE);

    // "Relink…" asks the system's chooser, which a test never opens.
    rig.click(rig.media().relink.center(), NONE);
    assert_eq!(rig.app.media_asked(), 1);

    // The snare's line, then a file of another length dropped for it.
    rig.click(rig.media().row(ids[1]).unwrap().center(), NONE);
    rig.drop_file(&short, rig.media().list.center());
    rig.media_done();
    assert!(rig.app.message().contains("short.wav is 1.50 s"), "{}", rig.app.message());
    assert_eq!(rig.app.offline().len(), 2);

    // The kick's line, then its file under another name: chosen by hand, the same length.
    rig.click(rig.media().row(ids[0]).unwrap().center(), NONE);
    rig.drop_file(&elsewhere.join("bounce.wav"), rig.media().list.center());
    rig.media_done();
    assert_eq!(rig.app.offline(), [ids[1]]);
    assert_eq!(rig.app.media_rows()[0].found, Some(How::Same), "its content is the recorded one");
    assert!(matches!(rig.app.media_rows()[1].state, MediaState::Offline(_)));
    assert_eq!(
        rig.app.message(),
        "Relinked 1 of 2 missing files; 1 still offline · 1 outside the project: Collect into project copies it in"
    );
}

#[test]
fn collect_copies_the_files_from_outside_into_audio_as_one_undo_step_and_keeps_the_copies_on_undo() {
    let test = "media-collect";
    let (mut rig, _) = Rig::outside(test);
    let store = rig.app.store().unwrap().clone();
    // A file of another content already has the kick's name in audio/.
    tone(&store.audio_dir(), "kick.wav", 440.0, 2.0);
    rig.app.run_menu("media.panel");
    rig.frame(vec![], NONE);
    let list = rig.texts_in(rig.media().list);
    assert_eq!(list.iter().filter(|t| t.contains("outside the project")).count(), 2, "{list:?}");
    rig.click(rig.media().collect.center(), NONE);
    rig.media_done();
    assert_eq!(rig.paths(), ["audio/kick 2.wav", "audio/snare.wav"]);
    assert_eq!(rig.undo_title().as_deref(), Some("Collect media"));
    assert_eq!(rig.app.message(), "Collected 2 files into audio/");
    let audio: Vec<String> = {
        let mut names: Vec<String> = std::fs::read_dir(store.audio_dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    };
    assert_eq!(audio, ["kick 2.wav", "kick.wav", "snare.wav"], "no part file is left behind");
    let list = rig.texts_in(rig.media().list);
    assert_eq!(list.iter().filter(|t| t.contains("in the project")).count(), 2, "{list:?}");

    // Undone, the project points outside again; the copies stay, and a second collect
    // takes them as they are.
    rig.app.session_mut().undo();
    assert!(Path::new(&rig.paths()[0]).is_absolute());
    assert!(store.audio_dir().join("snare.wav").is_file());
    rig.app.run_menu("media.collect");
    rig.media_done();
    assert_eq!(rig.paths(), ["audio/kick 2.wav", "audio/snare.wav"]);
    assert_eq!(rig.app.message(), "Collected 0 files into audio/, 2 there already");
    assert_eq!(std::fs::read_dir(store.audio_dir()).unwrap().count(), 3);

    // Nothing left outside: nothing to do.
    rig.app.run_menu("media.collect");
    assert_eq!(rig.app.message(), "every file the project uses is in its folder already");
    let _ = Rect::NOTHING;
}

#[test]
fn a_project_opened_with_files_missing_looks_near_itself_and_offers_what_it_finds_until_a_click_relinks_it() {
    let test = "media-near";
    let (rig, document) = Rig::outside(test);
    drop(rig);
    // The files went into the project's own folder, under another name for the kick.
    let project = document.parent().unwrap().to_path_buf();
    let bounces = project.join("Bounces");
    std::fs::create_dir_all(&bounces).unwrap();
    let outside = scratch_keep(test).join("outside");
    std::fs::rename(outside.join("kick.wav"), bounces.join("Kick final.wav")).unwrap();
    std::fs::rename(outside.join("snare.wav"), bounces.join("snare.wav")).unwrap();
    let mut rig = Rig::reopen(&format!("{test}-reopened"), &document);
    rig.media_done();
    // Found, and offered: the project is as it was opened, offline, with no undo step.
    assert_eq!(rig.app.offline().len(), 2);
    assert_eq!(
        rig.undo_title(),
        Some("Import audio".into()),
        "a find changes nothing: the last step is the one kept with the project"
    );
    let mut offers = rig.app.media_offers();
    offers.sort_by_key(|(_, file, _)| file.clone());
    let files: Vec<_> = offers.iter().map(|(_, f, how)| (f.file_name().unwrap().to_string_lossy().into_owned(), *how)).collect();
    assert_eq!(files, [("Kick final.wav".to_string(), How::Renamed), ("snare.wav".to_string(), How::Same)]);
    assert!(rig.app.message().starts_with("Found the 2 missing files near the project"), "{}", rig.app.message());
    assert!(!rig.app.media_shown(), "Media files does not open by itself");
    let piece = rig.app.layout().status_piece("found").expect("the status line offers what was found");
    assert_eq!(rig.texts_in(piece), ["Found 2 of 2: Relink"]);

    rig.click(piece.center(), NONE);
    rig.settle();
    assert!(rig.app.offline().is_empty(), "{}", rig.app.message());
    assert_eq!(rig.paths(), ["Bounces/Kick final.wav", "Bounces/snare.wav"]);
    assert_eq!(rig.undo_title().as_deref(), Some("Relink media"));
    assert_eq!(rig.app.message(), "Relinked 2 files");
    assert_eq!(rig.app.layout().status_piece("found"), None);
    rig.app.session_mut().undo();
    assert!(rig.paths()[0].contains("outside"), "one undo step points the project back");
}

#[test]
fn a_file_is_found_where_it_would_be_had_the_folders_above_the_project_moved_with_it() {
    let test = "media-tree";
    let (rig, document) = Rig::outside(test);
    drop(rig);
    // The project's folder and the folder of its files both move to a new place, keeping
    // the tail of the files' path: <new>/media-tree/outside/kick.wav.
    let new = scratch(&format!("{test}-new"));
    let project = document.parent().unwrap();
    std::fs::rename(project, new.join("Idea")).unwrap();
    std::fs::create_dir_all(new.join(test)).unwrap();
    std::fs::rename(scratch_keep(test).join("outside"), new.join(test).join("outside")).unwrap();
    let moved = new.join("Idea").join(document.file_name().unwrap());
    let mut rig = Rig::reopen(&format!("{test}-reopened"), &moved);
    rig.media_done();
    assert_eq!(rig.app.offline().len(), 2);
    let offers = rig.app.media_offers();
    assert_eq!(offers.len(), 2, "{offers:?}");
    assert!(offers.iter().all(|(_, file, how)| file.starts_with(new.join(test)) && *how == How::Same), "{offers:?}");
}

#[test]
fn a_find_in_a_folder_lists_both_files_that_fit_one_missing_file_and_relink_all_leaves_that_one_to_be_chosen() {
    let test = "media-two";
    let (rig, document) = Rig::outside(test);
    drop(rig);
    let place = scratch_keep(test).join("place");
    let outside = scratch_keep(test).join("outside");
    std::fs::create_dir_all(place.join("a")).unwrap();
    std::fs::rename(outside.join("snare.wav"), place.join("snare.wav")).unwrap();
    std::fs::remove_file(outside.join("kick.wav")).unwrap();
    // Two kicks of the recorded length, neither of its bytes: which one is not for Moody to say.
    tone(&place.join("a"), "kick.wav", 225.0, 2.0);
    tone(&place.join("b"), "kick.wav", 230.0, 2.0);
    let mut rig = Rig::reopen(&format!("{test}-reopened"), &document);
    rig.media_done();
    let ids: Vec<_> = rig.app.session().project().sources.iter().map(|s| s.id).collect();
    assert!(rig.app.media_offers().is_empty(), "nothing near the project");
    assert_eq!(rig.app.message(), "2 audio files are offline (kick.wav, …): File > Media files relinks them");

    // As the palette and A folder… do: a folder to look in.
    rig.app.run_menu_with("media.find", serde_json::json!({ "where": place.to_string_lossy() }));
    rig.media_done();
    assert!(rig.app.media_shown());
    assert_eq!(
        rig.undo_title(),
        Some("Import audio".into()),
        "a find changes nothing: the last step is the one kept with the project"
    );
    let media = rig.media();
    let kicks = media.offers_of(ids[0]);
    assert_eq!(kicks.len(), 2, "both are listed under the kick: {:?}", media.offers);
    assert!(kicks.iter().all(|o| o.how == How::Length));
    let list = rig.texts_in(media.list);
    assert_eq!(list.iter().filter(|t| *t == "same name and length, other bytes").count(), 2, "{list:?}");
    assert_eq!(list.iter().filter(|t| *t == "Relink").count(), 3, "{list:?}");
    assert!(rig.app.message().contains("two files that differ fit kick.wav"), "{}", rig.app.message());

    // Relink all takes the snare and leaves the kick to be chosen.
    rig.click(media.relink_all.expect("Relink all is offered").center(), NONE);
    rig.settle();
    assert_eq!(rig.app.offline(), [ids[0]]);
    assert_eq!(rig.undo_title().as_deref(), Some("Relink media"));
    assert!(rig.app.message().contains("1 has two files that differ: choose one"), "{}", rig.app.message());
    // The second kick, by its own Relink.
    let second = rig.media().offers_of(ids[0])[1].clone();
    assert!(second.file.starts_with(place.join("b")));
    rig.click(second.relink.center(), NONE);
    rig.settle();
    assert!(rig.app.offline().is_empty(), "{}", rig.app.message());
    assert_eq!(rig.paths()[0], place.join("b").join("kick.wav").to_string_lossy());
    assert!(rig.media().offers.is_empty());
    assert!(rig.media().find.is_none(), "nothing is missing: no Find missing files");
}

#[test]
fn an_offline_item_s_menu_and_its_file_block_look_for_that_file_alone() {
    let test = "media-one";
    let (rig, document) = Rig::outside(test);
    drop(rig);
    let outside = scratch_keep(test).join("outside");
    let elsewhere = scratch_keep(test).join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::rename(outside.join("kick.wav"), elsewhere.join("kick.wav")).unwrap();
    std::fs::rename(outside.join("snare.wav"), elsewhere.join("snare.wav")).unwrap();
    let mut rig = Rig::reopen(&format!("{test}-reopened"), &document);
    rig.media_done();
    let ids: Vec<_> = rig.app.session().project().sources.iter().map(|s| s.id).collect();
    assert!(rig.app.media_offers().is_empty(), "nothing near the project");
    // Both turn up in the project's folder: a find for the kick alone finds it, not the snare.
    let project = document.parent().unwrap().to_path_buf();
    std::fs::rename(elsewhere.join("kick.wav"), project.join("kick.wav")).unwrap();
    std::fs::rename(elsewhere.join("snare.wav"), project.join("snare.wav")).unwrap();

    rig.right_click(rig.item_rect(0, 0).center(), NONE);
    assert!(rig.menu_ids().contains(&"media.find_file"), "{:?}", rig.menu_ids());
    rig.choose("Find this file…");
    rig.media_done();
    assert!(rig.app.media_shown());
    assert_eq!(
        rig.undo_title(),
        Some("Import audio".into()),
        "a find changes nothing: the last step is the one kept with the project"
    );
    let offers = rig.app.media_offers();
    assert_eq!(offers.iter().map(|(id, _, how)| (*id, *how)).collect::<Vec<_>>(), [(ids[0], How::Same)]);
    let found = rig.media().offers_of(ids[0])[0].relink;
    rig.click(found.center(), NONE);
    rig.settle();
    assert_eq!(rig.app.offline(), [ids[1]]);

    // An item whose file is there is offered no find.
    rig.key(eframe::egui::Key::Escape, NONE);
    rig.right_click(rig.item_rect(0, 0).center(), NONE);
    assert!(!rig.menu_ids().contains(&"media.find_file"), "{:?}", rig.menu_ids());
    rig.key(eframe::egui::Key::Escape, NONE);

    // The snare's File block, in Properties, ends with Find….
    rig.click(rig.item_rect(1, 0).center(), NONE);
    rig.key(eframe::egui::Key::I, CMD);
    let find = rig.app.properties_find().expect("an offline file's block ends with Find…");
    assert_eq!(rig.texts_in(find), ["Find…"]);
    rig.click(find.center(), NONE);
    rig.media_done();
    assert_eq!(rig.app.media_offers().iter().map(|(id, _, _)| *id).collect::<Vec<_>>(), [ids[1]]);
}

#[test]
fn a_click_on_a_line_shows_the_files_block_at_the_foot_whose_lines_lead_on() {
    let (mut rig, _) = Rig::outside("media-foot");
    let ids: Vec<_> = rig.app.session().project().sources.iter().map(|s| s.id).collect();
    rig.app.run_menu("media.panel");
    rig.frame(vec![], NONE);
    assert!(rig.media().foot.is_none(), "no block until a line is clicked");
    let snare = rig.media().row(ids[1]).unwrap();
    rig.click(snare.center(), NONE);
    let foot = rig.media().foot.expect("the snare's block");
    let said = rig.texts_in(foot);
    assert!(["FILE", "snare.wav", "outside the project", "1 item"].iter().all(|t| said.contains(&t.to_string())), "{said:?}");
    assert!(rig.media().rows_area.bottom() <= foot.top(), "the list gives it room");
    rig.look_at("foot", rig.media().list.expand(4.0));

    // Its lines lead where Properties' do.
    let [used, find, reveal] = rig.app.media_foot_hits();
    assert!(find.is_none(), "the file is there");
    rig.click(reveal.expect("the folder's button").center(), NONE);
    assert_eq!(rig.app.revealed().last().and_then(|f| f.file_name()).unwrap(), "snare.wav");
    rig.click(used.expect("Used by").center(), NONE);
    let snares: std::collections::BTreeSet<_> = rig.items(1).iter().map(|i| i.id).collect();
    assert_eq!(rig.selected_items(), snares);
    rig.click(rig.media().row(ids[1]).unwrap().center(), NONE);
    assert!(rig.media().foot.is_none(), "a second click hides it");
}
