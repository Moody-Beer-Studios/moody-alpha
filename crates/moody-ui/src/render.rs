//! The Render panel (N-1, N-2; DESIGN §13), in the lower zone with `⌘3`: the matrix of
//! sources (the master, then the track tree) over ranges (the song, the selection, each
//! section), every tick a file; how the files are made; their names as the pattern gives
//! them, before anything is written; presets; and the jobs, each with its progress, a way
//! to stop it and, once done, its files with a way to show each in the Finder.
//!
//! What is ticked and set here is view state: it is not the document, not undone, and a
//! preset is how it is kept. Rendering runs in the background (`RenderTask`) from a
//! snapshot of the project, so nothing here waits for it and edits made meanwhile do not
//! change it. Everything the panel starts is a command, so the palette, the menus and keys
//! reach it too.

use crate::app::App;
use crate::field::{TextField, Typed};
use crate::gestures::Kind;
use crate::gestures::panels as places;
use crate::palette::Choice;
use crate::panel::{self, BUTTON_H, Lower};
use crate::scroll::{self, Spans};
use crate::theme::tint;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use moody_engine::render::{
    BITRATES, Channels, Depth, FileResult, Format, Instances, MidiFiles, Normalize, Outcome, Place, Preset, RATES, RangeSpec,
    Reading, Scope, Settings, SourceSpec, TOKENS, Wave, file_names, global_presets_dir, output_dir, prepare, presets_in,
    project_presets_dir, project_rate, today, unknown_tokens,
};
pub use moody_engine::render::{Range, Source};
use moody_model::TrackId;
use moody_plugins::RenderTask;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Duration;

const GAP: f32 = 6.0;
const ROW_H: f32 = 22.0;
const HEAD_H: f32 = 26.0;
const NAME_W: f32 = 180.0;
const COLUMN_W: f32 = 84.0;
const TICK: f32 = 14.0;
const INDENT: f32 = 12.0;
const SETTINGS_W: f32 = 300.0;
const OUTPUT_W: f32 = 360.0;
const LINE_H: f32 = 18.0;
const BAR_H: f32 = 6.0;
/// A file's waveform in the list of jobs.
const WAVE_H: f32 = 26.0;
/// How many finished jobs stay listed.
const KEEP_JOBS: usize = 4;

/// What a button of the settings sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Format(Format),
    Bits(Depth),
    /// An MP3's bitrate, kbps: in place of Bits while MP3 is chosen.
    Bitrate(u32),
    Rate(Option<u32>),
    Dither(Option<bool>),
    TailAuto,
    Through(bool),
    Channels(Channels),
    Midi(MidiFiles),
    Plugins(Instances),
    /// Whether stems keep their own fx.
    StemFx(bool),
    /// Off, to a peak or to a loudness: the kind only, the target is typed.
    Normalize(Normalize),
    /// Each file to the target by itself, or the stems of a range as a set.
    NormalizeEach(bool),
}

/// A field typed into in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Pattern,
    Tail,
    /// What Normalize brings the files to: dBTP or LUFS.
    Target,
}

/// A job started from the panel or a command.
pub(crate) struct JobView {
    pub label: String,
    pub task: RenderTask,
    /// Files that could not even start (no selection, an empty song), with why.
    pub early: Vec<FileResult>,
    /// Said in the status line when it ended.
    told: bool,
}

impl JobView {
    /// How each file ended so far: those that could not start, then the job's.
    pub fn results(&self) -> Vec<FileResult> {
        self.early.iter().cloned().chain(self.task.results().iter().flatten().cloned()).collect()
    }

    pub fn files(&self) -> usize {
        self.early.len() + self.task.files().len()
    }

    /// Its files as its list shows them: those that ended, and those being written, with
    /// their waveforms as far as they are (the progress, #renders).
    fn lines(&self) -> Vec<FileLine> {
        let mut out: Vec<FileLine> =
            self.early.iter().map(|r| FileLine { name: r.name.clone(), result: Some(r.clone()), wave: None }).collect();
        for (n, (name, _)) in self.task.files().iter().enumerate() {
            let result = self.task.results().get(n).cloned().flatten();
            let wave = self.task.wave(n);
            if result.is_none() && wave.is_none() {
                continue;
            }
            let name = result.as_ref().map_or_else(|| name.clone(), |r| r.name.clone());
            out.push(FileLine { name, result, wave });
        }
        out
    }
}

/// A file in a job's list: how it ended, once it has, and its waveform when it has one.
struct FileLine {
    name: String,
    result: Option<FileResult>,
    wave: Option<Wave>,
}

impl FileLine {
    /// How tall its line is: its name, then its waveform and what it measured under it.
    fn height(&self) -> f32 {
        if self.wave.is_some() { LINE_H + WAVE_H + 2.0 + LINE_H } else { LINE_H }
    }
}

/// Seconds of sound a second, as a job's line says it.
fn speed_text(speed: f64) -> String {
    if speed >= 10.0 { format!("{speed:.0}× real time") } else { format!("{speed:.1}× real time") }
}

/// The panel's state: view state, kept for the session.
pub(crate) struct RenderPanel {
    pub ticks: BTreeSet<(Source, Range)>,
    pub settings: Settings,
    /// The preset last loaded or saved.
    pub preset: Option<String>,
    pub editing: Option<(Field, TextField)>,
    pub jobs: Vec<JobView>,
    scroll: egui::Vec2,
    /// How far the list of jobs, and of the names to be written, are scrolled.
    jobs_scroll: f32,
    preview_scroll: f32,
    settings_scroll: f32,
    /// A button that opens the palette, pressed: it opens on the release, as the palette
    /// closes on a press outside it.
    asking: Option<(&'static str, Rect)>,
    /// The files asked to be shown in the Finder, latest last.
    pub revealed: Vec<PathBuf>,
    /// The project folder the ticks and settings are of, and what of them is in its
    /// `.moody/render.toml`: they are kept there as they change.
    kept_for: Option<PathBuf>,
    kept: Option<(BTreeSet<(Source, Range)>, Settings)>,
    /// A quit was held back once because a render was running: the next one goes through.
    quit_held: bool,
    /// An export of MIDI waiting for the chooser: its label and cells, and where the chosen
    /// folder is handed over.
    export: Option<(String, Vec<(Source, Range)>)>,
    picked: std::rc::Rc<std::cell::RefCell<Option<PathBuf>>>,
    ctx: Option<egui::Context>,
}

/// A name the panel shows before it is written, and why it is not the one the pattern
/// gave, when it is not.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub name: String,
    pub note: Option<String>,
}

impl Default for RenderPanel {
    fn default() -> Self {
        RenderPanel {
            ticks: [(Source::Master, Range::Song)].into(),
            settings: Settings::default(),
            preset: None,
            editing: None,
            jobs: Vec::new(),
            scroll: egui::Vec2::ZERO,
            jobs_scroll: 0.0,
            preview_scroll: 0.0,
            settings_scroll: 0.0,
            asking: None,
            revealed: Vec::new(),
            kept_for: None,
            kept: None,
            quit_held: false,
            export: None,
            picked: Default::default(),
            ctx: None,
        }
    }
}

/// Where the panel's parts are, for drawing, the pointer, and tests.
#[derive(Clone, Debug)]
pub struct RenderLayout {
    pub zone: Rect,
    pub grip: Rect,
    /// The matrix: its area, each column's head and each row's name, then the ticks.
    pub matrix: Rect,
    pub columns: Vec<(Range, Rect)>,
    pub rows: Vec<(Source, usize, Rect)>,
    pub cells: Vec<((Source, Range), Rect)>,
    /// The settings and how tall their rows are together: those that do not fit scroll.
    pub settings: Rect,
    pub settings_h: f32,
    pub buttons: Vec<(Control, Rect)>,
    pub fields: Vec<(Field, Rect)>,
    pub load: Rect,
    pub save: Rect,
    pub output: Rect,
    pub render: Rect,
    /// The names of the files that will be written: the folder's line on top, then a line
    /// per name in sight (by its place in `render_preview`) within `names_area`, where they
    /// scroll; `names_h` is how tall they are all together.
    pub preview: Rect,
    pub names: Vec<(usize, Rect)>,
    pub names_area: Rect,
    pub names_h: f32,
    /// Where the jobs are, where their lines scroll, and how tall those are together.
    pub jobs_area: Rect,
    pub jobs_list: Rect,
    pub jobs_h: f32,
    /// Each job, newest first: its head with the bar, and its cancel while it runs;
    /// nothing for a head scrolled out of sight.
    pub jobs: Vec<(Rect, Option<Rect>)>,
    /// The lines in sight of the jobs: the job (in the order they began), the file (None
    /// for its head) and where.
    pub job_lines: Vec<(usize, Option<usize>, Rect)>,
    /// The files written in sight, with the place to click to show each in the Finder.
    pub files: Vec<(PathBuf, Rect)>,
}

impl RenderLayout {
    fn empty(zone: Rect) -> Self {
        let none = Rect::NOTHING;
        RenderLayout {
            zone,
            grip: none,
            matrix: none,
            columns: Vec::new(),
            rows: Vec::new(),
            cells: Vec::new(),
            settings: none,
            settings_h: 0.0,
            buttons: Vec::new(),
            fields: Vec::new(),
            load: none,
            save: none,
            output: none,
            render: none,
            preview: none,
            names: Vec::new(),
            names_area: none,
            names_h: 0.0,
            jobs_area: none,
            jobs_list: none,
            jobs_h: 0.0,
            jobs: Vec::new(),
            job_lines: Vec::new(),
            files: Vec::new(),
        }
    }

    pub fn cell(&self, source: Source, range: Range) -> Option<Rect> {
        self.cells.iter().find(|(c, _)| *c == (source, range)).map(|(_, r)| *r)
    }

    pub fn button(&self, control: Control) -> Option<Rect> {
        self.buttons.iter().find(|(c, _)| *c == control).map(|(_, r)| *r)
    }

    pub fn field(&self, field: Field) -> Option<Rect> {
        self.fields.iter().find(|(f, _)| *f == field).map(|(_, r)| *r)
    }

    pub fn row(&self, source: Source) -> Option<Rect> {
        self.rows.iter().find(|(s, ..)| *s == source).map(|(_, _, r)| *r)
    }

    pub fn column(&self, range: Range) -> Option<Rect> {
        self.columns.iter().find(|(r, _)| *r == range).map(|(_, r)| *r)
    }
}

