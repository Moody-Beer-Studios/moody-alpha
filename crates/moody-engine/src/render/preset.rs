//! Render presets: what to render and how, kept as a TOML file people can read and edit
//! (N-5). A preset names its sources and ranges by what they are ("all-stems", "section:
//! Verse"), not by ids, so that one preset serves every project. A preset of one project may
//! add the id after a `#` ("track:Bass#0190…"): the track or section is then found by it
//! first, so that renaming it does not lose it, and by its name in any other project. Three
//! are built in, "Master", "Stems" and "Click"; a file of the same name shadows them, and a
//! project's file shadows a global one.

use super::{
    Channels, DEFAULT_FOLDER, DEFAULT_PATTERN, Depth, Format, Instances, MP3_BITRATES, MidiFiles, Normalize, Range, Scope,
    Settings, Source,
};
use moody_model::{SectionId, TrackId};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// A name and, after the last `#`, an id, when what follows it is one.
fn named<T: FromStr>(text: &str) -> (String, Option<T>) {
    if let Some((name, id)) = text.rsplit_once('#')
        && let Ok(id) = id.trim().parse()
    {
        return (name.trim().to_string(), Some(id));
    }
    (text.trim().to_string(), None)
}

fn with_id(kind: &str, name: &str, id: Option<impl std::fmt::Display>) -> String {
    match id {
        Some(id) => format!("{kind}:{name}#{id}"),
        None => format!("{kind}:{name}"),
    }
}

/// A source as a preset or the command line names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceSpec {
    Master,
    /// Every top-level track, a folder with what is in it.
    AllStems,
    /// Every click track (M-6): a click track is a track.
    Click,
    /// The track of this id, or when there is none, the tracks of this name, wherever they
    /// are in the tree.
    Track(String, Option<TrackId>),
}

impl SourceSpec {
    pub fn parse(text: &str) -> Result<SourceSpec, String> {
        let text = text.trim();
        Ok(match text.to_lowercase().as_str() {
            "master" => SourceSpec::Master,
            "all-stems" | "stems" => SourceSpec::AllStems,
            "click" => SourceSpec::Click,
            lower if lower.starts_with("track:") => {
                let (name, id) = named(&text["track:".len()..]);
                SourceSpec::Track(name, id)
            }
            _ => return Err(format!("not a source: \"{text}\" (master, all-stems, click or track:<name>)")),
        })
    }

    pub fn text(&self) -> String {
        match self {
            SourceSpec::Master => "master".into(),
            SourceSpec::AllStems => "all-stems".into(),
            SourceSpec::Click => "click".into(),
            SourceSpec::Track(name, id) => with_id("track", name, *id),
        }
    }

    /// The tracks of this name.
    pub fn track(name: &str) -> SourceSpec {
        SourceSpec::Track(name.into(), None)
    }

    /// The sources it stands for in `scope`, in the order of the tree.
    pub fn resolve(&self, scope: &Scope) -> Result<Vec<Source>, String> {
        let project = scope.project;
        let tracks = project.tracks_flat();
        let found: Vec<Source> = match self {
            SourceSpec::Master => return Ok(vec![Source::Master]),
            SourceSpec::AllStems => project.tracks.iter().map(|t| Source::Track(t.id)).collect(),
            SourceSpec::Click => tracks.iter().filter(|(t, _)| t.is_click()).map(|(t, _)| Source::Track(t.id)).collect(),
            SourceSpec::Track(_, Some(id)) if tracks.iter().any(|(t, _)| t.id == *id) => vec![Source::Track(*id)],
            SourceSpec::Track(name, _) => tracks
                .iter()
                .filter(|(t, _)| t.props.name.trim().eq_ignore_ascii_case(name))
                .map(|(t, _)| Source::Track(t.id))
                .collect(),
        };
        if found.is_empty() {
            return Err(match self {
                SourceSpec::Track(name, _) => format!("there is no track \"{name}\""),
                SourceSpec::Click => "there is no click track".into(),
                _ => "there are no tracks".into(),
            });
        }
        Ok(found)
    }
}

/// A range as a preset or the command line names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RangeSpec {
    Song,
    Selection,
    /// Every section, each a file.
    Sections,
    /// The section of this id, or when there is none, those of this name.
    Section(String, Option<SectionId>),
    /// Every arrangement, each a file.
    Arrangements,
    /// The arrangement of this id, or when there is none, the one of this name.
    Arrangement(String, Option<moody_model::ArrangementId>),
}

