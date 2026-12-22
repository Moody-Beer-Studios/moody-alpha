//! Rendering to files (N-1, N-2, E-5): a job is a list of files, each a source (the master,
//! or one track's output: a stem) over a range (the song, the time selection, a section),
//! with a tail. The graph is compiled for the file's rate with the long resampler, run on a
//! thread of its own from a snapshot of the project, and written as it goes.
//!
//! A stem is what one track hands on: its items, its children and what the sends to it
//! bring, through its own fx, fader and pan, as it is heard in the mix. Every other track
//! still runs, so that what reaches the track is as in the mix; only the way to the master
//! bus is shut for all but it. What its sends feed is in the stem when the track it sends to
//! is part of it (a return inside the same folder), and otherwise not. So the stems of the
//! top-level tracks, taken before the master, add up to the master bus (`Tap`). A stem
//! goes through the master's fx and fader when the job says so.

mod encode;
pub mod midifile;
mod names;
mod preset;
mod run;

pub use names::{TOKENS, expand, file_names, today, unknown_tokens};
pub use preset::{Place, Preset, RangeSpec, SourceSpec, presets_in};
#[cfg(target_os = "macos")]
pub use run::render_class;
pub use run::{COLUMNS, Clip, FileResult, Job, Outcome, Progress, Reading, Running, Watch, Wave, run, run_on};
// The model's own, so that a caller needs no other crate to read what a .mid holds.
pub use midifile::{has_midi, no_audio, song, song_of_route, tracks_of};
pub use moody_model::smf;

use crate::media::Media;
use moody_model::{ArrangementId, Project, SectionId, TrackId};
use std::path::{Path, PathBuf};

/// Where a project keeps its render presets: in its folder beside the document, where they
/// go with a copy of it (ARCHITECTURE §9), not in `.moody/`, which may be thrown away.
pub fn project_presets_dir(project_dir: &Path) -> PathBuf {
    project_dir.join("presets").join("render")
}

/// Where the render presets every project sees are kept, in Moody's config folder.
pub fn global_presets_dir(config_dir: &Path) -> PathBuf {
    config_dir.join("render-presets")
}

/// The folder `settings` write to: relative to the project's folder, or absolute.
pub fn output_dir(settings: &Settings, project_dir: &Path) -> PathBuf {
    let folder = settings.folder.trim();
    let folder = if folder.is_empty() { DEFAULT_FOLDER } else { folder };
    project_dir.join(folder)
}

/// The rate a project renders at when nothing names another: the rate it records at, or
/// before it has recorded, the rate most of its audio files have, or 48 kHz. Never the
/// device's: `moody render` has none, and the window and it must write the same files (N-8).
pub fn project_rate(project: &Project) -> u32 {
    if let Some(rate) = project.record_rate {
        return rate;
    }
    let mut counts: Vec<(u32, usize)> = Vec::new();
    for source in &project.sources {
        match counts.iter_mut().find(|(r, _)| *r == source.rate) {
            Some((_, n)) => *n += 1,
            None => counts.push((source.rate, 1)),
        }
    }
    // The most files; of as many, the higher rate.
    counts.into_iter().max_by_key(|&(rate, n)| (n, rate)).map_or(48_000, |(rate, _)| rate)
}

/// The rates a render can be asked for besides the project's own.
pub const RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];

/// The longest tail a render takes from the fx by itself: a reverb that says it never ends
/// is cut here. One typed in is taken as it is.
pub const TAIL_CAP: f64 = 10.0;

/// What a render writes when nothing says otherwise.
pub const DEFAULT_PATTERN: &str = "{project} - {source} - {range}";
pub const DEFAULT_FOLDER: &str = "Renders";

/// The kind of file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Wav,
    Flac,
    /// Constant bitrate, from rusty_mp3 (pure Rust, Apache-2.0). Takes the float mix: no
    /// depth, no dither, and no rate above 48 kHz.
    Mp3,
}

/// The bitrates the Render panel offers, kbps. A preset may name any of `MP3_BITRATES`.
pub const BITRATES: [u32; 4] = [128, 192, 256, 320];

/// Every bitrate of MPEG-1 Layer III, kbps.
pub const MP3_BITRATES: [u32; 14] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320];

impl Format {
    pub const ALL: [Format; 3] = [Format::Wav, Format::Flac, Format::Mp3];

