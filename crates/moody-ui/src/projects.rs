//! Projects from within the app (S-9…S-12): a new idea, *Open…*, the recent projects, the
//! start without a project, and an idea given its place on its first *Save*. A window holds
//! one project: another takes its place, the one before saved first.

use crate::app::App;
use crate::palette::Choice;
use eframe::egui;
use moody_core::Store;
use moody_model::{Project, Track};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Default)]
pub(crate) struct Projects {
    ctx: Option<egui::Context>,
    /// What the system's choosers handed back: a project to open, a place for the idea.
    open: Rc<RefCell<Option<PathBuf>>>,
    place: Rc<RefCell<Option<PathBuf>>>,
    /// A REAPER project being brought over, on a thread of its own: its `.rpp`, and the work.
    bringing: Option<(PathBuf, std::thread::JoinHandle<Result<crate::Brought, String>>)>,
}

/// The folder as the file system has it, so two spellings of one folder are one.
fn same(a: &Path, b: &Path) -> bool {
    let real = |p: &Path| moody_core::canonical(p).unwrap_or_else(|_| p.to_path_buf());
    real(a) == real(b)
}

/// `dir` with the home folder as `~`, for a note.
fn shown(dir: &Path) -> String {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match home.as_deref().and_then(|home| dir.strip_prefix(home).ok()) {
        Some(inside) => format!("~/{}", inside.display()),
        None => dir.display().to_string(),
    }
}

/// The text of argument `name`, trimmed; empty when it is not given.
fn text<'a>(args: &'a Value, name: &str) -> &'a str {
    args[name].as_str().unwrap_or_default().trim()
}

impl App {
    /// Whether the project is an idea: one without a place of its own, kept among the ideas.
    pub(crate) fn is_idea(&self) -> bool {
        self.store().is_none_or(|store| store.dir().parent().is_some_and(|parent| same(parent, &self.ideas_dir)))
    }

    /// Why the project cannot be put away or moved now, if it cannot: something is still
    /// writing into its folder.
    fn project_busy(&self) -> Option<String> {
        if self.recording() {
            Some("stop the recording first".into())
        } else if !self.freezes.jobs.is_empty() {
            Some("a freeze is running: wait for it, or cancel it".into())
        } else if self.rendering() {
            Some("a render is running: wait for it, or cancel it".into())
        } else if self.media_busy() {
            Some("a relink or collect is running: wait for it, or cancel it".into())
        } else {
            None
        }
    }

    /// Saves what there is to save, stops playback and closes plug-in editors, before
    /// another project takes this one's place. False, and said why, when it cannot be now.
    pub(crate) fn put_away(&mut self) -> bool {
        if let Some(why) = self.project_busy() {
            self.message = why;
            return false;
        }
        self.stop(false);
        // The view keeps which editors were open: before they close.
        self.keep_view(0.0, true);
        self.plugins.close_editors();
        if self.session.dirty() {
            self.write();
        }
        true
    }

    /// `project.new` (S-9): an empty idea in place of the project, which is saved first. It
    /// gets its folder among the ideas once there is something in it, as at a start.
    pub(crate) fn new_project(&mut self) {
        if !self.put_away() {
            return;
        }
        self.new_idea();
        self.message = "A new idea: it is kept among the ideas once there is something in it".into();
    }

    /// A new idea, ready to record: one track, selected and so armed (or armed outright when
    /// selecting does not arm). Not a change: the idea gets no folder for it.
    pub(crate) fn new_idea(&mut self) {
        let mut project = Project::new();
        let mut track = Track::new("Audio 1");
        let id = track.id;
        track.props.armed = self.settings.text("arm_selected") == "off";
        project.tracks.push(track);
        self.forget_project(project);
        self.session.view_mut().selection.tracks = [id].into();
    }

    /// An idea with no track at all, for tests that begin from nothing.
    pub fn empty_idea(&mut self) {
        self.forget_project(Project::new());
    }

