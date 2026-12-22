//! The Media panel (S-7, S-8), in the lower zone: one list of the audio files the project
//! uses, each marked as offline (with why), outside the project, or in it. A file or a
//! folder dropped on it, chosen with "Relink…" or named to `media.relink`, is looked
//! through for the missing ones (`relink.rs`); "Collect" copies the files from outside
//! into `audio/`. Both run in the background with a bar and a cancel, and what they find
//! changes the document in one undo step, which points the project back where it was:
//! the files on disk stay.
//!
//! A source is offline when its file cannot be read, or reads as another length, rate or
//! channel count than the project recorded: its items are then drawn hatched and named
//! so, not as the silence they play.

use crate::app::App;
use crate::gestures::Kind;
use crate::gestures::panels as places;
use crate::loader::Loaded;
use crate::panel::{self, Lower, PAD};
use crate::relink::{self, Found, How, Outcome, Scope, Task, ToCollect};
use crate::scroll::Spans;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};
use moody_model::{Content, Op, Source, SourceId};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

const TOP_H: f32 = 24.0;
const ROW_H: f32 = 20.0;
const BUTTON_H: f32 = panel::BUTTON_H;
const JOB_H: f32 = 30.0;
/// The foot of the list, saying how to relink, while files are offline.
const HINT_H: f32 = 22.0;
/// The command that looks for one missing file: an offline item's menu and the File block.
pub(crate) const FIND_FILE: &str = "media.find_file";
/// How long the look on opening may take: a project on a slow disk opens all the same.
const LOOK_ON_OPEN: Duration = Duration::from_secs(4);

/// Where a source's file stands.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// It cannot be read, or is not the file the project recorded: why.
    Offline(String),
    /// Read from outside the project's folder: what Collect copies in.
    Outside,
    Inside,
}

/// A line of the list.
#[derive(Clone, Debug)]
pub struct MediaRow {
    pub source: Source,
    pub name: String,
    pub state: State,
    /// How the last search found it, when it did.
    pub found: Option<How>,
}

pub(crate) struct MediaPanel {
    /// The sources whose file could not be read, with why.
    pub offline: BTreeMap<SourceId, String>,
    /// How the last search found each file it found.
    found: HashMap<SourceId, How>,
    pub task: Option<Task>,
    /// Whether the task is the look on opening, which any other job replaces.
    auto: bool,
    /// Whether the look on opening has been made for this project.
    looked: bool,
    /// What finds offered and is not yet relinked: every file that fits, best first.
    offers: Vec<Found>,
    /// The missing files the last find looked for.
    looked_for: Vec<SourceId>,
    /// What the system's chooser is asked for: a folder to find in, or to relink from.
    choosing_find: bool,
    /// The line chosen: the missing file a chosen file is for.
    pub chosen: Option<SourceId>,
    /// The file whose File block stands at the foot of the list.
    pub shown: Option<SourceId>,
    /// Where that block's lines can be pressed, as last drawn.
    foot: std::cell::Cell<crate::properties::Hits>,
    scroll: f32,
    /// How many offline files the status line has told of.
    told: usize,
    /// How often the system's chooser was asked for; tests count it, as none opens there.
    pub asked: usize,
    /// What the system's chooser chose, handed over on the next frame.
    picked: Rc<RefCell<Option<PathBuf>>>,
    /// To wake the window when the chooser closes.
    ctx: Option<egui::Context>,
}

impl Default for MediaPanel {
    fn default() -> Self {
        MediaPanel {
            offline: BTreeMap::new(),
            found: HashMap::new(),
            task: None,
            auto: false,
            looked: false,
            offers: Vec::new(),
            looked_for: Vec::new(),
            choosing_find: false,
            chosen: None,
            shown: None,
            foot: Default::default(),
            scroll: 0.0,
            told: 0,
            asked: 0,
            picked: Rc::default(),
            ctx: None,
        }
    }
}

impl MediaPanel {
    /// Forgets what belonged to the project that was open.
    pub fn clear(&mut self) {
        self.offline.clear();
        self.found.clear();
        self.task = None;
        self.auto = false;
        self.looked = false;
        self.offers.clear();
        self.chosen = None;
        self.shown = None;
        self.told = 0;
    }
}

/// Where the panel's parts are, for drawing, the pointer, and tests.
#[derive(Clone, Debug)]
pub struct MediaLayout {
    pub zone: Rect,
    pub grip: Rect,
    /// "Find missing files", while any are.
    pub find: Option<Rect>,
    pub relink: Rect,
    pub collect: Rect,
    /// After a find: "Relink all" while it offers any, "A folder…" and "Everywhere" while
    /// files are still offline.
    pub relink_all: Option<Rect>,
    pub look_folder: Option<Rect>,
    pub look_everywhere: Option<Rect>,
    /// The job's line with its bar, and its cancel while it runs.
    pub job: Option<(Rect, Option<Rect>)>,
    pub list: Rect,
    /// A row per file in sight, within `rows_area`, where they scroll and which cuts the
    /// ones at its edges; `rows_h` is how tall they are all together.
    pub rows: Vec<(SourceId, Rect)>,
    pub rows_area: Rect,
    pub rows_h: f32,
    /// A line per file found, in sight, under the missing one it is for.
    pub offers: Vec<OfferLine>,
    /// The File block of the file a click on its line showed, at the foot of the list.
    pub foot: Option<Rect>,
}

/// A file a find offers for a missing one: its line and its "Relink".
#[derive(Clone, Debug)]
pub struct OfferLine {
    pub source: SourceId,
    pub file: PathBuf,
    pub how: How,
    pub rect: Rect,
    pub relink: Rect,
}

impl MediaLayout {
    pub fn row(&self, id: SourceId) -> Option<Rect> {
        self.rows.iter().find(|(s, _)| *s == id).map(|(_, r)| *r)
    }

    /// The lines of the files found for `id`.
    pub fn offers_of(&self, id: SourceId) -> Vec<&OfferLine> {
        self.offers.iter().filter(|o| o.source == id).collect()
    }
}

