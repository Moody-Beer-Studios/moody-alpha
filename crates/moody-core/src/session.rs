//! An open project: the document, the view state that actions read (cursor, selection),
//! the undo history and the action registry. The only way to change the document is
//! through `run` or `edit`.

use crate::Error;
use crate::actions::{self, ActionDef, Run};
use crate::args::Args;
use moody_analysis::{Analysis, Pitch, Sung};
use moody_model::{FxId, Item, ItemId, Lane, LaneId, Op, Project, SetId, SourceId, Track, TrackId};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

mod alone;
mod batch;
mod comments;
mod going;
mod limit;
mod settings;

pub use limit::HISTORY_BYTES;

pub use comments::{Author, secs_at, ticks_at};
pub(crate) use comments::{TimeMove, TimeMoves};

/// State that belongs to the window, not the document. It is not saved with the project
/// and, apart from the selection, undo leaves it alone.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// The edit cursor, seconds.
    pub cursor: f64,
    /// The time range, seconds, start before end: what loop and punch recording work on.
    /// Not undoable, like the cursor; the window keeps it with the view.
    pub range: Option<(f64, f64)>,
    /// A range that was turned off, kept so that it can be turned on again.
    pub range_off: Option<(f64, f64)>,
    /// Folders whose children are hidden in the track list. Not undoable; the window keeps
    /// it with the view.
    pub folded: BTreeSet<TrackId>,
    pub selection: Selection,
    /// The tracks whose lanes are shown under them (C-1).
    pub takes_shown: BTreeSet<TrackId>,
    /// The lane that plays alone on its track in place of what plays, until switched off (C-6).
    pub audition: Option<LaneId>,
    /// The longest overlap that is a crossfade's and not a piece, seconds: the setting
    /// `crossfade_max`, which the window keeps here for what lands (a recording, a choice).
    pub crossfade_max: f64,
    /// The tracks whose automation rows are shown under them (X-7): each its own, by the
    /// icon of its header; `A` shows or hides them all.
    pub auto_shown: BTreeSet<TrackId>,
    /// Automation rows hidden one by one, while the rows of their track show.
    pub auto_hidden: BTreeSet<moody_model::AutoId>,
    /// What the last action wants said besides what it did: a bar a range operation gave a
    /// signature of its own, say. The frontend takes it.
    pub note: Option<String>,
    /// Tracks hidden from the track list and the mixer (T-10): a hidden folder hides what
    /// is in it. They keep playing. Not undoable, as folding is not (`visibility.rs`).
    pub hidden: BTreeSet<TrackId>,
    /// The master's and the monitor's rows under the tracks, hidden each on its own. They are
    /// not tracks: no set and no "show only" touches them, "show all" brings them back.
    pub master_hidden: bool,
    pub monitor_hidden: bool,
    /// The visibility set last recalled (T-8), which `set_status` compares with `hidden`.
    pub set: Option<SetId>,
    /// The arrangement chosen to play (O-4); none is the timeline as it lies. Not undoable,
    /// as the playhead is not.
    pub arrangement: Option<moody_model::ArrangementId>,
    /// What the Arrangement window shows when it is not what plays: `Some(None)` the
    /// timeline, `Some(Some(id))` that arrangement; `None` follows what plays. The entry
    /// actions work on what it shows. Not undoable.
    pub arrangement_shown: Option<Option<moody_model::ArrangementId>>,
    /// Whether items show their transients (D-8).
    pub transients_shown: bool,
    /// Edit groups let their tracks be edited one at a time (D-7). Not saved, so a project
    /// always opens with its groups at work.
    pub groups_suspended: bool,
    /// The conversation open at its pin (O-1), which the comment actions work on when none
    /// is named. Not saved.
    pub conversation: Option<moody_model::ConversationId>,
}

