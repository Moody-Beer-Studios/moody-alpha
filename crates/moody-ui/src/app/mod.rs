//! The window: owns the session, the engine and the view, and turns keys and pointer
//! gestures into actions. Nothing here changes the document except through the session.

mod config;
mod keys;
mod measure;
mod nav;
mod project;
mod query;
mod record;
mod status;
mod transport;

use crate::audio::rate_text;
use crate::commands::{GLIDE, repeats};
use crate::field::{TextField, Typed};
use crate::gestures::Kind;
use crate::gestures::overlays as places;
use crate::import::Onto;
use crate::keymap::{Chord, HEADER, Keymap, base};
use crate::kit::Icon;
use crate::lanes::Lanes;
use crate::loader::Loader;
use crate::machine::{Machine, pair};
use crate::meter::{Meter, MeterReading};
use crate::mixer::Mixer;
use crate::palette::Palette;
use crate::panel::{LOWER_H, Lower};
use crate::pointer::Part;
use crate::settings::{self, Settings};
use crate::settingswindow::SettingsWindow;
use crate::takes::Takes;
use crate::theme::{self, Theme};
use crate::timeline::Press;
use crate::viewfile::ViewState;
use eframe::egui::{self, Key};
use moody_analysis::{Peaks, content_hash, default_cache_dir};
use moody_core::{
    Context, CutShort, Error, Held, Journal, Lock, Pass, Phase, Punch, Recorded, Session, Store, add_captures_with_midi,
    add_loop_recordings, new_idea_dir, passes, placement,
};
use moody_engine::{Audio, CaptureSpec, Drive, Engine, Event, Hear, Media, Monitor, RecordMute, TakeSpec};
use moody_model::{Input, Item, LaneId, Op, Parent, Project, Source, SourceId, Track, TrackId, TrackSlot};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// What a track records from when it has not been given an input.
/// What the status line says while the output is gone (E-7).
const WAITING: &str = "no audio output — waiting for a device";
/// Said when something would play while a render runs the playing plug-ins.
pub(crate) const LENT: &str = "a render is using the playing plug-ins: playback waits until it is done";

pub(crate) const DEFAULT_INPUT: Input = Input { first: 1, count: 1 };
/// What a track that was given no input reads, where its input is said and chosen.
pub(crate) const NO_INPUT: &str = "No input";

/// What a recording has written so far, to draw its waveform as it grows (from the
/// engine's min/max bins), and for the moment after it ends until the new item's own
/// peaks are there.
pub(crate) struct LiveWave {
    pub track: TrackId,
    /// Which recording of the engine this is; another one means the bins are not these.
    recording: u64,
    /// Where the take's first frame is on the timeline.
    pub start: Option<f64>,
    /// Per channel of the take, bins of `LIVE_BINS_PER_SECOND` from `start`.
    pub channels: Vec<Vec<(f32, f32)>>,
    /// Once the recording is over: the item's source, and the stretch it covers.
    ended: Option<(SourceId, f64, f64)>,
}

impl LiveWave {
    /// How many bins there are.
    pub fn bins(&self) -> usize {
        self.channels.first().map_or(0, Vec::len)
    }

    /// The stretch of the timeline that is left to draw once the recording is over.
    pub fn ended(&self) -> Option<(f64, f64)> {
        self.ended.map(|(_, from, until)| (from, until))
    }

    /// The lowest and highest sample of one channel, or over all channels for `None`, from
    /// `t0` to `t1` seconds on the timeline; `None` where there are no bins (yet).
    pub fn range(&self, channel: Option<usize>, t0: f64, t1: f64) -> Option<(f32, f32)> {
        let per = moody_engine::LIVE_BINS_PER_SECOND;
        let start = self.start?;
        let (a, b) = ((t0 - start) * per, (t1 - start) * per);
        let n = self.bins();
        if n == 0 || b < 0.0 || a >= n as f64 {
            return None;
        }
        let a = a.max(0.0) as usize;
        let b = (b.ceil() as usize).clamp(a + 1, n);
        let mut out = (0.0f32, 0.0f32);
        let all = &self.channels[..];
        for bins in channel.map_or(all, |c| &all[c..=c]) {
            for (lo, hi) in &bins[a..b.min(bins.len())] {
                out = (out.0.min(*lo), out.1.max(*hi));
            }
        }
        Some(out)
    }
}

/// A recording in progress.
struct Recording {
    /// Where the transport started, and where it punches in and out.
    punch: Punch,
    /// The tracks being recorded, in the order their files were asked for.
    tracks: Vec<TrackId>,
    /// Those recording MIDI (`midi.rs`).
    midi: Vec<TrackId>,
    /// Once stopped, and while capture goes on for the post-roll: when to finish, and
    /// where the take ends on the timeline.
    tail: Option<(Instant, f64)>,
    /// The loop it runs round, a take a pass (R-6): the range as it was when it began.
    looped: Option<(f64, f64)>,
    /// Whether the loop has gone round, and where the transport was a frame ago.
    wrapped: bool,
    last_pos: f64,
}

/// What is silent because it is being recorded over (DESIGN §7, tape-style): the tracks
/// of a recording that has not been stopped, from the punch-in point to the punch-out
/// point, or on to the end. Pre-roll and post-roll are heard. Derived afresh from the
/// recording state each frame, so that no way out of that state can leave it on.
fn record_mutes(recording: Option<&Recording>) -> Vec<RecordMute> {
    let Some(r) = recording.filter(|r| r.tail.is_none()) else { return Vec::new() };
    r.tracks.iter().chain(&r.midi).map(|track| RecordMute { track: *track, from: r.punch.from, until: r.punch.to }).collect()
}

/// What the status line says of a take's level: a take that looks empty in the window
/// is told apart from one that is only quiet, and from an input that gave nothing.
fn take_level(peak: f32) -> String {
    let db = 20.0 * peak.max(1e-6).log10();
    match peak {
        p if p <= 0.0 => "the input gave only silence".to_string(),
        p if p < QUIET_TAKE => format!("a quiet take: peak {db:.0} dB (turn the input's gain up)"),
        _ => format!("peak {db:.1} dB"),
    }
}

/// A take whose peak is below this (−30 dB) is said to be quiet: its waveform is all but flat.
const QUIET_TAKE: f32 = 0.0316;

/// Whether `track` records: it is armed and is not a click track, which a file may still
/// have armed from before arming one was refused. Nor one that was given no input.
fn records(track: &Track) -> bool {
    track.props.armed && can_arm(track) && !track.takes_midi()
}

/// Whether `track` has an R: a click track has nothing to record, and a track may have
/// been given no input.
pub(crate) fn can_arm(track: &Track) -> bool {
    !track.is_click() && !track.props.no_input
}

/// Which tracks hear their input (R-8): the armed ones whose monitor is on. When is the
/// `monitoring` setting's to say: whenever the input is open (`always`), or tape-style
/// (`tape`, and whatever else an old file says): while the transport is stopped, and while
/// recording only from the punch-in to the punch-out point, the very stretch `record_mutes`
/// silences, so that one place says when a track is recorded over. Pre-roll, post-roll and
/// plain playback hear the track's own audio.
fn monitors(mode: &str, armed: &[&Track], recording: Option<&Recording>) -> Vec<Monitor> {
    let input = |track: &Track| track.props.input.unwrap_or(DEFAULT_INPUT);
    let on = || armed.iter().filter(|t| t.props.monitor);
    let all = |when: Hear| on().map(|t| Monitor { track: t.id, input: input(t), when }).collect();
    match (mode, recording) {
        ("always", _) => all(Hear::Always),
        (_, None) => all(Hear::Stopped),
        (_, Some(_)) => record_mutes(recording)
            .into_iter()
            .filter_map(|m| on().find(|t| t.id == m.track).map(|t| (m, input(t))))
            .map(|(m, input)| Monitor { track: m.track, input, when: Hear::Between { from: m.from, until: m.until } })
            .collect(),
    }
}

/// The menu of inputs, open on a track header.
pub(crate) struct InputMenu {
    pub track: TrackId,
    at: egui::Pos2,
    choices: Vec<InputChoice>,
}

/// A line of the input menu: device inputs for a track that records audio, MIDI for one
/// that takes MIDI (every port, or one).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum InputChoice {
    /// No input: the track cannot be armed and nothing is recorded on it.
    None,
    Audio(Input),
    Midi(moody_model::MidiIn),
    /// Where its MIDI goes (I-5): its instrument, or a port, whose channel is asked next.
    Out(Option<String>),
    Channel(String, u8),
    /// The device map that names its controllers (I-4), or none.
    Map(Option<String>),
}

/// The least and the most a track's own row can be high when it has a height of its own:
/// at the least its header's buttons still fit.
pub(crate) const MIN_TRACK_H: f32 = 24.0;
pub(crate) const MAX_TRACK_H: f32 = 520.0;

/// The height of every track and each one's own factor, as `view.track_heights` keeps them.
pub(crate) type Heights = (f32, BTreeMap<TrackId, f32>);

/// A track name being edited in its header, with `lane` the name of one of its takes, or
/// with `control` the track's name for that controller, in the Editor's lane of it.
pub(crate) struct Rename {
    pub track: TrackId,
    pub text: TextField,
    pub lane: Option<LaneId>,
    pub control: Option<moody_model::ControlKind>,
    /// The drum map's row of this pitch, its name typed over the drum grid's names.
    pub drum: Option<u8>,
}