/// `~/…` as the home folder: what a path typed into the palette may start with.
fn expand(path: &str) -> PathBuf {
    let path = path.trim();
    match path.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(rest),
        None => PathBuf::from(path),
    }
}

impl App {
    /// Whether the Media files window is shown.
    pub fn media_shown(&self) -> bool {
        self.panel_shown(Lower::Media)
    }

    /// Where the Media panel is, while it is shown.
    pub fn media_layout(&self) -> Option<MediaLayout> {
        self.shown_zone(Lower::Media).map(|zone| self.media_layout_in(zone))
    }

    /// The sources whose file is offline.
    pub fn offline(&self) -> Vec<SourceId> {
        self.files.offline.keys().copied().collect()
    }

    /// Whether a relink or collect is running.
    /// Where the File block at the foot was drawn to be pressed: Used by, Find… and the
    /// folder's button, each while it is there.
    pub fn media_foot_hits(&self) -> [Option<Rect>; 3] {
        let hits = self.files.foot.get();
        [hits.link, hits.find, hits.reveal].map(|hit| hit.map(|(r, _)| r))
    }

    pub fn media_busy(&self) -> bool {
        self.files.task.as_ref().is_some_and(|t| !t.is_done())
    }

    /// Whether a job other than the look on opening runs.
    fn media_working(&self) -> bool {
        self.media_busy() && !self.files.auto
    }

    /// What finds offered and is not relinked yet: for each file found, the missing source,
    /// where it is and how it fits.
    pub fn media_offers(&self) -> Vec<(SourceId, PathBuf, How)> {
        self.files.offers.iter().map(|f| (f.source, f.file.clone(), f.how)).collect()
    }

    /// What the look on opening found, while none of it is relinked: how many of how many.
    pub(crate) fn found_on_open(&self) -> Option<(usize, usize)> {
        let done = self.files.auto && self.files.task.as_ref().is_some_and(Task::is_done);
        let n = self.offered_sources().len();
        (done && n > 0).then_some((n, self.files.offline.len()))
    }

    /// The missing sources a find offered files for, in the order of the document.
    fn offered_sources(&self) -> Vec<SourceId> {
        let mut ids: Vec<SourceId> = Vec::new();
        for f in &self.files.offers {
            if !ids.contains(&f.source) {
                ids.push(f.source);
            }
        }
        ids
    }

    /// How often "Relink…" asked for the system's chooser.
    pub fn media_asked(&self) -> usize {
        self.files.asked
    }

    /// Whether the source's items are drawn as offline.
    pub(crate) fn is_offline(&self, id: SourceId) -> bool {
        self.files.offline.contains_key(&id)
    }

    /// The files the project's items use, in the order of the document, with where each
    /// stands. Sources no item uses are left out: nothing would be heard of them.
    pub fn media_rows(&self) -> Vec<MediaRow> {
        let project = self.session.project();
        let mut used = BTreeSet::new();
        for track in project.all_tracks() {
            for item in track.items() {
                if let Content::Audio { source, .. } = item.content {
                    used.insert(source);
                }
            }
        }
        let inside = |s: &Source| {
            !Path::new(&s.path).is_absolute() || self.store().is_none_or(|st| s.path.starts_with(&*st.dir().to_string_lossy()))
        };
        project
            .sources
            .iter()
            .filter(|s| used.contains(&s.id))
            .map(|s| MediaRow {
                source: s.clone(),
                name: relink::file_name(&s.path),
                state: match self.files.offline.get(&s.id) {
                    Some(why) => State::Offline(why.clone()),
                    None if inside(s) => State::Inside,
                    None => State::Outside,
                },
                found: self.files.found.get(&s.id).copied(),
            })
            .collect()
    }

    /// Takes in a file the loader is done with: its audio and peaks, or why it is offline.
    pub(crate) fn take_loaded(&mut self, loaded: Loaded) {
        let id = loaded.id;
        let source = self.session.project().source(id).cloned();
        match loaded.result {
            Ok((audio, peaks)) => {
                let read = (audio.rate, audio.channels.len() as u16, audio.frames() as u64);
                if let Some(source) = source.clone().filter(|s| read != (s.rate, s.channels, s.frames)) {
                    let why = format!("another file is there ({:.2} s, not {:.2} s)", audio.secs(), source.secs());
                    self.files.offline.insert(id, why);
                    return;
                }
                self.files.offline.remove(&id);
                self.peaks.insert(id, peaks);
                self.media.insert(id, audio);
                if let (Some(audio), Some(source)) = (self.media.get(id).cloned(), source) {
                    self.analyser.analyse(id, source.hash, audio);
                }
                // The engine has the project already, but not this audio.
                self.synced = None;
            }
            Err(e) => {
                let Some(source) = source else { return self.message = e };
                let file = self.store().map_or_else(|| PathBuf::from(&source.path), |s| s.resolve(&source.path));
                let why = if file.exists() { e } else { "not found".into() };
                self.files.offline.insert(id, why);
            }
        }
    }

    /// Each frame: what the chooser chose, how the job is doing, and, once all files are
    /// read, how many are offline, said once.
    pub(crate) fn tick_media(&mut self, ctx: &egui::Context) {
        if self.files.ctx.is_none() {
            self.files.ctx = Some(ctx.clone());
        }
        let picked = self.files.picked.borrow_mut().take();
        if let Some(path) = picked {
            if std::mem::take(&mut self.files.choosing_find) {
                self.run_command("media.find", json!({ "where": path.to_string_lossy() }));
            } else {
                let chosen = self.files.chosen.map_or(String::new(), |c| c.to_string());
                self.run_command("media.relink", json!({ "path": path.to_string_lossy(), "source": chosen }));
            }
        }
        let outcome = self.files.task.as_mut().and_then(Task::poll);
        if let Some(outcome) = outcome {
            self.media_done(outcome);
        }
        if self.media_busy() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let offline = self.files.offline.len();
        if self.loading() == 0 && offline != self.files.told {
            if offline > self.files.told {
                let project = self.session.project();
                let names: Vec<String> =
                    self.files.offline.keys().filter_map(|id| project.source(*id)).map(|s| relink::file_name(&s.path)).collect();
                self.message = match &names[..] {
                    [one] => format!("{one} is offline: File > Media files relinks it"),
                    [first, ..] => format!("{offline} audio files are offline ({first}, …): File > Media files relinks them"),
                    [] => format!("{offline} audio files are offline"),
                };
            }
            self.files.told = offline;
            // A project that opens with files missing is looked through near it, by
            // itself: what is found is offered, since opening should not change it.
            if offline > 0 && !std::mem::replace(&mut self.files.looked, true) && self.files.task.is_none() {
                self.start_find(None, Some(LOOK_ON_OPEN));
                self.files.auto = self.files.task.is_some();
            }
        }
    }