impl RangeSpec {
    pub fn parse(text: &str) -> Result<RangeSpec, String> {
        let text = text.trim();
        Ok(match text.to_lowercase().as_str() {
            "song" | "all" => RangeSpec::Song,
            "selection" => RangeSpec::Selection,
            "sections" => RangeSpec::Sections,
            "arrangements" => RangeSpec::Arrangements,
            lower if lower.starts_with("arrangement:") => {
                let (name, id) = named(&text["arrangement:".len()..]);
                RangeSpec::Arrangement(name, id)
            }
            lower if lower.starts_with("section:") => {
                let (name, id) = named(&text["section:".len()..]);
                RangeSpec::Section(name, id)
            }
            _ => {
                return Err(format!(
                    "not a range: \"{text}\" (song, selection, sections, section:<name>, arrangements or arrangement:<name>)"
                ));
            }
        })
    }

    pub fn text(&self) -> String {
        match self {
            RangeSpec::Song => "song".into(),
            RangeSpec::Selection => "selection".into(),
            RangeSpec::Sections => "sections".into(),
            RangeSpec::Section(name, id) => with_id("section", name, *id),
            RangeSpec::Arrangements => "arrangements".into(),
            RangeSpec::Arrangement(name, id) => with_id("arrangement", name, *id),
        }
    }

    /// The sections of this name.
    pub fn section(name: &str) -> RangeSpec {
        RangeSpec::Section(name.into(), None)
    }

    pub fn resolve(&self, scope: &Scope) -> Result<Vec<Range>, String> {
        let sections = scope.project.props.sections.iter().filter(|s| !s.is_marker());
        let arrangements = scope.project.props.arrangements.iter();
        let found: Vec<Range> = match self {
            RangeSpec::Arrangements => arrangements.map(|a| Range::Arrangement(a.id)).collect(),
            RangeSpec::Arrangement(_, Some(id)) if arrangements.clone().any(|a| a.id == *id) => vec![Range::Arrangement(*id)],
            RangeSpec::Arrangement(name, _) => {
                arrangements.filter(|a| a.name.trim().eq_ignore_ascii_case(name)).map(|a| Range::Arrangement(a.id)).collect()
            }
            RangeSpec::Song => return Ok(vec![Range::Song]),
            RangeSpec::Selection => return Ok(vec![Range::Selection]),
            RangeSpec::Sections => sections.map(|s| Range::Section(s.id)).collect(),
            RangeSpec::Section(_, Some(id)) if sections.clone().any(|s| s.id == *id) => vec![Range::Section(*id)],
            RangeSpec::Section(name, _) => {
                sections.filter(|s| s.name.trim().eq_ignore_ascii_case(name)).map(|s| Range::Section(s.id)).collect()
            }
        };
        if found.is_empty() {
            return Err(match self {
                RangeSpec::Section(name, _) => format!("there is no section \"{name}\""),
                RangeSpec::Arrangement(name, _) => format!("there is no arrangement \"{name}\""),
                RangeSpec::Arrangements => "there are no arrangements".into(),
                _ => "there are no sections".into(),
            });
        }
        Ok(found)
    }
}

/// Where a preset comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Builtin,
    Global,
    Project,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    /// Its file's name without `.toml`.
    pub name: String,
    pub place: Place,
    pub settings: Settings,
    /// Every one of these over every one of `ranges`.
    pub sources: Vec<SourceSpec>,
    pub ranges: Vec<RangeSpec>,
    /// Single files besides: a source over a range.
    pub cells: Vec<(SourceSpec, RangeSpec)>,
}

/// The file as it is read; what is left out takes its default.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PresetFile {
    #[serde(default)]
    sources: Vec<String>,
    #[serde(default)]
    ranges: Vec<String>,
    #[serde(default)]
    cells: Vec<[String; 2]>,
    format: Option<String>,
    bits: Option<u32>,
    rate: Option<u32>,
    dither: Option<bool>,
    tail: Option<f64>,
    through_master: Option<bool>,
    channels: Option<String>,
    pattern: Option<String>,
    folder: Option<String>,
    midi: Option<String>,
    plugins: Option<String>,
    bitrate: Option<u32>,
    stem_fx: Option<bool>,
    normalize: Option<String>,
    normalize_each: Option<bool>,
}

/// The top of a preset file Moody writes.
const HEADER: &str = "\
# A render preset of Moody: what to render (sources × ranges, plus single cells) and how.
# sources: master, all-stems, click, track:<name>
# ranges:  song, selection, sections, section:<name>
# A name may end in #<id>: that track or section of this project, whatever it is called.
# Left out: rate is the project's, dither is on for 16-bit, tail comes from the fx.
# Tokens in pattern: {project} {source} {range} {date} {rate} {bits} {format} {n}
# midi: no, also (a .mid beside each MIDI track's audio) or only (.mid files alone)
# plugins: playing (lent by playback, which waits) or own (made again, in memory twice)
# format: wav, flac or mp3; bitrate: an MP3's, kbps (320 when left out)
# stem_fx = false: stems without their tracks' fx (instruments still play)
# normalize: off, peak:-1 (dBTP) or lufs:-14; normalize_each: each file alone, not the stems as a set
";