/// A latency measurement in progress: the engine is playing the probe and recording it.
struct Measuring {
    until: Instant,
    /// Where the recording goes; deleted afterwards.
    path: PathBuf,
    reference: Vec<f32>,
    rate: u32,
    /// The device pair being measured.
    pair: String,
}

/// How long the window is on screen, in ms, before the plug-ins begin to load.
const SHOWN_FIRST_MS: f32 = 200.0;

/// How the window is started.
pub struct Options {
    /// A project folder or document to open, and audio files to add as tracks.
    pub paths: Vec<PathBuf>,
    /// When the process began, to measure start-up (B-1).
    pub started: Instant,
    /// Whether to open an audio output. The tests run without one.
    pub audio: bool,
    /// Run on the simulated device pair instead of the system's, driven this way
    /// (`MOODY_DEVICE=sim` in real time). No real device is opened.
    pub simulated: Option<Drive>,
    /// Where untitled projects are saved (R-9).
    pub ideas_dir: PathBuf,
    /// Where peaks are cached (S-3).
    pub cache_dir: PathBuf,
    /// The file that holds what Moody remembers about this machine.
    pub machine_path: PathBuf,
    /// The user's settings, a text file (A-5).
    pub settings_path: PathBuf,
    /// The folder of the user's themes.
    pub themes_dir: PathBuf,
    /// The file of key bindings laid over the built-in ones (A-3).
    pub keymap_path: PathBuf,
    /// Where CLAP plug-ins are looked for; their scan is cached in `cache_dir`.
    pub plugin_dirs: Vec<PathBuf>,
    /// Whether "Reveal" on a rendered file opens the Finder. Tests leave it off.
    pub finder: bool,
    /// Whether the window draws its own title bar, the system's made see-through over it
    /// (macOS): set by `run`, so the rig lays the window out without one unless asked.
    pub title_bar: bool,
    /// What the assistant sends with and keeps keys in. None is HTTP and the system's
    /// keychain; the rig gives a stand-in, so that no test touches either.
    pub assistant: Option<moody_assistant::Client>,
    /// Where crash reports are kept and how they are sent; None keeps none.
    pub reports: Option<crate::Reports>,
    /// How new versions are looked for and installed; None never looks (`updates.rs`).
    pub updates: Option<crate::Updates>,
}

impl Options {
    /// The settings for normal use.
    pub fn standard(paths: Vec<PathBuf>, started: Instant) -> Self {
        let home = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default());
        let music = home.join("Music");
        let ideas_dir = if music.is_dir() { music } else { home.clone() }.join("Moody").join("Ideas");
        let config = config_dir();
        Self {
            paths,
            started,
            audio: true,
            simulated: (std::env::var("MOODY_DEVICE").as_deref() == Ok("sim")).then_some(Drive::RealTime),
            ideas_dir,
            cache_dir: default_cache_dir(),
            machine_path: config.join("settings.json"),
            settings_path: config.join("settings.toml"),
            themes_dir: config.join("themes"),
            keymap_path: config.join("keymap.toml"),
            plugin_dirs: moody_plugins::default_dirs(),
            finder: true,
            title_bar: cfg!(target_os = "macos"),
            assistant: None,
            reports: Some(crate::Reports::standard()),
            updates: None,
        }
    }
}

/// Where the user's settings, keys, themes and render presets are kept.
pub fn config_dir() -> PathBuf {
    let home = PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default());
    if cfg!(target_os = "macos") {
        home.join("Library").join("Application Support").join("Moody")
    } else {
        home.join(".config").join("moody")
    }
}