    /// As presets and the command line write it, and the file's extension.
    pub fn name(self) -> &'static str {
        match self {
            Format::Wav => "wav",
            Format::Flac => "flac",
            Format::Mp3 => "mp3",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Format::Wav => "WAV",
            Format::Flac => "FLAC",
            Format::Mp3 => "MP3",
        }
    }

    pub fn parse(text: &str) -> Option<Format> {
        Format::ALL.into_iter().find(|f| f.name().eq_ignore_ascii_case(text.trim()))
    }

    /// The sample formats it can hold; none for MP3, which has no depth.
    pub fn depths(self) -> &'static [Depth] {
        match self {
            Format::Wav => &[Depth::Int16, Depth::Int24, Depth::Float32],
            Format::Flac => &[Depth::Int16, Depth::Int24],
            Format::Mp3 => &[],
        }
    }

    /// Whether settings of `depth` can be written in it: MP3 ignores the depth.
    pub fn holds(self, depth: Depth) -> bool {
        self == Format::Mp3 || self.depths().contains(&depth)
    }

    /// The rate a file of this format is written at for a render at `rate`: MP3 holds 32,
    /// 44.1 and 48 kHz, so 88.2 and 96 are halved, and any other rate goes to 48 or 44.1,
    /// whichever it is a multiple of.
    pub fn rate_for(self, rate: u32) -> u32 {
        if self != Format::Mp3 {
            return rate;
        }
        let mut r = rate;
        while r > 48_000 {
            r /= 2;
        }
        match r {
            32_000 | 44_100 | 48_000 => r,
            _ if rate.is_multiple_of(11_025) => 44_100,
            _ => 48_000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Depth {
    Int16,
    Int24,
    Float32,
}

impl Depth {
    pub const ALL: [Depth; 3] = [Depth::Int16, Depth::Int24, Depth::Float32];

    pub fn bits(self) -> u32 {
        match self {
            Depth::Int16 => 16,
            Depth::Int24 => 24,
            Depth::Float32 => 32,
        }
    }

    /// 16, 24, or 32 for float.
    pub fn from_bits(bits: u32) -> Option<Depth> {
        Depth::ALL.into_iter().find(|d| d.bits() == bits)
    }

    pub fn title(self) -> &'static str {
        match self {
            Depth::Int16 => "16-bit",
            Depth::Int24 => "24-bit",
            Depth::Float32 => "32-bit float",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Channels {
    Stereo,
    /// Left and right, halved and added: a centred mono track comes out as it went in.
    Mono,
}

impl Channels {
    pub fn count(self) -> usize {
        match self {
            Channels::Stereo => 2,
            Channels::Mono => 1,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Channels::Stereo => "stereo",
            Channels::Mono => "mono",
        }
    }

    pub fn parse(text: &str) -> Option<Channels> {
        [Channels::Stereo, Channels::Mono].into_iter().find(|c| c.name().eq_ignore_ascii_case(text.trim()))
    }
}

/// Whether the cells of tracks with MIDI write a `.mid` as well as their audio (N-6). A
/// track with MIDI and nothing to play it (`midifile::no_audio`: it plays to hardware, or
/// has no instrument) writes its `.mid` whatever this says, and no audio.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MidiFiles {
    /// Audio only.
    #[default]
    No,
    /// Audio, and a `.mid` beside it of each cell whose source has MIDI.
    Also,
    /// A `.mid` only: no audio is rendered. The master's is every track with MIDI.
    Only,
}

impl MidiFiles {
    pub const ALL: [MidiFiles; 3] = [MidiFiles::No, MidiFiles::Also, MidiFiles::Only];

    /// As presets and the command line write it.
    pub fn name(self) -> &'static str {
        match self {
            MidiFiles::No => "no",
            MidiFiles::Also => "also",
            MidiFiles::Only => "only",
        }
    }

    pub fn parse(text: &str) -> Option<MidiFiles> {
        let text = text.trim().to_lowercase();
        match text.as_str() {
            "off" | "false" => Some(MidiFiles::No),
            "on" | "true" => Some(MidiFiles::Also),
            _ => MidiFiles::ALL.into_iter().find(|m| m.name() == text),
        }
    }
}

/// Which instances of the project's plug-ins a render in the window runs. `moody render`
/// has none playing, so it always makes its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Instances {
    /// The ones that play, lent to it: no plug-in is made twice, so it takes no more memory,
    /// and nothing plays until it is done.
    #[default]
    Playing,
    /// Its own, made for it with the playing ones' settings: playback goes on, and every
    /// plug-in is in memory twice meanwhile.
    Own,
}

impl Instances {
    pub const ALL: [Instances; 2] = [Instances::Playing, Instances::Own];

    /// As presets write it.
    pub fn name(self) -> &'static str {
        match self {
            Instances::Playing => "playing",
            Instances::Own => "own",
        }
    }

    pub fn parse(text: &str) -> Option<Instances> {
        let text = text.trim().to_lowercase();
        Instances::ALL.into_iter().find(|i| i.name() == text)
    }
}