impl View {
    /// The tracks of `project` that are shown, in display order with their depth: a
    /// folded folder hides everything inside it, and a hidden track is left out with
    /// everything inside it.
    pub fn visible_tracks<'a>(&self, project: &'a Project) -> Vec<(&'a Track, usize)> {
        fn walk<'a>(tracks: &'a [Track], depth: usize, view: &View, out: &mut Vec<(&'a Track, usize)>) {
            for t in tracks.iter().filter(|t| !view.hidden.contains(&t.id)) {
                out.push((t, depth));
                if !view.folded.contains(&t.id) {
                    walk(&t.children, depth + 1, view, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(&project.tracks, 0, self, &mut out);
        out
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub items: BTreeSet<ItemId>,
    pub tracks: BTreeSet<TrackId>,
    /// Notes by their item and their place among its notes (`midi.rs`): what the note
    /// actions work on when they are not named.
    pub notes: BTreeSet<(ItemId, usize)>,
    /// Controller events by their item and their place among its events (`Clip::controls`,
    /// `item_controls.rs`): what the Editor's controller lane edits. Selecting either these
    /// or notes lets go of the other, so that a key works on what was selected last.
    pub controls: BTreeSet<(ItemId, usize)>,
}

/// A plug-in that a frontend's scan found and `fx.add` can put in a chain. The core does
/// not scan: what is installed is the frontend's to say.
#[derive(Clone, Debug, PartialEq)]
pub struct InstalledPlugin {
    pub format: moody_model::PluginFormat,
    pub id: String,
    pub name: String,
    pub vendor: String,
    /// It plays notes: `track.add_instrument` offers it, and `fx.add` gives the track a
    /// MIDI input with it.
    pub instrument: bool,
    /// It says it plays drums: its track's MIDI is edited in the drum grid from the start.
    pub drums: bool,
}

/// A parameter of a running plug-in as the frontend reads it, so that `automation.add`
/// can name a lane of it and give the lane its range. The core runs no plug-ins.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginParam {
    pub id: u32,
    pub name: String,
    pub min: f64,
    pub max: f64,
    pub stepped: bool,
}

/// One entry of the undo or redo stack.
struct Step {
    title: String,
    /// The edits that take the document to the other side of this step, in order.
    ops: Vec<Op>,
    /// The selection on the other side.
    selection: Selection,
    /// Where conversations go on the other side: what the step moved them from.
    comments: Vec<(moody_model::ConversationId, moody_model::Target)>,
    /// A change to something outside the document that the window keeps under this number
    /// (a drum map's file): crossing the step hands it out (`take_outside`).
    outside: Option<u64>,
    /// The plug-ins' settings on the other side, by reference into `Session::states`: a
    /// change made in a plug-in's window (`record_settings`). Crossing the step writes them
    /// into the slots and hands them out for the running plug-ins (`take_loads`).
    states: Vec<(moody_model::FxId, Option<crate::states::StateRef>)>,
    /// When the step was made, in seconds since 1970.
    made: u64,
    /// Which step it is, whichever side it is on: where the project was saved is told by it.
    id: u64,
    /// The steps this one took back alone (`undo_alone`), by their ids.
    alone_of: Vec<u64>,
}

/// A number no other step of this run has; 0 stands for the start of the history.
fn step_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// A step as the History window lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryLine {
    pub title: String,
    /// When it was made, in seconds since 1970.
    pub made: u64,
    /// The tracks it touched, whole or through their items, as far as they still exist.
    pub tracks: Vec<TrackId>,
    /// How many items it touched.
    pub items: usize,
    /// It changed the project's settings: tempo, sections, the master.
    pub project: bool,
    /// The plug-ins whose settings it changed.
    pub settings: Vec<FxId>,
    /// When it was taken back alone by a step that is still done.
    pub gone: Option<u64>,
    /// It is outside the document (a drum map's file): it cannot be taken back alone.
    pub outside: bool,
}

/// Now, in seconds since 1970, for a step's time.
fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// One finished change to the document, as the edits that made it: replaying `ops` in
/// order on the document as it was before gives the document as it is after. This is
/// what the crash journal records (actions depend on view state; edits do not).
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub title: String,
    pub ops: Vec<Op>,
}

pub struct Session {
    project: Project,
    view: View,
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// The steps outside the document undone (false) or redone (true) and not yet handed
    /// out, by their numbers; and the number the next one gets.
    crossed: Vec<(u64, bool)>,
    next_outside: u64,
    revision: u64,
    /// The revision that was last written to disk.
    saved: u64,
    /// The step after which the document is as it was last written (0: the start of the
    /// history); none once that step is forgotten.
    saved_step: Option<u64>,
    /// When it was saved, in seconds since 1970: 0 when this session does not know.
    saved_secs: u64,
    /// When the session began, and whether the history was kept from an earlier one.
    opened: u64,
    kept: bool,
    /// How many bytes the history may take in memory, what each step takes by its id,
    /// and how many of the oldest steps were let go to stay under it.
    history_limit: usize,
    step_bytes: HashMap<u64, usize>,
    let_go: usize,
    fit_held: bool,
    actions: Vec<ActionDef>,
    preview: Option<Preview>,
    /// Finished changes that `take_changes` has not handed out yet.
    changes: Vec<Change>,
    /// The plug-ins' states the history refers to.
    states: crate::states::States,
    /// Settings that crossing a step gave plug-in slots, for the running plug-ins to load.
    loads: Vec<(moody_model::FxId, Option<String>)>,
    /// While a drag is previewed, where `transact` leaves its change instead of `changes`.
    holding: bool,
    held: Option<Change>,
    /// The tracks whose lanes the previewed step would show: shown when the drag is kept,
    /// not while it lasts, so that no row grows under the pointer.
    held_shown: BTreeSet<TrackId>,
    /// The plug-ins the frontend found, which `fx.add` offers.
    installed: Vec<InstalledPlugin>,
    /// The parameters of running plug-ins, by slot, as the frontend last read them.
    plugin_params: HashMap<FxId, Vec<PluginParam>>,
    /// The device maps the frontend read (I-4), which name controller lanes.
    device_maps: Vec<moody_model::DeviceMap>,
    /// The key bound to each action, as the frontend shows it, for messages that name one.
    keys: HashMap<String, String>,
    /// The track presets there are, which the frontend reads and says.
    track_presets: Vec<moody_model::TrackPreset>,
    /// Changed outside the document's edits since the last save: a plug-in's settings.
    touched: bool,
    /// The stretch of time `range.copy` or `range.cut` took, for `range.paste`. Not saved,
    /// not undone.
    clipboard: Option<crate::ripple::RangeClip>,
    /// The notes `note.copy` or `note.cut` took, for `note.paste`, counted from the first
    /// one's start. There is one clipboard: a copy of time empties this, and the reverse.
    note_clip: Option<Vec<moody_model::Note>>,
    /// The controller events `control.copy` or `control.cut` took, for `control.paste`,
    /// counted from the first one's tick; copying notes or time empties it, and the reverse.
    control_clip: Option<Vec<moody_model::Control>>,
    /// Takes waiting for their files' analysis to be fitted to their attacks (R-10).
    pub(crate) waiting: Vec<crate::attacks::Waiting>,
    /// Whether a source was analysed since the parts that follow were last made (16b).
    pub(crate) follow_stale: bool,
    /// Takes waiting for their files' analysis, and that of what they replaced, to have
    /// their levels matched (R-11).
    pub(crate) matching: Vec<crate::retakes::Matching>,
    /// The takes of a first recording played free, waiting for their files' analysis for
    /// the grid to be fitted to one (R-12).
    pub(crate) free: Option<crate::free::Waiting>,
    /// What the frontend has worked out about the sources so far (D-8, D-11).
    analysis: HashMap<SourceId, Arc<Analysis>>,
    /// The pitch the frontend found of each source so far (16a), and the notes found in it
    /// once its analysis is there too, as the Pitch view finds them.
    pitch: HashMap<SourceId, Arc<Pitch>>,
    sung: HashMap<SourceId, Arc<Sung>>,
    /// The project's conversations (O-1), and who writes in this session.
    comments: moody_model::Comments,
    author: Author,
    /// Lines written that `take_comment_lines` has not handed out yet.
    comment_lines: Vec<moody_model::Event>,
    /// Where the drag in progress would move conversations, written once it is kept.
    held_comments: Vec<(moody_model::ConversationId, moody_model::Target)>,
}

/// A drag in progress: the action it will end up as has been run with the values so far,
/// and is taken back and run again every time the pointer moves.
struct Preview {
    /// Whether the top of the undo stack is the step made by the preview.
    has_step: bool,
    /// The redo stack from before the drag, put back if the drag changes nothing.
    redo: Vec<Step>,
    /// What the step did, which only counts once the drag is committed.
    change: Option<Change>,
    /// The tracks that got a second lane, whose lanes show once the drag is committed.
    shown: BTreeSet<TrackId>,
}

/// A change in progress. Edits applied through it are recorded so that the whole
/// transaction becomes one undo step, or is rolled back if it fails.
pub struct Txn<'a> {
    project: &'a mut Project,
    pub view: &'a mut View,
    /// The plug-ins that can be added.
    pub installed: &'a [InstalledPlugin],
    /// What the running plug-ins say of their parameters.
    pub plugin_params: &'a HashMap<FxId, Vec<PluginParam>>,
    /// The device maps there are (I-4).
    pub device_maps: &'a [moody_model::DeviceMap],
    /// The keys bound to actions, as the frontend shows them (`Session::set_keys`).
    pub keys: &'a HashMap<String, String>,
    /// The track presets there are.
    pub track_presets: &'a [moody_model::TrackPreset],
    /// The stretch of time copied, which the range operations read and write.
    pub clipboard: &'a mut Option<crate::ripple::RangeClip>,
    /// The notes copied, which the note actions read and write.
    pub note_clip: &'a mut Option<Vec<moody_model::Note>>,
    /// The controller events copied, which the control actions read and write.
    pub control_clip: &'a mut Option<Vec<moody_model::Control>>,
    /// The sources analysed so far.
    pub analysis: &'a HashMap<SourceId, Arc<Analysis>>,
    /// The sources whose notes are found so far, which the pitch actions read.
    pub sung: &'a HashMap<SourceId, Arc<Sung>>,
    inverses: Vec<Op>,
    /// The edits that were applied, in order.
    forwards: Vec<Op>,
    /// While an action locked to edit groups runs: the counterparts of the selection,
    /// which the selection's accessors hand out with it (`groups.rs`).
    pub(crate) reach: Option<crate::groups::Reach>,
    /// How the edit moved time, for the comments on bars.
    pub(crate) time: TimeMoves,
    /// While a section is moved: its splices are said as one carry, not each on its own.
    pub(crate) carrying: bool,
}