pub struct App {
    pub(crate) session: Session,
    /// The project's folder, once it has one: an idea gets its folder at the first save.
    store: Option<Store>,
    /// The crash journal, while the project has a folder and the journal works.
    journal: Option<Journal>,
    /// Our claim on the project's folder, and who else has the project open, if anyone:
    /// then it is read-only and nothing is written to its folder.
    lock: Option<Lock>,
    /// Assistants outside, through `moody mcp`.
    pub(crate) outside: crate::outside::Outside,
    other: Option<Held>,
    pub(crate) ideas_dir: PathBuf,
    pub(crate) loader: Loader,
    /// The view as last seen, when it last changed (egui time), and as last written or read.
    view_seen: Option<ViewState>,
    /// Plug-in editors the view kept open, to open once their plug-ins run, and where.
    pub(crate) editors_due: Vec<(moody_model::FxId, Option<(f64, f64)>)>,
    /// What the status line said last, oldest first: its message's click lists them.
    pub(crate) messages: Vec<String>,
    /// The tooltip a zone asked for while it was drawn (`tips.rs`).
    pub(crate) tip: std::cell::RefCell<Option<crate::tips::Tip>>,
    /// What `⌥` (or `⌘⌥`, `⇧⌥`) would do with a press where the pointer rests, as a zone
    /// found it while it was drawn: shown beside the pointer (`kit::pencil`).
    pub(crate) pencil: Option<(egui::Pos2, crate::kit::pencil::Does)>,
    view_changed: f64,
    view_kept: Option<ViewState>,
    /// Since when (in egui time) the document has had unsaved changes.
    dirty_since: Option<f64>,
    /// A window title waiting to be set.
    title: Option<String>,
    /// The window's title as it was last set, which the title bar draws.
    pub(crate) window_title: String,
    /// Whether the window draws its own title bar (`Options::title_bar`), and when it was
    /// last pressed, to tell a double click.
    pub(crate) title_bar: bool,
    pub(crate) title_pressed: Option<f64>,
    /// Full screen was asked to be entered or left: done in the next frame, which has the
    /// window to ask.
    full_screen_asked: bool,
    pub(crate) engine: Engine,
    pub(crate) plugins: moody_plugins::Plugins,
    /// The frame the plug-ins were last ticked in: a frame syncs twice, but a load must move
    /// on one phase a frame, never two.
    pub(crate) plugins_frame: Option<u64>,
    pub(crate) media: Media,
    pub(crate) peaks: HashMap<SourceId, Peaks>,
    /// Finds the transients and levels of loaded files, in the background (D-8, D-11).
    pub(crate) analyser: crate::analyser::Analyser,
    pub(crate) audio: bool,
    /// The MIDI ports are open: a track took MIDI (`midi.rs`).
    pub(crate) midi_open: bool,
    /// The trackpad's drums (`trackpad/`), read only while the Trackpad view plays.
    pub(crate) trackpad: crate::trackpad::Trackpad,
    /// A touchpad's pinch on Linux, read beside winit (`pinch.rs`).
    pub(crate) pinch: crate::pinch::Pinch,
    /// The timeline's whole area last frame.
    pub(crate) window: egui::Rect,
    /// Where the lanes were drawn last frame.
    pub(crate) lanes: egui::Rect,
    /// Where an `⌥`-click would have cut last frame.
    pub(crate) split_shown: Option<f64>,
    /// Paths named on the command line, opened on the first frame.
    pending: Vec<PathBuf>,
    /// The document revision the engine was last given.
    pub(crate) synced: Option<u64>,
    frames: u64,
    /// What the user asked for; the engine follows within a buffer.
    pub(crate) playing: bool,
    recording: Option<Recording>,
    /// Whether the range is looped, and the loop the engine was last given.
    pub(crate) looping: bool,
    loop_sent: Option<(f64, f64)>,
    /// The stretches of the arrangement chosen that the engine was last given (O-4).
    route_sent: Option<Vec<(f64, f64)>>,
    /// Whether the engine has been heard playing since playback was asked for: once it
    /// has, its stopping by itself is the end of the arrangement.
    engine_played: bool,
    /// The entry of the arrangement being played, counted from 0.
    pub(crate) entry_now: Option<usize>,
    /// A step to another entry by hand, waiting for the next bar line (`arrangements.rs`).
    pub(crate) stepped: Option<crate::arrangements::Stepped>,
    /// With no arrangement chosen, the stretches a queued jump to a section plays
    /// (`section.queue`), until playback stops.
    pub(crate) queued: Option<Vec<moody_model::Leg>>,
    /// The zoom before `view.zoom_to` items and the one it gave, (pps, scroll_t) each: the
    /// same again while the view is still as it gave it goes back.
    pub(crate) zoom_back: Option<((f64, f64), (f64, f64))>,
    /// The preset `view.track_heights` gave last, the heights before it and the ones it
    /// gave: the same preset again while they are still as it gave them goes back.
    pub(crate) heights_back: Option<(String, Heights, Heights)>,
    pub(crate) input_menu: Option<InputMenu>,
    pub(crate) rename: Option<Rename>,
    /// The Sections and Tempo lanes: what is picked, dragged or being typed into.
    pub(crate) lane: Lanes,
    /// Take lanes: a take name clicked, and the audition the engine has.
    pub(crate) takes: Takes,
    /// The track header last clicked without a modifier, and when: a second click on its
    /// name soon after edits the name.
    pub(crate) header_click: Option<(TrackId, f64)>,
    /// The track whose header's lower edge was pressed last, and when: a second press soon
    /// after puts its height back.
    pub(crate) grip_click: Option<(TrackId, f64)>,
    /// The header's pan last pressed, for the double click that centres it.
    /// The last press on a header's pan (false) or volume (true), for a double click.
    pub(crate) pan_click: crate::panel::DoubleClick<(TrackId, bool)>,
    /// The lower edge of an automation row or a take row last pressed: a second press
    /// soon after puts its height back.
    pub(crate) row_edge_click: crate::panel::DoubleClick<crate::timeline::SubRow>,
    /// When the grip of the Tempo lane was last pressed, to tell a double click.
    pub(crate) tempo_grip_click: Option<f64>,
    /// The crossfade last clicked (by its earlier item) and when: a second click soon
    /// after cycles its shape.
    pub(crate) crossfade_click: Option<(moody_model::ItemId, f64)>,
    /// The last click on a block of a folder's overview (the folder, when): a second one
    /// soon after folds or unfolds it.
    pub(crate) block_click: Option<(moody_model::TrackId, f64)>,
    /// The last click on the empty space under the last track, whose second adds one.
    pub(crate) below_click: crate::panel::DoubleClick<()>,
    /// The last press on a pinned row's level block: the monitor's, or the master's.
    pub(crate) pin_click: crate::panel::DoubleClick<bool>,
    /// Whether the pinned level held has been dragged: the monitor's has no preview to say so.
    pub(crate) pin_moved: bool,
    /// The upper edge of a pinned row last pressed: a second press soon after puts its
    /// height back.
    pub(crate) pin_grip_click: crate::panel::DoubleClick<bool>,
    /// When the tempo in the top bar was tapped, in window time: the last eight of a run.
    taps: Vec<f64>,
    /// The top bar: where it was laid out, the position typed, which is in front.
    pub(crate) top: crate::topbar::TopBar,
    /// The pointer of this frame, and which part of the window has it (`pointer.rs`).
    pub(crate) hand: crate::pointer::Hand,
    /// The run of taps has set a tempo, so the next tap replaces that step.
    tap_set: bool,
    /// The window's time at the last frame, for commands that have no frame of their own.
    pub(crate) window_time: f64,
    /// The fade last clicked (of an item, and whether the one in) and when: a
    /// second click soon after cycles its shape.
    pub(crate) fade_click: Option<(moody_model::ItemId, bool, f64)>,
    /// Where ⇧-click on a header extends the selection from.
    pub(crate) track_anchor: Option<TrackId>,
    /// The track selection the arming last followed, and the tracks it armed: those are
    /// disarmed again once they are no longer selected, the ones armed by hand are not.
    arm_seen: Option<std::collections::BTreeSet<TrackId>>,
    arm_selected: std::collections::BTreeSet<TrackId>,
    pub(crate) machine: Machine,
    pub(crate) settings: Settings,
    settings_path: PathBuf,
    /// The connections to models, and what is being asked of them.
    pub(crate) assistant: crate::assistant::Assistant,
    /// The settings file's and the theme file's modification times as of the last look.
    settings_seen: Option<SystemTime>,
    theme_seen: Option<SystemTime>,
    /// The colours in use. Drawing code reads them as `self.theme.line`.
    pub(crate) theme: Theme,
    themes_dir: PathBuf,
    theme_problems: Vec<String>,
    /// Whether egui has still to be given the theme's visuals.
    visuals_stale: bool,
    /// The track height setting as last applied, to follow it when it changes.
    track_height_set: f64,
    #[cfg(target_os = "macos")]
    bar: Option<crate::menubar::Bar>,
    pub(crate) keymap: Keymap,
    pub(crate) keymap_path: PathBuf,
    /// What the last import of REAPER's keys brought and left (`reaper/app.rs`).
    pub(crate) reaper_import: Option<crate::reaper::Outcome>,
    /// When the keymap file was last changed, as of the last look, and when that was.
    keymap_seen: Option<SystemTime>,
    keymap_checked: f64,
    /// The macros of `macros.toml` (A-4).
    pub(crate) macros: crate::macros::MacroFile,
    /// The layouts of `layouts.toml`, and the one chosen last.
    pub(crate) layouts: crate::layouts::Layouts,
    pub(crate) device_maps: crate::devicemaps::DeviceMapFiles,
    pub(crate) track_presets: crate::presets::TrackPresetFiles,
    /// When the files were last looked at, for all that are watched.
    watch_checked: f64,
    pub(crate) palette: Option<Palette>,
    /// The settings window, while it is open (A-13).
    pub(crate) settings_window: Option<SettingsWindow>,
    /// The About window, while it is open.
    pub(crate) about: Option<crate::about::AboutWindow>,
    /// The feedback window, while it is open (`feedback.rs`).
    pub(crate) feedback: Option<crate::feedback::FeedbackWindow>,
    /// The context menu, while one is open.
    pub(crate) context: Option<crate::context::ContextMenu>,
    /// Where a `⌃`-press began: let go without moving it opens the context menu.
    pub(crate) ctrl_press: Option<egui::Pos2>,
    /// What the palette ran last, latest first.
    pub(crate) recent: Vec<&'static str>,
    measuring: Option<Measuring>,
    /// The device pair whose stored round trip the engine was last given.
    latency_pair: Option<String>,
    /// Whether the input is open, or was asked for and refused: it follows the arm buttons.
    input_wanted: bool,
    /// The input level, for the status line.
    input_peak: f32,
    /// Whether the user has been told the output is gone, since it was last opened: told
    /// once, while the status line says that Moody is waiting for a device.
    told_gone: bool,
    /// What each track's meter shows, from the peaks the engine gave last frame.
    meters: HashMap<TrackId, Meter>,
    /// The master's meter, from the engine's peak of the output.
    pub(crate) master_meter: Meter,
    /// The window time the meters were last fed, and whether any of them is lit.
    pub(crate) meter_at: f64,
    meters_lit: bool,
    /// Moody or a helper of its plug-ins is the active app (`pace.rs`).
    pub(crate) in_front: bool,
    /// The waveforms of the recording in progress, a take each in the order of its tracks.
    pub(crate) live: Vec<LiveWave>,
    /// What the MIDI recording has heard so far, a take per track, drawn as it comes in.
    pub(crate) live_midi: Vec<moody_engine::MidiTake>,
    /// The last position the engine reported and when it changed, to move the playhead
    /// smoothly between audio callbacks.
    heard: (f64, Instant),
    /// After a seek, until when the engine's old position is ignored.
    hold_until: Option<Instant>,
    pub(crate) message: String,
    /// Where crash reports are kept, and those that wait for a yes or no (`reports.rs`).
    pub(crate) reports: Option<crate::Reports>,
    pub(crate) waiting: crate::reports::Waiting,
    /// New versions: the look, the cards, What's changed (`updates.rs`).
    pub(crate) update: crate::updates::Update,
    /// Where the playhead was when playback or recording last started: Enter goes back to it.
    play_origin: Option<f64>,
    /// `sought` as a stop that went back to `play_origin` left it: a view the playhead left
    /// that way shows it near its left edge, ready to play again (not near the right one,
    /// as for a step back).
    pub(crate) returned: Option<u64>,