/// How a job's files are made, whatever their sources and ranges.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub format: Format,
    pub depth: Depth,
    /// `None`: the project's rate (or the engine's, when the project has none).
    pub rate: Option<u32>,
    /// `None`: on for 16-bit, off for 24. Never for float.
    pub dither: Option<bool>,
    /// Seconds rendered past each range, items silent; `None`: the longest fx tail, at most
    /// `TAIL_CAP`.
    pub tail: Option<f64>,
    /// Stems go through the master's fx and fader; else they are taken as they reach it.
    pub through_master: bool,
    pub channels: Channels,
    pub pattern: String,
    /// Where the files go: relative to the project's folder, or absolute.
    pub folder: String,
    /// Whether MIDI tracks write a `.mid` too (N-6).
    pub midi: MidiFiles,
    /// Which plug-in instances it runs.
    pub plugins: Instances,
    /// An MP3's bitrate, kbps (`MP3_BITRATES`); nothing else reads it.
    pub bitrate: u32,
    /// Stems are rendered through their tracks' fx; off, each stem's track and those under
    /// it run their instruments and no other fx (the master's fx are the master's).
    pub stem_fx: bool,
    /// Whether, and to what, the files are brought by one gain once rendered.
    pub normalize: Normalize,
    /// Each file to the target by itself; else the files of a pass (the master and the
    /// stems of a range) share one gain, the loudest meeting it, so the stems still add up.
    pub normalize_each: bool,
}

/// What a render's files are normalized to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Normalize {
    #[default]
    Off,
    /// The highest true peak, dBTP.
    Peak(f64),
    /// Integrated loudness, LUFS; a true peak is never brought above `LOUDNESS_CEILING`.
    Loudness(f64),
}

/// The highest true peak loudness normalizing lifts a file to, dBTP.
pub const LOUDNESS_CEILING: f64 = -1.0;

impl Normalize {
    pub const PEAK: f64 = -1.0;
    pub const LOUDNESS: f64 = -14.0;

    /// The gain, dB, that brings a file measured as `reading` to the target; none for a
    /// file of silence, which no gain makes louder.
    pub fn gain(self, reading: Reading) -> Option<f64> {
        if !reading.true_peak.is_finite() || reading.true_peak < -120.0 {
            return None;
        }
        match self {
            Normalize::Off => None,
            Normalize::Peak(target) => Some(target - reading.true_peak),
            Normalize::Loudness(target) => {
                let lufs = reading.integrated;
                (lufs.is_finite() && lufs > -70.0).then(|| (target - lufs).min(LOUDNESS_CEILING - reading.true_peak))
            }
        }
    }

    /// As presets and the command line write it: `off`, `peak:-1`, `lufs:-14`.
    pub fn text(self) -> String {
        match self {
            Normalize::Off => "off".into(),
            Normalize::Peak(db) => format!("peak:{db}"),
            Normalize::Loudness(db) => format!("lufs:{db}"),
        }
    }

    /// `off`, `peak`, `peak:-0.3`, `lufs`, `lufs:-16` (also `loudness`).
    pub fn parse(text: &str) -> Option<Normalize> {
        let text = text.trim().to_lowercase();
        let (kind, value) = match text.split_once(':') {
            Some((k, v)) => (k.trim().to_string(), Some(v.trim().parse::<f64>().ok().filter(|v| v.is_finite())?)),
            None => (text.clone(), None),
        };
        match kind.as_str() {
            "off" | "no" | "none" if value.is_none() => Some(Normalize::Off),
            "peak" => Some(Normalize::Peak(value.unwrap_or(Normalize::PEAK))),
            "lufs" | "loudness" => Some(Normalize::Loudness(value.unwrap_or(Normalize::LOUDNESS))),
            _ => None,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            format: Format::Wav,
            depth: Depth::Int24,
            rate: None,
            dither: None,
            tail: None,
            through_master: false,
            channels: Channels::Stereo,
            pattern: DEFAULT_PATTERN.into(),
            folder: DEFAULT_FOLDER.into(),
            midi: MidiFiles::No,
            plugins: Instances::Playing,
            bitrate: 320,
            stem_fx: true,
            normalize: Normalize::Off,
            normalize_each: false,
        }
    }
}