/// The rows of the settings: a label and its buttons. MP3 has a Bitrate row in place of
/// Bits, no Dither (it takes the float mix) and no rate above 48k; `project` is the rate
/// the project renders at, which an MP3 may only hold halved. Normalized, with `stems`
/// ticked, a row says whether they are brought to the target as a set.
fn setting_rows(settings: &Settings, project: u32, with_stems: bool) -> Vec<(&'static str, Vec<(Control, String)>)> {
    let mp3 = settings.format == Format::Mp3;
    let format = Format::ALL.into_iter().map(|f| (Control::Format(f), f.title().to_string())).collect();
    let bits = Depth::ALL
        .into_iter()
        .filter(|d| settings.format.depths().contains(d))
        .map(|d| (Control::Bits(d), if d == Depth::Float32 { "32 float".into() } else { d.bits().to_string() }))
        .collect();
    let bitrates = BITRATES.into_iter().map(|b| (Control::Bitrate(b), b.to_string())).collect();
    let rate_text = |r: u32| if r.is_multiple_of(1000) { format!("{}k", r / 1000) } else { format!("{}k", r as f64 / 1000.0) };
    let held = settings.format.rate_for(project);
    let own = if held == project { "Project".to_string() } else { format!("Project ({})", rate_text(held)) };
    let rate = std::iter::once((Control::Rate(None), own))
        .chain(RATES.into_iter().filter(|&r| settings.format.rate_for(r) == r).map(|r| (Control::Rate(Some(r)), rate_text(r))))
        .collect();
    let dither = [(None, "Auto"), (Some(true), "On"), (Some(false), "Off")]
        .into_iter()
        .map(|(d, t)| (Control::Dither(d), t.to_string()))
        .collect();
    let stems = vec![(Control::Through(false), "Before master".into()), (Control::Through(true), "Through master".into())];
    let channels =
        vec![(Control::Channels(Channels::Stereo), "Stereo".into()), (Control::Channels(Channels::Mono), "Mono".into())];
    let midi = vec![
        (Control::Midi(MidiFiles::No), "No .mid".into()),
        (Control::Midi(MidiFiles::Also), "Also .mid".into()),
        (Control::Midi(MidiFiles::Only), "Only .mid".into()),
    ];
    let plugins = vec![
        (Control::Plugins(Instances::Playing), "Reuse playing".into()),
        (Control::Plugins(Instances::Own), "Own copies".into()),
    ];
    let mut rows = vec![("Format", format), if mp3 { ("Bitrate", bitrates) } else { ("Bits", bits) }, ("Rate", rate)];
    if !mp3 {
        rows.push(("Dither", dither));
    }
    rows.extend([("Stems", stems), ("Channels", channels), ("MIDI", midi), ("Plug-ins", plugins)]);
    rows.push(("Stem fx", vec![(Control::StemFx(true), "On".into()), (Control::StemFx(false), "Off".into())]));
    let normalize = [
        (Normalize::Off, "Off"),
        (Normalize::Peak(Normalize::PEAK), "Peak"),
        (Normalize::Loudness(Normalize::LOUDNESS), "Loudness"),
    ];
    rows.push(("Normalize", normalize.into_iter().map(|(n, t)| (Control::Normalize(n), t.to_string())).collect()));
    if settings.normalize != Normalize::Off && with_stems {
        let each =
            vec![(Control::NormalizeEach(false), "Stems as a set".into()), (Control::NormalizeEach(true), "Each file".into())];
        rows.push(("", each));
    }
    rows
}

/// Whether `control` is what the settings hold.
fn chosen(settings: &Settings, control: Control) -> bool {
    match control {
        Control::Format(f) => settings.format == f,
        Control::Bits(d) => settings.depth_for_format() == d,
        Control::Bitrate(b) => settings.bitrate == b,
        // A rate an MP3 cannot hold is rendered halved: that one is lit.
        Control::Rate(r) => settings.rate.map(|x| settings.format.rate_for(x)) == r,
        Control::Dither(d) => settings.dither == d,
        Control::TailAuto => settings.tail.is_none(),
        Control::Through(t) => settings.through_master == t,
        Control::Channels(c) => settings.channels == c,
        Control::Midi(m) => settings.midi == m,
        Control::Plugins(i) => settings.plugins == i,
        Control::StemFx(on) => settings.stem_fx == on,
        Control::Normalize(n) => std::mem::discriminant(&settings.normalize) == std::mem::discriminant(&n),
        Control::NormalizeEach(each) => settings.normalize_each == each,
    }
}

/// The normalize target as the field shows it, and its unit.
fn target_text(normalize: Normalize) -> (String, &'static str) {
    match normalize {
        Normalize::Peak(db) => (format!("{db:.1}"), "dBTP"),
        Normalize::Loudness(db) => (format!("{db:.1}"), "LUFS"),
        Normalize::Off => (String::new(), ""),
    }
}