    // The camera and gesture state, as tuned in the feel spike.
    pub(crate) pps: f64,
    pub(crate) scroll_t: f64,
    pub(crate) track_h: f32,
    /// The height of the Tempo lane, which is dragged. View state like the track heights.
    pub(crate) tempo_h: f32,
    /// Which global lanes are shown, and those `⌃G` hid, which it brings back. View state.
    pub(crate) shown_lanes: crate::lanes::ShownLanes,
    pub(crate) lanes_before: Option<crate::lanes::ShownLanes>,
    /// What the lower zone shows, if it is open, and how tall it is. View state.
    pub(crate) lower: Option<Lower>,
    pub(crate) lower_h: f32,
    /// Where the lower zone was drawn last frame, for which panel.
    pub(crate) zone: crate::panel::Zone,
    pub(crate) mixer: Mixer,
    pub(crate) render: crate::render::RenderPanel,
    /// Tracks being frozen, and what is known of the frozen files (T-7).
    pub(crate) freezes: crate::freeze::Freezes,
    /// Items being rendered in place (D-12).
    pub(crate) inplace: crate::inplace::InPlaces,
    /// The flatten under way (C-5), while its files are rendered and read.
    pub(crate) flatten: Option<crate::flatten::Flattening>,
    pub(crate) click: crate::clickedit::ClickPanel,
    pub(crate) arrangement_panel: crate::arrpanel::ArrangementPanel,
    /// The History window's scroll (`historywindow.rs`).
    pub(crate) history: crate::historywindow::HistoryWindow,
    /// The MIDI editor: the item it edits, its view, its gesture and the drum maps (`editor/`).
    pub(crate) editor: crate::editor::EditorPanel,
    /// The Media panel, with what is offline and the relink or collect running.
    pub(crate) files: crate::mediapanel::MediaPanel,
    /// The choosers of *Open…* and of an idea's place (S-9, S-11).
    pub(crate) projects: crate::projects::Projects,
    /// What "Import…" was given by the chooser.
    pub(crate) imports: crate::import::Imports,
    /// Whether revealing a rendered file shows it in the Finder; the tests leave it off.
    pub(crate) finder: bool,
    /// Tracks of a height of their own: the factor of `track_h` each has. View state, not
    /// the document, kept with the rest of the view.
    pub(crate) track_scale: BTreeMap<TrackId, f32>,
    /// Automation rows and take rows of a height of their own, in points, set by dragging
    /// their lower edge. View state, kept as the tracks' heights are.
    pub(crate) auto_h: BTreeMap<moody_model::AutoId, f32>,
    pub(crate) take_h: BTreeMap<moody_model::LaneId, f32>,
    /// The heights of their own of the master's and the monitor's pinned rows, in points, set
    /// by dragging their upper edge; and the one a drag asked for (which row, how high),
    /// taken at the start of the next frame as `header_w_dragged` is.
    pub(crate) pin_h: [Option<f32>; 2],
    pub(crate) pin_h_dragged: Option<(usize, Option<f32>)>,
    /// How wide the track headers are, set by dragging their right edge. View state too.
    pub(crate) header_w: f32,
    /// The width a drag of the headers' edge asked for, taken at the start of the next
    /// frame: the frame's rects are made from the width before the pointer is read, and a
    /// width changed between the two drew the headers shifted against the drag.
    pub(crate) header_w_dragged: Option<f32>,
    /// When the headers' right edge was last pressed, for the double click that resets it.
    pub(crate) edge_click: Option<f64>,
    /// The tracks that have clipped since their header's clip mark was last clicked.
    pub(crate) clipped: std::collections::BTreeSet<TrackId>,
    pub(crate) scroll_y: f32,
    pub(crate) wave_zoom: f32,
    /// A listening press in the ruler, held (`timeline/listen.rs`).
    pub(crate) listen: Option<crate::timeline::listen::Listen>,
    pub(crate) press: Press,
    /// What `⇧` has made of the timeline's drag of a value since its press.
    pub(crate) finer: crate::finer::Finer,
    /// Automation's points selected and passes being written (X-7).
    pub(crate) autos: crate::automation::Autos,
    /// The project as it was when the drag being previewed began. What a drag snaps to is
    /// read from it: read from the previewed project, the points move with the drag (an
    /// item cut back under the dragged one), and the drag flips between two places.
    pub(crate) rest: Option<moody_model::Project>,
    pub(crate) follow: bool,
    /// Counts the times an action moved the playhead: the Editor pages to it then.
    pub(crate) sought: u64,
    pub(crate) reveal: bool,
    shuttle: f64,
    /// The keys held down that glide the playhead.
    held: Vec<Key>,
    /// The playhead is being glided with ⌘[ / ⌘]; see `keys`.
    gliding: bool,
    pub(crate) view_dur: f64,
    pub(crate) view_h: f32,
    pub(crate) mid_pan: bool,
    /// The view under a press: held against paging, scrolled at the edges by a drag.
    pub(crate) drag_view: crate::timeline::DragView,
    pub(crate) wheel_pending: Option<(f64, egui::Vec2, egui::Modifiers, f32, f32)>,
    pub(crate) last_phys_wheel: f64,
    pub(crate) mid_released_at: f64,
    pub(crate) min_pps: f64,
    pub(crate) cmd_gesture: bool,
    pub(crate) last_wheel: f64,