    /// The `media.*` commands.
    pub(crate) fn media_command(&mut self, id: &str, args: &Value) {
        match id {
            "media.panel" => self.toggle_lower(Lower::Media),
            "media.choose" => self.choose_media(false),
            "media.choose_find" => self.choose_media(true),
            "media.find" => {
                let place = args["where"].as_str().unwrap_or_default().trim();
                let scope = match place {
                    "" | "near" => None,
                    "everywhere" => Some(Scope::Everywhere),
                    path => match moody_core::canonical(&expand(path)) {
                        Ok(dir) if dir.is_dir() => Some(Scope::Folder(dir)),
                        _ => return self.message = format!("{path} is not a folder"),
                    },
                };
                self.start_find(scope, None);
            }
            FIND_FILE => {
                let named = args["source"].as_str().and_then(|s| s.parse().ok());
                match named.or_else(|| self.selected_offline()) {
                    Some(id) if self.files.offline.contains_key(&id) => self.start_find_of(None, None, Some(id)),
                    Some(_) => self.message = "that file is not missing".into(),
                    None => self.message = "select an item whose file is offline".into(),
                }
            }
            "media.relink_found" => {
                let source = args["source"].as_str().and_then(|s| s.parse().ok());
                let file = args["file"].as_str().filter(|f| !f.is_empty()).map(expand);
                self.relink_found(source, file);
            }
            "media.relink" => {
                let path = args["path"].as_str().unwrap_or_default();
                let chosen = args["source"].as_str().and_then(|s| s.parse().ok());
                self.start_relink(expand(path), chosen);
            }
            crate::properties::SELECT_ITEMS => self.select_items_of(args["source"].as_str().and_then(|s| s.parse().ok())),
            crate::properties::REVEAL => self.reveal_file(args["source"].as_str().and_then(|s| s.parse().ok())),
            "media.collect" => self.start_collect(),
            "media.cancel" => match &self.files.task {
                Some(task) if !task.is_done() => task.cancel(),
                _ => self.message = "nothing is being relinked or collected".into(),
            },
            _ => {}
        }
    }

    /// "Relink…": the system's chooser, for a file or a folder. Tests never open it.
    fn choose_media(&mut self, find: bool) {
        if self.files.offline.is_empty() {
            self.message = "no audio file is offline".into();
            return;
        }
        self.files.asked += 1;
        self.files.choosing_find = find;
        if !self.finder {
            return;
        }
        let what = match self.files.chosen.and_then(|c| self.session.project().source(c)) {
            _ if find => "Choose a folder to look for the missing files in".to_string(),
            Some(source) => format!("Where is {}? Choose it, or a folder to look in", relink::file_name(&source.path)),
            None => "Choose a missing file, or a folder to look for the missing files in".to_string(),
        };
        #[cfg(target_os = "macos")]
        if let Some(ctx) = self.files.ctx.clone()
            && crate::picker::choose(&ctx, &what, self.files.picked.clone())
        {
            return;
        }
        self.message = format!("{what}: drop it on the Media panel");
    }

    fn start_relink(&mut self, place: PathBuf, chosen: Option<SourceId>) {
        if let Some(why) = self.media_refused() {
            self.message = why;
            return;
        }
        let wanted: Vec<Source> =
            self.files.offline.keys().filter_map(|id| self.session.project().source(*id)).cloned().collect();
        if wanted.is_empty() {
            self.message = "no audio file is offline".into();
            return;
        }
        let Ok(place) = moody_core::canonical(&place) else {
            self.message = format!("{} is not there", place.display());
            return;
        };
        self.files.found.clear();
        self.files.offers.clear();
        self.files.auto = false;
        self.files.task = Some(relink::search(place, wanted, chosen));
        self.open_task(Lower::Media);
    }

    /// Starts a find: near the project when `scope` is none. It changes nothing; what it
    /// finds is offered.
    fn start_find(&mut self, scope: Option<Scope>, limit: Option<Duration>) {
        self.start_find_of(scope, limit, None);
    }

    /// The file of the first selected item, when it is offline.
    pub(crate) fn selected_offline(&self) -> Option<SourceId> {
        let project = self.session.project();
        let items = self.session.view().selection.items.iter().filter_map(|id| project.item(*id));
        items.filter_map(|i| i.item.source()).find(|id| self.files.offline.contains_key(id))
    }

