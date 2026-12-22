//! The project's folder: opening, the lock, the journal, saving, copies and imports.

use super::*;

impl App {
    /// The open project's name and its folder; an idea that was never saved has neither.
    pub(crate) fn project_place(&self) -> Option<(String, PathBuf)> {
        self.store.as_ref().map(|store| (store.name(), store.dir().to_path_buf()))
    }

    /// The project's folder; an untitled project gets one in the Ideas folder.
    pub(crate) fn ensure_store(&mut self) -> Option<Store> {
        if self.store.is_none() {
            match Store::create(&new_idea_dir(&self.ideas_dir)) {
                Ok(store) => {
                    self.remember(&store);
                    self.title = Some(store.name());
                    self.lock = Lock::acquire(&store).ok();
                    self.store = Some(store);
                }
                Err(e) => self.message = format!("cannot save: {e}"),
            }
        }
        self.store.clone()
    }

    /// Puts the project's folder first among the recent ones (S-12).
    pub(super) fn remember(&mut self, store: &Store) {
        if let Err(e) = self.machine.opened(store.dir()) {
            self.message = format!("recent projects: {e}");
        }
    }

    /// Lets go of the project's folder, its lock and its journal, to move it.
    pub(crate) fn release_folder(&mut self) {
        self.journal = None;
        self.lock = None;
    }

    /// The project's folder is `store` now: its lock and title, and a journal once saved.
    pub(crate) fn take_folder(&mut self, store: Store) {
        self.lock = Lock::acquire(&store).ok();
        self.title = Some(store.name());
        self.start_journal(&store);
        self.store = Some(store);
    }

    /// Puts `project` in place of the one there, with nothing of the old one left: no
    /// folder, no files loaded, no undo steps, nothing pressed or half-done. What is
    /// scrolled goes back to the start; the zoom and the lower zone stay.
    pub(crate) fn forget_project(&mut self, project: Project) {
        self.lock = None;
        self.other = None;
        self.journal = None;
        self.store = None;
        // Empty: the window is "Moody" again until the idea has a folder.
        self.title = Some(String::new());
        self.media = Media::new();
        self.peaks.clear();
        self.files.clear();
        self.freezes = Default::default();
        self.track_scale.clear();
        self.auto_h.clear();
        self.take_h.clear();
        self.meters.clear();
        self.press = Press::None;
        self.rest = None;
        self.autos = Default::default();
        self.input_menu = None;
        self.rename = None;
        self.context = None;
        self.comments.forget();
        self.comment_list.forget();
        self.flatten = None;
        self.track_anchor = None;
        self.play_origin = None;
        self.silent_hidden.clear();
        // A new session knows nothing the window told the old one. The plug-ins' parameters
        // are of the old project's slots and are told again before `automation.add`.
        let installed = self.session.installed().to_vec();
        self.session = Session::new(project);
        self.forget_pitch();
        self.share_keys();
        self.session.set_device_maps(self.device_maps.list.clone());
        self.session.set_installed(installed);
        (self.scroll_t, self.scroll_y) = (0.0, 0.0);
        self.looping = false;
        self.view_seen = Some(self.view());
        self.view_kept = self.view_seen.clone();
        self.synced = None;
        self.dirty_since = None;
    }