    started: Instant,
    startup_ms: Option<f32>,
    /// While the opened project's audio loads, with `MOODY_STARTUP`: its frames, the
    /// longest, and how many were slow; said once the last file is in.
    load_frames: Option<LoadFrames>,
    /// Where the status line was drawn, and its pieces about the output and the input.
    pub(crate) status: egui::Rect,
    /// Whether the Properties window is open, and where it was drawn (`properties.rs`).
    pub(crate) properties: crate::properties::Properties,
    /// The list of a track's fx that its header's chip opens (`fxlist.rs`).
    pub(crate) fx_list: crate::fxlist::FxList,
    /// The field that asks what takes an fx's place (`replacelist.rs`), while it is open.
    pub(crate) replace_list: Option<crate::replacelist::ReplaceList>,
    /// The list of what a track is connected to that its header's io button opens (`iolist.rs`).
    pub(crate) io_list: crate::iolist::IoList,
    /// The track whose io button the pointer is over, in a header: its routes are outlined.
    pub(crate) io_pointed: Option<TrackId>,
    pub(crate) colour_picker: crate::colourpicker::ColourPicker,
    /// The comments' pins and the conversation open at one (`comments.rs`).
    pub(crate) comments: crate::comments::Comments,
    pub(crate) comment_list: crate::commentlist::CommentList,
    /// The left zone's inspector (`inspector.rs`).
    pub(crate) inspector: crate::inspector::Inspector,
    pub(crate) track_list: crate::tracklist::TrackList,
    /// The mixer and the Editor in windows of their own (`panelwindow.rs`).
    pub(crate) out: crate::panelwindow::Outs,
    /// Where the status line's Output, Input and load were drawn, and its capture and dropouts.
    status_audio: [Option<egui::Rect>; 3],
    status_capture: Option<egui::Rect>,
    status_dropouts: Option<egui::Rect>,
    status_pieces: Vec<(&'static str, egui::Rect)>,
    /// The dropouts the status line was told to forget: it counts those after.
    xruns_seen: u32,
    /// The tracks with silent MIDI when the status line was told to hide that: it says so
    /// again once another goes silent (`midi.hide_silent`).
    pub(crate) silent_hidden: std::collections::BTreeSet<TrackId>,
    /// Where the status line's buttons of the mixer and the Editor were drawn.
    status_panels: [Option<egui::Rect>; 2],
    /// How far start-up had come, in ms since the process began, at each of its steps.
    marks: Vec<(&'static str, f32)>,
    /// Whether the plug-ins' loads still wait for the window to be on screen.
    loads_held: bool,
    cpu_ms: f32,
    /// What each track costs the audio thread, for the load's menu.
    costs: status::TrackCosts,
}

impl App {
    pub fn new(options: Options) -> Self {
        // The window and its GPU device exist by now: their making is the first step.
        let window_ms = options.started.elapsed().as_secs_f32() * 1000.0;
        let Options {
            paths,
            started,
            audio,
            simulated,
            ideas_dir,
            cache_dir,
            machine_path,
            settings_path,
            themes_dir,
            keymap_path,
            plugin_dirs,
            finder,
            title_bar,
            assistant,
            reports,
            updates,
        } = options;
        let mut app = Self {
            store: None,
            journal: None,
            lock: None,
            outside: Default::default(),
            other: None,
            ideas_dir,
            loader: Loader::new(&cache_dir),
            analyser: crate::analyser::Analyser::new(&cache_dir),
            view_seen: None,
            editors_due: Vec::new(),
            messages: Vec::new(),
            tip: Default::default(),
            pencil: None,
            view_changed: 0.0,
            view_kept: None,
            dirty_since: None,
            title: None,
            window_title: "Moody".to_string(),
            title_bar,
            title_pressed: None,
            full_screen_asked: false,
            audio,
            midi_open: false,
            trackpad: Default::default(),
            pinch: Default::default(),
            window: egui::Rect::NOTHING,
            lanes: egui::Rect::NOTHING,
            split_shown: None,
            session: Session::new(Project::new()),
            engine: simulated.map_or_else(Engine::new, Engine::simulated),
            plugins: crate::plugins::start(plugin_dirs, &cache_dir),
            plugins_frame: None,
            media: Media::new(),
            peaks: HashMap::new(),
            pending: paths,
            synced: None,
            frames: 0,
            playing: false,
            recording: None,
            looping: false,
            loop_sent: None,
            route_sent: None,
            engine_played: false,
            entry_now: None,
            stepped: None,
            queued: None,
            zoom_back: None,
            heights_back: None,
            input_menu: None,
            rename: None,
            lane: Lanes::default(),
            takes: Takes::default(),
            header_click: None,
            grip_click: None,
            pan_click: Default::default(),
            row_edge_click: Default::default(),
            tempo_grip_click: None,
            tempo_h: crate::lanes::TEMPO_H,
            shown_lanes: Default::default(),
            lanes_before: None,
            lower: None,
            lower_h: LOWER_H,
            out: Default::default(),
            fx_list: Default::default(),
            replace_list: None,
            io_list: Default::default(),
            io_pointed: None,
            colour_picker: Default::default(),
            comments: Default::default(),
            comment_list: Default::default(),
            inspector: Default::default(),
            track_list: Default::default(),
            zone: Default::default(),
            mixer: Mixer::default(),
            render: Default::default(),
            freezes: Default::default(),
            inplace: Default::default(),
            flatten: None,
            click: Default::default(),
            arrangement_panel: Default::default(),
            history: Default::default(),
            editor: Default::default(),
            files: Default::default(),
            projects: Default::default(),
            imports: Default::default(),
            finder,
            reports,
            waiting: Default::default(),
            update: crate::updates::Update::with(updates),
            crossfade_click: None,
            block_click: None,
            below_click: Default::default(),
            pin_click: Default::default(),
            pin_moved: false,
            pin_grip_click: Default::default(),
            taps: Vec::new(),
            top: Default::default(),
            hand: Default::default(),
            tap_set: false,
            window_time: 0.0,
            fade_click: None,
            track_anchor: None,
            arm_seen: None,
            arm_selected: Default::default(),
            machine: Machine::load(&machine_path),
            settings: Settings::defaults(),
            assistant: crate::assistant::Assistant::new(
                settings_path.parent().map_or_else(config_dir, Path::to_path_buf).join("assistant.toml"),
                assistant,
            ),
            settings_path,
            settings_seen: None,
            theme_seen: None,
            theme: theme::builtin("dark").expect("the dark theme ships"),
            themes_dir,
            theme_problems: Vec::new(),
            visuals_stale: true,
            track_height_set: 0.0,
            #[cfg(target_os = "macos")]
            bar: None,
            keymap: Keymap::builtin(),
            keymap_path,
            reaper_import: None,
            keymap_seen: None,
            keymap_checked: 0.0,
            macros: Default::default(),
            layouts: Default::default(),
            device_maps: Default::default(),
            track_presets: Default::default(),
            watch_checked: 0.0,
            palette: None,
            settings_window: None,
            about: None,
            feedback: None,
            context: None,
            ctrl_press: None,
            recent: Vec::new(),
            measuring: None,
            latency_pair: None,
            input_wanted: false,
            input_peak: 0.0,
            told_gone: false,
            meters: HashMap::new(),
            master_meter: Meter::new(false, 2, 0.0),
            meter_at: 0.0,
            meters_lit: false,
            in_front: true,
            live: Vec::new(),
            live_midi: Vec::new(),
            heard: (0.0, Instant::now()),
            hold_until: None,
            play_origin: None,
            returned: None,
            message: String::new(),
            pps: 60.0,
            scroll_t: 0.0,
            track_h: 72.0,
            track_scale: BTreeMap::new(),
            auto_h: BTreeMap::new(),
            take_h: BTreeMap::new(),
            pin_h: [None; 2],
            pin_h_dragged: None,
            header_w: crate::timeline::HEADER_W,
            header_w_dragged: None,
            edge_click: None,
            clipped: Default::default(),
            scroll_y: 0.0,
            wave_zoom: 1.0,
            listen: None,
            press: Press::None,
            finer: Default::default(),
            autos: Default::default(),
            rest: None,
            follow: true,
            sought: 0,
            reveal: false,
            shuttle: 0.0,
            held: Vec::new(),
            gliding: false,
            view_dur: 100.0,
            view_h: 600.0,
            mid_pan: false,
            drag_view: Default::default(),
            wheel_pending: None,
            last_phys_wheel: -1.0,
            mid_released_at: -1.0,
            min_pps: 1.0,
            cmd_gesture: false,
            last_wheel: -1.0,
            started,
            startup_ms: None,
            load_frames: std::env::var_os("MOODY_STARTUP").map(|_| LoadFrames::default()),
            status: egui::Rect::NOTHING,
            properties: Default::default(),
            status_audio: [None; 3],
            status_capture: None,
            status_dropouts: None,
            status_pieces: Vec::new(),
            xruns_seen: 0,
            silent_hidden: Default::default(),
            status_panels: [None; 2],
            marks: vec![("window", window_ms)],
            // A device stepped by a test has no screen to wait for.
            loads_held: audio && !matches!(simulated, Some(Drive::Stepped)),
            cpu_ms: 0.0,
            costs: Default::default(),
        };
        app.load_settings();
        app.load_macros();
        app.load_layouts();
        app.load_device_maps();
        app.load_track_presets();
        app.load_keymap();
        app.engine.set_fx_factory(app.plugins.factory());
        // The devices this machine was set to, opened on the first frame; the monitor
        // section as it was left.
        let _ = app.engine.choose(app.machine.devices.clone());
        app.engine.set_listen(app.machine.monitor.listen());
        app.engine.set_monitor_fx(app.machine.monitor_fx.clone());
        // How playback renders ahead, where this machine was set otherwise than the engine's own.
        if let Some(ms) = app.machine.render_ahead {
            app.engine.set_anticipate(ms);
        }
        app.engine.set_stop_mode(app.machine.stop_mode);
        app.plugins.pause_loads(app.loads_held);
        app.mark("settings");
        app
    }

    fn mark(&mut self, step: &'static str) {
        self.marks.push((step, self.started.elapsed().as_secs_f32() * 1000.0));
    }

    /// The steps of start-up and when each was done, in ms since the process began. The
    /// last, "shown", is the first frame drawn after the project and the audio output
    /// were opened: what the settings window calls the start.
    pub fn startup(&self) -> &[(&'static str, f32)] {
        &self.marks
    }

    /// The folder of the user's settings, keys, themes and render presets.
    pub(crate) fn config_dir(&self) -> PathBuf {
        self.settings_path.parent().map_or_else(config_dir, Path::to_path_buf)
    }

    pub(crate) fn cursor(&self) -> f64 {
        self.session.view().cursor
    }

    /// Runs an action. An action with nothing to work on is not an error worth showing.
    pub(crate) fn act(&mut self, id: &str, args: Value) {
        let before = self.cursor();
        if self.monitor_fx_action(id, &args) {
            return;
        }
        self.share_settings();
        let args = self.with_settings(id, args);
        let args = if id == "follow.new" {
            match self.follow_new_args(args) {
                Some(args) => args,
                None => return,
            }
        } else {
            args
        };
        self.store_plugin_states();
        if id == "automation.add" || id == "automation.set_target" {
            self.describe_plugins();
        }
        // A replaced fx's window shows the one in its place.
        let replacing = (id == "fx.replace")
            .then(|| args.get("fx").and_then(Value::as_str).and_then(|f| f.parse().ok()))
            .flatten()
            .and_then(|fx| self.replacing(fx));
        let result = self.session.run(id, args);
        if let Some(was) = replacing.filter(|_| result.is_ok()) {
            self.follow_replaced(was);
        }
        // A new part that follows is shown at once, in the Follow view (`#follow`).
        let made =
            (id == "follow.new" && result.is_ok()).then(|| self.session.view().selection.items.iter().next().copied()).flatten();
        self.settle(result, before);
        if let Some(part) = made {
            self.open_editor_on(part);
        }
        // An undo may have crossed a drum map's change: its file is written back now.
        self.cross_map_steps();
    }

    /// Tells the session the settings it reads itself: how long an overlap is still a
    /// crossfade where something lands (a recording, a choice of take).
    pub(crate) fn share_settings(&mut self) {
        let max = self.settings.num("crossfade_max");
        if self.session.view().crossfade_max != max {
            self.session.view_mut().crossfade_max = max;
        }
    }

    /// `args` with the settings an action takes as arguments filled in: how long a
    /// crossfade an edit may leave on its own.
    pub(crate) fn with_settings(&self, id: &str, mut args: Value) -> Value {
        const CROSSFADING: [&str; 5] =
            ["item.move_by", "item.trim_by", "item.trim_start_to_cursor", "item.trim_end_to_cursor", "item.crossfade"];
        if CROSSFADING.contains(&id) && args.get("crossfade_max").is_none() {
            if args.is_null() {
                args = json!({});
            }
            args["crossfade_max"] = json!(self.settings.num("crossfade_max"));
        }
        // Automation follows items unless the setting says not (DESIGN §8).
        const FOLLOWING: [&str; 3] = ["item.move_by", "item.duplicate", "item.duplicate_to"];
        if FOLLOWING.contains(&id) && args.get("automation").is_none() {
            if args.is_null() {
                args = json!({});
            }
            args["automation"] = json!(self.settings.text("automation_follows_items") != "off");
        }
        args
    }

    /// Runs an action as the current state of a drag (see `Session::preview`).
    pub(crate) fn preview(&mut self, id: &str, args: Value) {
        if self.monitor_fx_action(id, &args) {
            return;
        }
        let before = self.cursor();
        self.share_settings();
        let args = self.with_settings(id, args);
        if !self.session.previewing() {
            self.rest = Some(self.session.project().clone());
        }
        let result = self.session.preview(id, args);
        self.settle(result, before);
    }

    pub(crate) fn settle(&mut self, result: Result<(), Error>, cursor_before: f64) {
        match result {
            Ok(()) | Err(Error::Disabled(_)) => {}
            Err(e) => self.message = e.to_string(),
        }
        // What an action has to say besides (a bar a range operation gave a signature).
        if let Some(note) = self.session.view_mut().note.take() {
            self.message = note;
        }
        let cursor = self.cursor();
        if cursor != cursor_before {
            self.reveal = true;
            self.sought += 1;
            // A recording is placed by where the transport is, so it is left alone. A jump
            // while playing is where playback now starts: Space returns there.
            if self.playing && !self.gliding && self.recording.is_none() {
                self.seek(cursor);
                self.play_origin = Some(cursor);
            }
        }
    }

    /// Reads the engine's peaks once and moves every track's meter on: an armed track
    /// shows the input channels it records from, any other its output.
    fn update_meters(&mut self, ctx: &egui::Context, now: f64) {
        let output = self.engine.take_track_peaks();
        self.update_costs();
        let input = self.engine.take_input_peaks();
        let recorded = |t: &moody_model::Track| records(t).then(|| t.props.input.unwrap_or(DEFAULT_INPUT));
        let all = self.session.project().tracks_flat().into_iter();
        let tracks: Vec<(TrackId, Option<Input>, usize)> =
            all.map(|(t, _)| (t.id, recorded(t), t.props.format.channels())).collect();
        self.meters.retain(|id, _| tracks.iter().any(|(t, ..)| t == id));
        for (id, armed, format) in tracks {
            let (is_input, channels, peaks) = match armed {
                Some(armed) => {
                    let at = |n: usize| input.get((armed.first as usize).saturating_sub(1) + n).copied().unwrap_or(0.0);
                    match armed.count {
                        1 => (true, 1, [at(0); 2]),
                        _ => (true, 2, [at(0), at(1)]),
                    }
                }
                None => {
                    let [l, r] = output.iter().find(|(t, _)| *t == id).map_or([0.0; 2], |(_, p)| *p);
                    // A mono track's one bar: its level after the fader, which the pan
                    // leaves on the nearer side.
                    let peaks = if format == 1 { [l.max(r); 2] } else { [l, r] };
                    (false, format, peaks)
                }
            };
            let meter = self.meters.entry(id).or_insert_with(|| Meter::new(is_input, channels, now));
            if !meter.is(is_input, channels) {
                *meter = Meter::new(is_input, channels, now);
            }
            meter.feed(peaks, now);
            // A header's clip mark stays lit until it is clicked.
            if meter.reading(now).clip {
                self.clipped.insert(id);
            }
        }
        self.clipped.retain(|id| self.meters.contains_key(id));
        self.master_meter.feed(self.engine.take_peak(), now);
        self.meter_at = now;
        self.meters_lit = self.meters.values().any(|m| m.lit(now)) || self.master_meter.lit(now);
        if self.meters_lit {
            self.repaint_moving_after(ctx, Duration::from_millis(33));
        }
    }

    /// What the meter on `track`'s header shows, when it has one.
    pub fn meter(&self, track: TrackId) -> Option<MeterReading> {
        self.meters.get(&track).map(|m| m.reading(self.meter_at))
    }

    /// Whether any meter shows something, so that the window keeps redrawing; when none
    /// does, the meters leave the window to sleep.
    pub fn meters_lit(&self) -> bool {
        self.meters_lit
    }

    /// How many bins of its waveform the recording on `track` has, once it has begun.
    pub fn live_bins(&self, track: TrackId) -> usize {
        self.live.iter().find(|w| w.track == track).map_or(0, LiveWave::bins)
    }

    /// Where the first frame of the recording on `track` is on the timeline.
    pub fn live_start(&self, track: TrackId) -> Option<f64> {
        self.live.iter().find(|w| w.track == track).and_then(|w| w.start)
    }

    /// Runs the simulated device (`Drive::Stepped`) on for `secs`, on this thread. Does
    /// nothing on any other device.
    pub fn advance_device(&mut self, secs: f64) {
        self.engine.advance(secs);
    }

    /// As `advance_device`, and returns what the simulated output played meanwhile:
    /// interleaved stereo at its rate.
    pub fn hear_device(&mut self, secs: f64) -> Vec<f32> {
        self.engine.advance_heard(secs)
    }

    /// Start-up work that should not delay the first frame.
    fn first_frames(&mut self) {
        if self.frames == 0 {
            self.mark("first frame");
        }
        // A plug-in's own start can hold this thread for seconds. Begun with the project it
        // did so before the system had put the first frames on screen: the window stood blank.
        if self.loads_held
            && self.startup_ms.is_some_and(|shown| self.started.elapsed().as_secs_f32() * 1000.0 - shown >= SHOWN_FIRST_MS)
        {
            self.loads_held = false;
            self.plugins.pause_loads(false);
        }
        // The frame after the one that did the work: that one has been shown by now.
        if self.frames == 2 {
            self.mark("shown");
            self.startup_ms = self.marks.last().map(|m| m.1);
            if std::env::var_os("MOODY_STARTUP").is_some() {
                let steps: Vec<String> = self.marks.iter().map(|(step, ms)| format!("{step} {ms:.0}")).collect();
                log::info!("start-up, ms: {}", steps.join(" · "));
            }
        }
        if self.frames == 1 {
            let paths = std::mem::take(&mut self.pending);
            let reaper = |p: &PathBuf| crate::rpp::is_reaper_project(p);
            match paths.iter().find(|p| Store::is_project(p)) {
                Some(project) => self.open(project),
                // A REAPER project opens in place of where the window starts, once brought over.
                None if paths.iter().all(reaper) => self.start_without_project(),
                None => {}
            }
            for path in paths.iter().filter(|p| !Store::is_project(p)) {
                match reaper(path) {
                    true => self.open_reaper(path),
                    false => self.import(path, 0.0, None),
                }
            }
            self.look_for_reports();
            self.mark("project");
            if self.audio {
                match self.engine.open() {
                    Ok(event) => self.note(&event),
                    Err(e) => self.message = format!("no audio output: {e}"),
                }
            }
            self.mark("audio");
        }
        self.frames += 1;
    }

    pub(crate) fn note(&mut self, event: &Event) {
        self.message = match event {
            // Said only when it is not one of the tries every second.
            Event::Opening if self.told_gone => return,
            Event::Opening => "opening the audio output…".into(),
            Event::InputFailed(why) => format!("no audio input: {why}"),
            Event::Opened { device, rate, channels } => {
                self.told_gone = false;
                format!("output: {device}, {rate} Hz, {channels} ch")
            }
            Event::Changed => {
                self.told_gone = true;
                match self.pause_lost() {
                    Some(what) => format!("the audio output went away; {what}"),
                    None => "the output device went away or changed; reopening".into(),
                }
            }
            Event::Failed(why) => {
                // Tried again every second: the status line says it stands, so say it once.
                if std::mem::replace(&mut self.told_gone, true) {
                    return;
                }
                format!("no audio output: {why}")
            }
            // The engine opens the input again by itself once it is back.
            Event::InputLost => match self.recording.is_some().then(|| self.pause_lost()).flatten() {
                Some(what) => format!("the audio input went away; {what}"),
                None => "the audio input went away".into(),
            },
            Event::InputOpened { device, rate, channels } => format!("input: {device}, {rate} Hz, {channels} ch"),
            Event::Broken => "the audio stopped after an internal error; save and restart Moody".into(),
        };
    }

    /// The audio stopped by itself (E-7): the playhead stays where the audio stopped, a
    /// recording ends keeping what came in, and the transport is paused; it does not start
    /// again by itself when a device is back. Says what it did, if anything.
    fn pause_lost(&mut self) -> Option<String> {
        if !self.playing && self.recording.is_none() {
            return None;
        }
        if self.playing {
            let pos = self.engine.pos();
            self.session.view_mut().cursor = pos;
            self.heard = (pos, Instant::now());
            self.hold_until = None;
        }
        let what = if self.recording.is_some() {
            self.finish_recording();
            "the recording so far was kept".to_string()
        } else {
            format!("paused at {}", self.position_text(self.cursor()).replace("   ", " · "))
        };
        self.engine.stop();
        self.playing = false;
        Some(what)
    }

    /// Whether the output is gone and Moody is waiting for a device.
    fn output_missing(&self) -> bool {
        self.audio && self.engine.output_missing()
    }

    /// Keeps the engine and the playhead in step with the session.
    fn sync(&mut self, ctx: &egui::Context) {
        let events = self.engine.tick();
        // A lost output takes the input with it; the output says what happened.
        let output_gone = events.contains(&Event::Changed);
        for event in events.iter().filter(|e| !(output_gone && **e == Event::InputLost)) {
            self.note(event);
        }
        self.tick_plugins(ctx);
        for loaded in self.loader.take() {
            let Err(loaded) = self.take_frozen(loaded) else { continue };
            let Err(loaded) = self.take_rendered(loaded) else { continue };
            if let Err(loaded) = self.take_flattened(loaded) {
                self.take_loaded(loaded);
            }
        }
        for (id, analysis) in self.analyser.take() {
            self.session.set_analysis(id, analysis);
        }
        // A take that came in during a drag is fitted to its attacks and matched to what it
        // replaced once it is let go (R-10, R-11).
        self.session.settle_takes();
        // What a fit that waited for the analysis did, or why it did nothing (R-12).
        if let Some(note) = self.session.view_mut().note.take() {
            self.message = note;
        }
        self.tick_pitch();
        if self.analyser.waiting > 0 {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        self.tick_media(ctx);
        self.tick_imports(ctx);
        self.tick_projects(ctx);
        // A file or a stretch's plan that comes in is played from the next tick on.
        if self.loader.waiting > 0 || self.engine.planning() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
        if let Some(title) = self.title.take() {
            let title = if title.is_empty() { "Moody".to_string() } else { format!("{title} — Moody") };
            self.window_title = title.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
        if std::mem::take(&mut self.full_screen_asked) {
            // The window's own word on where it is: the green button changes it too.
            let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
        }
        let now = ctx.input(|i| i.time);
        self.autosave(now);
        self.keep_view(now, false);
        self.watch_keymap(now);
        self.watch_macros(now);
        self.watch_device_maps(now);
        self.watch_track_presets(now);
        self.watch_config(now);
        self.watch_comments(ctx, now);
        self.tick_outside(ctx);
        let drum_maps = self.drum_maps_dir();
        self.editor.maps.watch(&drum_maps, now);
        self.editor.maps.sync_kits(self.session.project());
        if self.measuring.as_ref().is_some_and(|m| Instant::now() >= m.until) {
            self.finish_measuring();
        }
        if self.measuring.is_some() {
            // The engine has the probe; the project comes back when it is done.
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        // Recordings are placed with the measured round trip of the devices in use.
        let pair = self.device_pair();
        if pair != self.latency_pair && self.recording.is_none() {
            self.engine.set_round_trip(pair.as_ref().and_then(|p| self.machine.round_trip(p)));
            self.latency_pair = pair;
        }
        self.engine.set_record_mute(record_mutes(self.recording.as_ref()));
        let monitors = monitors(self.settings.text("monitoring"), &self.armed(), self.recording.as_ref());
        self.engine.set_monitors(monitors);
        let capture =
            self.armed().into_iter().map(|t| CaptureSpec { track: t.id, input: t.props.input.unwrap_or(DEFAULT_INPUT) });
        self.engine.set_capture(self.settings.num("capture_minutes") * 60.0, capture.collect());
        self.sync_midi();
        // What is played while stopped is captured at the playhead, which the stopped
        // transport does not follow.
        self.engine.set_playhead(self.cursor());
        // The loop is the range, else the whole song; a recording keeps the one it began
        // with, or none.
        let wanted = match &self.recording {
            Some(recording) => recording.looped,
            None => self.loop_span(),
        };
        if wanted != self.loop_sent {
            self.engine.set_loop(wanted);
            self.loop_sent = wanted;
        }
        self.sync_route();
        let audition = self.session.view().audition;
        if audition != self.takes.audition_sent {
            self.engine.set_audition(audition);
            self.takes.audition_sent = audition;
        }
        if self.synced != Some(self.session.revision()) {
            match self.heard_project() {
                Some(heard) => self.engine.set_project(&heard, &self.media),
                None => self.engine.set_project(self.session.project(), &self.media),
            }
            self.synced = Some(self.session.revision());
            // The input is open while a track is armed, so that `R` records at once.
            let armed = !self.armed().is_empty();
            if self.audio && armed != self.input_wanted && self.recording.is_none() {
                self.input_wanted = armed;
                if !armed {
                    self.engine.close_input();
                } else if let Err(e) = self.engine.open_input() {
                    self.message = format!("no audio input: {e}");
                }
            }
        }
        if self.engine.input().is_some() {
            // The level falls back slowly enough to read.
            self.input_peak = self.engine.take_input_peak().max(self.input_peak * 0.9);
            self.repaint_moving_after(ctx, Duration::from_millis(50));
        }
        let window_now = ctx.input(|i| i.time);
        self.update_meters(ctx, window_now);
        self.tick_automation();
        if self.recording.is_some() {
            self.read_live();
            self.read_live_midi();
        }
        let (peaks, waiting) = (&self.peaks, self.loader.waiting);
        self.live.retain(|w| w.ended.is_none_or(|(source, ..)| waiting > 0 && !peaks.contains_key(&source)));
        if self.playing && !self.gliding {
            let now = Instant::now();
            if self.hold_until.is_some_and(|until| now >= until) {
                self.hold_until = None;
            }
            let pos = self.engine.pos();
            if self.hold_until.is_none() && pos != self.heard.0 {
                self.heard = (pos, now);
            }
            let shown = self.heard.0 + now.duration_since(self.heard.1).as_secs_f64().min(0.05);
            self.session.view_mut().cursor = shown;
            self.follow_route();
            self.repaint_moving(ctx);
        } else if self.playing {
            self.repaint_moving(ctx);
        } else {
            // Device changes are noticed in `tick`, so keep ticking while idle.
            self.repaint_idle(ctx);
        }
        self.follow_recording(ctx);
        self.arm_the_selected();
    }

    /// A tap on the tempo (`tempo.tap`): from the second of a run on, the tempo point that
    /// is picked in the tempo lane, or else holds at the playhead, is set to the taps' pace, in
    /// whole beats a minute. A run ends after two seconds without a tap, and is one undo step however many taps it had.
    pub(crate) fn tap_tempo(&mut self, now: f64) {
        const RUN: f64 = 2.0;
        if self.taps.last().is_some_and(|last| now - last > RUN) {
            self.taps.clear();
            self.tap_set = false;
        }
        self.taps.push(now);
        if self.taps.len() > 8 {
            self.taps.remove(0);
        }
        let (Some(first), n) = (self.taps.first().copied(), self.taps.len()) else { return };
        if n < 2 || now <= first {
            return;
        }
        let range = moody_model::BPM_RANGE;
        let bpm = (60.0 * (n - 1) as f64 / (now - first)).round().clamp(*range.start(), *range.end());
        let tempo = self.tempo();
        // The point whose value is being typed or that is picked in the tempo lane; else
        // the one that holds at the playhead.
        let picked = self.lane.tapped().and_then(|beat| tempo.points().iter().find(|p| p.beat == beat).copied());
        let beat = tempo.beat_at(self.cursor());
        let held = || tempo.points().iter().rfind(|p| p.beat <= beat + 1e-9).or(tempo.points().first()).copied();
        let Some(point) = picked.or_else(held) else { return };
        if self.tap_set && self.session.undo_title() == Some("Set tempo") {
            self.act("edit.undo", Value::Null);
        }
        let at_bar = tempo.bar_at(point.beat).0 + 1;
        self.act("tempo.set", json!({ "bpm": bpm, "at_bar": at_bar, "ramp": point.ramp, "per_second": point.per_second }));
        self.tap_set = true;
        self.lane.show_tapped(bpm);
    }
}

#[cfg(target_os = "macos")]
impl App {
    /// Runs what was chosen in the menu bar and brings the bar up to date. Only the real
    /// window comes here; tests build frames without it.
    fn menu_bar(&mut self, ctx: &egui::Context) {
        if self.bar.is_none() {
            self.bar = crate::menubar::Bar::new(ctx);
        }
        let chosen = self.bar.as_mut().map(|bar| bar.chosen()).unwrap_or_default();
        for id in chosen {
            self.run_menu(id);
        }
        let menus = self.menus();
        if let Some(bar) = &mut self.bar {
            bar.sync(menus);
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        self.menu_bar(ui.ctx());
        self.frame(ui);
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.pinch.add_to(raw);
    }

    fn on_exit(&mut self) {
        self.pinch.stop();
        self.finish_recording();
        if self.session.dirty() {
            self.write();
        }
        self.quitting();
        self.keep_view(0.0, true);
        self.lock = None;
    }
}

/// Where things are on screen, for tests that drive the window with a simulated pointer.
#[derive(Clone, Debug)]
pub struct Layout {
    /// The area the track lanes are drawn in; the headers are to its left, and above it
    /// are the Tempo, Signature and Sections lanes and the ruler.
    pub lanes: egui::Rect,
    /// Where an `⌥`-click would cut, while the pointer is on what it cuts: the
    /// time the line under it shows.
    pub split: Option<f64>,
    pub ruler: egui::Rect,
    pub sections: egui::Rect,
    /// The Comments lane (`comments.rs`).
    pub comments: egui::Rect,
    pub signatures: egui::Rect,
    pub keys: egui::Rect,
    pub tempo: egui::Rect,
    /// A hidden lane has no height. The eye on the label of each lane shown, which hides it,
    /// drawn while the pointer is on the label.
    pub lane_eyes: Vec<(crate::lanes::GlobalLane, egui::Rect)>,
    /// The corner above the headers that says how many lanes are hidden, while any are.
    pub hidden_lanes: Option<egui::Rect>,
    /// Points per second.
    pub pps: f64,
    /// The top bar's button of the inspector, at its left edge above the left zone.
    pub inspector_button: egui::Rect,
    pub track_list_button: egui::Rect,
    /// Every part of the top bar.
    pub bar: crate::topbar::BarLayout,
    /// The time at the left edge of the lanes.
    pub scroll_t: f64,
    /// How far down the rows the lanes are scrolled, points.
    pub scroll_y: f32,
    pub track_h: f32,
    /// Where each shown track's own row is, from the top of the lanes before scrolling:
    /// its top and its height, which is `track_h` unless the track has one of its own.
    pub rows: Vec<(f32, f32)>,
    /// The height of a take's row under its track.
    pub sub_h: f32,
    /// The height of all tracks together, take rows and the empty row under them included.
    pub rows_height: f32,
    /// Where the markers of the time range's start and end are in the ruler, when there is
    /// a range: the points to press on.
    pub range_markers: Option<(egui::Pos2, egui::Pos2)>,
    /// Where the parts of each shown track's header are, as `rows`.
    pub headers: Vec<crate::timeline::HeaderLayout>,
    /// The headers outlined for a route: amber where the track pointed at sends to, green
    /// where it gets a send from.
    pub routed: Vec<(moody_model::TrackId, crate::timeline::Routed)>,
    /// Where each automation row shown is, in the order of the tracks (X-7).
    pub automation: Vec<crate::timeline::AutoRowLayout>,
    /// The row under each track's automation rows where one is added, while they show.
    pub automation_adds: Vec<crate::timeline::AutoAddLayout>,
    /// Where each take row shown is, in the order of the tracks, the empty one left out.
    pub take_rows: Vec<crate::takes::TakeRowLayout>,
    /// The foot of the track list, while tracks are hidden or a visibility set is shown
    /// (T-10, T-8): a click on it shows them all.
    pub foot: Option<egui::Rect>,
    /// The master's and the monitor's rows, pinned under the tracks' headers; none in a
    /// timeline too short for them.
    pub pinned: Option<crate::timeline::PinnedLayout>,
    /// Where the Editor's parts are, while the lower zone shows it.
    pub editor: Option<crate::editor::EditorLayout>,
    /// The status line at the foot of the window, and where it says what plays and what
    /// is recorded from: a click on either opens the settings window on Audio.
    pub status: egui::Rect,
    /// The status line's buttons of the mixer and the Editor.
    pub status_mixer: Option<egui::Rect>,
    pub status_editor: Option<egui::Rect>,
    pub status_output: Option<egui::Rect>,
    pub status_input: Option<egui::Rect>,
    /// The DSP load, the capture and the dropouts, while they are drawn.
    pub status_load: Option<egui::Rect>,
    pub status_capture: Option<egui::Rect>,
    pub status_dropouts: Option<egui::Rect>,
    /// Every piece of the status line drawn, by its name ("plugins", "undo", "load", …),
    /// left to right.
    pub status_pieces: Vec<(&'static str, egui::Rect)>,
}

impl Layout {
    /// Where the status line's piece named `id` is, while it is drawn.
    pub fn status_piece(&self, id: &str) -> Option<egui::Rect> {
        self.status_pieces.iter().find(|(piece, _)| *piece == id).map(|(_, rect)| *rect)
    }
}

impl App {
    /// Builds one frame of the whole window.
    /// What a press with the keys held would do where the pointer rests, shown beside it
    /// (`kit::pencil`), as the last frame found it.
    pub fn pencil(&self) -> Option<crate::Pencil> {
        self.pencil.map(|(_, does)| does)
    }

    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        let frame_start = Instant::now();
        let loading = self.loader.waiting > 0;
        crate::scroll::new_frame(ctx);
        self.hand.read(ctx);
        // A tap or a scroll on the trackpad while it plays drums is not the pointer's.
        let busy = self.trackpad_frame(ctx.input(|i| i.focused), ctx.input(|i| i.time));
        self.hand.trackpad_busy(busy);
        self.pencil = None;
        if std::mem::take(&mut self.visuals_stale) {
            ctx.set_visuals(self.theme.visuals());
        }
        self.first_frames();
        self.share_settings();
        self.share_author();
        self.poll_assistant();
        self.poll_reports(ctx);
        self.updates_frame(ctx);
        if self.assistant.waiting() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.sync(ctx);
        // Nothing here is worked by keyboard focus, and Tab must not hand it to a label
        // of the top bar, where Space and Enter would then press it.
        ctx.memory_mut(|memory| {
            if let Some(focused) = memory.focused() {
                memory.surrender_focus(focused);
            }
        });
        self.panel_windows_begin(ctx);
        self.keys(ctx);
        self.panel_windows_after_keys(ctx);
        self.fx_list_pointer();
        self.io_list_pointer();
        self.colour_picker_pointer();
        self.updates_pointer();
        self.conversation_pointer();
        self.comment_list_pointer();
        self.properties_pointer();
        self.replace_window_pointer();
        self.fx_windows_pointer(ctx);
        self.tasks_inside(ctx);
        if self.shuttle != 0.0 || self.frames < 3 {
            ctx.request_repaint();
        }

        if self.title_bar_shown(ctx) {
            egui::Panel::top("title")
                .exact_size(crate::titlebar::HEIGHT)
                .resizable(false)
                .frame(egui::Frame::new().fill(self.theme.panel))
                .show(ui, |ui| self.title_bar(ui));
        }
        egui::Panel::top("bar")
            .exact_size(crate::topbar::HEIGHT)
            .resizable(false)
            .frame(egui::Frame::new().fill(self.theme.panel))
            .show(ui, |ui| self.top_bar(ui));
        let status = egui::Panel::bottom("status")
            .exact_size(crate::kit::status::HEIGHT)
            .resizable(false)
            .frame(egui::Frame::new().fill(self.theme.panel))
            .show(ui, |ui| self.status_line(ui));
        self.status = status.response.rect;
        // Only the panel shown has a place this frame.
        self.zone.clear();
        if let Some(lower) = self.lower {
            let h = self.lower_height(ctx.content_rect().height());
            egui::Panel::bottom("lower")
                .exact_size(h)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(self.theme.bg))
                .show(ui, |ui| self.lower_panel(ui, lower));
        }
        // The left zone lies beside the timeline, between the top bar and the lower zone.
        if let Some(shows) = self.inspector.shows {
            egui::Panel::left("left")
                .exact_size(crate::inspector::WIDTH)
                .resizable(false)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(self.theme.panel))
                .show(ui, |ui| match shows {
                    crate::inspector::Left::Inspector => self.inspector_ui(ui),
                    crate::inspector::Left::Tracks => self.track_list_ui(ui),
                });
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(self.theme.bg)).show(ui, |ui| {
            self.timeline(ui);
            self.show_tip(ui);
            if let Some((tip, does)) = self.pencil {
                let layer = egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("pencil"));
                crate::kit::pencil::badge(&ui.ctx().layer_painter(layer), &self.theme, tip, does);
            }
        });
        self.fx_windows_ui(ctx);
        self.fx_list_ui(ctx);
        self.replace_window_ui(ctx);
        self.io_list_ui(ctx);
        self.colour_picker_ui(ctx);
        self.comment_list_ui(ctx);
        self.conversation_ui(ctx);
        // A palette opened from a pedal board's window is drawn there.
        if self.out.palette_in.is_none() {
            self.palette_ui(ctx);
        }
        self.settings_ui(ctx);
        self.about_ui(ctx);
        self.feedback_ui(ctx);
        self.updates_ui(ctx);
        self.properties_ui(ctx);
        // A menu opened in a panel's window is drawn there.
        if self.out.menu_in.is_none() {
            self.context_ui(ctx);
        }
        self.press_is_placed();
        self.panel_windows_ui(ctx);
        // An edit made this frame should be heard without waiting for the next one.
        self.sync(ctx);
        self.journal_changes();
        self.write_comments();

        // The frame that opened the project is built; what follows until "shown" is its
        // painting and the wait for the screen.
        if self.frames == 2 && self.startup_ms.is_none() {
            self.mark("built");
        }
        let cpu_ms = frame_start.elapsed().as_secs_f32() * 1000.0;
        self.cpu_ms = self.cpu_ms * 0.9 + cpu_ms * 0.1;
        self.watch_loading(cpu_ms, loading);
    }
}

/// The frames drawn while a project's audio loads (`MOODY_STARTUP`).
#[derive(Default)]
struct LoadFrames {
    frames: u32,
    slow: u32,
    longest_ms: f32,
}

impl App {
    /// Counts the frames while the opened project's files load, and says how they went once
    /// they are all in: a slow frame is one the window stalls on.
    fn watch_loading(&mut self, cpu_ms: f32, loading: bool) {
        const SLOW_MS: f32 = 50.0;
        let Some(watch) = &mut self.load_frames else { return };
        if self.frames < 2 {
            return;
        }
        // A frame that began with files out counts: the last of them is taken in it.
        if loading {
            watch.frames += 1;
            watch.slow += u32::from(cpu_ms >= SLOW_MS);
            watch.longest_ms = watch.longest_ms.max(cpu_ms);
        }
        if self.loader.waiting > 0 {
            return;
        }
        if watch.frames > 0 {
            let ms = self.started.elapsed().as_secs_f32() * 1000.0;
            log::info!(
                "audio loaded by {ms:.0} ms: {} frames meanwhile, {} of {SLOW_MS:.0} ms or more, the longest {:.0} ms",
                watch.frames,
                watch.slow,
                watch.longest_ms
            );
        }
        self.load_frames = None;
    }
}

/// When the file at `path` was last changed; None when it is not there.
fn mtime(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|file| file.modified()).ok()
}

/// The load in the status line; its piece keeps the room of 100%.
fn load_text(share: f64) -> String {
    format!("{:.0}%", (share * 100.0).clamp(0.0, 999.0))
}

/// The least room the message keeps before the status line's pieces give way.
const MESSAGE_LEAST: f32 = 200.0;

#[cfg(test)]
mod record_mute_tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn tracks_being_recorded_are_silent_from_the_punch_in_until_the_recording_is_stopped() {
        let tracks = vec![TrackId::new(), TrackId::new()];
        let punch = Punch { start: 2.0, from: 4.0, to: Some(8.0) };
        let mut recording = Recording {
            punch,
            tracks: tracks.clone(),
            midi: Vec::new(),
            tail: None,
            looped: None,
            wrapped: false,
            last_pos: 0.0,
        };
        let want = |until| tracks.iter().map(|t| RecordMute { track: *t, from: 4.0, until }).collect::<Vec<_>>();
        assert_eq!(record_mutes(Some(&recording)), want(Some(8.0)));
        recording.punch.to = None;
        assert_eq!(record_mutes(Some(&recording)), want(None), "open-ended without a range");
        recording.tail = Some((Instant::now(), 9.0));
        assert!(record_mutes(Some(&recording)).is_empty(), "the post-roll is heard");
        assert!(record_mutes(None).is_empty());
    }

    #[test]
    fn a_take_that_looks_empty_is_said_to_be_quiet_or_silent() {
        assert_eq!(take_level(0.5), "peak -6.0 dB");
        assert_eq!(take_level(0.016), "a quiet take: peak -36 dB (turn the input's gain up)");
        assert_eq!(take_level(0.0), "the input gave only silence");
    }
}