    /// As `start_find`, for `only` that missing file when one is named.
    fn start_find_of(&mut self, scope: Option<Scope>, limit: Option<Duration>, only: Option<SourceId>) {
        if let Some(why) = self.media_refused() {
            self.message = why;
            return;
        }
        let project = self.session.project();
        let wanted: Vec<Source> = self
            .files
            .offline
            .keys()
            .filter(|id| only.is_none_or(|o| o == **id))
            .filter_map(|id| project.source(*id))
            .cloned()
            .collect();
        if wanted.is_empty() {
            self.message = "no audio file is offline".into();
            return;
        }
        let scope = scope.unwrap_or_else(|| {
            let store = self.store();
            let dir = store.map(|s| s.dir().to_path_buf());
            // The folders of the files that are there, each once, the project's own left out.
            let mut others: Vec<PathBuf> = Vec::new();
            for s in project.sources.iter().filter(|s| !self.files.offline.contains_key(&s.id)) {
                let file = store.map_or_else(|| PathBuf::from(&s.path), |st| st.resolve(&s.path));
                if let Some(folder) = file.parent().map(Path::to_path_buf)
                    && !others.contains(&folder)
                    && dir.as_ref().is_none_or(|d| !folder.starts_with(d))
                {
                    others.push(folder);
                }
            }
            Scope::Near { project: dir.unwrap_or_default(), others }
        });
        let near = matches!(scope, Scope::Near { .. });
        self.files.offers.clear();
        self.files.auto = false;
        self.files.looked_for = wanted.iter().map(|s| s.id).collect();
        self.files.task = Some(relink::look(scope, wanted, limit));
        if limit.is_none() || !near {
            self.open_task(Lower::Media);
        }
    }

    /// Relinks what finds offered: for `source`, the file `file` or the first found; with no
    /// source, each missing file whose files found are all of its content (or only one).
    fn relink_found(&mut self, source: Option<SourceId>, file: Option<PathBuf>) {
        if let Some(why) = self.read_only() {
            self.message = why;
            return;
        }
        let offers = &self.files.offers;
        let mut taken: Vec<Found> = Vec::new();
        let mut waiting = Vec::new();
        match source {
            Some(id) => {
                let pick = offers.iter().find(|f| f.source == id && file.as_ref().is_none_or(|p| *p == f.file));
                match pick {
                    Some(f) => taken.push(f.clone()),
                    None => return self.message = "nothing found for that file: Find missing files looks for it".into(),
                }
            }
            None => {
                for id in self.offered_sources() {
                    let of: Vec<&Found> = offers.iter().filter(|f| f.source == id).collect();
                    let one_content = of.iter().all(|f| f.how != How::Length);
                    if of.len() == 1 || one_content {
                        taken.push(of[0].clone());
                    } else {
                        waiting.push(id);
                    }
                }
            }
        }
        if taken.is_empty() {
            self.message = match waiting.len() {
                0 => "nothing was found to relink: Find missing files looks for them".into(),
                n => format!(
                    "{n} missing file{} two files that differ: choose one with its Relink",
                    if n == 1 { " has" } else { "s have" }
                ),
            };
            return;
        }
        let wanted = self.files.offline.len();
        if self.relink_to(&taken, wanted) && !waiting.is_empty() {
            let n = waiting.len();
            self.message += &format!(" · {n} {} two files that differ: choose one", if n == 1 { "has" } else { "have" });
        }
    }

    /// Points the sources of `found` at their files in one undo step, and says so; whether
    /// it did.
    fn relink_to(&mut self, found: &[Found], wanted: usize) -> bool {
        let store = self.store().cloned();
        let path_of = |file: &Path| store.as_ref().map_or_else(|| file.to_string_lossy().into_owned(), |s| s.source_path(file));
        let project = self.session.project();
        let sources: Vec<Source> = found
            .iter()
            .filter_map(|f| {
                let old = project.source(f.source)?;
                Some(Source { path: path_of(&f.file), hash: f.hash.clone(), ..old.clone() })
            })
            .collect();
        let outside = sources.iter().filter(|s| Path::new(&s.path).is_absolute()).count();
        let result = self.session.edit("Relink media", |t| sources.into_iter().try_for_each(|s| t.apply(Op::SetSource(s))));
        if let Err(e) = result {
            self.message = e.to_string();
            return false;
        }
        for f in found {
            self.files.found.insert(f.source, f.how);
            self.files.offers.retain(|o| o.source != f.source);
            let folder = self.store().map(|s| s.dir().to_path_buf());
            self.loader.load(f.source, f.file.clone(), f.hash.clone(), folder.as_deref());
        }
        let left = wanted - found.len().min(wanted);
        let mut text = match left {
            0 => format!("Relinked {} file{}", found.len(), if found.len() == 1 { "" } else { "s" }),
            _ => format!("Relinked {} of {wanted} missing files; {left} still offline", found.len()),
        };
        // A file outside the project goes when that folder does: Collect copies it in.
        if outside > 0 {
            let them = if outside == 1 { "it" } else { "them" };
            text += &format!(" · {outside} outside the project: Collect into project copies {them} in");
        }
        self.message = text;
        self.files.chosen = None;
        true
    }

    fn start_collect(&mut self) {
        if let Some(why) = self.media_refused() {
            self.message = why;
            return;
        }
        let Some(store) = self.ensure_store() else { return };
        let rows = self.media_rows();
        let files: Vec<ToCollect> = rows
            .iter()
            .filter(|r| r.state == State::Outside)
            .map(|r| ToCollect { source: r.source.id, from: store.resolve(&r.source.path), hash: r.source.hash.clone() })
            .collect();
        if files.is_empty() {
            let offline = rows.iter().filter(|r| matches!(r.state, State::Offline(_))).count();
            self.message = match offline {
                0 => "every file the project uses is in its folder already".into(),
                n => format!("nothing to collect: relink the {n} offline file{} first", if n == 1 { "" } else { "s" }),
            };
            return;
        }
        self.files.task = Some(relink::collect(store.audio_dir(), files));
        self.open_task(Lower::Media);
    }

    /// Why no job may start now, if none may.
    fn media_refused(&self) -> Option<String> {
        if self.media_working() {
            return Some("a relink or collect is running: wait for it, or cancel it".into());
        }
        self.read_only()
    }