/// Seconds as m:ss.
fn mss(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Where a file clipped, "2 clips: 0:12, 1:34" (three times at most); none when it did not.
fn clips_text(wave: &Wave) -> Option<String> {
    let clips = wave.clips();
    if clips.is_empty() {
        return None;
    }
    let s = if clips.len() == 1 { "" } else { "s" };
    let at: Vec<String> = clips.iter().take(3).map(|c| mss(c.from)).collect();
    let more = if clips.len() > 3 { "…" } else { "" };
    Some(format!("{} clip{s}: {}{more}", clips.len(), at.join(", ")))
}

/// A cell as a preset names it: by name, and with `ids` by id first too.
fn spec_of(scope: &Scope, (source, range): (Source, Range), ids: bool) -> (SourceSpec, RangeSpec) {
    let source = match source {
        Source::Master => SourceSpec::Master,
        Source::Track(id) => SourceSpec::Track(scope.source_name(source).unwrap_or_default(), ids.then_some(id)),
    };
    let range = match range {
        Range::Song => RangeSpec::Song,
        Range::Selection => RangeSpec::Selection,
        Range::Section(id) => RangeSpec::Section(scope.range_name(range).unwrap_or_default(), ids.then_some(id)),
        Range::Arrangement(id) => RangeSpec::Arrangement(scope.range_name(range).unwrap_or_default(), ids.then_some(id)),
    };
    (source, range)
}

/// The cells `preset` ticks in `scope`, leaving out those that are not there any more,
/// where `cells_in` would refuse them all.
fn resolve_each(preset: &Preset, scope: &Scope) -> BTreeSet<(Source, Range)> {
    let mut out = BTreeSet::new();
    let product = preset.sources.iter().flat_map(|s| preset.ranges.iter().map(move |r| (s, r)));
    for (s, r) in product.chain(preset.cells.iter().map(|(s, r)| (s, r))) {
        if let (Ok(sources), Ok(ranges)) = (s.resolve(scope), r.resolve(scope)) {
            out.extend(sources.into_iter().flat_map(|s| ranges.iter().map(move |r| (s, *r))));
        }
    }
    out
}

/// A rendered file's loudness, short: integrated LUFS and true peak, a peak over 0 dBTP
/// with its sign (the file clips, or would once it is cut down to integers).
fn reading_text(reading: Reading) -> String {
    let number = |v: f64| {
        let v = (v * 10.0).round() / 10.0;
        if v == 0.0 { "0.0".to_string() } else { format!("{v:.1}").replace('-', "−") }
    };
    if reading.integrated < -70.0 {
        return "silent".into();
    }
    let sign = if reading.true_peak >= 0.05 { "+" } else { "" };
    format!("{} LUFS  {sign}{} dBTP", number(reading.integrated), number(reading.true_peak))
}

/// `text` as it fits in `width`: whole, or with "…" in the middle, keeping more of the end,
/// where the names of a render's files differ.
fn fitted_middle(painter: &Painter, text: &str, font: &FontId, width: f32) -> String {
    let fits = |s: &str| painter.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x <= width;
    if fits(text) {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    // The longest that fits, a third of it from the start.
    let (mut lo, mut hi) = (0, chars.len());
    let cut = |n: usize| {
        let head = n / 3;
        let tail = n - head;
        format!("{}…{}", chars[..head].iter().collect::<String>(), chars[chars.len() - tail..].iter().collect::<String>())
    };
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(&cut(mid)) { lo = mid } else { hi = mid - 1 }
    }
    cut(lo)
}

/// A field being typed into, within `room`: as `TextField` draws it when it fits; when it
/// does not, the stretch around the caret, whole characters only, with "…" for what is
/// out of sight on either side, so a long pattern can be typed to its end.
fn paint_field(painter: &Painter, field: &TextField, room: Rect, font: FontId, t: &crate::theme::Theme) {
    let at = pos2(room.left(), room.center().y);
    let width = |s: &str| painter.layout_no_wrap(s.to_string(), font.clone(), t.text).size().x;
    let text = field.text();
    if width(text) <= room.width() {
        field.paint(painter, at, font, t.text, t.accent, t.selection());
        return;
    }
    let caret = if field.is_selected() { text.len() } else { field.caret() };
    let bounds: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
    let shown = |from: usize, to: usize| {
        let mut s = String::new();
        if from > 0 {
            s.push('…');
        }
        s.push_str(&text[from..to]);
        if to < text.len() {
            s.push('…');
        }
        s
    };
    // From the caret leftwards as far as it fits, then rightwards.
    let (mut from, mut to) = (caret, caret);
    for &b in bounds.iter().rev().filter(|&&b| b < caret) {
        if width(&shown(b, to)) > room.width() {
            break;
        }
        from = b;
    }
    for &b in bounds.iter().filter(|&&b| b > caret) {
        if width(&shown(from, b)) > room.width() {
            break;
        }
        to = b;
    }
    let line = shown(from, to);
    let before = width(&format!("{}{}", if from > 0 { "…" } else { "" }, &text[from..caret]));
    if field.is_selected() {
        let half = font.size * 0.75;
        let rect = Rect::from_min_max(pos2(at.x - 1.0, at.y - half), pos2(at.x + width(&line) + 1.0, at.y + half));
        painter.rect_filled(rect, 2.0, t.selection());
    }
    painter.text(at, Align2::LEFT_CENTER, line, font.clone(), t.text);
    if !field.is_selected() {
        let x = at.x + before + 1.0;
        let half = font.size * 0.6;
        painter.line_segment([pos2(x, at.y - half), pos2(x, at.y + half)], Stroke::new(1.0, t.accent));
    }
}

fn tail_text(tail: f64) -> String {
    let text = format!("{tail:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text} s")
}

impl App {
    /// Where the Render panel is, while it is shown.
    pub fn render_layout(&self) -> Option<RenderLayout> {
        self.shown_zone(Lower::Render).map(|zone| self.render_layout_in(zone))
    }

    /// Whether the Render window is shown.
    pub fn render_shown(&self) -> bool {
        self.panel_shown(Lower::Render)
    }

    /// What is ticked in the matrix.
    pub fn render_ticks(&self) -> Vec<(Source, Range)> {
        self.render.ticks.iter().copied().collect()
    }

    /// How the panel makes its files now.
    pub fn render_settings(&self) -> &Settings {
        &self.render.settings
    }

    /// Whether a render is running.
    pub fn rendering(&self) -> bool {
        self.render.jobs.iter().any(|j| !j.task.is_done())
    }

    /// The file the oldest running job is at, and how many it writes: the status line's piece
    /// while the Render window is closed.
    pub(crate) fn render_progress(&self) -> Option<(usize, usize)> {
        let job = self.render.jobs.iter().find(|j| !j.task.is_done())?;
        Some(((job.task.file().unwrap_or(0) + job.early.len() + 1).min(job.files()), job.files()))
    }

    /// Whether a render runs, or waits to run, the instances that play, or the engine has not
    /// had them back yet: nothing plays then.
    pub fn render_borrows(&self) -> bool {
        self.render.jobs.iter().any(|j| j.task.borrows()) || self.engine.lending()
    }

    /// How each file of each job ended so far, oldest job first.
    pub fn render_results(&self) -> Vec<Vec<FileResult>> {
        self.render.jobs.iter().map(JobView::results).collect()
    }

    /// The files the panel asked the Finder to show.
    pub fn revealed(&self) -> &[PathBuf] {
        &self.render.revealed
    }

    /// What the scope of a render is now: the project as it is, its folder's name, the
    /// time selection and today.
    fn render_scope<'a>(&'a self, name: &'a str, date: &'a str) -> Scope<'a> {
        // The project's rate, never the device's: `moody render` has no device (N-8).
        let rate = project_rate(self.session.project());
        let view = self.session.view();
        Scope { project: self.session.project(), selection: view.range, name, date, rate }
    }

    /// The project's name as `{project}` gives it: its folder's, or "Untitled" before it has one.
    fn project_name(&self) -> String {
        self.store().map_or_else(|| "Untitled".to_string(), |s| s.name())
    }

    /// The ticked cells in the matrix's order: sources down, ranges across.
    /// Whether a track's stem is ticked.
    fn stems_ticked(&self) -> bool {
        self.render.ticks.iter().any(|(source, _)| matches!(source, Source::Track(_)))
    }

    fn ticked(&self) -> Vec<(Source, Range)> {
        let scope = self.render_scope("", "");
        let ranges = scope.ranges();
        let mut out = Vec::new();
        for (source, _) in scope.sources() {
            for range in &ranges {
                if self.render.ticks.contains(&(source, *range)) {
                    out.push((source, *range));
                }
            }
        }
        out
    }

    /// The files the ticks would write now, as names, or why one cannot be: what the panel
    /// shows before anything is written.
    pub fn render_preview(&self) -> Vec<Result<Named, String>> {
        let (name, date) = (self.project_name(), today());
        let scope = self.render_scope(&name, &date);
        let folder = self.render_folder();
        let cells = self.ticked();
        let settings = self.shown_render_settings();
        file_names(&scope, &settings, &cells, &folder)
            .into_iter()
            .map(|planned| {
                planned
                    .map(|p| {
                        // A name the pattern gave that is taken gets a number: say by what.
                        let ext = p.path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
                        let given = format!("{}.{ext}", p.base);
                        let taken = (p.name != given)
                            .then(|| if folder.join(&given).exists() { "name taken" } else { "named twice" }.to_string());
                        // A .mid alone says why there is no audio beside it.
                        let note = match (taken, p.note) {
                            (Some(a), Some(b)) => Some(format!("{a} · {b}")),
                            (a, b) => a.or(b),
                        };
                        Named { name: p.name, note }
                    })
                    .map_err(|((source, range), why)| {
                        let what = format!(
                            "{} · {}",
                            scope.source_name(source).unwrap_or_default(),
                            scope.range_name(range).unwrap_or_default()
                        );
                        format!("{what}: {why}")
                    })
            })
            .collect()
    }

    /// Where the files go: the settings' folder in the project's, or for an idea not
    /// saved yet, in the folder it will get.
    fn render_folder(&self) -> PathBuf {
        let dir = self.store().map_or_else(|| PathBuf::from("."), |s| s.dir().to_path_buf());
        output_dir(&self.render.settings, &dir)
    }

    /// The settings as the names are shown: while the pattern is typed, with what is typed
    /// so far, so that the names change with each key (N-4).
    fn shown_render_settings(&self) -> std::borrow::Cow<'_, Settings> {
        match &self.render.editing {
            Some((Field::Pattern, text)) if !text.text().trim().is_empty() => {
                let mut settings = self.render.settings.clone();
                settings.pattern = text.text().trim().to_string();
                std::borrow::Cow::Owned(settings)
            }
            _ => std::borrow::Cow::Borrowed(&self.render.settings),
        }
    }

    /// The pattern's tokens that are not tokens, as shown now.
    pub fn render_unknown_tokens(&self) -> Vec<String> {
        unknown_tokens(&self.shown_render_settings().pattern)
    }

    /// Keeps the panel's ticks and settings with the project, in `.moody/render.toml`, as a
    /// preset of single cells that names its tracks and sections by id: written when they
    /// change, read when another project is opened. A project opened for the first time
    /// with no such file starts from the defaults; an idea that has just got its folder
    /// keeps what was ticked before it had one.
    pub(crate) fn keep_render_panel(&mut self) {
        let Some(store) = self.store().cloned() else { return };
        let file = store.view_file().with_file_name("render.toml");
        let dir = store.dir().to_path_buf();
        if self.render.kept_for.as_ref() != Some(&dir) {
            let fresh = self.render.kept_for.is_some();
            self.render.kept_for = Some(dir);
            match std::fs::read_to_string(&file) {
                Ok(text) => match Preset::parse_any("render", Place::Project, &text) {
                    Ok(preset) => {
                        let scope = self.render_scope("", "");
                        let ticks = resolve_each(&preset, &scope);
                        self.render.ticks = ticks;
                        self.render.settings = preset.settings;
                    }
                    Err(why) => {
                        self.message = format!("{}: {why}", file.display());
                        self.reset_render_panel();
                    }
                },
                Err(_) if fresh => self.reset_render_panel(),
                Err(_) => {}
            }
            self.render.kept = Some((self.render.ticks.clone(), self.render.settings.clone()));
            return;
        }
        let now = (self.render.ticks.clone(), self.render.settings.clone());
        if self.render.kept.as_ref() == Some(&now) || self.read_only().is_some() {
            return;
        }
        let scope = self.render_scope("", "");
        let cells = self.ticked().into_iter().map(|cell| spec_of(&scope, cell, true)).collect();
        let preset = Preset {
            name: "render".into(),
            place: Place::Project,
            settings: now.1.clone(),
            sources: Vec::new(),
            ranges: Vec::new(),
            cells,
        };
        let text = format!("# The Render panel of this project as it was left: what is ticked, and how.\n{}", preset.to_toml());
        if let Some(Err(e)) = file.parent().map(|d| std::fs::create_dir_all(d).and_then(|()| std::fs::write(&file, text))) {
            self.message = format!("{}: {e}", file.display());
        }
        self.render.kept = Some(now);
    }

    /// The ticks and settings a project starts with: the master over the song, as 24-bit WAV.
    fn reset_render_panel(&mut self) {
        let fresh = RenderPanel::default();
        self.render.ticks = fresh.ticks;
        self.render.settings = fresh.settings;
        self.render.preset = None;
        self.render.editing = None;
    }

    /// Holds back the first quit while a render runs, and says how to go on: the second
    /// quits, cancelling the render (the file being written is removed; those done stay).
    fn hold_quit_for_render(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) || !self.rendering() {
            return;
        }
        if !self.render.quit_held {
            self.render.quit_held = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.message = "a render is running: quit again to stop it, or wait for it to finish".into();
        }
    }

    /// The presets there are, built in, global and the project's, and what in their files
    /// could not be read.
    pub fn render_presets(&self) -> (Vec<Preset>, Vec<String>) {
        let global = global_presets_dir(&self.config_dir());
        let mut dirs = vec![(global.as_path(), Place::Global)];
        let project = self.store().map(|s| project_presets_dir(s.dir()));
        if let Some(project) = &project {
            dirs.push((project.as_path(), Place::Project));
        }
        presets_in(&dirs)
    }

    /// The palette's choices for an argument of a render command.
    pub(crate) fn render_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        match (id, param) {
            ("render.preset" | "render.load_preset", "preset") => {
                let (presets, _) = self.render_presets();
                let place = |p: Place| match p {
                    Place::Builtin => "built in",
                    Place::Global => "every project",
                    Place::Project => "this project",
                };
                Some(
                    presets
                        .iter()
                        .map(|p| Choice { title: p.name.clone(), note: place(p.place).into(), value: p.name.clone() })
                        .collect(),
                )
            }
            _ => None,
        }
    }

    /// Runs a command of the Render panel.
    pub(crate) fn render_command(&mut self, id: &str, args: &Value) {
        match id {
            "render.panel" => self.toggle_lower(Lower::Render),
            "render.start" => {
                let cells = self.ticked();
                if cells.is_empty() {
                    self.message = "nothing is ticked to render".into();
                    return;
                }
                let label = self.render.preset.clone().unwrap_or_else(|| "Render".into());
                self.start_render(label, cells, self.render.settings.clone());
            }
            "render.master" => {
                self.start_render("Master".into(), vec![(Source::Master, Range::Song)], self.render.settings.clone());
            }
            "render.selected_stems" => {
                let selected = &self.session.view().selection.tracks;
                let scope = self.render_scope("", "");
                let cells: Vec<(Source, Range)> = scope
                    .sources()
                    .into_iter()
                    .filter(|(s, _)| matches!(s, Source::Track(id) if selected.contains(id)))
                    .map(|(s, _)| (s, Range::Song))
                    .collect();
                if cells.is_empty() {
                    self.message = "select the tracks to render stems of".into();
                    return;
                }
                self.start_render("Stems of selected tracks".into(), cells, self.render.settings.clone());
            }
            "render.preset" | "render.load_preset" => {
                let name = args["preset"].as_str().unwrap_or_default();
                let (presets, _) = self.render_presets();
                let Some(preset) = presets.into_iter().find(|p| p.name.eq_ignore_ascii_case(name.trim())) else {
                    self.message = format!("there is no render preset \"{name}\"");
                    return;
                };
                let cells = match preset.cells_in(&self.render_scope("", "")) {
                    Ok(cells) => cells,
                    Err(why) => {
                        self.message = format!("{}: {why}", preset.name);
                        return;
                    }
                };
                if id == "render.preset" {
                    self.start_render(preset.name.clone(), cells, preset.settings);
                } else {
                    self.render.ticks = cells.into_iter().collect();
                    self.render.settings = preset.settings;
                    self.render.preset = Some(preset.name.clone());
                    self.message = format!("render preset \"{}\" loaded", preset.name);
                }
            }
            "render.save_preset" => self.save_render_preset(args),
            "render.cancel" => {
                for job in &mut self.render.jobs {
                    job.task.cancel();
                }
            }
            "render.midi_selected" | "render.midi_project" => self.export_midi(id, args),
            "render.reveal" => {
                let Some(path) = args["path"].as_str().map(PathBuf::from) else { return };
                self.reveal(path);
            }
            _ => {}
        }
    }

    /// Saves what is ticked and set as a preset: by what the ticks are, so that it serves
    /// other projects (every top-level track is "all-stems", every section "sections").
    fn save_render_preset(&mut self, args: &Value) {
        let name = args["name"].as_str().unwrap_or_default().trim().to_string();
        let global = args["global"].as_bool().unwrap_or(false);
        let dir = match (global, self.ensure_store()) {
            (true, _) => global_presets_dir(&self.config_dir()),
            (false, Some(store)) => project_presets_dir(store.dir()),
            (false, None) => return,
        };
        let ticked = self.ticked();
        if ticked.is_empty() {
            self.message = "a preset keeps what is ticked: tick something first".into();
            return;
        }
        let scope = self.render_scope("", "");
        let top: Vec<Source> = self.session.project().tracks.iter().map(|t| Source::Track(t.id)).collect();
        let sections: Vec<Range> = scope.ranges().into_iter().filter(|r| matches!(r, Range::Section(_))).collect();
        // A project's preset finds its tracks and sections by id first, so that a rename
        // does not lose them; a global one serves other projects, by name.
        let source_spec = |s: Source| spec_of(&scope, (s, Range::Song), !global).0;
        let range_spec = |r: Range| spec_of(&scope, (Source::Master, r), !global).1;
        // A product of sources and ranges is written as one; anything else cell by cell.
        let sources: Vec<Source> = ticked.iter().map(|c| c.0).fold(Vec::new(), |mut v, s| {
            if !v.contains(&s) {
                v.push(s);
            }
            v
        });
        let ranges: Vec<Range> = ticked.iter().map(|c| c.1).fold(Vec::new(), |mut v, r| {
            if !v.contains(&r) {
                v.push(r);
            }
            v
        });
        let product = sources.len() * ranges.len() == ticked.len();
        let mut preset = Preset {
            name: name.clone(),
            place: if global { Place::Global } else { Place::Project },
            settings: self.render.settings.clone(),
            sources: Vec::new(),
            ranges: Vec::new(),
            cells: Vec::new(),
        };
        if product {
            let tracks: Vec<Source> = sources.iter().copied().filter(|s| *s != Source::Master).collect();
            if sources.contains(&Source::Master) {
                preset.sources.push(SourceSpec::Master);
            }
            if !top.is_empty() && tracks == top {
                preset.sources.push(SourceSpec::AllStems);
            } else {
                preset.sources.extend(tracks.into_iter().map(source_spec));
            }
            let named: Vec<Range> = ranges.iter().copied().filter(|r| !matches!(r, Range::Section(_))).collect();
            preset.ranges.extend(named.into_iter().map(range_spec));
            let chosen: Vec<Range> = ranges.iter().copied().filter(|r| matches!(r, Range::Section(_))).collect();
            if !sections.is_empty() && chosen == sections {
                preset.ranges.push(RangeSpec::Sections);
            } else {
                preset.ranges.extend(chosen.into_iter().map(range_spec));
            }
        } else {
            preset.cells = ticked.iter().map(|(s, r)| (source_spec(*s), range_spec(*r))).collect();
        }
        match preset.save(&dir) {
            Ok(path) => {
                self.render.preset = Some(name);
                self.message = format!("render preset saved: {}", path.display());
            }
            Err(why) => self.message = why,
        }
    }

    /// "Export MIDI of the selected tracks…" and "…of the project…" (I-7): a render of `.mid`
    /// files only, over the song, named by the panel's pattern: a file per selected track
    /// with MIDI (with what is under it), or one of every track with MIDI (the master's
    /// `.mid`). Into the folder the arguments name, or the one the chooser gives, which
    /// begins in the render folder; without a chooser (tests), the render folder.
    fn export_midi(&mut self, id: &str, args: &Value) {
        let scope = self.render_scope("", "");
        let cells: Vec<(Source, Range)> = match id {
            "render.midi_project" => vec![(Source::Master, Range::Song)],
            _ => {
                let selected = &self.session.view().selection.tracks;
                let sources = scope.sources().into_iter().map(|(s, _)| s);
                sources.filter(|s| matches!(s, Source::Track(id) if selected.contains(id))).map(|s| (s, Range::Song)).collect()
            }
        };
        let cells: Vec<(Source, Range)> = cells.into_iter().filter(|(s, _)| !scope.midi_tracks(*s).is_empty()).collect();
        if cells.is_empty() {
            self.message = match id {
                "render.midi_project" => "the project has no MIDI to export".into(),
                _ => "select the tracks with MIDI to export".into(),
            };
            return;
        }
        let label = match id {
            "render.midi_project" => "MIDI of the project",
            _ => "MIDI of selected tracks",
        }
        .to_string();
        if let Some(folder) = args["folder"].as_str().filter(|f| !f.trim().is_empty()) {
            self.start_midi_export(label, cells, PathBuf::from(folder));
            return;
        }
        if self.finder {
            #[cfg(target_os = "macos")]
            if let Some(ctx) = self.render.ctx.clone() {
                let start = self.render_folder();
                let start = if start.is_dir() { start } else { start.parent().map(PathBuf::from).unwrap_or(start) };
                if crate::picker::choose_folder(
                    &ctx,
                    "Choose the folder for the .mid files",
                    "Export",
                    &start,
                    self.render.picked.clone(),
                ) {
                    self.render.export = Some((label, cells));
                    return;
                }
            }
        }
        let folder = self.render_folder();
        self.start_midi_export(label, cells, folder);
    }

    fn start_midi_export(&mut self, label: String, cells: Vec<(Source, Range)>, folder: PathBuf) {
        let mut settings = self.render.settings.clone();
        settings.midi = MidiFiles::Only;
        settings.folder = folder.to_string_lossy().into_owned();
        self.start_render(label, cells, settings);
    }

    /// Starts a job of `cells` with `settings`, from the project as it is now. The panel
    /// opens to show it.
    pub(crate) fn start_render(&mut self, label: String, cells: Vec<(Source, Range)>, settings: Settings) {
        if self.loading() > 0 {
            self.message = "audio files are still loading: render when they are in".into();
            return;
        }
        let Some(store) = self.ensure_store() else { return };
        let (name, date) = (store.name(), today());
        let scope = self.render_scope(&name, &date);
        let folder = output_dir(&settings, store.dir());
        // A frozen track whose file is lost renders live, as it plays. The job holds its
        // own copy of the project and the audio: what is edited from now on is not in it.
        let live: Vec<_> = self.freezes.live.keys().copied().collect();
        let heard = moody_engine::freeze::heard(self.session.project(), &live).into_owned();
        let (job, refused) = prepare(&scope, settings, &cells, &folder, heard, self.media.clone());
        let early = refused
            .into_iter()
            .map(|((source, range), why)| {
                let what = format!(
                    "{} · {}",
                    scope.source_name(source).unwrap_or_default(),
                    scope.range_name(range).unwrap_or_default()
                );
                FileResult::not_written(what, PathBuf::new(), Outcome::Failed(why))
            })
            .collect();
        let task = RenderTask::start(&self.plugins, job, false);
        // Let go of, it lets go of what it asked to be lent.
        if task.borrows() && self.recording() {
            self.message =
                "a render that reuses the playing plug-ins cannot run while recording: stop first, or render with own \
                            copies"
                    .into();
            return;
        }
        // The playing plug-ins are lent to it: playback stops for it.
        if task.borrows() && self.playing {
            self.stop(false);
        }
        self.render.jobs.push(JobView { label, task, early, told: false });
        // The oldest finished ones make room.
        while self.render.jobs.len() > KEEP_JOBS {
            match self.render.jobs.iter().position(|j| j.task.is_done()) {
                Some(n) => drop(self.render.jobs.remove(n)),
                None => break,
            }
        }
        self.open_task(Lower::Render);
    }

    /// Each frame: moves the jobs on, a plug-in phase only in a frame the playing plug-ins
    /// have none, and says when one is done.
    pub(crate) fn tick_renders(&mut self, ctx: &egui::Context) {
        self.keep_render_panel();
        if self.render.ctx.is_none() {
            self.render.ctx = Some(ctx.clone());
        }
        let picked = self.render.picked.borrow_mut().take();
        if let (Some(folder), Some((label, cells))) = (picked, self.render.export.take()) {
            self.start_midi_export(label, cells, folder);
        }
        if self.render.jobs.is_empty() {
            return;
        }
        self.hold_quit_for_render(ctx);
        let may_load = self.plugins.loading().is_none();
        let mut active = false;
        for job in &mut self.render.jobs {
            if job.task.is_done() {
                continue;
            }
            job.task.tick(may_load);
            active |= !job.task.is_done();
        }
        for job in self.render.jobs.iter_mut().filter(|j| j.task.is_done() && !j.told) {
            job.told = true;
            let results = job.results();
            let wrote = results.iter().filter(|r| r.outcome == Outcome::Wrote).count();
            let s = |n: usize| if n == 1 { "" } else { "s" };
            self.message = match results.len() - wrote {
                0 => format!("{}: rendered {wrote} file{}", job.label, s(wrote)),
                not => format!("{}: rendered {wrote} file{}, {not} not", job.label, s(wrote)),
            };
            if let Some(missing) = job.task.missing().first() {
                self.message = format!("{} · {missing}", self.message);
            }
        }
        if active {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    /// Shows a rendered file, or the project's folder, in the Finder; in tests it is only
    /// noted.
    pub(crate) fn reveal(&mut self, path: PathBuf) {
        if self.finder {
            #[cfg(target_os = "macos")]
            let _ = std::process::Command::new("open").arg("-R").arg(&path).spawn();
        }
        self.render.revealed.push(path);
    }

    /// While a field of the panel is typed into, all typing goes to it.
    pub(crate) fn render_input(&mut self, events: &[egui::Event]) {
        for event in events {
            let Some((_, text)) = &mut self.render.editing else { return };
            match text.feed(event) {
                Typed::Enter => self.finish_render_edit(true),
                Typed::Escape => self.finish_render_edit(false),
                Typed::Edited | Typed::Nothing => {}
            }
        }
    }

    /// Ends the typing in a field: what was typed is taken when `keep` and it reads.
    pub(crate) fn finish_render_edit(&mut self, keep: bool) {
        let Some((field, text)) = self.render.editing.take() else { return };
        if !keep {
            return;
        }
        let typed = text.text().trim();
        match field {
            Field::Pattern if typed.is_empty() => self.message = "a name pattern cannot be empty".into(),
            Field::Pattern => self.render.settings.pattern = typed.to_string(),
            Field::Tail => {
                let number = typed.trim_end_matches('s').trim().replace(',', ".");
                match number.parse::<f64>() {
                    Ok(t) if t.is_finite() && (0.0..=600.0).contains(&t) => self.render.settings.tail = Some(t),
                    _ if typed.eq_ignore_ascii_case("auto") || typed.is_empty() => self.render.settings.tail = None,
                    _ => self.message = format!("not a tail: \"{typed}\" (seconds, or auto)"),
                }
            }
            Field::Target => {
                let number = typed.trim_end_matches(|c: char| c.is_alphabetic()).trim().replace(',', ".").replace('−', "-");
                let settings = &mut self.render.settings;
                match (number.parse::<f64>(), settings.normalize) {
                    (Ok(db), Normalize::Peak(_)) if (-60.0..=0.0).contains(&db) => settings.normalize = Normalize::Peak(db),
                    (Ok(db), Normalize::Loudness(_)) if (-60.0..=0.0).contains(&db) => {
                        settings.normalize = Normalize::Loudness(db)
                    }
                    _ => self.message = format!("not a target: \"{typed}\" (from -60 to 0)"),
                }
            }
        }
    }

    fn render_layout_in(&self, zone: Rect) -> RenderLayout {
        let mut out = RenderLayout::empty(zone);
        out.grip = self.grip_of(Lower::Render, zone);
        let inner = panel::inner(zone);
        let output = Rect::from_min_max(pos2(inner.right() - OUTPUT_W, inner.top()), inner.max);
        let settings =
            Rect::from_min_max(pos2(output.left() - GAP - SETTINGS_W, inner.top()), pos2(output.left() - GAP, inner.bottom()));
        let matrix = Rect::from_min_max(inner.min, pos2(settings.left() - GAP, inner.bottom()));
        (out.matrix, out.settings, out.output) = (matrix, settings, output);

        // The matrix: column heads along the top, row names down the left.
        let scope = self.render_scope("", "");
        let body_top = matrix.top() + HEAD_H;
        // The rows and columns in sight, those at an edge cut by it.
        let (sx, sy) = (self.render.scroll.x, self.render.scroll.y);
        let ranges = scope.ranges();
        let across = Spans::stacked(std::iter::repeat_n(COLUMN_W, ranges.len()), 0.0, 0.0);
        for (range, at) in ranges.into_iter().zip(across.place(matrix.width() - NAME_W, sx)) {
            let Some(at) = at else { continue };
            let x = matrix.left() + NAME_W + at;
            out.columns.push((range, Rect::from_min_size(pos2(x, matrix.top()), vec2(COLUMN_W, HEAD_H))));
        }
        let sources = scope.sources();
        let down = Spans::stacked(std::iter::repeat_n(ROW_H, sources.len()), 0.0, 0.0);
        for ((source, depth), at) in sources.into_iter().zip(down.place(matrix.height() - HEAD_H, sy)) {
            let Some(at) = at else { continue };
            let y = body_top + at;
            out.rows.push((source, depth, Rect::from_min_size(pos2(matrix.left(), y), vec2(NAME_W, ROW_H))));
            for (range, head) in &out.columns {
                let centre = pos2(head.center().x, y + ROW_H * 0.5);
                out.cells.push(((source, *range), Rect::from_center_size(centre, vec2(TICK, TICK))));
            }
        }

        // The settings: a row each, the buttons sharing its width; they scroll when the
        // zone is too short for them all.
        let list = settings_list(settings);
        let rows = setting_rows(&self.render.settings, project_rate(self.session.project()), self.stems_ticked());
        // Normalized: a row more, for the target.
        let target = usize::from(self.render.settings.normalize != Normalize::Off);
        let lines = Spans::stacked(std::iter::repeat_n(BUTTON_H, rows.len() + 3 + target), 0.0, 6.0);
        let places = lines.place(list.height(), self.render.settings_scroll);
        let row = |n: usize| places[n].map(|at| panel::setting_row(settings, list.top() + at));
        for (n, (_, buttons)) in rows.iter().enumerate() {
            let Some(r) = row(n) else { continue };
            let rects = panel::setting_buttons(r, buttons.len(), f32::INFINITY);
            out.buttons.extend(buttons.iter().map(|(control, _)| *control).zip(rects));
        }
        if target == 1
            && let Some(r) = row(rows.len())
        {
            out.fields.push((Field::Target, Rect::from_min_size(r.min, vec2(74.0, BUTTON_H))));
        }
        let rows_len = rows.len() + target;
        if let Some(r) = row(rows_len) {
            let auto = Rect::from_min_size(r.min, vec2(64.0, BUTTON_H));
            out.buttons.push((Control::TailAuto, auto));
            out.fields.push((Field::Tail, Rect::from_min_max(pos2(auto.right() + 3.0, r.top()), r.max)));
        }
        if let Some(r) = row(rows_len + 1) {
            out.fields.push((Field::Pattern, r));
        }
        if let Some(r) = row(rows_len + 2) {
            let half = (r.width() - 3.0) / 2.0;
            out.load = Rect::from_min_size(r.min, vec2(half, BUTTON_H));
            out.save = Rect::from_min_size(pos2(r.left() + half + 3.0, r.top()), vec2(half, BUTTON_H));
        }
        out.settings_h = lines.total;

        // The output: the button, the names to be written, then the jobs; each list scrolls.
        let o = output.shrink2(vec2(8.0, 6.0));
        out.render = Rect::from_min_size(o.min, vec2(o.width(), 24.0));
        let jobs = self.render.jobs.len();
        let preview_bottom = if jobs == 0 { o.bottom() } else { (out.render.bottom() + 6.0 + o.height() * 0.4).min(o.bottom()) };
        out.preview = Rect::from_min_max(pos2(o.left(), out.render.bottom() + 6.0), pos2(o.right(), preview_bottom));
        // Under the line that names the folder.
        let names = Rect::from_min_max(pos2(o.left(), out.preview.top() + LINE_H - 2.0), out.preview.max);
        let count = self.render_preview().len().max(1);
        let spans = Spans::stacked(std::iter::repeat_n(LINE_H, count), 0.0, 0.0);
        for (n, at) in spans.place(names.height(), self.render.preview_scroll).into_iter().enumerate() {
            if let Some(at) = at {
                out.names.push((n, Rect::from_min_size(pos2(names.left(), names.top() + at), vec2(names.width(), LINE_H))));
            }
        }
        out.names_area = names;
        out.names_h = spans.total;
        out.jobs_area = Rect::from_min_max(pos2(output.left(), out.preview.bottom() + 4.0), output.max);
        let list = Rect::from_min_max(pos2(o.left(), out.preview.bottom() + 8.0), pos2(o.right(), output.bottom() - 4.0));
        // A line for each job's head and each of its files, newest job first.
        let mut lines: Vec<(usize, Option<usize>, f32)> = Vec::new();
        let files: Vec<Vec<FileLine>> = self.render.jobs.iter().map(JobView::lines).collect();
        for (n, _) in self.render.jobs.iter().enumerate().rev() {
            lines.push((n, None, LINE_H + BAR_H + 6.0));
            let count = files[n].len();
            for (r, file) in files[n].iter().enumerate() {
                lines.push((n, Some(r), file.height() + if r + 1 == count { 6.0 } else { 2.0 }));
            }
        }
        let spans = Spans::stacked(lines.iter().map(|l| l.2), 0.0, 0.0);
        out.jobs = vec![(Rect::NOTHING, None); jobs];
        for ((job, result, h), at) in lines.iter().zip(spans.place(list.height(), self.render.jobs_scroll)) {
            let Some(at) = at else { continue };
            let line = Rect::from_min_size(pos2(o.left(), list.top() + at), vec2(o.width(), *h));
            match result {
                None => {
                    let head = Rect::from_min_size(line.min, vec2(o.width(), LINE_H + BAR_H + 4.0));
                    let running = !self.render.jobs[*job].task.is_done();
                    let cancel = running
                        .then(|| Rect::from_center_size(pos2(o.right() - 7.0, head.top() + LINE_H * 0.5), vec2(14.0, 14.0)));
                    out.jobs[jobs - 1 - job] = (head, cancel);
                }
                Some(r) => {
                    if let Some(result) = files[*job][*r].result.as_ref().filter(|r| r.outcome == Outcome::Wrote) {
                        let reveal = Rect::from_min_size(pos2(o.right() - 48.0, line.top()), vec2(48.0, LINE_H));
                        out.files.push((result.path.clone(), reveal));
                    }
                }
            }
            out.job_lines.push((*job, *result, line));
        }
        out.jobs_list = list;
        out.jobs_h = spans.total;
        out
    }

    /// The lower zone, when it shows the Render panel: takes the pointer, then draws.
    pub(crate) fn render_panel(&mut self, ui: &mut egui::Ui, painter: &Painter, zone: Rect) {
        // The names shown are the ones that will be written, and they come from the
        // project's folder: an idea gets its folder now, as it would at its first save.
        if self.store().is_none() {
            self.ensure_store();
        }
        self.render_pointer(ui, zone);
        let layout = self.render_layout_in(zone);
        self.draw_render(painter, &layout);
    }

    fn render_pointer(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let pointer = self.pointer_in(self.part_of(Lower::Render), zone);
        let (hover, over, pressed, released) = (pointer.hover, pointer.over, pointer.pressed, pointer.released);
        let events = self.turned(&pointer);
        let layout = self.render_layout_in(zone);
        if pressed && let Some((field, _)) = &self.render.editing {
            let inside = hover.is_some_and(|p| layout.field(*field).is_some_and(|r| r.contains(p)));
            if !inside {
                self.finish_render_edit(true);
            }
        }
        if let Some(p) = pointer.press()
            && !self.press_zone_grip(layout.grip, p, pointer.now)
        {
            self.render_press(p, &layout);
        }
        self.follow_zone_grip(pointer);
        if released
            && let Some((id, rect)) = self.render.asking.take()
            && hover.is_some_and(|p| rect.contains(p))
        {
            self.does(Kind::Click);
            self.run_menu(id);
        }
        // The wheel scrolls the list under it: the matrix down and across, the settings,
        // the names to be written, the jobs.
        if let Some(p) = over {
            let d = crate::scroll::wheel(&events);
            let list = match () {
                _ if d == egui::Vec2::ZERO => None,
                _ if layout.matrix.contains(p) => Some(places::RENDER_MATRIX),
                _ if d.y == 0.0 => None,
                _ if layout.settings.contains(p) => Some(places::RENDER_SETTINGS),
                _ if layout.names_area.contains(p) => Some(places::RENDER_NAMES),
                _ if layout.jobs_area.contains(p) => Some(places::RENDER_JOBS),
                _ => None,
            };
            if let Some(list) = list {
                self.did(list, Kind::Wheel);
            }
            if layout.matrix.contains(p) {
                self.render.scroll -= d;
            } else if layout.settings.contains(p) {
                self.render.settings_scroll -= d.y;
            } else if layout.names_area.contains(p) {
                self.render.preview_scroll -= d.y;
            } else if layout.jobs_area.contains(p) {
                self.render.jobs_scroll -= d.y;
            }
        }
        let most = |total: f32, room: f32| (total - room).max(0.0);
        self.render.jobs_scroll = self.render.jobs_scroll.clamp(0.0, most(layout.jobs_h, layout.jobs_list.height()));
        self.render.preview_scroll = self.render.preview_scroll.clamp(0.0, most(layout.names_h, layout.names_area.height()));
        let settings = most(layout.settings_h, layout.settings.height() - 8.0);
        self.render.settings_scroll = self.render.settings_scroll.clamp(0.0, settings);
        let (rows, columns) = self.matrix_size();
        let matrix = layout.matrix;
        let most = vec2(most(columns, matrix.width() - NAME_W), most(rows, matrix.height() - HEAD_H));
        self.render.scroll = self.render.scroll.clamp(egui::Vec2::ZERO, most);
        let icon = if self.zone.grip.held() || over.is_some_and(|p| layout.grip.contains(p)) {
            Some(CursorIcon::ResizeVertical)
        } else if over.is_some_and(|p| layout.fields.iter().any(|(_, r)| r.contains(p))) {
            Some(CursorIcon::Text)
        } else if over.is_some_and(|p| {
            layout.files.iter().any(|(_, r)| r.contains(p)) || layout.jobs.iter().any(|(_, c)| c.is_some_and(|c| c.contains(p)))
        }) {
            Some(CursorIcon::PointingHand)
        } else {
            None
        };
        if let Some(icon) = icon {
            ui.ctx().set_cursor_icon(icon);
        }
    }

    /// How tall all the matrix's rows are together, and how wide its columns.
    fn matrix_size(&self) -> (f32, f32) {
        let scope = self.render_scope("", "");
        (scope.sources().len() as f32 * ROW_H, scope.ranges().len() as f32 * COLUMN_W)
    }

    fn render_press(&mut self, p: Pos2, layout: &RenderLayout) {
        let in_matrix = layout.matrix.contains(p);
        // A row or column an edge cuts is clicked only where it is in sight.
        let past_names = p.x > layout.matrix.left() + NAME_W;
        if in_matrix && p.y > layout.matrix.top() + HEAD_H {
            // A tick, or a row's name: the whole row.
            if let Some((cell, _)) = layout.cells.iter().find(|(_, r)| past_names && r.expand(4.0).contains(p)) {
                self.did(places::RENDER_CELL, Kind::Click);
                if !self.render.ticks.remove(cell) {
                    self.render.ticks.insert(*cell);
                }
                return;
            }
            // A whole row or column: those scrolled out of sight too.
            if let Some((source, ..)) = layout.rows.iter().find(|(_, _, r)| r.contains(p)) {
                let ranges = self.render_scope("", "").ranges();
                let cells: Vec<(Source, Range)> = ranges.into_iter().map(|range| (*source, range)).collect();
                self.did(places::RENDER_ROW, Kind::Click);
                self.toggle_all(&cells);
                return;
            }
            return self.press_on(places::RENDER_REST);
        }
        if in_matrix
            && past_names
            && let Some((range, _)) = layout.columns.iter().find(|(_, r)| r.contains(p))
        {
            let sources = self.render_scope("", "").sources();
            let cells: Vec<(Source, Range)> = sources.into_iter().map(|(source, _)| (source, *range)).collect();
            self.did(places::RENDER_COLUMN, Kind::Click);
            self.toggle_all(&cells);
            return;
        }
        let in_settings = settings_list(layout.settings).contains(p);
        if let Some((control, _)) = layout.buttons.iter().find(|(_, r)| in_settings && r.contains(p)) {
            self.did(places::RENDER_SETTING, Kind::Click);
            let s = &mut self.render.settings;
            match *control {
                Control::Format(f) => {
                    s.format = f;
                    s.depth = s.depth_for_format();
                }
                Control::Bits(d) => s.depth = d,
                Control::Bitrate(b) => s.bitrate = b,
                Control::Rate(r) => s.rate = r,
                Control::Dither(d) => s.dither = d,
                Control::TailAuto => s.tail = None,
                Control::Through(t) => s.through_master = t,
                Control::Channels(c) => s.channels = c,
                Control::Midi(m) => s.midi = m,
                Control::Plugins(i) => s.plugins = i,
                Control::StemFx(on) => s.stem_fx = on,
                // The kind chosen again keeps the target typed.
                Control::Normalize(n) if chosen(s, Control::Normalize(n)) => {}
                Control::Normalize(n) => s.normalize = n,
                Control::NormalizeEach(each) => s.normalize_each = each,
            }
            return;
        }
        if let Some((field, _)) = layout.fields.iter().find(|(_, r)| in_settings && r.contains(p)) {
            self.press_on(places::RENDER_FIELD);
            if self.render.editing.as_ref().is_some_and(|(f, _)| f == field) {
                return;
            }
            self.does(Kind::Click);
            let text = match field {
                Field::Pattern => self.render.settings.pattern.clone(),
                Field::Tail => self.render.settings.tail.map_or_else(String::new, |t| tail_text(t).trim_end_matches(" s").into()),
                Field::Target => target_text(self.render.settings.normalize).0,
            };
            self.render.editing = Some((*field, TextField::selected(text)));
            return;
        }
        if in_settings && layout.load.contains(p) {
            self.press_on(places::RENDER_PRESET);
            self.render.asking = Some(("render.load_preset", layout.load));
        } else if in_settings && layout.save.contains(p) {
            self.press_on(places::RENDER_PRESET);
            self.render.asking = Some(("render.save_preset", layout.save));
        } else if layout.render.contains(p) {
            self.did(places::RENDER_START, Kind::Click);
            self.run_command("render.start", Value::Null);
        } else if !layout.jobs_list.contains(p) {
            self.press_on(places::RENDER_REST);
        } else if let Some((path, _)) = layout.files.iter().find(|(_, r)| r.contains(p)) {
            self.did(places::RENDER_FILE, Kind::Click);
            self.run_command("render.reveal", json!({ "path": path.to_string_lossy() }));
        } else if let Some(n) = layout.jobs.iter().position(|(_, c)| c.is_some_and(|c| c.contains(p))) {
            // Newest first on screen.
            let index = self.render.jobs.len() - 1 - n;
            self.did(places::RENDER_CANCEL, Kind::Click);
            self.render.jobs[index].task.cancel();
        } else {
            self.press_on(places::RENDER_REST);
        }
    }

    /// Ticks all of `cells`, or when they all are, none.
    fn toggle_all(&mut self, cells: &[(Source, Range)]) {
        if cells.iter().all(|c| self.render.ticks.contains(c)) {
            cells.iter().for_each(|c| {
                self.render.ticks.remove(c);
            });
        } else {
            self.render.ticks.extend(cells.iter().copied());
        }
    }

    fn draw_render(&self, painter: &Painter, layout: &RenderLayout) {
        let t = &self.theme;
        let zone = layout.zone;
        panel::draw_ground(painter, t, zone, self.zone.grip.held());
        for panel in [layout.matrix, layout.settings, layout.output] {
            painter.rect_filled(panel, 4.0, t.strip);
        }
        self.draw_matrix(painter, layout);
        self.draw_settings(painter, layout);
        self.draw_output(painter, layout);
    }

    fn draw_matrix(&self, painter: &Painter, layout: &RenderLayout) {
        let t = &self.theme;
        let m = layout.matrix;
        let small = FontId::proportional(10.0);
        let body = FontId::proportional(11.0);
        let scope = self.render_scope("", "");
        let project = self.session.project();
        let flat = project.tracks_flat();
        let colour_of = |id: TrackId| t.track_colour_of(&flat, id);
        let heads = scroll::view(
            painter,
            Rect::from_min_max(pos2(m.left() + NAME_W, m.top()), pos2(m.right(), m.top() + HEAD_H)),
            scroll::Axis::Across,
        );
        let names = scroll::view(
            painter,
            Rect::from_min_max(pos2(m.left(), m.top() + HEAD_H), pos2(m.left() + NAME_W, m.bottom())),
            scroll::Axis::Down,
        );
        let cells = painter.with_clip_rect(Rect::from_min_max(pos2(m.left() + NAME_W, m.top() + HEAD_H), m.max));
        let corner = Rect::from_min_size(m.min, vec2(NAME_W, HEAD_H));
        painter.text(pos2(corner.left() + 8.0, corner.center().y), Align2::LEFT_CENTER, "Source", small.clone(), t.faint);
        painter.line_segment(
            [pos2(m.left() + 4.0, m.top() + HEAD_H), pos2(m.right() - 4.0, m.top() + HEAD_H)],
            Stroke::new(1.0, t.line),
        );
        for (range, head) in &layout.columns {
            let title = scope.range_name(*range).unwrap_or_default();
            let usable = scope.span(*range).is_ok();
            if let Range::Section(id) = range {
                // A section's colour as a band under its name, as in the Sections lane.
                let sections = &project.props.sections[..];
                if let Some(n) = sections.iter().position(|s| s.id == *id) {
                    let [r, g, b] = self.section_colour(n, &sections[n]);
                    let band = Rect::from_min_max(
                        pos2(head.left() + 6.0, head.bottom() - 4.0),
                        pos2(head.right() - 6.0, head.bottom() - 2.0),
                    );
                    heads.rect_filled(band, 1.0, Color32::from_rgb(r, g, b));
                }
            }
            let ink = if usable { t.text } else { t.faint };
            let room = head.shrink2(vec2(4.0, 0.0));
            let galley = crate::scroll::fitted(painter, title, small.clone(), ink, room.width());
            heads.galley(
                pos2(room.center().x - galley.size().x * 0.5, head.center().y - galley.size().y * 0.5 - 1.0),
                galley,
                ink,
            );
        }
        // A top-level folder's rows, its own and those under it, are tinted in its colour,
        // as its group is in the mixer.
        let mut group: Option<[u8; 3]> = None;
        let body_area = painter.with_clip_rect(Rect::from_min_max(pos2(m.left(), m.top() + HEAD_H), m.max));
        for (source, depth, row) in &layout.rows {
            let Source::Track(id) = source else { continue };
            if *depth == 0 {
                let folder = flat.iter().any(|(tr, _)| tr.id == *id && !tr.children.is_empty());
                group = folder.then(|| colour_of(*id));
            }
            if let Some(colour) = group {
                let band = Rect::from_min_max(pos2(m.left() + 3.0, row.top()), pos2(m.right() - 3.0, row.bottom()));
                body_area.rect_filled(band, 0.0, tint(colour, 0.10, t.strip));
            }
        }
        for (source, depth, row) in &layout.rows {
            let selected = matches!(source, Source::Track(id) if self.session.view().selection.tracks.contains(id));
            if selected {
                names.rect_filled(row.shrink2(vec2(2.0, 1.0)), 3.0, t.line);
            }
            let x = row.left() + 8.0 + *depth as f32 * INDENT;
            let (title, ink) = match source {
                Source::Master => ("Master".to_string(), t.text),
                Source::Track(id) => {
                    let colour = colour_of(*id);
                    let mark = Rect::from_min_size(pos2(x, row.center().y - 5.0), vec2(3.0, 10.0));
                    names.rect_filled(mark, 1.0, Color32::from_rgb(colour[0], colour[1], colour[2]));
                    (scope.source_name(*source).unwrap_or_default(), t.text)
                }
            };
            let text_x = if matches!(source, Source::Master) { x } else { x + 8.0 };
            // A track with MIDI says so at the row's end: its cells can write a .mid (N-6).
            let mut right = row.right() - 6.0;
            if let Source::Track(id) = source
                && flat.iter().any(|(tr, _)| tr.id == *id && moody_engine::render::has_midi(tr))
            {
                let tag = painter.layout_no_wrap("MIDI".into(), small.clone(), t.faint);
                right -= tag.size().x;
                names.galley(pos2(right, row.center().y - tag.size().y * 0.5), tag, t.faint);
                right -= 6.0;
            }
            let galley = crate::scroll::fitted(painter, title, body.clone(), ink, right - text_x);
            names.galley(pos2(text_x, row.center().y - galley.size().y * 0.5), galley, ink);
            if matches!(source, Source::Master) {
                let y = row.bottom() - 0.5;
                cells.line_segment([pos2(m.left() + NAME_W, y), pos2(m.right() - 4.0, y)], Stroke::new(1.0, t.line));
                names.line_segment([pos2(m.left() + 4.0, y), pos2(m.left() + NAME_W, y)], Stroke::new(1.0, t.line));
            }
        }
        // How far the matrix is scrolled, when it does not fit: thin bars, as the mixer has.
        let (tall, wide) = self.matrix_size();
        let (room_w, room_h) = (m.width() - NAME_W, m.height() - HEAD_H);
        let across = Rect::from_min_max(pos2(m.left() + NAME_W, m.bottom() - 4.0), pos2(m.right() - 6.0, m.bottom() - 2.0));
        crate::scroll::draw_bar(painter, t, across, room_w, wide, self.render.scroll.x);
        let down = Rect::from_min_max(pos2(m.right() - 4.0, m.top() + HEAD_H), pos2(m.right() - 2.0, m.bottom() - 6.0));
        crate::scroll::draw_bar(painter, t, down, room_h, tall, self.render.scroll.y);
        for ((source, range), cell) in &layout.cells {
            let usable = scope.span(*range).is_ok();
            let on = self.render.ticks.contains(&(*source, *range));
            match (on, usable) {
                (true, true) => {
                    cells.rect_filled(*cell, 3.0, t.accent);
                    let c = cell.center();
                    let tick = vec![c + vec2(-3.5, 0.0), c + vec2(-1.0, 2.5), c + vec2(3.5, -2.5)];
                    cells.add(egui::Shape::line(tick, Stroke::new(1.6, t.bg)));
                }
                (true, false) => {
                    cells.rect_stroke(*cell, 3.0, Stroke::new(1.0, t.armed), StrokeKind::Inside);
                }
                (false, _) => {
                    cells.rect_stroke(*cell, 3.0, Stroke::new(1.0, if usable { t.dim } else { t.line }), StrokeKind::Inside);
                }
            }
        }
    }

    fn draw_settings(&self, painter: &Painter, layout: &RenderLayout) {
        let t = &self.theme;
        let painter = &scroll::view(painter, settings_list(layout.settings), scroll::Axis::Down);
        let s = &self.render.settings;
        let label = |y: f32, text: &str| panel::setting_label(painter, t, layout.settings, y, text);
        let button = |r: Rect, text: &str, on: bool| crate::kit::button::text(painter, t, r, text, crate::kit::State::Rest, on);
        for (title, buttons) in &setting_rows(s, project_rate(self.session.project()), self.stems_ticked()) {
            if let Some(first) = buttons.first().and_then(|(c, _)| layout.button(*c)) {
                label(first.center().y, title);
            }
            for (control, text) in buttons {
                if let Some(r) = layout.button(*control) {
                    button(r, text, chosen(s, *control));
                }
            }
        }
        if let Some(auto) = layout.button(Control::TailAuto) {
            label(auto.center().y, "Tail");
            button(auto, "Auto", s.tail.is_none());
        }
        let field = |f: Field, shown: String, ghost: bool| {
            let Some(r) = layout.field(f) else { return };
            let editing = self.render.editing.as_ref().filter(|(e, _)| *e == f);
            crate::kit::value::edged_box(painter, t, r, crate::kit::value::TYPING_R, editing.is_some());
            let clip = painter.with_clip_rect(r.shrink(1.0));
            let font = FontId::proportional(11.0);
            match editing {
                Some((_, text)) => paint_field(&clip, text, r.shrink2(vec2(5.0, 0.0)), font, t),
                None => {
                    // Too long for the field, it ends in "…" rather than being cut.
                    let ink = if ghost { t.faint } else { t.text };
                    let galley = crate::scroll::fitted(painter, shown, font, ink, r.width() - 10.0);
                    clip.galley(pos2(r.left() + 5.0, r.center().y - galley.size().y * 0.5), galley, ink);
                }
            }
        };
        let tail = match s.tail {
            Some(tail) => (tail_text(tail), false),
            None => ("from the fx".to_string(), true),
        };
        field(Field::Tail, tail.0, tail.1);
        if let Some(r) = layout.field(Field::Target) {
            let (value, unit) = target_text(s.normalize);
            label(r.center().y, "Target");
            field(Field::Target, value, false);
            let held = matches!(s.normalize, Normalize::Loudness(_)).then_some(", its peak under −1 dBTP").unwrap_or_default();
            let note = format!("{unit}{held}");
            let room = layout.settings.right() - r.right() - 12.0;
            let galley = crate::scroll::fitted(painter, note, FontId::proportional(10.0), t.faint, room);
            painter.galley(pos2(r.right() + 6.0, r.center().y - galley.size().y * 0.5), galley, t.faint);
        }
        if let Some(r) = layout.field(Field::Pattern) {
            label(r.center().y, "Name");
        }
        field(Field::Pattern, s.pattern.clone(), false);
        if layout.load.is_positive() {
            label(layout.load.center().y, "Preset");
            let preset = self.render.preset.clone().unwrap_or_else(|| "Load…".into());
            button(layout.load, &preset, false);
            button(layout.save, "Save as…", false);
        }
        let track = Rect::from_min_max(
            pos2(layout.settings.right() - 4.0, layout.settings.top() + 4.0),
            pos2(layout.settings.right() - 2.0, layout.settings.bottom() - 4.0),
        );
        crate::scroll::draw_bar(
            painter,
            t,
            track,
            layout.settings.height() - 8.0,
            layout.settings_h,
            self.render.settings_scroll,
        );
    }

    fn draw_output(&self, painter: &Painter, layout: &RenderLayout) {
        let t = &self.theme;
        let painter = &painter.with_clip_rect(layout.output);
        let small = FontId::proportional(10.0);
        let body = FontId::proportional(11.0);
        let preview = self.render_preview();
        let ready = preview.iter().filter(|p| p.is_ok()).count();
        let s = if ready == 1 { "" } else { "s" };
        let r = layout.render;
        let can = ready > 0;
        crate::kit::form::primary(painter, t, r, &format!("Render {ready} file{s}"), can);

        // The names, as they will be written, or why a tick cannot be.
        let p = layout.preview;
        // Over the names: a token mistyped, the tokens while the pattern is typed, or else
        // the folder they go into.
        let unknown = self.render_unknown_tokens();
        let editing = matches!(self.render.editing, Some((Field::Pattern, _)));
        let (head, ink) = if !unknown.is_empty() {
            let s = if unknown.len() == 1 { "" } else { "s" };
            (format!("Not a token{s}: {}", unknown.join(" ")), t.armed)
        } else if editing {
            (TOKENS.iter().map(|(t, _)| format!("{{{t}}}")).collect::<Vec<_>>().join(" "), t.faint)
        } else {
            let folder = self.render_folder();
            let shown_folder = folder.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
            (format!("Into {shown_folder}"), t.faint)
        };
        let into = crate::scroll::fitted(painter, head, small.clone(), ink, p.width());
        painter.galley(pos2(p.left(), p.top() + 6.0 - into.size().y * 0.5), into, ink);
        let outer = painter;
        let painter = &scroll::view(outer, layout.names_area, scroll::Axis::Down);
        for (n, r) in &layout.names {
            let (text, note, ink, font) = match preview.get(*n) {
                Some(Ok(named)) => (named.name.clone(), named.note.clone(), t.text, &body),
                Some(Err(why)) => (why.clone(), None, t.armed, &small),
                None => ("Tick a source under a range".to_string(), None, t.faint, &small),
            };
            // A name that got a number says why, after it, in small type.
            let note = note.map(|n| format!("  {n}"));
            let note_w = note.as_ref().map_or(0.0, |n| painter.layout_no_wrap(n.clone(), small.clone(), t.faint).size().x);
            let text = match preview.get(*n) {
                Some(Ok(_)) => fitted_middle(painter, &text, font, r.width() - 6.0 - note_w),
                _ => text,
            };
            let mut job = egui::text::LayoutJob::default();
            job.append(&text, 0.0, egui::TextFormat::simple(font.clone(), ink));
            if let Some(note) = note {
                job.append(&note, 0.0, egui::TextFormat::simple(small.clone(), t.faint));
            }
            job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 6.0);
            let galley = painter.layout_job(job);
            painter.galley(pos2(r.left(), r.top() + 2.0 + (LINE_H - 4.0 - galley.size().y) * 0.5), galley, ink);
        }
        let a = layout.names_area;
        let track = Rect::from_min_max(pos2(a.right() + 3.0, a.top()), pos2(a.right() + 5.0, a.bottom()));
        scroll::draw_bar(outer, t, track, a.height(), layout.names_h, self.render.preview_scroll);

        // The jobs, newest first: a bar each, and their files.
        let l = layout.jobs_list;
        let track = Rect::from_min_max(pos2(l.right() + 3.0, l.top()), pos2(l.right() + 5.0, l.bottom()));
        scroll::draw_bar(outer, t, track, l.height(), layout.jobs_h, self.render.jobs_scroll);
        let painter = &scroll::view(outer, l, scroll::Axis::Down);
        let mut files = layout.files.iter();
        let lines: Vec<Vec<FileLine>> = self.render.jobs.iter().map(JobView::lines).collect();
        for (job_n, line_n, line) in &layout.job_lines {
            let job = &self.render.jobs[*job_n];
            let done = job.task.is_done();
            let results = job.results();
            let Some(n) = line_n else {
                let (head, cancel) = layout.jobs[self.render.jobs.len() - 1 - job_n];
                let waves = lines[*job_n].iter().any(|f| f.wave.is_some());
                let speed = job.task.speed().filter(|(x, _)| x.is_finite() && *x > 0.0);
                let state = match job.task.preparing() {
                    Some(_) if job.task.borrowing() => "waiting for the playing plug-ins".into(),
                    Some((n, of)) => format!("loading plug-ins {n} of {of}"),
                    None if !done && job.task.normalizing() => "normalizing".into(),
                    None if !done => {
                        let percent = format!("{:.0} %", job.task.fraction() * 100.0);
                        match speed {
                            Some((x, _)) => format!("{percent} · {}", speed_text(x)),
                            None => percent,
                        }
                    }
                    None => {
                        let wrote = results.iter().filter(|r| r.outcome == Outcome::Wrote).count();
                        match results.iter().filter(|r| r.outcome == Outcome::Cancelled).count() {
                            0 if wrote == results.len() => match speed {
                                Some((x, took)) => format!("done in {:.1} s · {}", took.as_secs_f64(), speed_text(x)),
                                None => "done".into(),
                            },
                            0 => format!("{wrote} of {} written", results.len()),
                            _ => "cancelled".into(),
                        }
                    }
                };
                // The clips of all its files so far, in the clip colour.
                let clips: usize = lines[*job_n].iter().filter_map(|f| f.wave.as_ref()).map(|w| w.clips().len()).sum();
                let title_room = head.width() - if cancel.is_some() { 22.0 } else { 0.0 };
                let mut text = egui::text::LayoutJob::default();
                text.append(&job.label, 0.0, egui::TextFormat::simple(body.clone(), t.text));
                text.append(&format!("  {state}"), 0.0, egui::TextFormat::simple(small.clone(), t.dim));
                if clips > 0 {
                    let s = if clips == 1 { "" } else { "s" };
                    text.append(&format!(" · {clips} clip{s}"), 0.0, egui::TextFormat::simple(small.clone(), t.clip));
                }
                text.wrap = egui::text::TextWrapping::truncate_at_width(title_room);
                let galley = painter.layout_job(text);
                painter.galley(pos2(head.left(), head.top() + LINE_H * 0.5 - galley.size().y * 0.5), galley, t.text);
                // The waveforms are the progress once a pass writes them; till then, a bar.
                if !waves {
                    let bar = Rect::from_min_size(pos2(head.left(), head.top() + LINE_H + 1.0), vec2(head.width(), BAR_H));
                    // Full when every file was written; a job that stopped short leaves it empty.
                    let whole = results.iter().all(|r| r.outcome == Outcome::Wrote);
                    let fraction = match done {
                        true if whole => 1.0,
                        true => 0.0,
                        false => job.task.fraction() as f32,
                    };
                    panel::draw_progress(painter, t, bar, fraction);
                }
                if let Some(c) = cancel {
                    crate::kit::button::cancel(painter, t, c);
                }
                continue;
            };
            let Some(file) = lines[*job_n].get(*n) else { continue };
            let centre = line.top() + LINE_H * 0.5;
            match file.result.as_ref().map(|r| &r.outcome) {
                Some(Outcome::Wrote) | None => {
                    let written = file.result.is_some();
                    let reveal = if written { files.next().map(|(_, r)| *r) } else { None };
                    let mut right = reveal.map_or(line.right(), |r| r.left() - 4.0);
                    let result = file.result.as_ref();
                    // How loud it came out: under its waveform, or after its name without one.
                    let measured = result.and_then(|r| r.reading).map(|reading| {
                        // Over 0 dBTP it clips: said in the clip colour. An MP3 is read as it
                        // decodes, and a player's own decoder may land a little higher: over -1.
                        let limit = if file.name.ends_with(".mp3") { -1.0 } else { 0.0 };
                        let ink = if reading.true_peak >= limit + 0.05 { t.clip } else { t.dim };
                        (reading_text(reading), ink)
                    });
                    if file.wave.is_none()
                        && let Some((text, ink)) = &measured
                    {
                        let galley = painter.layout_no_wrap(text.clone(), small.clone(), *ink);
                        right -= galley.size().x;
                        painter.galley(pos2(right, centre - galley.size().y * 0.5), galley, *ink);
                        right -= 8.0;
                    }
                    let ink = if written { t.text } else { t.dim };
                    let name = fitted_middle(painter, &file.name, &body, right - line.left() - 12.0);
                    let galley = painter.layout_no_wrap(name, body.clone(), ink);
                    if written {
                        painter.circle_filled(pos2(line.left() + 3.0, centre), 2.5, t.meter);
                    } else {
                        painter.circle_stroke(pos2(line.left() + 3.0, centre), 2.5, Stroke::new(1.0, t.dim));
                    }
                    painter.galley(pos2(line.left() + 12.0, centre - galley.size().y * 0.5), galley, ink);
                    if let Some(r) = reveal {
                        painter.text(pos2(r.right(), centre), Align2::RIGHT_CENTER, "Reveal", small.clone(), t.accent);
                    }
                    let Some(wave) = &file.wave else { continue };
                    let area =
                        Rect::from_min_size(pos2(line.left() + 12.0, line.top() + LINE_H), vec2(line.width() - 12.0, WAVE_H));
                    draw_wave(painter, t, area, wave);
                    // Under it: what it measured and the gain it was given, or how far it is.
                    let mut text = egui::text::LayoutJob::default();
                    let mono = FontId::monospace(10.0);
                    let mut add = |s: String, ink: Color32| {
                        let gap = if text.text.is_empty() { "" } else { "   " };
                        text.append(&format!("{gap}{s}"), 0.0, egui::TextFormat::simple(mono.clone(), ink));
                    };
                    match result {
                        Some(r) => {
                            if let Some((m, ink)) = measured {
                                add(m, ink);
                            }
                            if let Some(gain) = r.gain {
                                add(format!("normalized {gain:+.1} dB"), t.faint);
                            }
                        }
                        None => add(format!("{} of {}", mss(wave.reached * wave.secs), mss(wave.secs)), t.faint),
                    }
                    if let Some(clips) = clips_text(wave) {
                        add(clips, t.clip);
                    }
                    text.wrap = egui::text::TextWrapping::truncate_at_width(area.width());
                    let galley = painter.layout_job(text);
                    let y = area.bottom() + 2.0 + LINE_H * 0.5 - galley.size().y * 0.5;
                    painter.galley(pos2(area.left(), y), galley, t.text);
                }
                Some(outcome) => {
                    // A failure in the record colour; a cancel was asked for, so it is calm.
                    let (why, ink) = match outcome {
                        Outcome::Failed(why) => (why.clone(), t.armed),
                        _ => ("cancelled".into(), t.faint),
                    };
                    let mut job = egui::text::LayoutJob::default();
                    job.append(&file.name, 0.0, egui::TextFormat::simple(body.clone(), t.dim));
                    job.append(&format!("  {why}"), 0.0, egui::TextFormat::simple(small.clone(), ink));
                    job.wrap = egui::text::TextWrapping::truncate_at_width(line.width() - 12.0);
                    let galley = painter.layout_job(job);
                    painter.circle_stroke(pos2(line.left() + 3.0, centre), 2.5, Stroke::new(1.0, ink));
                    painter.galley(pos2(line.left() + 12.0, centre - galley.size().y * 0.5), galley, t.text);
                }
            }
        }
    }
}