impl Txn<'_> {
    pub fn project(&self) -> &Project {
        self.project
    }

    pub fn apply(&mut self, op: Op) -> Result<(), Error> {
        let forward = op.clone();
        self.inverses.push(op.apply(self.project)?);
        self.forwards.push(forward);
        Ok(())
    }

    /// Counts every MIDI item this transaction changed from its own start again, in the
    /// same step (`midi::rebase`): nothing is heard differently.
    fn fit_midi(&mut self) -> Result<(), Error> {
        for op in crate::midi::rebase(self.project, &self.forwards) {
            self.apply(op)?;
        }
        Ok(())
    }

    /// Keeps the lanes to their rules after every action, in the same undo step, so that
    /// no action has to remember: a lane that lost its last item goes (a track keeps one),
    /// and a track that got its second lane shows its lanes (DESIGN §7). `before` is the tracks with more than one lane as they were when the
    /// transaction began.
    fn fit_lanes(&mut self, before: &[Track]) -> Result<(), Error> {
        let mut ids: Vec<TrackId> = before.iter().map(|t| t.id).collect();
        let now: Vec<TrackId> = self.project.all_tracks().into_iter().filter(|t| t.has_takes()).map(|t| t.id).collect();
        ids.extend(now.into_iter().filter(|id| before.iter().all(|t| t.id != *id)));
        for id in ids {
            let was = before.iter().find(|t| t.id == id);
            let Some(now) = self.project.track(id) else { continue };
            if was.is_some_and(|was| now.lanes == was.lanes) {
                continue;
            }
            // Nothing is left on it to choose.
            let had = |lane: LaneId| was.and_then(|w| w.lane(lane)).is_some_and(|l| !l.items.is_empty());
            let mut emptied: Vec<LaneId> = now.lanes.iter().filter(|l| l.items.is_empty() && had(l.id)).map(|l| l.id).collect();
            if emptied.len() == now.lanes.len() {
                emptied.remove(0);
            }
            for lane in emptied {
                self.apply(Op::RemoveLane(lane))?;
                if self.view.audition == Some(lane) {
                    self.view.audition = None;
                }
            }
            let now = self.project.track(id).expect("the track was just found");
            // A track with one lane has none to show, so it folds by itself.
            if was.is_none() && now.has_takes() {
                self.view.takes_shown.insert(id);
            }
        }
        Ok(())
    }

    /// Makes `lanes` the lanes of `track`, as the primitive edits that take them from what
    /// they are to that: items removed, changed, added and moved between lanes; lanes
    /// added, removed, reordered and renamed. Nothing when they are the same already.
    pub(crate) fn set_lanes(&mut self, track: TrackId, lanes: Vec<Lane>) -> Result<(), Error> {
        let old = self.project.track(track).ok_or_else(|| Error::Refused(format!("there is no track {track}")))?.lanes.clone();
        if old == lanes {
            return Ok(());
        }
        if lanes.is_empty() {
            return Err(Error::Refused("a track needs at least one lane".into()));
        }
        let now_on = |item: ItemId| lanes.iter().find(|l| l.items.iter().any(|i| i.id == item)).map(|l| l.id);
        // What left its lane, for good or for another one.
        for lane in &old {
            for item in lane.items.iter().filter(|i| now_on(i.id) != Some(lane.id)) {
                self.apply(Op::RemoveItem(item.id))?;
            }
        }
        // New lanes first, so that the track always has one.
        for (index, lane) in lanes.iter().enumerate().filter(|(_, l)| old.iter().all(|o| o.id != l.id)) {
            let count = self.project.track(track).expect("the track was just found").lanes.len();
            let empty = Lane { items: Vec::new(), ..lane.clone() };
            self.apply(Op::InsertLane { track, index: index.min(count), lane: empty })?;
        }
        for lane in old.iter().filter(|o| lanes.iter().all(|l| l.id != o.id)) {
            self.apply(Op::RemoveLane(lane.id))?;
        }
        for (index, lane) in lanes.iter().enumerate() {
            let at = &self.project.track(track).expect("the track was just found").lanes[index];
            if at.id != lane.id {
                self.apply(Op::MoveLane { id: lane.id, index })?;
            }
        }
        for lane in &lanes {
            let was = old.iter().find(|o| o.id == lane.id);
            if was.is_some_and(|was| was.name != lane.name) {
                self.apply(Op::SetLane { id: lane.id, name: lane.name.clone() })?;
            }
            for item in &lane.items {
                match was.and_then(|was| was.items.iter().find(|i| i.id == item.id)) {
                    Some(same) if same == item => {}
                    Some(_) => self.apply(Op::SetItem(item.clone()))?,
                    None => self.apply(Op::InsertItem { lane: lane.id, item: item.clone() })?,
                }
            }
        }
        Ok(())
    }

    /// The selected items with their track and lane, in track order, then by start. While
    /// an action locked to edit groups runs, their counterparts too.
    pub fn selected_items(&self) -> Vec<Placed> {
        self.items().into_iter().filter(|p| self.chosen(p.item.id)).collect()
    }

    fn chosen(&self, id: ItemId) -> bool {
        self.view.selection.items.contains(&id) || self.reach.as_ref().is_some_and(|r| r.items.contains(&id))
    }

    /// The selected item a counterpart stands beside, while an action locked to edit
    /// groups runs: what a cut at its transients goes by.
    pub(crate) fn leader(&self, id: ItemId) -> ItemId {
        self.reach.as_ref().and_then(|r| r.leader.get(&id)).copied().unwrap_or(id)
    }

    /// Every item, in track order, then by start.
    pub fn items(&self) -> Vec<Placed> {
        let tracks = self.project().tracks_flat();
        let lanes = tracks.iter().flat_map(|(t, _)| t.lanes.iter().map(move |l| (t.id, l)));
        lanes.flat_map(|(track, l)| l.items.iter().map(move |i| Placed { track, lane: l.id, item: i.clone() })).collect()
    }
}