    /// Opens the project at `path` in place of the current one.
    pub(crate) fn open(&mut self, path: &Path) {
        let (store, mut project) = match Store::open(path) {
            Ok(opened) => opened,
            Err(e) => return self.message = e.to_string(),
        };
        // The old project's lock goes first, so that opening it again finds it free.
        self.lock = None;
        self.other = None;
        match Lock::acquire(&store) {
            Ok(lock) => self.lock = Some(lock),
            Err(held) => self.other = Some(held),
        }
        // What a crash left in the journal goes back in before anything is built from it.
        // Not when someone else has the project open: the journal is theirs.
        let recovered = if self.other.is_some() {
            0
        } else {
            Journal::recover(&store, &mut project).unwrap_or_else(|e| {
                self.message = format!("journal: {e}");
                0
            })
        };
        let mut kept = self.other.is_none();
        if recovered > 0 {
            match store.save(&project) {
                Ok(()) => {
                    let s = if recovered == 1 { "" } else { "s" };
                    self.message = format!("Recovered {recovered} change{s} from before the crash");
                }
                Err(e) => {
                    kept = false;
                    self.message = format!("cannot save: {e}");
                }
            }
        }
        let (lock, other) = (self.lock.take(), self.other.take());
        let sources: Vec<_> = project.sources.iter().map(|s| (s.id, store.resolve(&s.path), s.hash.clone())).collect();
        self.forget_project(project);
        (self.lock, self.other) = (lock, other);
        // The undo history kept with the document, when nothing has changed it since.
        if self.other.is_none() && recovered == 0 {
            match moody_core::load_history(&store, &mut self.session) {
                Ok(moody_core::Kept::Stale) => {
                    self.message = "The undo history kept with the project was for another version of it".into();
                }
                Ok(_) => {}
                Err(e) => self.message = format!("the undo history could not be read: {e}"),
            }
        }
        for (id, path, hash) in sources {
            self.loader.load(id, path, hash, self.store.as_ref().map(Store::dir));
        }
        self.title = Some(store.name());
        if self.other.is_none() {
            self.remember(&store);
        }
        // Without the save the old journal still holds what was recovered: keep it.
        if kept {
            self.start_journal(&store);
        }
        if let Some(view) = ViewState::read(&store.view_file()) {
            self.pps = view.pps;
            self.scroll_t = view.scroll_t;
            self.scroll_y = view.scroll_y as f32;
            // A file from when the zoom went down to 16.
            self.track_h = (view.track_h as f32).max(crate::app::MIN_TRACK_H);
            self.tempo_h = view.tempo_h as f32;
            self.header_w = view.header_w as f32;
            (self.shown_lanes, self.lanes_before) = (view.lanes, None);
            self.out.restore(&view.windows);
            // A task kept as the lower zone's by an older view is a window now, and not opened.
            self.lower = Lower::named(&view.lower).filter(|lower| !lower.task() && self.out.of(*lower).is_none());
            self.lower_h = view.lower_h as f32;
            self.session.view_mut().cursor = view.cursor;
            let project = self.session.project();
            self.track_scale =
                view.scales.iter().filter(|(id, _)| project.track(**id).is_some()).map(|(id, f)| (*id, *f as f32)).collect();
            // A row that is gone takes its height with it.
            self.auto_h = view
                .auto_heights
                .iter()
                .filter(|(id, _)| self.auto_lane(**id).is_some())
                .map(|(id, h)| (*id, *h as f32))
                .collect();
            let lanes: std::collections::BTreeSet<moody_model::LaneId> =
                project.tracks_flat().iter().flat_map(|(t, _)| t.lanes.iter().map(|l| l.id)).collect();
            self.take_h = view.take_heights.iter().filter(|(id, _)| lanes.contains(id)).map(|(id, h)| (*id, *h as f32)).collect();
            self.pin_h = view.pin_heights.map(|h| h.map(|h| h as f32));
            let known = |ids: &std::collections::BTreeSet<TrackId>| {
                ids.iter().copied().filter(|id| project.track(*id).is_some()).collect()
            };
            let (hidden, folded, pitch) = (known(&view.hidden), known(&view.folded), known(&view.pitch));
            let selected: std::collections::BTreeSet<TrackId> = known(&view.selected);
            let arrangement = view.arrangement.filter(|id| project.props.arrangements.iter().any(|a| a.id == *id));
            let shown = self.session.view_mut();
            (shown.hidden, shown.folded, shown.set) = (hidden, folded, view.set);
            [shown.master_hidden, shown.monitor_hidden] = view.pins_hidden;
            shown.arrangement = arrangement;
            shown.selection.tracks = selected;
            (shown.range, shown.range_off) = (view.range, view.range_off);
            self.looping = view.looping;
            self.mixer.shows = if view.mixer_path { crate::mixer::Shows::Path } else { crate::mixer::Shows::Shown };
            self.inspector.shows = crate::inspector::Left::from_name(&view.left);
            self.layouts.in_use = Some(view.layout).filter(|name| !name.is_empty());
            self.editor.pitch = pitch;
            self.editor.wave = !view.no_wave;
            self.editor.grid = view.editor_grid;
            self.editor.lanes = crate::editor::lanes_from_view(&view.editor_lanes, self.session.project());
            let project = self.session.project();
            self.editor.channels =
                view.editor_channels.iter().filter(|(id, _)| project.item(**id).is_some()).map(|(id, ch)| (*id, *ch)).collect();
            self.editor.channel_ghosts = !view.no_channel_ghosts;
            let list = &mut self.comment_list;
            list.filter = crate::commentlist::Filter::named(&view.comment_filter).unwrap_or_default();
            (list.hidden, list.read) = (view.comments_hidden, view.comments_read);
            self.restore_fx_windows(&view.fx_windows, &view.editors);
        }
        self.view_seen = Some(self.view());
        self.view_kept = self.view_seen.clone();
        match store.read_comments() {
            Ok(comments) => self.session.set_comments(comments),
            Err(e) => self.message = format!("comments: {e}"),
        }
        self.store = Some(store);
    }