    /// Points the project at what a job found or copied, in one undo step.
    fn media_done(&mut self, outcome: Outcome) {
        let label = self.files.task.as_ref().map(|t| t.label.clone()).unwrap_or_default();
        let store = self.store().cloned();
        let path_of = |file: &Path| store.as_ref().map_or_else(|| file.to_string_lossy().into_owned(), |s| s.source_path(file));
        match outcome {
            Outcome::Cancelled => self.message = format!("{label}: cancelled, nothing changed"),
            Outcome::Failed(why) => self.message = why,
            Outcome::Found(found) => {
                let wanted = self.files.offline.len();
                if found.is_empty() {
                    self.message = format!("{label}: none of the {wanted} missing files is there");
                    return;
                }
                self.relink_to(&found, wanted);
            }
            Outcome::Offered(found) => {
                let auto = self.files.auto;
                let wanted = self.files.offline.len();
                self.files.offers = found.into_iter().filter(|f| self.files.offline.contains_key(&f.source)).collect();
                let ids = self.offered_sources();
                if ids.is_empty() {
                    if auto {
                        // Nothing near: the window and the message stay as they were.
                        self.files.task = None;
                        self.files.auto = false;
                    } else {
                        let further =
                            if label.ends_with("everywhere") { "" } else { ": A folder… or Everywhere looks further" };
                        let project = self.session.project();
                        let none = match &self.files.looked_for[..] {
                            [one] => format!(
                                "{} is not there",
                                project.source(*one).map(|s| relink::file_name(&s.path)).unwrap_or_default()
                            ),
                            _ => format!("none of the {wanted} missing files is there"),
                        };
                        self.message = format!("{label}: {none}{further}");
                    }
                    return;
                }
                let project = self.session.project();
                let named = |id: SourceId| project.source(id).map(|s| relink::file_name(&s.path)).unwrap_or_default();
                let twice: Vec<SourceId> = ids
                    .iter()
                    .copied()
                    .filter(|id| {
                        let of: Vec<&Found> = self.files.offers.iter().filter(|f| f.source == *id).collect();
                        of.len() > 1 && of.iter().any(|f| f.how == How::Length)
                    })
                    .collect();
                let mut text = match (ids.len(), wanted) {
                    (1, 1) => format!("Found {}", named(ids[0])),
                    (n, of) if n == of => format!("Found the {n} missing files"),
                    (n, of) => format!("Found {n} of {of} missing files"),
                };
                text += &format!(" {}", label.trim_start_matches("Looking "));
                text += if auto { ": Relink in the status line takes them" } else { ": Relink takes one, Relink all every one" };
                if let Some(id) = twice.first() {
                    text += &format!(" · two files that differ fit {}: choose one", named(*id));
                }
                self.message = text;
            }
            Outcome::Collected { copies, reused } => {
                let project = self.session.project();
                let sources: Vec<Source> = copies
                    .iter()
                    .filter_map(|(id, file)| Some(Source { path: path_of(file), ..project.source(*id)?.clone() }))
                    .collect();
                let result =
                    self.session.edit("Collect media", |t| sources.into_iter().try_for_each(|s| t.apply(Op::SetSource(s))));
                if let Err(e) = result {
                    self.message = e.to_string();
                    return;
                }
                let copied = copies.len() - reused;
                let offline = self.files.offline.len();
                let mut text = format!("Collected {copied} file{} into audio/", if copied == 1 { "" } else { "s" });
                if reused > 0 {
                    text += &format!(", {reused} there already");
                }
                if offline > 0 {
                    text += &format!("; {offline} offline not collected");
                }
                self.message = text;
            }
        }
    }