/// A copy of an item with where it was found.
#[derive(Clone, Debug)]
pub struct Placed {
    pub track: TrackId,
    pub lane: LaneId,
    pub item: Item,
}

impl Session {
    pub fn new(project: Project) -> Self {
        Self {
            project,
            view: View {
                cursor: 0.0,
                range: None,
                range_off: None,
                folded: BTreeSet::new(),
                selection: Selection::default(),
                takes_shown: BTreeSet::new(),
                audition: None,
                crossfade_max: crate::crossfade::CROSSFADE_MAX,
                auto_shown: BTreeSet::new(),
                auto_hidden: BTreeSet::new(),
                note: None,
                hidden: BTreeSet::new(),
                master_hidden: false,
                monitor_hidden: false,
                set: None,
                arrangement: None,
                arrangement_shown: None,
                transients_shown: false,
                groups_suspended: false,
                conversation: None,
            },
            undo: Vec::new(),
            redo: Vec::new(),
            crossed: Vec::new(),
            next_outside: 0,
            revision: 0,
            saved: 0,
            saved_step: Some(0),
            saved_secs: 0,
            opened: now_secs(),
            kept: false,
            history_limit: HISTORY_BYTES,
            step_bytes: HashMap::new(),
            let_go: 0,
            fit_held: false,
            actions: actions::standard(),
            preview: None,
            changes: Vec::new(),
            states: Default::default(),
            loads: Vec::new(),
            holding: false,
            held: None,
            held_shown: BTreeSet::new(),
            installed: Vec::new(),
            plugin_params: HashMap::new(),
            device_maps: Vec::new(),
            keys: HashMap::new(),
            track_presets: Vec::new(),
            touched: false,
            clipboard: None,
            note_clip: None,
            control_clip: None,
            waiting: Vec::new(),
            follow_stale: false,
            matching: Vec::new(),
            free: None,
            analysis: HashMap::new(),
            pitch: HashMap::new(),
            sung: HashMap::new(),
            comments: moody_model::Comments::default(),
            author: Author { id: moody_model::AuthorId::new(), name: String::new() },
            comment_lines: Vec::new(),
            held_comments: Vec::new(),
        }
    }

    pub fn project(&self) -> &Project {
        &self.project
    }