    pub(super) fn view(&self) -> ViewState {
        let project = self.session.project();
        ViewState {
            pps: self.pps,
            scroll_t: self.scroll_t,
            scroll_y: self.scroll_y as f64,
            track_h: self.track_h as f64,
            tempo_h: self.tempo_h as f64,
            header_w: self.header_width() as f64,
            lanes: self.shown_lanes,
            lower: self.lower.map_or("", Lower::name).to_string(),
            lower_h: self.lower_h as f64,
            windows: self.out.kept(),
            scales: self
                .track_scale
                .iter()
                .filter(|(id, _)| project.track(**id).is_some())
                .map(|(id, f)| (*id, *f as f64))
                .collect(),
            auto_heights: self
                .auto_h
                .iter()
                .filter(|(id, _)| self.auto_lane(**id).is_some())
                .map(|(id, h)| (*id, *h as f64))
                .collect(),
            take_heights: self.take_h.iter().map(|(id, h)| (*id, *h as f64)).collect(),
            pin_heights: self.pin_h.map(|h| h.map(f64::from)),
            pins_hidden: [self.session.view().master_hidden, self.session.view().monitor_hidden],
            cursor: self.cursor(),
            hidden: self.session.view().hidden.iter().copied().filter(|id| project.track(*id).is_some()).collect(),
            folded: self.session.view().folded.iter().copied().filter(|id| project.track(*id).is_some()).collect(),
            selected: self.session.view().selection.tracks.iter().copied().filter(|id| project.track(*id).is_some()).collect(),
            set: self.session.view().set,
            arrangement: self.session.view().arrangement,
            range: self.session.view().range,
            range_off: self.session.view().range_off,
            looping: self.looping,
            mixer_path: self.mixer.shows == crate::mixer::Shows::Path,
            left: self.inspector.shows.map_or("", crate::inspector::Left::name).to_string(),
            layout: self.layouts.in_use.clone().unwrap_or_default(),
            pitch: self.editor.pitch.iter().copied().filter(|id| project.track(*id).is_some()).collect(),
            no_wave: !self.editor.wave,
            editor_grid: self.editor.grid,
            editor_lanes: crate::editor::lanes_for_view(&self.editor.lanes, project),
            editor_channels: self
                .editor
                .channels
                .iter()
                .filter(|(id, _)| project.item(**id).is_some())
                .map(|(id, ch)| (*id, *ch))
                .collect(),
            no_channel_ghosts: !self.editor.channel_ghosts,
            comment_filter: self.comment_list.filter.name().to_string(),
            comments_hidden: self.comment_list.hidden,
            comments_read: self.comment_list.read.clone(),
            fx_windows: self.kept_fx_windows(),
            editors: self.plugins.open_editors().into_iter().map(|(fx, pos)| crate::viewfile::FxPlace { fx, pos }).collect(),
        }
    }

    /// Writes the view when it has changed and then been still for a second, or `force`d.
    pub(crate) fn keep_view(&mut self, now: f64, force: bool) {
        let Some(store) = &self.store else { return };
        if self.other.is_some() {
            return;
        }
        let view = self.view();
        if self.view_seen.as_ref() != Some(&view) {
            self.view_seen = Some(view.clone());
            self.view_changed = now;
        }
        if self.view_kept.as_ref() != Some(&view) && (force || now - self.view_changed >= 1.0) {
            view.write(&store.view_file());
            self.view_kept = Some(view);
        }
    }

    /// A journal for the document as it is on disk now. If that fails the app goes on
    /// without one; the next save tries again.
    pub(super) fn start_journal(&mut self, store: &Store) {
        match Journal::start(store) {
            Ok(journal) => self.journal = Some(journal),
            Err(e) => {
                self.journal = None;
                self.message = format!("no crash journal: {e}");
            }
        }
    }

    /// Hands what the session changed to the journal, or drops it where there is none.
    pub(crate) fn journal_changes(&mut self) {
        let changes = self.session.take_changes();
        if let Some(Err(e)) = self.journal.as_mut().map(|j| j.append(&changes)) {
            self.journal = None;
            self.message = format!("no crash journal: {e}");
        }
    }

    /// Writes the project as it is now to a folder of its own beside the original and opens
    /// that, editable, with a lock of its own: what to do with a project another Moody has
    /// open. The original is not touched, and recordings are linked, never copied.
    pub(super) fn open_copy(&mut self) {
        let Some(store) = self.store.clone().filter(|_| self.other.is_some()) else {
            return self.message = "nothing to copy: the project is not read-only".into();
        };
        self.session.commit_preview();
        let copy = store.copy_to_sibling(self.session.project());
        self.open_copied(copy, "Opened a copy");
    }