    fn media_layout_in(&self, zone: Rect) -> MediaLayout {
        let grip = self.grip_of(Lower::Media, zone);
        let inner = panel::inner(zone);
        let offline = !self.files.offline.is_empty();
        let collect = Rect::from_min_size(pos2(inner.right() - 150.0, inner.top() + 2.0), vec2(150.0, BUTTON_H));
        let relink = Rect::from_min_size(pos2(collect.left() - 96.0, inner.top() + 2.0), vec2(90.0, BUTTON_H));
        let find = offline.then(|| Rect::from_min_size(pos2(relink.left() - 136.0, inner.top() + 2.0), vec2(130.0, BUTTON_H)));
        let mut top = inner.top() + TOP_H + 4.0;
        let (mut relink_all, mut look_folder, mut look_everywhere) = (None, None, None);
        let job = self.files.task.as_ref().map(|task| {
            let r = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), JOB_H - 6.0));
            let cancel =
                (!task.is_done()).then(|| Rect::from_center_size(pos2(r.right() - 8.0, r.top() + 8.0), vec2(14.0, 14.0)));
            // A find that is done offers what to do next, on its line, from the right.
            if matches!(task.outcome, Some(Outcome::Offered(_))) {
                let mut right = r.right();
                let mut place = |w: f32| {
                    let b = Rect::from_min_size(pos2(right - w, r.top() + 1.0), vec2(w, BUTTON_H));
                    right -= w + 6.0;
                    b
                };
                if offline {
                    look_everywhere = Some(place(90.0));
                    look_folder = Some(place(80.0));
                }
                if !self.files.offers.is_empty() {
                    relink_all = Some(place(80.0));
                }
            }
            (r, cancel)
        });
        if job.is_some() {
            top += JOB_H;
        }
        let list = Rect::from_min_max(pos2(inner.left(), top), inner.max);
        // While files are offline, the foot of the list says how to relink them; above
        // that stands the File block of the file shown, as tall as it is, while the list
        // keeps half the room.
        let hint = if offline { HINT_H } else { 0.0 };
        let shown = self.files.shown.filter(|id| self.session.project().source(*id).is_some());
        let block = shown.map(|id| crate::properties::lines_height(self.file_lines(id).len()));
        let block = block.map(|h| h.min((list.height() - hint) * 0.5));
        let foot = block
            .map(|h| Rect::from_min_max(pos2(list.left(), list.bottom() - hint - h), pos2(list.right(), list.bottom() - hint)));
        let room = Rect::from_min_max(list.min, pos2(list.right(), foot.map_or(list.bottom() - hint, |f| f.top())));
        // A line per file, and under a missing one a line per file found for it.
        let sources = self.media_rows();
        let mut lines: Vec<(SourceId, Option<&Found>)> = Vec::new();
        for row in &sources {
            lines.push((row.source.id, None));
            lines.extend(self.files.offers.iter().filter(|f| f.source == row.source.id).map(|f| (row.source.id, Some(f))));
        }
        let spans = Spans::stacked(std::iter::repeat_n(ROW_H, lines.len()), 4.0, 0.0);
        let mut rows = Vec::new();
        let mut offers = Vec::new();
        for ((id, offer), at) in lines.into_iter().zip(spans.place(room.height(), self.files.scroll)) {
            let Some(at) = at else { continue };
            let rect = Rect::from_min_size(pos2(list.left(), room.top() + at), vec2(list.width(), ROW_H));
            match offer {
                None => rows.push((id, rect)),
                Some(f) => {
                    let relink = Rect::from_min_size(pos2(rect.right() - 76.0, rect.top() + 1.0), vec2(64.0, ROW_H - 2.0));
                    offers.push(OfferLine { source: id, file: f.file.clone(), how: f.how, rect, relink });
                }
            }
        }
        MediaLayout {
            zone,
            grip,
            find,
            relink,
            collect,
            relink_all,
            look_folder,
            look_everywhere,
            job,
            list,
            rows,
            rows_area: room,
            rows_h: spans.total,
            offers,
            foot,
        }
    }

    /// The lower zone, when it shows the Media panel: takes the pointer and what is
    /// dropped on it, then draws.
    pub(crate) fn media_panel(&mut self, ui: &mut egui::Ui, painter: &Painter, zone: Rect) {
        self.media_pointer(ui, zone);
        let layout = self.media_layout_in(zone);
        let hovering = !self.hand.files_over().is_empty();
        self.draw_media(painter, &layout, hovering);
    }

    fn media_pointer(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let pointer = self.pointer_in(self.part_of(Lower::Media), zone);
        let over = pointer.over;
        let events = self.turned(&pointer);
        let layout = self.media_layout_in(zone);
        // A file or folder dropped here is for relinking, not for importing as a track.
        if over.is_some() && self.files_dropped() {
            let dropped = self.take_dropped(crate::pointer::Part::Lower);
            if let Some(path) = dropped.first().map(|f| f.path().to_path_buf()) {
                let chosen = self.files.chosen.map_or(String::new(), |c| c.to_string());
                self.did(places::MEDIA_PANEL, Kind::Drop);
                self.run_command("media.relink", json!({ "path": path.to_string_lossy(), "source": chosen }));
            }
        }
        if let Some(p) = pointer.press()
            && !self.press_zone_grip(layout.grip, p, pointer.now)
        {
            self.media_press(p, &layout);
        }
        self.follow_zone_grip(pointer);
        let turned = crate::scroll::wheel(&events).y;
        if turned != 0.0 && over.is_some_and(|p| layout.list.contains(p)) {
            self.did(places::MEDIA_LIST, Kind::Wheel);
            self.files.scroll -= turned;
        }
        self.files.scroll = self.files.scroll.clamp(0.0, (layout.rows_h - layout.rows_area.height()).max(0.0));
        let busy = self.media_working();
        let can = |r: Rect, ok: bool| ok && over.is_some_and(|p| r.contains(p));
        let can_at = |r: Option<Rect>, ok: bool| r.is_some_and(|r| can(r, ok));
        let in_list = |r: Rect| r.intersect(layout.rows_area);
        let pointing = can(layout.relink, !self.files.offline.is_empty() && !busy)
            || can(layout.collect, !busy)
            || can_at(layout.find, !busy)
            || can_at(layout.relink_all, true)
            || can_at(layout.look_folder, !busy)
            || can_at(layout.look_everywhere, !busy)
            || layout.offers.iter().any(|o| can(in_list(o.relink), true))
            || layout.job.and_then(|(_, c)| c).is_some_and(|c| can(c, true));
        if self.zone.grip.held() || over.is_some_and(|p| layout.grip.contains(p)) {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        } else if pointing {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
    }

    fn media_press(&mut self, p: Pos2, layout: &MediaLayout) {
        let hit = |r: Option<Rect>| r.is_some_and(|r| r.contains(p));
        if hit(layout.find) {
            self.did(places::MEDIA_FIND, Kind::Click);
            return self.run_command("media.find", Value::Null);
        }
        if hit(layout.relink_all) {
            self.did(places::MEDIA_RELINK_ALL, Kind::Click);
            return self.run_command("media.relink_found", Value::Null);
        }
        if hit(layout.look_folder) {
            self.did(places::MEDIA_LOOK_FOLDER, Kind::Click);
            return self.run_command("media.choose_find", Value::Null);
        }
        if hit(layout.look_everywhere) {
            self.did(places::MEDIA_LOOK_EVERYWHERE, Kind::Click);
            return self.run_command("media.find", json!({ "where": "everywhere" }));
        }
        if layout.list.contains(p)
            && let Some(offer) = layout.offers.iter().find(|o| o.relink.intersect(layout.rows_area).contains(p))
        {
            self.did(places::MEDIA_FOUND, Kind::Click);
            let args = json!({ "source": offer.source.to_string(), "file": offer.file.to_string_lossy() });
            return self.run_command("media.relink_found", args);
        }
        if layout.relink.contains(p) {
            self.did(places::MEDIA_RELINK, Kind::Click);
            return self.run_command("media.choose", Value::Null);
        }
        if layout.collect.contains(p) {
            self.did(places::MEDIA_COLLECT, Kind::Click);
            return self.run_command("media.collect", Value::Null);
        }
        if let Some((_, Some(cancel))) = layout.job
            && cancel.contains(p)
        {
            self.did(places::MEDIA_CANCEL, Kind::Click);
            return self.run_command("media.cancel", Value::Null);
        }
        // The File block at the foot, as last drawn.
        if layout.foot.is_some_and(|f| f.contains(p)) {
            let hits = self.files.foot.get();
            let at = |hit: Option<(Rect, SourceId)>| hit.filter(|(r, _)| r.contains(p)).map(|(_, id)| id.to_string());
            if let Some(source) = at(hits.link) {
                self.did(places::MEDIA_USED, Kind::Click);
                return self.run_command(crate::properties::SELECT_ITEMS, json!({ "source": source }));
            }
            if let Some(source) = at(hits.find) {
                self.did(places::MEDIA_FIND_ONE, Kind::Click);
                return self.run_command(FIND_FILE, json!({ "source": source }));
            }
            if let Some(source) = at(hits.reveal) {
                self.did(places::MEDIA_REVEAL, Kind::Click);
                return self.run_command(crate::properties::REVEAL, json!({ "source": source }));
            }
        }
        if layout.list.contains(p)
            && let Some((id, _)) = layout.rows.iter().find(|(_, r)| r.intersect(layout.rows_area).contains(p))
        {
            // An offline line is chosen: a file chosen next is for it. Any line shows its
            // File block at the foot, until it is clicked again.
            let offline = self.files.offline.contains_key(id);
            self.did(if offline { places::MEDIA_OFFLINE } else { places::MEDIA_FILE }, Kind::Click);
            self.files.chosen = (offline && self.files.chosen != Some(*id)).then_some(*id);
            self.files.shown = (self.files.shown != Some(*id)).then_some(*id);
            return;
        }
        self.press_on(places::MEDIA_REST);
    }

    fn draw_media(&self, painter: &Painter, layout: &MediaLayout, hovering: bool) {
        let t = &self.theme;
        let zone = layout.zone;
        panel::draw_ground(painter, t, zone, self.zone.grip.held());
        let small = FontId::proportional(10.0);
        let body = FontId::proportional(11.0);
        let rows = self.media_rows();
        let offline = rows.iter().filter(|r| matches!(r.state, State::Offline(_))).count();
        let outside = rows.iter().filter(|r| r.state == State::Outside).count();
        let y = layout.relink.center().y;
        let left = zone.left() + PAD;
        painter.text(pos2(left, y), Align2::LEFT_CENTER, "Media", FontId::proportional(13.0), t.text);
        let s = |n: usize| if n == 1 { "" } else { "s" };
        let mut summary = format!("{} file{}", rows.len(), s(rows.len()));
        if offline > 0 {
            summary += &format!(" · {offline} offline");
        }
        if outside > 0 {
            summary += &format!(" · {outside} outside the project");
        }
        let summary = crate::scroll::fitted(painter, summary, body.clone(), t.dim, layout.relink.left() - 8.0 - (left + 50.0));
        painter.galley(pos2(left + 50.0, y - summary.size().y * 0.5), summary, t.dim);
        let busy = self.media_working();
        // The one worth doing now is lit; one that cannot be done now is at a third.
        let button = |r: Rect, text: &str, strong: bool, can: bool| {
            let state = if can { crate::kit::State::Rest } else { crate::kit::State::NotNow };
            crate::kit::button::text(painter, t, r, text, state, strong && can);
        };
        if let Some(r) = layout.find {
            button(r, "Find missing files", self.files.offers.is_empty(), !busy);
        }
        button(layout.relink, "Relink…", false, offline > 0 && !busy);
        button(layout.collect, "Collect into project", offline == 0 && outside > 0, outside > 0 && !busy);

        if let (Some((r, _)), Some(Task { outcome: Some(Outcome::Offered(_)), label, .. })) = (layout.job, &self.files.task) {
            // A find that is done: what it found, and where to look next.
            let n = self.offered_sources().len();
            let scope = label.trim_start_matches("Looking ");
            let said = match n {
                0 => format!("Nothing left to relink of what was found {scope}"),
                n => format!("Found {n} of {offline} {scope}"),
            };
            let room = [layout.relink_all, layout.look_folder, layout.look_everywhere]
                .iter()
                .flatten()
                .map(|b| b.left())
                .fold(r.right(), f32::min);
            let galley = crate::scroll::fitted(painter, said, body.clone(), t.text, room - r.left() - 8.0);
            painter.galley(pos2(r.left(), r.top() + 1.0 + BUTTON_H * 0.5 - galley.size().y * 0.5), galley, t.text);
            if let Some(b) = layout.relink_all {
                button(b, "Relink all", true, true);
            }
            if let Some(b) = layout.look_folder {
                button(b, "A folder…", false, !busy);
            }
            if let Some(b) = layout.look_everywhere {
                button(b, "Everywhere", false, !busy);
            }
        } else if let (Some((r, cancel)), Some(task)) = (layout.job, &self.files.task) {
            let state = match &task.outcome {
                None => format!("{:.0}%", task.progress().fraction() * 100.0),
                Some(Outcome::Cancelled) => "cancelled".into(),
                Some(Outcome::Failed(_)) => "failed".into(),
                Some(_) => "done".into(),
            };
            let galley = panel::job_line(painter, t, &task.label, &state, r.width() - 24.0);
            painter.galley(pos2(r.left(), r.top() + 8.0 - galley.size().y * 0.5), galley, t.text);
            let bar = Rect::from_min_size(pos2(r.left(), r.top() + 17.0), vec2(r.width(), 5.0));
            let fraction = match &task.outcome {
                None => task.progress().fraction(),
                Some(Outcome::Found(_) | Outcome::Collected { .. }) => 1.0,
                Some(_) => 0.0,
            };
            panel::draw_progress(painter, t, bar, fraction);
            if let Some(c) = cancel {
                crate::kit::button::cancel(painter, t, c);
            }
        }

        let list = layout.list;
        painter.rect_filled(list, 4.0, t.strip);
        if hovering && offline > 0 {
            painter.rect_stroke(list, 4.0, Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
        }
        let clip = painter.with_clip_rect(list.shrink(1.0));
        if rows.is_empty() {
            clip.text(list.center(), Align2::CENTER_CENTER, "The project uses no audio files yet", body.clone(), t.dim);
            return;
        }
        let name_w = (list.width() * 0.28).clamp(140.0, 280.0);
        let state_w = 230.0;
        let warn = t.clip;
        let a = layout.rows_area;
        let track = Rect::from_min_max(pos2(a.right() - 4.0, a.top() + 4.0), pos2(a.right() - 2.0, a.bottom() - 2.0));
        crate::scroll::draw_bar(painter, t, track, a.height(), layout.rows_h, self.files.scroll);
        let hint_clip = clip;
        let clip = crate::scroll::view(&hint_clip, a.intersect(list.shrink(1.0)), crate::scroll::Axis::Down);
        for (id, r) in &layout.rows {
            let Some(row) = rows.iter().find(|row| row.source.id == *id) else { continue };
            if self.files.chosen == Some(row.source.id) || self.files.shown == Some(row.source.id) {
                clip.rect_filled(r.shrink2(vec2(3.0, 1.0)), 3.0, t.line);
            }
            let cy = r.center().y;
            let mark = Rect::from_center_size(pos2(r.left() + 12.0, cy), vec2(8.0, 8.0));
            let (mark_ink, state, state_ink) = match &row.state {
                State::Offline(why) => (warn, format!("offline: {why}"), warn),
                State::Outside => (t.dim, "outside the project".to_string(), t.dim),
                State::Inside => (t.faint, "in the project".to_string(), t.faint),
            };
            match &row.state {
                State::Offline(_) => hatch(&clip, mark, warn),
                _ => {
                    clip.circle_filled(mark.center(), 3.0, mark_ink);
                }
            }
            let state = match row.found {
                Some(how) if !matches!(row.state, State::Offline(_)) => format!("relinked: {}", how.text()),
                _ => state,
            };
            let text = |x: f32, w: f32, s: &str, font: &FontId, ink: Color32| {
                let galley = crate::scroll::fitted(&clip, s, font.clone(), ink, w);
                clip.galley(pos2(x, cy - galley.size().y * 0.5), galley, ink);
            };
            let name_ink = if matches!(row.state, State::Offline(_)) { warn } else { t.text };
            text(r.left() + 24.0, name_w - 28.0, &row.name, &body, name_ink);
            let path_w = r.width() - name_w - state_w - 16.0;
            text(r.left() + name_w, path_w, &row.source.path, &small, t.faint);
            let length = format!("{:.1} s", row.source.secs());
            text(r.right() - state_w, state_w - 8.0, &format!("{length} · {state}"), &small, state_ink);
        }
        // The files found for a missing one, under it: where, how, and its Relink.
        for offer in &layout.offers {
            let r = offer.rect;
            let cy = r.center().y;
            let text = |x: f32, w: f32, s: &str, font: &FontId, ink: Color32| {
                let galley = crate::scroll::fitted(&clip, s, font.clone(), ink, w);
                clip.galley(pos2(x, cy - galley.size().y * 0.5), galley, ink);
            };
            clip.line_segment([pos2(r.left() + 12.0, r.top()), pos2(r.left() + 12.0, cy)], Stroke::new(1.0, t.faint));
            clip.line_segment([pos2(r.left() + 12.0, cy), pos2(r.left() + 20.0, cy)], Stroke::new(1.0, t.faint));
            let shown = home_short(&offer.file);
            let how_w = 200.0;
            text(r.left() + 24.0, r.width() - how_w - 110.0, &shown, &small, t.text);
            text(offer.relink.left() - how_w - 8.0, how_w, offer.how.text(), &small, t.dim);
            let clipped = clip.with_clip_rect(clip.clip_rect().intersect(layout.rows_area));
            crate::kit::button::text(&clipped, t, offer.relink, "Relink", crate::kit::State::Rest, false);
        }
        // The File block of the file shown, past a line, as Properties draws it.
        self.files.foot.set(Default::default());
        if let (Some(foot), Some(id)) = (layout.foot, self.files.shown) {
            let block = hint_clip.with_clip_rect(foot.intersect(hint_clip.clip_rect()));
            block.hline(foot.left() + 12.0..=foot.right() - 12.0, foot.top() + 0.5, Stroke::new(1.0, t.line));
            let lines = self.file_lines(id);
            let width = foot.width().min(crate::properties::WIDTH + 120.0);
            let at = Rect::from_min_size(foot.min, vec2(width, foot.height()));
            self.files.foot.set(crate::properties::draw_lines(&block, t, at, &lines));
        }
        if offline > 0 {
            let hint = match self.files.chosen {
                Some(_) => "Drop the file for the chosen line here, or a folder to look in",
                None => "Drop a file or a folder here to relink · click a missing line to choose the file for it",
            };
            let hint = crate::scroll::fitted(painter, hint, small, t.faint, list.width() - 24.0);
            let y = layout.rows_area.bottom() + HINT_H * 0.5;
            hint_clip.galley(pos2(list.left() + 12.0, y - hint.size().y * 0.5), hint, t.faint);
        }
    }
}

/// A path with the home folder as `~`, as it is said in the list.
fn home_short(file: &Path) -> String {
    let shown = file.to_string_lossy().into_owned();
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && shown.starts_with(&format!("{home}/")) => format!("~{}", &shown[home.len()..]),
        _ => shown,
    }
}

/// Diagonal stripes in `ink` over `r`: what offline is drawn as, never as quiet audio.
pub(crate) fn hatch(painter: &Painter, r: Rect, ink: Color32) {
    stripes(painter, r, ink, 1.5, 6.0);
}

/// Stripes rising to the right over `r`, `width` thick and `step` apart along the row,
/// counted from `r`'s left so that they stay on an item as the view scrolls.
pub(crate) fn stripes(painter: &Painter, r: Rect, ink: Color32, width: f32, step: f32) {
    let seen = r.intersect(painter.clip_rect());
    if !seen.is_positive() {
        return;
    }
    let painter = painter.with_clip_rect(seen);
    let first = r.left() - r.height();
    // Only those in sight: a long item scrolled far has thousands before them.
    let mut x = first + ((seen.left() - r.height() - width - first) / step).floor().max(0.0) * step;
    while x < seen.right() + width {
        painter.line_segment([pos2(x, r.bottom()), pos2(x + r.height(), r.top())], Stroke::new(width, ink));
        x += step;
    }
}