impl Settings {
    /// Whether the samples are dithered as they are cut down to integers.
    pub fn dithers(&self) -> bool {
        self.format != Format::Mp3 && self.depth != Depth::Float32 && self.dither.unwrap_or(self.depth == Depth::Int16)
    }

    /// The depth this format can hold nearest to the one asked for: FLAC has no float.
    pub fn depth_for_format(&self) -> Depth {
        match (self.format, self.depth) {
            (Format::Flac, Depth::Float32) => Depth::Int24,
            (_, depth) => depth,
        }
    }
}

/// What a file is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    Master,
    /// A track's output, a folder's with all under it: a stem.
    Track(TrackId),
}

/// The stretch of the song a file holds, before its tail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Range {
    /// From the start to the end of the last item.
    Song,
    /// The time selection of the window.
    Selection,
    Section(SectionId),
    /// An arrangement, as it plays (O-9): its sections one after another.
    Arrangement(ArrangementId),
}

/// What a job's sources and ranges are read against: the project and the window's state.
pub struct Scope<'a> {
    pub project: &'a Project,
    /// The time selection, if there is one (none without a window).
    pub selection: Option<(f64, f64)>,
    /// `{project}` in a name.
    pub name: &'a str,
    /// `{date}` in a name.
    pub date: &'a str,
    /// The rate a job renders at when its settings name none.
    pub rate: u32,
}

impl Scope<'_> {
    /// The sources there are: the master, then every track in the order of the tree, with
    /// its depth.
    pub fn sources(&self) -> Vec<(Source, usize)> {
        let tracks = self.project.tracks_flat();
        std::iter::once((Source::Master, 0)).chain(tracks.into_iter().map(|(t, depth)| (Source::Track(t.id), depth))).collect()
    }

    /// The ranges there are: the song, the selection, then each section (markers are no
    /// stretch), then each arrangement.
    pub fn ranges(&self) -> Vec<Range> {
        let sections = &self.project.props.sections[..];
        let sections = sections.iter().filter(|s| !s.is_marker()).map(|s| Range::Section(s.id));
        let arrangements = self.project.props.arrangements.iter().map(|a| Range::Arrangement(a.id));
        [Range::Song, Range::Selection].into_iter().chain(sections).chain(arrangements).collect()
    }

    pub fn source_name(&self, source: Source) -> Option<String> {
        match source {
            Source::Master => Some("Master".into()),
            Source::Track(id) => {
                let tracks = self.project.tracks_flat();
                tracks.iter().find(|(t, _)| t.id == id).map(|(t, _)| t.props.name.clone())
            }
        }
    }

    pub fn range_name(&self, range: Range) -> Option<String> {
        match range {
            Range::Song => Some("Song".into()),
            Range::Selection => Some("Selection".into()),
            Range::Section(id) => self.project.props.sections.iter().find(|s| s.id == id).map(|s| s.name.clone()),
            Range::Arrangement(id) => self.project.props.arrangements.iter().find(|a| a.id == id).map(|a| a.name.clone()),
        }
    }

    /// The stretches an arrangement plays, one after another; empty for any other range,
    /// which is one stretch of the song as it lies.
    pub fn route(&self, range: Range) -> Vec<(f64, f64)> {
        let Range::Arrangement(id) = range else { return Vec::new() };
        let props = &self.project.props;
        let found = props.arrangements.iter().find(|a| a.id == id);
        found.map(|a| a.legs(&props.sections).iter().map(|l| (l.start, l.end)).collect()).unwrap_or_default()
    }

    /// Where a range starts and ends, seconds, or why it cannot be rendered. An
    /// arrangement starts where its first section does and is as long as it plays: where
    /// it goes meanwhile is its `route`.
    pub fn span(&self, range: Range) -> Result<(f64, f64), String> {
        let (from, to) = match range {
            Range::Arrangement(id) => {
                self.project.props.arrangements.iter().find(|a| a.id == id).ok_or("the arrangement is gone")?;
                let route = self.route(range);
                let from = route.first().ok_or("the arrangement has no sections")?.0;
                (from, from + route.iter().map(|(a, b)| b - a).sum::<f64>())
            }
            Range::Song => (0.0, self.project.end()),
            Range::Selection => self.selection.ok_or("there is no time selection")?,
            Range::Section(id) => {
                let section = self.project.props.sections.iter().find(|s| s.id == id).ok_or("the section is gone")?;
                (section.start, section.end())
            }
        };
        if to - from < 0.001 {
            return Err(match range {
                Range::Song => "the song is empty".into(),
                _ => "the range is empty".into(),
            });
        }
        Ok((from, to))
    }

    /// The rate `settings` render at: the one asked for, or the project's, as the format
    /// can hold it.
    pub fn rate_of(&self, settings: &Settings) -> u32 {
        settings.format.rate_for(settings.rate.unwrap_or(self.rate))
    }

    /// The tracks a source's `.mid` holds: every track with MIDI for the master, the track
    /// and those under it with MIDI for a track; none when there is none.
    pub fn midi_tracks(&self, source: Source) -> Vec<TrackId> {
        midifile::tracks_of(self.project, source).iter().map(|t| t.id).collect()
    }

    /// Why a source has no audio to render, when it has none: a track with MIDI and nothing
    /// to play it (`midifile::no_audio`).
    pub fn no_audio(&self, source: Source) -> Option<String> {
        let Source::Track(id) = source else { return None };
        let project = self.project;
        let track = project.tracks_flat().into_iter().map(|(t, _)| t).find(|t| t.id == id)?;
        midifile::no_audio(project, track).then(|| match track.props.midi_out {
            Some(_) => "plays to hardware: no audio".to_string(),
            None => "no instrument: no audio".to_string(),
        })
    }
}