impl Preset {
    /// "Master" (the master over the song), "Stems" (every top-level track over the song,
    /// before the master) and "Click" (each click track over the song, mono, with no
    /// tail: the file a live rig plays to the band, M-6).
    pub fn builtins() -> Vec<Preset> {
        let preset = |name: &str, source| Preset {
            name: name.into(),
            place: Place::Builtin,
            settings: Settings::default(),
            sources: vec![source],
            ranges: vec![RangeSpec::Song],
            cells: Vec::new(),
        };
        let mut click = preset("Click", SourceSpec::Click);
        click.settings.channels = Channels::Mono;
        click.settings.tail = Some(0.0);
        vec![preset("Master", SourceSpec::Master), preset("Stems", SourceSpec::AllStems), click]
    }

    pub fn parse(name: &str, place: Place, text: &str) -> Result<Preset, String> {
        let preset = Preset::parse_any(name, place, text)?;
        if (preset.sources.is_empty() || preset.ranges.is_empty()) && preset.cells.is_empty() {
            return Err("it renders nothing: give it sources and ranges, or cells".into());
        }
        Ok(preset)
    }

    /// As `parse`, and a preset of nothing is one too: what the Render panel keeps of
    /// itself, ticks and settings, when nothing is ticked.
    pub fn parse_any(name: &str, place: Place, text: &str) -> Result<Preset, String> {
        let file: PresetFile = toml::from_str(text).map_err(|e| e.message().to_string())?;
        let mut settings = Settings::default();
        if let Some(format) = &file.format {
            settings.format = Format::parse(format).ok_or(format!("not a format: \"{format}\" (wav, flac or mp3)"))?;
        }
        if let Some(bits) = file.bits {
            settings.depth = Depth::from_bits(bits).ok_or(format!("bits must be 16, 24 or 32, not {bits}"))?;
        }
        if !settings.format.holds(settings.depth) {
            return Err(format!("{} cannot hold {}", settings.format.title(), settings.depth.title()));
        }
        if let Some(rate) = file.rate {
            if !(8_000..=384_000).contains(&rate) {
                return Err(format!("{rate} Hz is not a rate to render at"));
            }
            settings.rate = Some(rate);
        }
        settings.dither = file.dither;
        if let Some(bitrate) = file.bitrate {
            if !MP3_BITRATES.contains(&bitrate) {
                return Err(format!("{bitrate} kbps is not an MP3 bitrate (128, 192, 256, 320…)"));
            }
            settings.bitrate = bitrate;
        }
        if let Some(tail) = file.tail {
            if !(tail.is_finite() && (0.0..=600.0).contains(&tail)) {
                return Err(format!("a tail of {tail} s is not one"));
            }
            settings.tail = Some(tail);
        }
        settings.through_master = file.through_master.unwrap_or(false);
        if let Some(channels) = &file.channels {
            settings.channels = Channels::parse(channels).ok_or(format!("channels are stereo or mono, not \"{channels}\""))?;
        }
        settings.pattern = file.pattern.unwrap_or_else(|| DEFAULT_PATTERN.into());
        settings.folder = file.folder.unwrap_or_else(|| DEFAULT_FOLDER.into());
        if let Some(midi) = &file.midi {
            settings.midi = MidiFiles::parse(midi).ok_or(format!("midi is no, also or only, not \"{midi}\""))?;
        }
        if let Some(plugins) = &file.plugins {
            settings.plugins = Instances::parse(plugins).ok_or(format!("plugins are playing or own, not \"{plugins}\""))?;
        }
        settings.stem_fx = file.stem_fx.unwrap_or(true);
        if let Some(normalize) = &file.normalize {
            settings.normalize =
                Normalize::parse(normalize).ok_or(format!("normalize is off, peak:-1 or lufs:-14, not \"{normalize}\""))?;
        }
        settings.normalize_each = file.normalize_each.unwrap_or(false);
        let sources = file.sources.iter().map(|s| SourceSpec::parse(s)).collect::<Result<Vec<_>, _>>()?;
        let ranges = file.ranges.iter().map(|r| RangeSpec::parse(r)).collect::<Result<Vec<_>, _>>()?;
        let cells = file
            .cells
            .iter()
            .map(|[s, r]| Ok((SourceSpec::parse(s)?, RangeSpec::parse(r)?)))
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Preset { name: name.into(), place, settings, sources, ranges, cells })
    }

    pub fn load(path: &Path, place: Place) -> Result<Preset, String> {
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Preset::parse(&name, place, &text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// As a file: what differs from the defaults, under a header that says what can go there.
    pub fn to_toml(&self) -> String {
        let quote = |s: &str| toml::Value::String(s.to_string()).to_string();
        let list = |items: Vec<String>| format!("[{}]", items.iter().map(|s| quote(s)).collect::<Vec<_>>().join(", "));
        let s = &self.settings;
        let mut out = String::from(HEADER);
        out.push('\n');
        out += &format!("sources = {}\n", list(self.sources.iter().map(SourceSpec::text).collect()));
        out += &format!("ranges = {}\n", list(self.ranges.iter().map(RangeSpec::text).collect()));
        if !self.cells.is_empty() {
            let cells: Vec<String> =
                self.cells.iter().map(|(s, r)| format!("[{}, {}]", quote(&s.text()), quote(&r.text()))).collect();
            out += &format!("cells = [{}]\n", cells.join(", "));
        }
        out += &format!("format = {}\n", quote(s.format.name()));
        out += &format!("bits = {}\n", s.depth.bits());
        if let Some(rate) = s.rate {
            out += &format!("rate = {rate}\n");
        }
        if let Some(dither) = s.dither {
            out += &format!("dither = {dither}\n");
        }
        if let Some(tail) = s.tail {
            out += &format!("tail = {}\n", toml::Value::Float(tail));
        }
        out += &format!("through_master = {}\n", s.through_master);
        out += &format!("channels = {}\n", quote(s.channels.name()));
        out += &format!("pattern = {}\n", quote(&s.pattern));
        out += &format!("folder = {}\n", quote(&s.folder));
        // Written only when asked for, so that the presets from before it read the same.
        if s.midi != MidiFiles::No {
            out += &format!("midi = {}\n", quote(s.midi.name()));
        }
        if s.plugins != Instances::Playing {
            out += &format!("plugins = {}\n", quote(s.plugins.name()));
        }
        if s.format == Format::Mp3 || s.bitrate != Settings::default().bitrate {
            out += &format!("bitrate = {}\n", s.bitrate);
        }
        if !s.stem_fx {
            out += "stem_fx = false\n";
        }
        if s.normalize != Normalize::Off {
            out += &format!("normalize = {}\n", quote(&s.normalize.text()));
        }
        if s.normalize_each {
            out += "normalize_each = true\n";
        }
        out
    }

    /// Writes it as `<name>.toml` in `dir`, over a file of that name: saving a preset again
    /// under its name is how it is changed.
    pub fn save(&self, dir: &Path) -> Result<PathBuf, String> {
        let name = self.name.trim();
        if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
            return Err(format!("\"{name}\" cannot be a preset's name"));
        }
        let path = dir.join(format!("{name}.toml"));
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        std::fs::write(&path, self.to_toml()).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    }

    /// The files it makes in `scope`: every source over every range, then the single cells,
    /// each once, in that order.
    pub fn cells_in(&self, scope: &Scope) -> Result<Vec<(Source, Range)>, String> {
        let mut out: Vec<(Source, Range)> = Vec::new();
        let mut push = |cell: (Source, Range)| {
            if !out.contains(&cell) {
                out.push(cell);
            }
        };
        let mut sources = Vec::new();
        for spec in &self.sources {
            sources.extend(spec.resolve(scope)?);
        }
        let mut ranges = Vec::new();
        for spec in &self.ranges {
            ranges.extend(spec.resolve(scope)?);
        }
        for &source in &sources {
            for &range in &ranges {
                push((source, range));
            }
        }
        for (s, r) in &self.cells {
            for source in s.resolve(scope)? {
                for &range in &r.resolve(scope)? {
                    push((source, range));
                }
            }
        }
        Ok(out)
    }
}

/// The presets there are: the built-in ones, then those in each of `dirs` in turn (global,
/// then the project's), a later one of the same name taking the place of an earlier one.
/// Files that cannot be read are left out, with why.
pub fn presets_in(dirs: &[(&Path, Place)]) -> (Vec<Preset>, Vec<String>) {
    let mut presets = Preset::builtins();
    let mut problems = Vec::new();
    for (dir, place) in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut paths: Vec<PathBuf> =
            entries.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")).collect();
        paths.sort();
        for path in paths {
            match Preset::load(&path, *place) {
                Ok(preset) => match presets.iter().position(|p| p.name.eq_ignore_ascii_case(&preset.name)) {
                    Some(n) => presets[n] = preset,
                    None => presets.push(preset),
                },
                Err(why) => problems.push(why),
            }
        }
    }
    (presets, problems)
}