    /// `project.open` (S-9): the project at `path`, or the system's chooser for one.
    pub(crate) fn open_command(&mut self, args: &Value) {
        let path = text(args, "path");
        if !path.is_empty() {
            return self.open_project(Path::new(path));
        }
        let start = self.store().and_then(|s| s.dir().parent()).map_or_else(|| self.ideas_dir.clone(), Path::to_path_buf);
        #[cfg(target_os = "macos")]
        if self.finder
            && let Some(ctx) = self.projects.ctx.clone()
            && crate::picker::choose_project(&ctx, &start, self.projects.open.clone())
        {
            return;
        }
        let _ = start;
        self.message = "name the project to open, or choose it among the recent ones".into();
    }

    /// `project.open_recent` (S-12): the project at `path`, or the recent ones to choose
    /// from in the palette, the latest first.
    pub(crate) fn open_recent_command(&mut self, args: &Value) {
        let path = text(args, "path");
        if !path.is_empty() {
            return self.open_project(Path::new(path));
        }
        let choices = self.recent_choices();
        if choices.is_empty() {
            return self.message = "no other project has been open yet".into();
        }
        self.ask_choice("project.open_recent", json!({}), "path", choices, "Open a recent project".into());
    }

    /// The recent projects but the one open, as the palette offers them: by name, with
    /// where each is, ideas as such.
    pub(crate) fn recent_choices(&self) -> Vec<Choice> {
        let open = self.store().map(|s| s.dir().to_path_buf());
        let recent = self.machine.recent().into_iter().filter(|dir| open.as_deref().is_none_or(|open| !same(dir, open)));
        recent
            .map(|dir| {
                let name = dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().to_string());
                let place = dir.parent().unwrap_or(&dir);
                let note = if same(place, &self.ideas_dir) { "an idea".to_string() } else { shown(place) };
                Choice::new(name, dir.to_string_lossy()).noted(&note)
            })
            .collect()
    }

    /// Opens the project at `path` in place of this one, which is saved first. A REAPER
    /// project is brought over first (`open_reaper`).
    pub(crate) fn open_project(&mut self, path: &Path) {
        if crate::rpp::is_reaper_project(path) && path.is_file() {
            return self.open_reaper(path);
        }
        if !Store::is_project(path) {
            return self.message = format!("{} holds no project", path.display());
        }
        let dir = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
        if self.store().is_some_and(|store| same(store.dir(), dir)) {
            return self.message = format!("{} is open already", self.store().map(Store::name).unwrap_or_default());
        }
        if self.put_away() {
            self.open(path);
        }
    }

    /// `project.save` (S-11): writes the document. An idea is asked where it is to be kept,
    /// `path` or the system's chooser, and moved there; until it has a place it is saved
    /// among the ideas as before, and asked again at the next *Save*.
    pub(crate) fn save_command(&mut self, args: &Value) {
        let path = text(args, "path");
        if !path.is_empty() {
            return self.give_place(Path::new(path));
        }
        self.write();
        if !self.is_idea() || self.read_only().is_some() {
            return;
        }
        let start = self.place_to_start();
        let name = crate::names::suggest(&start);
        #[cfg(target_os = "macos")]
        if self.finder
            && let Some(ctx) = self.projects.ctx.clone()
            && crate::picker::choose_place(
                &ctx,
                "Where is this idea to be kept? Its folder and its recordings move there",
                "Save",
                &name,
                &start,
                self.projects.place.clone(),
            )
        {
            return;
        }
        self.message =
            format!("an idea stays among the ideas until it is given a place: name its folder, {}", start.join(name).display());
    }

    /// `project.save_as`: the project, as it is now, into a new folder at `path`, which is
    /// then the one open; the one it came from stays as it was last saved. An idea is
    /// given its place there instead.
    pub(crate) fn save_as(&mut self, args: &Value) {
        let path = Path::new(text(args, "path"));
        if self.is_idea() {
            return self.give_place(path);
        }
        if !path.is_absolute() {
            return self.message = format!("{} is not a whole path", path.display());
        }
        self.save_copy(path.to_path_buf(), "Saved as");
    }

    /// `project.save_version`: as Save as, into the next number beside it.
    pub(crate) fn save_version(&mut self) {
        if self.is_idea() {
            return self.message = "an idea has no versions until it is given a place: Save first".into();
        }
        let Some(dir) = self.store().map(Store::next_version) else { return };
        self.save_copy(dir, "Saved a new version");
    }

    fn save_copy(&mut self, to: PathBuf, said: &str) {
        if let Some(why) = self.read_only().or_else(|| self.project_busy()) {
            return self.message = why;
        }
        self.write();
        let Some(store) = self.store().cloned() else { return };
        let copy = store.copy_to(&to, self.session.project());
        self.open_copied(copy, said);
    }

    /// Where the chooser for an idea's place starts: beside the last project that has one,
    /// else in the folder around the ideas.
    fn place_to_start(&self) -> PathBuf {
        let placed = self.machine.recent().into_iter().filter_map(|dir| dir.parent().map(Path::to_path_buf));
        let mut placed = placed.filter(|place| !same(place, &self.ideas_dir));
        placed.next().or_else(|| self.ideas_dir.parent().map(Path::to_path_buf)).unwrap_or_else(|| self.ideas_dir.clone())
    }

    /// Moves the idea's folder to `to`, which becomes its name, and saves it there. Its
    /// undo steps, the view and what plays stay as they are: only the folder moves.
    pub(crate) fn give_place(&mut self, to: &Path) {
        if !self.is_idea() {
            return self.message = format!("{} has its place already", self.store().map(Store::name).unwrap_or_default());
        }
        if !to.is_absolute() {
            return self.message = format!("{} is not a whole path", to.display());
        }
        if let Some(why) = self.read_only().or_else(|| self.project_busy()) {
            return self.message = why;
        }
        if to.exists() {
            return self.message = format!("{} is there already", to.display());
        }
        self.session.commit_preview();
        self.store_plugin_states();
        self.journal_changes();
        let from = self.store().cloned();
        let placed = match &from {
            None => Store::create(to),
            Some(store) => {
                // Let go of the folder: the lock and the journal are in it.
                self.release_folder();
                let moved = store.move_to(to);
                if moved.is_err() {
                    self.take_folder(store.clone());
                }
                moved
            }
        };
        let store = match placed {
            Ok(store) => store,
            Err(e) => return self.message = format!("cannot move the idea: {e}"),
        };
        if let Err(e) = self.machine.moved(from.as_ref().map_or(store.dir(), Store::dir), store.dir()) {
            self.message = format!("recent projects: {e}");
        }
        let (name, place) = (store.name(), store.dir().parent().map(shown).unwrap_or_default());
        self.take_folder(store);
        self.write();
        self.keep_view(0.0, true);
        // Unless the write said why it failed.
        if !self.session.dirty() {
            self.message = format!("Saved as {name}, in {place}");
        }
    }

    /// What a start without a project gives (S-10), on the first frame: a new idea, the
    /// project of last time, or the recent projects to choose from over a new idea. When
    /// the project of last time has gone, the latest one still there, and a note saying so.
    pub(crate) fn start_without_project(&mut self) {
        self.new_idea();
        match self.settings.text("start_with") {
            "last" => {
                let latest = self.machine.recent().into_iter().next();
                let gone = self.machine.last_opened().filter(|dir| !Store::is_project(dir)).map(Path::to_path_buf);
                if let Some(latest) = &latest {
                    self.open(latest);
                }
                // Said once: the project opened now is the last one from here on. What the
                // open itself said goes first.
                if let Some(gone) = gone.filter(|_| self.message.is_empty()) {
                    let name = |dir: &Path| dir.file_name().map_or_else(|| shown(dir), |n| n.to_string_lossy().to_string());
                    let place = gone.parent().map(shown).unwrap_or_default();
                    self.message = match &latest {
                        Some(latest) => format!("{} is no longer in {place}: opened {} instead", name(&gone), name(latest)),
                        None => format!("{} is no longer in {place}: a new idea instead", name(&gone)),
                    };
                }
            }
            "recent" => {
                let choices = self.recent_choices();
                if !choices.is_empty() {
                    let question = "Open a recent project, or Escape for a new idea".to_string();
                    self.ask_choice("project.open_recent", json!({}), "path", choices, question);
                }
            }
            "template" => self.start_from_template(),
            _ => {}
        }
    }

    /// A start from the template the settings name, with all its tracks and its song, asking
    /// nothing; with none named, the templates to choose from as ⌘N gives them. A template
    /// that has gone gives a new idea, and says so.
    fn start_from_template(&mut self) {
        let named = self.settings.text("start_template").trim().to_string();
        let templates = self.templates();
        if templates.is_empty() {
            self.message = "There are no templates yet: a new idea instead".into();
            return;
        }
        if named.is_empty() {
            return self.new_project_command(&json!({}));
        }
        match templates.iter().find(|(name, _)| name.eq_ignore_ascii_case(&named)) {
            Some((name, _)) => self.new_project_command(&json!({ "template": name, "tracks": "all" })),
            None => {
                let place = shown(&self.templates_dir());
                self.message = format!("The template “{named}” is no longer in {place}: a new idea instead");
            }
        }
    }

    /// Opens the REAPER project at `rpp` as a Moody project: one made beside it, named after
    /// it, on a thread of its own (hashing the audio takes a while), then opened in place of
    /// this one. The audio stays where REAPER keeps it, and the REAPER file is only read.
    /// One brought over before is opened as it is now, so that nothing done in it is lost.
    pub(crate) fn open_reaper(&mut self, rpp: &Path) {
        if self.projects.bringing.is_some() {
            return self.message = "a REAPER project is being brought over already: wait for it".into();
        }
        let folder = crate::rpp::folder_beside(rpp);
        let name = folder.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        if Store::is_project(&folder) {
            self.open_project(&folder);
            if self.store().is_some_and(|store| same(store.dir(), &folder)) {
                self.message = format!(
                    "{name} was brought over from REAPER before, beside it: that one is open. To bring it over again, move {} away first",
                    shown(&folder)
                );
            }
            return;
        }
        if folder.exists() {
            return self.message = format!("cannot bring {name} over from REAPER: {} is there already", shown(&folder));
        }
        let ctx = self.projects.ctx.clone();
        let from = rpp.to_path_buf();
        let work = std::thread::Builder::new().name("reaper import".into()).spawn(move || {
            let brought = crate::rpp::bring_over(&from, None);
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
            brought
        });
        match work {
            Ok(work) => {
                self.projects.bringing = Some((rpp.to_path_buf(), work));
                self.message = format!("bringing {name} over from REAPER…");
            }
            Err(e) => self.message = format!("cannot bring {name} over from REAPER: {e}"),
        }
    }

    /// Whether a REAPER project is being brought over.
    pub fn bringing_over(&self) -> bool {
        self.projects.bringing.is_some()
    }

    /// Opens the REAPER project brought over, once it is, and says what did not come across.
    fn tick_bringing(&mut self) {
        if !self.projects.bringing.as_ref().is_some_and(|(_, work)| work.is_finished()) {
            return;
        }
        let Some((rpp, work)) = self.projects.bringing.take() else { return };
        let name = rpp.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let brought = match work.join() {
            Ok(Ok(brought)) => brought,
            Ok(Err(e)) => return self.message = format!("cannot bring {name} over from REAPER: {e}"),
            Err(_) => return self.message = format!("cannot bring {name} over from REAPER: the import failed"),
        };
        let folder = brought.document.parent().map(Path::to_path_buf).unwrap_or_default();
        self.open_project(&brought.document);
        if !self.store().is_some_and(|store| same(store.dir(), &folder)) {
            // Said why already; the project is there to open later.
            return;
        }
        let left = brought.report.len();
        self.message = match left {
            0 => format!("{name}, brought over from REAPER into {}: everything came across", shown(&folder)),
            1 => format!(
                "{name}, brought over from REAPER into {}: one thing did not come across, said in {}",
                shown(&folder),
                crate::rpp::REPORT
            ),
            n => format!(
                "{name}, brought over from REAPER into {}: {n} things did not come across, listed in {}",
                shown(&folder),
                crate::rpp::REPORT
            ),
        };
    }

    /// Takes what the choosers handed back.
    pub(crate) fn tick_projects(&mut self, ctx: &egui::Context) {
        if self.projects.ctx.is_none() {
            self.projects.ctx = Some(ctx.clone());
        }
        self.tick_bringing();
        let open = self.projects.open.borrow_mut().take();
        if let Some(path) = open {
            self.open_project(&path);
        }
        let place = self.projects.place.borrow_mut().take();
        if let Some(to) = place {
            self.give_place(&to);
        }
    }
}