/// What a file of a job is.
#[derive(Clone, Debug, PartialEq)]
pub enum FileKind {
    /// Rendered through the graph.
    Audio,
    /// A Standard MIDI File of what the source's MIDI tracks play (`midifile`), with the
    /// project's name as its title.
    Midi { title: String },
}

/// A file a job will write, as worked out before it starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub source: Source,
    pub range: Range,
    pub from: f64,
    pub to: f64,
    /// The stretches played from `from`, one after another, when the range is an
    /// arrangement (`Scope::route`); empty for the song as it lies from `from` to `to`.
    pub route: Vec<(f64, f64)>,
    /// The file's name, and where it goes.
    pub name: String,
    /// The name the pattern gave, before a number kept it apart from another file.
    pub base: String,
    pub path: PathBuf,
    pub kind: FileKind,
    /// Said beside its name before it is written: why a cell writes this and not audio.
    pub note: Option<String>,
}

impl Planned {
    /// An audio file of `source` over `range`.
    #[allow(clippy::too_many_arguments)]
    pub fn audio(source: Source, range: Range, from: f64, to: f64, name: String, base: String, path: PathBuf) -> Planned {
        Planned { source, range, from, to, route: Vec::new(), name, base, path, kind: FileKind::Audio, note: None }
    }

    pub fn is_midi(&self) -> bool {
        matches!(self.kind, FileKind::Midi { .. })
    }

    /// Where the file's dither noise starts: from what it is of, so that the same file
    /// gets the same noise from the window and from `moody render` (N-8), and stems added
    /// together do not add the same noise up.
    pub fn seed(&self) -> u64 {
        let source = match self.source {
            Source::Master => "master".to_string(),
            Source::Track(id) => id.to_string(),
        };
        let range = match self.range {
            Range::Song => "song".to_string(),
            Range::Selection => "selection".to_string(),
            Range::Section(id) => id.to_string(),
            Range::Arrangement(id) => id.to_string(),
        };
        // FNV-1a: the same on every machine and in every build, as std's hasher is not.
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in source.bytes().chain(*b"/").chain(range.bytes()) {
            hash = (hash ^ byte as u64).wrapping_mul(0x0100_0000_01b3);
        }
        hash
    }
}

/// A cell that cannot be rendered, and why.
pub type Refused = ((Source, Range), String);

/// The job that renders `cells` of `scope` with `settings` into `folder`, from `project` (the
/// project as heard: frozen tracks whose files are lost thawed) and `media`; and the cells
/// that cannot be rendered, with why. The window and `moody render` both start here, so
/// that the same preset makes the same files (N-8).
pub fn prepare(
    scope: &Scope,
    settings: Settings,
    cells: &[(Source, Range)],
    folder: &Path,
    project: Project,
    media: Media,
) -> (Job, Vec<Refused>) {
    let mut files = Vec::new();
    let mut refused = Vec::new();
    for planned in file_names(scope, &settings, cells, folder) {
        match planned {
            Ok(file) => files.push(file),
            Err(why) => refused.push(why),
        }
    }
    let rate = scope.rate_of(&settings);
    (Job { project, media, settings, rate, files }, refused)
}