/// A file's waveform in `area`: a bar per column from the middle, as high as its peak, in
/// the accent; a column that clipped in the clip colour with a mark over it. Drawn as far as
/// it is written, with a line at that edge while it is still being written.
fn draw_wave(painter: &Painter, t: &crate::theme::Theme, area: Rect, wave: &Wave) {
    let n = wave.columns.len().max(1);
    let w = area.width() / n as f32;
    let mid = area.center().y;
    painter.hline(area.x_range(), mid, Stroke::new(0.5, t.dim.gamma_multiply(0.25)));
    let ink = t.accent.gamma_multiply(0.7);
    let upto = (wave.reached * n as f64).ceil() as usize;
    for (c, &peak) in wave.columns.iter().enumerate().take(upto) {
        let x = area.left() + c as f32 * w;
        let a = (peak.min(1.0) * area.height() * 0.5).max(0.3);
        let clipped = peak >= 1.0;
        let bar = Rect::from_min_max(pos2(x, mid - a), pos2(x + (w * 0.8).max(0.6), mid + a));
        painter.rect_filled(bar, 0.0, if clipped { t.clip } else { ink });
        if clipped {
            let mark = Rect::from_min_max(pos2(x - 1.0, area.top()), pos2(x + w * 0.8 + 1.0, area.top() + 3.0));
            painter.rect_filled(mark, 0.0, t.clip);
        }
    }
    if wave.reached < 1.0 {
        let x = area.left() + area.width() * wave.reached as f32;
        painter.vline(x, area.y_range(), Stroke::new(1.0, t.text));
    }
}

/// Where the settings' rows scroll within the settings' column.
fn settings_list(settings: Rect) -> Rect {
    settings.shrink2(vec2(0.0, 4.0))
}