    /// A session of its own on a copy of the song, with what the frontend told this one
    /// (the analyses, the plug-ins, the keys) and no undo: what an action would do is run
    /// there and looked at, and this one is left as it is (a proposal's ghost).
    pub fn fork(&self) -> Session {
        let mut fork = Session::new(self.project.clone());
        fork.view = self.view.clone();
        fork.revision = self.revision;
        fork.saved = self.saved;
        fork.actions = self.actions.clone();
        fork.installed = self.installed.clone();
        fork.plugin_params = self.plugin_params.clone();
        fork.device_maps = self.device_maps.clone();
        fork.keys = self.keys.clone();
        fork.track_presets = self.track_presets.clone();
        fork.analysis = self.analysis.clone();
        fork.pitch = self.pitch.clone();
        fork.sung = self.sung.clone();
        fork.comments = self.comments.clone();
        fork.author = self.author.clone();
        fork
    }

    /// Takes in what the frontend worked out about a source, in the background: its
    /// transients and levels. Not an edit: nothing is compiled again for it.
    pub fn set_analysis(&mut self, source: SourceId, analysis: Arc<Analysis>) {
        self.analysis.insert(source, analysis);
        self.find_notes(source);
        self.follow_stale = true;
        self.settle_takes();
    }

    /// Takes in the pitch the frontend found of a source (16a). Not an edit, as the analysis.
    pub fn set_pitch(&mut self, source: SourceId, pitch: Arc<Pitch>) {
        self.pitch.insert(source, pitch);
        self.find_notes(source);
    }

    pub fn pitch(&self, source: SourceId) -> Option<&Arc<Pitch>> {
        self.pitch.get(&source)
    }

    /// A source's pitch with the notes found in it: once its pitch and its analysis are in.
    pub fn sung(&self, source: SourceId) -> Option<&Arc<Sung>> {
        self.sung.get(&source)
    }

    fn find_notes(&mut self, source: SourceId) {
        if let (Some(pitch), Some(analysis)) = (self.pitch.get(&source), self.analysis.get(&source)) {
            self.sung.insert(source, Arc::new(Sung::new(pitch.clone(), Some(analysis))));
        }
    }

    /// What is known about a source so far.
    pub fn analysis(&self, source: SourceId) -> Option<&Arc<Analysis>> {
        self.analysis.get(&source)
    }