    /// Opens what was copied, saying what came along, or why it could not be copied.
    pub(crate) fn open_copied(
        &mut self,
        copy: Result<(moody_core::Store, moody_core::Copied), moody_core::StoreError>,
        said: &str,
    ) {
        match copy {
            Ok((copy, copied)) => {
                self.open(copy.dir());
                // After `open`, which may have a message of its own.
                let s = |n: usize| if n == 1 { "" } else { "s" };
                let audio = match (copied.linked, copied.referred) {
                    (linked, 0) => format!("{linked} recording{} linked, none copied", s(linked)),
                    (linked, referred) => {
                        format!(
                            "{linked} linked, {referred} recording{} not linkable and read from the original folder",
                            s(referred)
                        )
                    }
                };
                self.message = format!("{said}, {} ({audio})", copy.name());
            }
            Err(e) => self.message = format!("cannot copy: {e}"),
        }
    }

    /// Writes the document to the project folder. An untitled project gets its folder,
    /// in the Ideas folder, the first time there is something to save. What `project.save`
    /// does besides is in `projects.rs`.
    pub fn write(&mut self) {
        self.session.commit_preview();
        self.store_plugin_states();
        // Journalled before the save, or the entry would be replayed onto a document
        // that has it already.
        self.journal_changes();
        if self.other.is_some() {
            return;
        }
        let Some(store) = self.ensure_store() else { return };
        match store.save(self.session.project()) {
            Ok(()) => {
                self.session.mark_saved();
                self.start_journal(&store);
                // The undo history goes with the document it belongs to (#history). Where the
                // journal could not start either, its message says why.
                if let Err(e) = moody_core::save_history(&store, &mut self.session)
                    && self.journal.is_some()
                {
                    self.message = format!("the undo history was not kept: {e}");
                }
            }
            Err(e) => self.message = format!("cannot save: {e}"),
        }
        self.dirty_since = None;
    }

    /// Saves a second after the last change, so nothing has to be saved by hand.
    pub(super) fn autosave(&mut self, now: f64) {
        if self.other.is_some() {
            return;
        }
        if !self.session.dirty() {
            self.dirty_since = None;
        } else if !self.session.previewing() {
            let since = *self.dirty_since.get_or_insert(now);
            if now - since >= self.settings.num("autosave_delay") {
                self.write();
            }
        }
    }

    /// Adds a WAV file as an item at `at` seconds, on `track` or on a new track: what a
    /// drop and "Import…" do (a MIDI file goes to `import_midi`, on the project's tempo; an
    /// MP3 or a video is converted first, `import_converted`). The file stays where it is;
    /// its audio is decoded in the background.
    pub(crate) fn import(&mut self, path: &Path, at: f64, track: Option<TrackId>) {
        self.import_with(path, at, track, crate::midifile::Tempo::Project);
    }

    /// As `import`; a MIDI file as `how` says, which says where the time it inserted ends.
    pub(crate) fn import_with(
        &mut self,
        path: &Path,
        at: f64,
        track: Option<TrackId>,
        how: crate::midifile::Tempo,
    ) -> Option<f64> {
        if crate::midifile::is_midi_file(path) {
            return self.import_midi(path, at, track, how);
        }
        if moody_engine::decode::kind(path).is_some() {
            self.import_converted(path, at, track);
            return None;
        }
        self.import_audio(path, at, track);
        None
    }

    pub(crate) fn import_audio(&mut self, path: &Path, at: f64, track: Option<TrackId>) {
        let file = moody_core::canonical(path).unwrap_or_else(|_| path.to_path_buf());
        let probed = Audio::probe_wav(&file).map_err(|e| e.to_string());
        let hashed = content_hash(&file).map_err(|e| format!("{}: {e}", file.display()));
        let ((rate, channels, frames), hash) = match (probed, hashed) {
            (Ok(probed), Ok(hash)) => (probed, hash),
            (Err(e), _) | (_, Err(e)) => return self.message = e,
        };
        let source_path = match &self.store {
            Some(store) => store.source_path(&file),
            None => file.to_string_lossy().to_string(),
        };
        let source = Source { id: SourceId::new(), path: source_path, hash: hash.clone(), rate, channels, frames };
        let landing = self.audio_landing(path, source.secs(), at, track);
        let item = Item::new(source.id, landing.start, landing.len, 0.0);
        self.loader.load(source.id, file, hash, self.store.as_ref().map(Store::dir));
        // Not an action of the session: the file is probed and loaded here, in the window.
        let result = self.session.edit("Import audio", |t| {
            t.apply(Op::AddSource(source))?;
            let lane = match landing.onto {
                // On a track that is there it lands as a recording does (R-5).
                Onto::Track(id) => return moody_core::land(t, id, item),
                Onto::New { name, .. } => {
                    let index = t.project().tracks.len();
                    let track = Track::new(name);
                    let lane = track.lanes[0].id;
                    t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index }, track })?;
                    lane
                }
            };
            t.apply(Op::InsertItem { lane, item })
        });
        if let Err(e) = result {
            self.message = e.to_string();
        }
    }
}