    pub fn analyses(&self) -> &HashMap<SourceId, Arc<Analysis>> {
        &self.analysis
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    /// Direct access to the view state, for things that are not worth an action (a
    /// rubber-band selection in progress, say).
    pub fn view_mut(&mut self) -> &mut View {
        &mut self.view
    }

    /// Whether the document has changed since `mark_saved` (or since it was opened).
    pub fn dirty(&self) -> bool {
        self.revision != self.saved || self.touched
    }

    /// Records that the document as it is now is on disk.
    pub fn mark_saved(&mut self) {
        self.saved = self.revision;
        self.saved_step = Some(self.undo.last().map_or(0, |s| s.id));
        self.saved_secs = now_secs();
        self.touched = false;
    }

    /// Says that the project has changed where the document does not show it yet: a
    /// plug-in's settings, which go into the document (`store_fx_state`) when it is saved.
    /// Nothing is compiled again for it.
    pub fn touch(&mut self) {
        self.touched = true;
    }

    /// Arms or disarms tracks as the selection moves over them. Not an undo step, and it
    /// leaves the project as saved as it was: nothing was edited. Returns whether any changed.
    pub fn set_armed(&mut self, tracks: &[(TrackId, bool)]) -> bool {
        let mut ops = Vec::new();
        for &(id, armed) in tracks {
            // A track with no input is never armed.
            let Some(track) = self.project.track(id).filter(|t| t.props.armed != armed && !(armed && t.props.no_input)) else {
                continue;
            };
            let op = Op::SetTrack { id, props: moody_model::TrackProps { armed, ..track.props.clone() } };
            if op.clone().apply(&mut self.project).is_ok() {
                ops.push(op);
            }
        }
        if ops.is_empty() {
            return false;
        }
        let clean = !self.dirty();
        self.changes.push(Change { title: "Arm with the selection".into(), ops });
        self.revision += 1;
        if clean {
            self.saved = self.revision;
        }
        true
    }

    /// The tracks that are armed or disarmed with `tracks`: see `groups::armed_with`.
    pub fn armed_with(&self, tracks: Vec<TrackId>) -> Vec<TrackId> {
        crate::groups::armed_in(&self.project, &self.view, tracks)
    }

    /// Writes a plug-in's state into its slot, wherever the slot is. Not an undo step:
    /// undo never changes a plug-in's settings, and the state written here is what the
    /// running plug-in holds anyway. The crash journal gets it as a change of its own.
    /// Returns false when there is no such plug-in slot or it holds that state already.
    pub fn store_fx_state(&mut self, id: moody_model::FxId, state: Option<String>) -> bool {
        self.write_state("Plug-in settings", id, state)
    }

    /// Writes `state` into the slot `id` as an edit the crash journal gets, titled `title`.
    /// False when there is no such plug-in slot or it holds that state already.
    fn write_state(&mut self, title: &str, id: moody_model::FxId, state: Option<String>) -> bool {
        // A plug-in in a chain, or a node of a pedal board in one.
        let set = |fx: &mut Vec<moody_model::FxSlot>| {
            let mut changed = None;
            for slot in fx.iter_mut() {
                slot.plugins_mut(|of, stored| {
                    if of == id && *stored != state {
                        *stored = state.clone();
                        changed = Some(());
                    }
                });
            }
            changed
        };
        let mut op = None;
        for (track, _) in self.project.tracks_flat() {
            let mut props = track.props.clone();
            if set(&mut props.fx).is_some() {
                op = Some(Op::SetTrack { id: track.id, props });
            }
        }
        let mut props = self.project.props.clone();
        if set(&mut props.master.fx).is_some() {
            op = Some(Op::SetProject { props });
        }
        let Some(op) = op else { return false };
        if op.clone().apply(&mut self.project).is_err() {
            return false;
        }
        self.changes.push(Change { title: title.into(), ops: vec![op] });
        self.revision += 1;
        true
    }

    /// Tells `fx.add` which plug-ins there are to add.
    pub fn set_installed(&mut self, plugins: Vec<InstalledPlugin>) {
        self.installed = plugins;
    }

    pub fn installed(&self) -> &[InstalledPlugin] {
        &self.installed
    }

    /// The stretch of time last copied or cut, which `range.paste` puts in.
    pub fn clipboard(&self) -> Option<&crate::ripple::RangeClip> {
        self.clipboard.as_ref()
    }

    /// The notes last copied or cut, which `note.paste` puts in; none when time was copied
    /// since.
    pub fn note_clip(&self) -> Option<&[moody_model::Note]> {
        self.note_clip.as_deref()
    }

    /// The controller events last copied or cut, which `control.paste` puts in; none when
    /// notes or time were copied since.
    pub fn control_clip(&self) -> Option<&[moody_model::Control]> {
        self.control_clip.as_deref()
    }

    /// Tells `automation.add` what the plug-in in slot `fx` says of its parameters.
    pub fn set_plugin_params(&mut self, fx: FxId, params: Vec<PluginParam>) {
        self.plugin_params.insert(fx, params);
    }

    /// Tells the actions which device maps there are (I-4): they name controller lanes
    /// and give a track its device's channel.
    pub fn set_device_maps(&mut self, maps: Vec<moody_model::DeviceMap>) {
        self.device_maps = maps;
    }

    pub fn device_maps(&self) -> &[moody_model::DeviceMap] {
        &self.device_maps
    }

    /// Tells the messages that name a key which key each action has, as the user sees it
    /// (`⇧⌘G`, `Ctrl+Shift+G`): by action id, an action with no key left out.
    pub fn set_keys(&mut self, keys: HashMap<String, String>) {
        self.keys = keys;
    }

    /// The key bound to `action`, as the frontend shows it.
    pub fn key(&self, action: &str) -> Option<&str> {
        self.keys.get(action).map(String::as_str)
    }

    pub fn set_track_presets(&mut self, presets: Vec<moody_model::TrackPreset>) {
        self.track_presets = presets;
    }

    pub fn track_presets(&self) -> &[moody_model::TrackPreset] {
        &self.track_presets
    }

    /// Goes up by one every time the document changes, undo and redo included.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Hands out the changes made to the document since the last call, oldest first. A
    /// drag in progress, a cancelled one and a failed transaction contribute nothing.
    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    pub fn actions(&self) -> &[ActionDef] {
        &self.actions
    }

    pub fn action(&self, id: &str) -> Option<&ActionDef> {
        self.actions.iter().find(|a| a.id == id)
    }

    /// Whether the action exists and would do something right now.
    pub fn enabled(&self, id: &str) -> bool {
        self.action(id).is_some_and(|a| (a.enabled)(self))
    }

    /// Runs an action by id. `args` is a JSON object or null.
    pub fn run(&mut self, id: &str, args: serde_json::Value) -> Result<(), Error> {
        self.commit_preview();
        self.run_now(id, args)
    }

    fn run_now(&mut self, id: &str, args: serde_json::Value) -> Result<(), Error> {
        let def = *self.action(id).ok_or_else(|| Error::UnknownAction(id.into()))?;
        let raw = args;
        let args = Args::parse(def.params, &raw).map_err(|why| Error::Args { action: def.id, why })?;
        if !(def.enabled)(self) {
            return Err(Error::Disabled(def.id));
        }
        match def.run {
            Run::Edit(f) => self.transact(def.title, |txn| crate::groups::run(txn, &def, f, &raw, &args)),
            Run::Direct(f) => f(self, &args),
        }
    }

    /// Runs an action as the current state of a drag. Each call first takes back what the
    /// previous call did, so `args` always describe the whole gesture, measured from where
    /// it began. The document really changes, so the drag can be seen and heard, and when
    /// `commit_preview` ends the gesture it is one undo step.
    pub fn preview(&mut self, id: &str, args: serde_json::Value) -> Result<(), Error> {
        if !matches!(self.action(id).map(|a| a.run), Some(Run::Edit(_))) {
            return Err(Error::Refused(format!("\"{id}\" cannot be previewed")));
        }
        self.revert_preview_step();
        let redo = match self.preview.take() {
            Some(preview) => preview.redo,
            None => std::mem::take(&mut self.redo),
        };
        let depth = self.undo.len();
        self.holding = true;
        let result = self.run_now(id, args);
        self.holding = false;
        let (change, shown) = (self.held.take(), std::mem::take(&mut self.held_shown));
        self.preview = Some(Preview { has_step: self.undo.len() > depth, redo, change, shown });
        result
    }

    /// Ends a drag and keeps what it did. Harmless when no drag is in progress.
    pub fn commit_preview(&mut self) {
        if let Some(preview) = self.preview.take() {
            if preview.has_step {
                self.changes.extend(preview.change);
                let held = std::mem::take(&mut self.held_comments);
                let back = self.move_comments(held);
                if let Some(step) = self.undo.last_mut() {
                    step.comments = back;
                }
                let project = &self.project;
                let with_lanes = preview.shown.into_iter().filter(|id| project.track(*id).is_some_and(Track::has_takes));
                self.view.takes_shown.extend(with_lanes);
                self.fit_history();
            } else {
                self.redo = preview.redo;
            }
        }
    }

    /// Ends a drag and puts everything back as it was before it began.
    pub fn cancel_preview(&mut self) {
        self.revert_preview_step();
        if let Some(preview) = self.preview.take() {
            self.redo = preview.redo;
        }
    }

    pub fn previewing(&self) -> bool {
        self.preview.is_some()
    }

    fn revert_preview_step(&mut self) {
        if self.preview.as_ref().is_some_and(|p| p.has_step) {
            let step = self.undo.pop().expect("the preview's step is on the undo stack");
            self.cross(step);
            let preview = self.preview.as_mut().expect("checked above");
            preview.has_step = false;
            preview.change = None;
        }
    }

    /// Runs `f` as one transaction. If it changes the document that becomes one undo step
    /// called `title`; if it fails, the document and the view are left as they were.
    pub fn edit<T>(&mut self, title: &str, f: impl FnOnce(&mut Txn) -> Result<T, Error>) -> Result<T, Error> {
        self.commit_preview();
        self.transact(title, f)
    }

    fn transact<T>(&mut self, title: &str, f: impl FnOnce(&mut Txn) -> Result<T, Error>) -> Result<T, Error> {
        let before = self.view.clone();
        let takes: Vec<Track> = self.project.all_tracks().into_iter().filter(|t| t.has_takes()).cloned().collect();
        let frozen = crate::frozen::Frozen::of(&self.project);
        let parts = crate::follow::parts(&self.project);
        let mut txn = Txn {
            project: &mut self.project,
            view: &mut self.view,
            installed: &self.installed,
            plugin_params: &self.plugin_params,
            device_maps: &self.device_maps,
            keys: &self.keys,
            track_presets: &self.track_presets,
            clipboard: &mut self.clipboard,
            note_clip: &mut self.note_clip,
            control_clip: &mut self.control_clip,
            analysis: &self.analysis,
            sung: &self.sung,
            inverses: Vec::new(),
            forwards: Vec::new(),
            reach: None,
            time: TimeMoves::default(),
            carrying: false,
        };
        let result = f(&mut txn).and_then(|value| txn.fit_lanes(&takes).map(|()| value));
        let result = result.and_then(|value| crate::follow::fit(&mut txn, &parts).map(|()| value));
        let result = result.and_then(|value| txn.fit_midi().map(|()| value));
        let result = result.and_then(|value| crate::groups::let_go(&mut txn).map(|()| value));
        let result = result.and_then(|value| crate::arrangements::forget_gone(&mut txn).map(|()| value));
        let result = result.and_then(|value| frozen.as_ref().map_or(Ok(()), |f| f.check(&txn.forwards)).map(|()| value));
        let (mut inverses, forwards, time) = (txn.inverses, txn.forwards, txn.time);
        inverses.reverse();
        match result {
            Ok(value) => {
                if !inverses.is_empty() {
                    let moves = comments::follow(&self.project, &self.comments, &forwards, &inverses, &time);
                    let change = Change { title: title.into(), ops: forwards };
                    // A drag's are written once it is kept, so that its every move writes none.
                    let back = match self.holding {
                        true => {
                            self.held_comments = moves;
                            Vec::new()
                        }
                        false => self.move_comments(moves),
                    };
                    if self.holding {
                        self.held = Some(change);
                        // The lanes a preview would show wait for the drag to be kept.
                        let shown = std::mem::replace(&mut self.view.takes_shown, before.takes_shown.clone());
                        self.held_shown = shown.difference(&before.takes_shown).copied().collect();
                    } else {
                        self.changes.push(change);
                    }
                    let mut inverses = inverses;
                    leave_out_states(&self.project, &mut inverses);
                    self.undo.push(Step {
                        title: title.into(),
                        ops: inverses,
                        selection: before.selection,
                        comments: back,
                        outside: None,
                        states: Vec::new(),
                        made: now_secs(),
                        id: step_id(),
                        alone_of: Vec::new(),
                    });
                    self.redo.clear();
                    self.revision += 1;
                    self.fit_history();
                }
                self.prune_selection();
                Ok(value)
            }
            Err(e) => {
                for op in inverses {
                    op.apply(&mut self.project).expect("an inverse always applies to the state it was recorded on");
                }
                self.view = before;
                Err(e)
            }
        }
    }

    /// Records a change the window made outside the document (a drum map's file) as a
    /// step of the history, titled `title`: undoing and redoing it hand its number out
    /// (`take_outside`) for the window to do. The document is not changed, so it is not
    /// marked as changed.
    pub fn record_outside(&mut self, title: &str) -> u64 {
        self.commit_preview();
        let n = self.next_outside;
        self.next_outside += 1;
        let step = Step {
            title: title.into(),
            ops: Vec::new(),
            selection: self.view.selection.clone(),
            comments: Vec::new(),
            outside: Some(n),
            states: Vec::new(),
            made: now_secs(),
            id: step_id(),
            alone_of: Vec::new(),
        };
        self.undo.push(step);
        self.redo.clear();
        self.fit_history();
        n
    }

    /// The steps outside the document undone (false) or redone (true) since last asked.
    pub fn take_outside(&mut self) -> Vec<(u64, bool)> {
        std::mem::take(&mut self.crossed)
    }

    /// How many steps undo can take back: a change of it says a step was made.
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    /// The title of the step `undo` would take back.
    pub fn undo_title(&self) -> Option<&str> {
        self.undo.last().map(|s| s.title.as_str())
    }

    /// The titles of the steps undo can take back, the next one first.
    pub fn undo_titles(&self) -> Vec<&str> {
        self.undo.iter().rev().map(|s| s.title.as_str()).collect()
    }

    pub fn redo_title(&self) -> Option<&str> {
        self.redo.last().map(|s| s.title.as_str())
    }

    /// Takes back the last step and forgets it, so that there is nothing to redo: a change
    /// that was only to be heard (an audition). Returns false when there is none.
    pub fn take_back(&mut self) -> bool {
        let done = self.undo();
        if done {
            self.redo.pop();
        }
        done
    }

    /// Takes back the last step. Returns false when there is none.
    pub fn undo(&mut self) -> bool {
        self.commit_preview();
        let Some(mut step) = self.undo.pop() else { return false };
        if let Some(n) = step.outside {
            self.crossed.push((n, false));
            self.redo.push(step);
            return true;
        }
        put_back_states(&self.project, &mut step.ops);
        if !step.ops.is_empty() {
            self.changes.push(Change { title: format!("Undo {}", step.title), ops: step.ops.clone() });
        }
        let back = self.cross(step);
        self.redo.push(back);
        true
    }

    pub fn redo(&mut self) -> bool {
        self.commit_preview();
        let Some(mut step) = self.redo.pop() else { return false };
        if let Some(n) = step.outside {
            self.crossed.push((n, true));
            self.undo.push(step);
            return true;
        }
        put_back_states(&self.project, &mut step.ops);
        if !step.ops.is_empty() {
            self.changes.push(Change { title: format!("Redo {}", step.title), ops: step.ops.clone() });
        }
        let back = self.cross(step);
        self.undo.push(back);
        true
    }

    /// Applies a step and returns the step that goes back again.
    fn cross(&mut self, mut step: Step) -> Step {
        let comments = self.cross_comments(&mut step);
        put_back_states(&self.project, &mut step.ops);
        let mut ops = Vec::with_capacity(step.ops.len());
        for op in step.ops {
            ops.push(op.apply(&mut self.project).expect("history always applies to the state it was recorded on"));
        }
        ops.reverse();
        leave_out_states(&self.project, &mut ops);
        let states = step.states.into_iter().map(|(fx, state)| (fx, self.cross_settings(&step.title, fx, state))).collect();
        let selection = std::mem::replace(&mut self.view.selection, step.selection);
        self.prune_selection();
        self.revision += 1;
        Step {
            title: step.title,
            ops,
            selection,
            comments,
            outside: step.outside,
            states,
            made: step.made,
            id: step.id,
            alone_of: step.alone_of,
        }
    }

    /// Drops selected ids that no longer exist.
    fn prune_selection(&mut self) {
        let project = &self.project;
        let selection = &mut self.view.selection;
        if !selection.items.is_empty() {
            let alive: BTreeSet<ItemId> = project.all_tracks().into_iter().flat_map(|t| t.items()).map(|i| i.id).collect();
            selection.items.retain(|id| alive.contains(id));
        }
        selection.tracks.retain(|id| project.track(*id).is_some());
        if !selection.notes.is_empty() {
            let count = |id: &ItemId| project.item(*id).and_then(|p| p.item.midi().map(|m| m.clip.notes.len())).unwrap_or(0);
            selection.notes.retain(|(id, n)| *n < count(id));
        }
        if !selection.controls.is_empty() {
            let count = |id: &ItemId| project.item(*id).and_then(|p| p.item.midi().map(|m| m.clip.controls.len())).unwrap_or(0);
            selection.controls.retain(|(id, n)| *n < count(id));
        }
        // Nothing out of sight stays selected, so that no action works on what cannot be seen.
        crate::visibility::deselect_hidden(&self.project, &mut self.view);
        // The timeline plays as it lies once the arrangement chosen is gone.
        if self.view.arrangement.is_some_and(|id| project.props.arrangements.iter().all(|a| a.id != id)) {
            self.view.arrangement = None;
        }
        if self.view.arrangement_shown.flatten().is_some_and(|id| project.props.arrangements.iter().all(|a| a.id != id)) {
            self.view.arrangement_shown = None;
        }
        if self.view.arrangement_shown == Some(self.view.arrangement) {
            self.view.arrangement_shown = None;
        }
        // An audition stops with its lane.
        if self.view.audition.is_some_and(|lane| project.lane(lane).is_none()) {
            self.view.audition = None;
        }
    }
}

/// The plug-in slots of the chains an edit replaces whole: a track's and the master's.
fn chains_of(ops: &mut [Op]) -> impl Iterator<Item = &mut moody_model::FxSlot> {
    ops.iter_mut()
        .flat_map(|op| match op {
            Op::SetTrack { props, .. } => props.fx.iter_mut(),
            Op::SetProject { props } => props.master.fx.iter_mut(),
            _ => [].iter_mut(),
        })
        .filter(|slot| !slot.plugins().is_empty())
}

/// The state of every plug-in slot the project has, by the slot's id.
fn plugin_states(project: &Project) -> HashMap<moody_model::FxId, Option<String>> {
    let slots = project.tracks_flat().into_iter().flat_map(|(t, _)| t.props.fx.iter()).chain(project.props.master.fx.iter());
    slots.flat_map(|slot| slot.plugins().into_iter().map(|(id, state)| (id, state.clone()))).collect()
}

/// Leaves out of a step the state of every plug-in whose slot the project still has: undo
/// never changes a plug-in's settings, and the state is most of a step's size (a track's
/// whole chain is copied for a pan move). Crossing the step puts back the state the slot
/// has then (`put_back_states`). A slot the project no longer has keeps its state: undo
/// must bring it back with it.
fn leave_out_states(project: &Project, ops: &mut [Op]) {
    let mut ids: Option<BTreeSet<moody_model::FxId>> = None;
    for slot in chains_of(ops) {
        let ids = ids.get_or_insert_with(|| plugin_states(project).into_keys().collect());
        slot.plugins_mut(|id, state| {
            if ids.contains(&id) {
                *state = None;
            }
        });
    }
}

/// Gives each plug-in slot of a step the state it has now: the project's, or, for a slot
/// the project has not (one that an earlier edit of the step takes out and a later one
/// puts back, as a macro can), the state an earlier edit of the step carried.
pub(crate) fn put_back_states(project: &Project, ops: &mut [Op]) {
    if chains_of(ops).next().is_none() {
        return;
    }
    let mut known = plugin_states(project);
    for op in ops.iter_mut() {
        for slot in chains_of(std::slice::from_mut(op)) {
            slot.plugins_mut(|id, state| match known.get(&id) {
                Some(now) => *state = now.clone(),
                None => {
                    known.insert(id, state.clone());
                }
            });
        }
    }
}
