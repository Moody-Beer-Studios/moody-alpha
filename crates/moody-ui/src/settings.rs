//! The user's settings (A-5): one text file, `settings.toml`, of `key = value` lines.
//! `SETTINGS` is the one place that says what exists; the file, the palette and the
//! behaviour that reads a value all go by it. Anything in the file that cannot be used is
//! reported and its default stands.
//!
//! What Moody remembers about the machine rather than what the user chose is not here
//! but in `machine.rs`.

use moody_core::{Lit, Param};
use std::collections::HashMap;
use std::path::Path;
use toml_edit::{DocumentMut, Item};

/// What a new settings file starts with.
pub(crate) const HEADER: &str = "\
# Moody settings. Every setting has a default; a line here replaces it. The file is read
# again whenever it changes; the settings window (cmd+,) and the palette (cmd+K, \"Setting\")
# change them here too.
";

pub(crate) enum Shape {
    Text,
    /// One of these words.
    Choice(&'static [&'static str]),
    Number {
        min: f64,
        max: f64,
    },
}

/// The sections the settings window lists the settings under, in its order. The file is
/// flat and knows nothing of them.
pub(crate) const SECTIONS: &[&str] =
    &["Appearance", "Timeline", "Playback", "Recording", "Trackpad", "Plug-ins", "Files", "Comments", "Reports", "Updates"];

pub(crate) struct SettingDef {
    /// One of `SECTIONS`.
    pub section: &'static str,
    pub key: &'static str,
    /// The palette's id for it: `setting.<key>`.
    pub id: &'static str,
    /// The palette's title: `Setting: <title>`.
    pub label: &'static str,
    /// One line, written above the setting in a new file and found by the palette.
    pub doc: &'static str,
    pub shape: Shape,
    pub default: Lit,
    /// The one field the palette asks it in.
    pub params: &'static [Param],
}

macro_rules! setting {
    ($section:literal, $key:literal, $title:literal, $doc:literal, text $default:literal) => {
        SettingDef {
            section: $section,
            key: $key,
            id: concat!("setting.", $key),
            label: concat!("Setting: ", $title),
            doc: $doc,
            shape: Shape::Text,
            default: Lit::Text($default),
            params: &[Param::text("value", $doc, Some($default))],
        }
    };
    ($section:literal, $key:literal, $title:literal, $doc:literal, one of $choices:expr, $default:literal) => {
        SettingDef {
            section: $section,
            key: $key,
            id: concat!("setting.", $key),
            label: concat!("Setting: ", $title),
            doc: $doc,
            shape: Shape::Choice($choices),
            default: Lit::Text($default),
            params: &[Param::text("value", $doc, Some($default))],
        }
    };
    ($section:literal, $key:literal, $title:literal, $doc:literal, number $min:literal to $max:literal, $default:literal) => {
        SettingDef {
            section: $section,
            key: $key,
            id: concat!("setting.", $key),
            label: concat!("Setting: ", $title),
            doc: $doc,
            shape: Shape::Number { min: $min, max: $max },
            default: Lit::Num($default),
            params: &[Param::num("value", $doc, Some($default))],
        }
    };
}

pub(crate) const SETTINGS: &[SettingDef] = &[
    setting!("Appearance", "theme", "Theme", "The colours of the window: dark, light, or the name of a file in the themes folder", text "dark"),
    setting!(
        "Timeline",
        "snap",
        "Snap",
        "Whether drags snap to the grid and to what is near (the top bar's switch, N); ⌘ held does the opposite",
        one of &["on", "off"], "on"
    ),
    setting!(
        "Timeline",
        "snap_distance",
        "Snap distance",
        "How near in points an item edge or the playhead must be to pull a drag onto it",
        number 0.0 to 64.0, 8.0
    ),
    setting!(
        "Files",
        "start_with",
        "A start without a project",
        "What Moody opens when started without a project: a new idea, the project open last time, the recent projects \
         to choose from over a new idea, or a new song from a template",
        one of &["idea", "last", "recent", "template"], "idea"
    ),
    setting!(
        "Files",
        "start_template",
        "Template to start from",
        "The template a start without a project begins a new song from, with all its tracks and its song, when that \
         start is a template; empty asks which",
        text ""
    ),
    setting!(
        "Files",
        "autosave_delay",
        "Autosave delay",
        "Seconds after the last change before the project is saved",
        number 0.1 to 600.0, 1.0
    ),
    setting!(
        "Playback",
        "stop_returns",
        "Stop returns the playhead",
        "Whether Space, on stopping playback or a recording, puts the playhead back where it started; Enter stops the other way",
        one of &["on", "off"], "on"
    ),
    setting!(
        "Playback",
        "glide_grace",
        "Bar move grace",
        "Seconds past a bar line or a section's start that still count as on it when stepping back while playing",
        number 0.0 to 5.0, 0.5
    ),
    setting!(
        "Appearance",
        "track_height",
        "Track height",
        "How tall tracks are in a project that has not been zoomed yet, in points",
        number 24.0 to 260.0, 72.0
    ),
    setting!(
        "Playback",
        "hear_edits",
        "Hear notes as they are edited",
        "Whether a note sounds when it is clicked, drawn or moved to another pitch in the Editor",
        one of &["on", "off"], "on"
    ),
    setting!(
        "Recording",
        "arm_selected",
        "Arm the selected tracks",
        "Whether selecting a track arms it, and disarms the one selected before; a track armed with its own R stays armed",
        one of &["on", "off"], "on"
    ),
    setting!(
        "Recording",
        "pre_roll_bars",
        "Pre-roll bars",
        "Bars the transport runs in before the take when recording from a standstill; 0 turns pre-roll off",
        number 0.0 to 16.0, 2.0
    ),
    setting!(
        "Timeline",
        "crossfade_max",
        "Crossfade maximum",
        "Seconds: the longest overlap that is a crossfade. An item moved further over one that plays cuts and mutes what it covers; a trim cuts the item underneath back to it",
        number 0.0 to 2.0, 0.05
    ),
    setting!(
        "Timeline",
        "modifiers",
        "Modifiers on drags",
        "Whose keys a drag of an item or a note takes: moody (⌘ not snapped, ⌥ copies, ⌃ slips) or reaper (⇧ not snapped, ⌘ copies, ⌥ slips)",
        one of &["moody", "reaper"], "moody"
    ),
    setting!(
        "Timeline",
        "automation_follows_items",
        "Automation follows items",
        "Whether moving or copying items along a track takes its automation with them",
        one of &["on", "off"], "on"
    ),
    setting!(
        "Timeline",
        "invert_zoom_horizontal",
        "Invert horizontal zoom",
        "Whether ⌘-scrolling up zooms time in rather than out, in the timeline and the Editor; a pinch stays as the fingers go",
        one of &["on", "off"], "off"
    ),
    setting!(
        "Timeline",
        "invert_zoom_vertical",
        "Invert vertical zoom",
        "Whether ⌥⌘-scrolling up makes the tracks, the Editor's rows or its waveform taller rather than shorter; a pinch stays as the fingers go",
        one of &["on", "off"], "off"
    ),
    setting!(
        "Recording",
        "post_roll",
        "Post-roll",
        "Seconds the input is kept after a take ends, hidden behind its right edge",
        number 0.0 to 10.0, 0.5
    ),
    setting!(
        "Recording",
        "monitoring",
        "Input monitoring",
        "When an armed track whose monitor is on plays its input: tape (the default: while stopped and once punched in) or always. Which tracks is each track's own switch",
        one of &["tape", "always"], "tape"
    ),
    setting!(
        "Recording",
        "capture_minutes",
        "Capture length",
        "Minutes of each armed track's input kept for Capture (shift+R): a mono track takes 11.5 MB a minute at 48 kHz",
        number 0.5 to 60.0, 5.0
    ),
    setting!(
        "Trackpad",
        "trackpad_listen_ms",
        "Listen to a hit",
        "Milliseconds a finger on the trackpad's drums is listened to before it sounds: shorter sounds sooner, longer hears better how hard it landed",
        number 0.0 to 30.0, 12.0
    ),
    setting!(
        "Trackpad",
        "trackpad_hold_pointer",
        "Hold the pointer still",
        "While the trackpad plays drums the pointer stays where it was, so that drumming neither moves it nor clicks somewhere else",
        one of &["on", "off"], "on"
    ),
    setting!(
        "Plug-ins",
        "plugin_settle",
        "Settle before rendering",
        "Seconds a plug-in loaded for a render or a freeze must hold its memory still before the render starts, so that a sampler has its samples in; 0 starts at once",
        number 0.0 to 10.0, 0.25
    ),
    setting!(
        "Comments",
        "comment_name",
        "Your name",
        "The name your comments carry, on this computer; empty is the account's name",
        text ""
    ),
    setting!(
        "Reports",
        "crash_reports",
        "Crash reports",
        "After a crash: ask whether to send its report to Moody's makers, send it without asking, or never keep one",
        one of &["ask", "send", "never"], "ask"
    ),
    setting!(
        "Updates",
        "updates",
        "Look for new versions",
        "Whether Moody asks GitHub once a day for a new version and downloads it: daily, never, or ask (the first start's question)",
        one of &["daily", "never", "ask"], "ask"
    ),
    setting!(
        "Updates",
        "update_install",
        "Install updates",
        "When a downloaded version is installed: restart, whenever Moody quits; ask, only by Restart now on its card",
        one of &["restart", "ask"], "restart"
    ),
    setting!(
        "Updates",
        "update_notes",
        "After an update",
        "Whether What's changed opens by itself after an update: show or hide; Help › What's changed shows it anyway",
        one of &["show", "hide"], "show"
    ),
];

/// What the settings in `config_dir` say of crash reports: "ask", "send" or "never". For the
/// start of the app, before its window reads them.
pub fn crash_reports(config_dir: &Path) -> String {
    Settings::load(&config_dir.join("settings.toml")).text("crash_reports").to_owned()
}

/// How long a render's own plug-in holds its memory still before the render starts, as the
/// settings in `config_dir` say: for `moody render`, which renders as the window would.
pub fn render_settle(config_dir: &Path) -> std::time::Duration {
    std::time::Duration::from_secs_f64(Settings::load(&config_dir.join("settings.toml")).num("plugin_settle"))
}

pub(crate) fn def(key: &str) -> Option<&'static SettingDef> {
    SETTINGS.iter().find(|s| s.key == key)
}

/// The setting a palette id (`setting.<key>`) stands for.
pub(crate) fn by_id(id: &str) -> Option<&'static SettingDef> {
    SETTINGS.iter().find(|s| s.id == id)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    Num(f64),
    Text(String),
}

impl Value {
    pub fn of(lit: Lit) -> Self {
        match lit {
            Lit::Num(n) => Value::Num(n),
            Lit::Text(t) => Value::Text(t.to_string()),
            Lit::Bool(b) => Value::Text(b.to_string()),
        }
    }

    /// As shown to the user and typed into a field.
    pub fn show(&self) -> String {
        match self {
            Value::Num(n) => format!("{n}"),
            Value::Text(t) => t.clone(),
        }
    }
}

impl SettingDef {
    /// Its name, as the settings window lists it.
    pub fn title(&self) -> &'static str {
        self.label.trim_start_matches("Setting: ")
    }

    /// `value` if it is one this setting can have.
    fn accept(&self, value: Value) -> Result<Value, String> {
        match (&self.shape, value) {
            (Shape::Number { min, max }, Value::Num(n)) if !(*min..=*max).contains(&n) => {
                Err(format!("{} is out of range ({} to {})", Value::Num(n).show(), min, max))
            }
            // One whose default is empty is empty for "none of its own": your name in comments.
            (Shape::Text, Value::Text(t)) if t.trim().is_empty() && !matches!(self.default, Lit::Text("")) => {
                Err("it needs a value".into())
            }
            (Shape::Choice(choices), Value::Text(t)) if !choices.contains(&t.as_str()) => {
                Err(format!("it must be one of {}", choices.join(", ")))
            }
            (_, value) => Ok(value),
        }
    }

    /// What was typed into the palette's field.
    pub fn parse(&self, typed: &str) -> Result<Value, String> {
        let typed = typed.trim();
        let value = match self.shape {
            Shape::Text | Shape::Choice(_) => Value::Text(typed.to_string()),
            Shape::Number { .. } => Value::Num(typed.replace(',', ".").parse().map_err(|_| "it must be a number".to_string())?),
        };
        self.accept(value)
    }

    /// An item of the file.
    fn read(&self, item: &Item) -> Result<Value, String> {
        let value = match self.shape {
            // Off was a choice until monitoring became each track's own switch.
            Shape::Choice(_) if self.key == "monitoring" && item.as_str() == Some("off") => Value::Text("tape".into()),
            Shape::Text | Shape::Choice(_) => Value::Text(item.as_str().ok_or("it must be text, in quotes")?.to_string()),
            Shape::Number { .. } => {
                Value::Num(item.as_float().or_else(|| item.as_integer().map(|n| n as f64)).ok_or("it must be a number")?)
            }
        };
        self.accept(value)
    }
}

/// Settings there once were: the three sets of headers went on 2026-12-15, when one header
/// became every track's.
const RETIRED: &[&str] = &["headers"];

pub(crate) struct Settings {
    values: HashMap<&'static str, Value>,
    /// What in the file could not be used, and why.
    pub problems: Vec<String>,
}

impl Settings {
    pub fn defaults() -> Self {
        Self { values: SETTINGS.iter().map(|s| (s.key, Value::of(s.default))).collect(), problems: Vec::new() }
    }

    /// The defaults with the file at `path` over them.
    pub fn load(path: &Path) -> Self {
        let mut settings = Self::defaults();
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return settings,
            Err(e) => {
                settings.problems.push(e.to_string());
                return settings;
            }
        };
        let doc = match text.parse::<DocumentMut>() {
            Ok(doc) => doc,
            Err(e) => {
                let line = e.span().map_or(1, |span| text[..span.start.min(text.len())].lines().count().max(1));
                settings.problems.push(format!("line {line}: {}", e.message()));
                return settings;
            }
        };
        for (key, item) in doc.iter() {
            // What a file of an earlier Moody may still say, and nothing reads any more.
            if RETIRED.contains(&key) {
                continue;
            }
            let Some(def) = def(key) else {
                settings.problems.push(format!("\"{key}\" is not a setting (the palette lists them all under Setting)"));
                continue;
            };
            match def.read(item) {
                Ok(value) => {
                    settings.values.insert(def.key, value);
                }
                Err(why) => settings.problems.push(format!("{key}: {why}; {} is used", Value::of(def.default).show())),
            }
        }
        settings
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    /// A number setting. The key must be one of the registry's.
    pub fn num(&self, key: &str) -> f64 {
        match self.get(key) {
            Some(Value::Num(n)) => *n,
            _ => panic!("{key} is not a number setting"),
        }
    }

    pub fn text(&self, key: &str) -> &str {
        match self.get(key) {
            Some(Value::Text(t)) => t,
            _ => panic!("{key} is not a text setting"),
        }
    }
}

/// Writes `value` for `def` into the file at `path`, in place of what the file had. The
/// rest of the file, comments included, is kept; a setting new to the file gets its
/// documentation above it, and a new file a header.
pub(crate) fn write(path: &Path, def: &SettingDef, value: &Value) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => HEADER.to_string(),
        Err(e) => return Err(fail(e)),
    };
    let mut doc =
        text.parse::<DocumentMut>().map_err(|e| format!("the settings file has an error to fix first: {}", e.message()))?;
    let new = match value {
        Value::Num(n) if n.fract() == 0.0 && n.abs() < 1e15 => toml_edit::Value::from(*n as i64),
        Value::Num(n) => toml_edit::Value::from(*n),
        Value::Text(t) => toml_edit::Value::from(t.as_str()),
    };
    match doc.get_mut(def.key).and_then(Item::as_value_mut) {
        Some(old) => {
            // The comment after the old value stays.
            let decor = old.decor().clone();
            *old = new;
            *old.decor_mut() = decor;
            text = doc.to_string();
        }
        None => {
            if doc.contains_key(def.key) {
                return Err(format!("{} is not a plain value in the settings file; fix it there", def.key));
            }
            if !text.ends_with('\n') {
                text.push('\n');
            }
            text += &format!("\n# {}\n{} = {}\n", def.doc, def.key, new.to_string().trim());
        }
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    std::fs::write(path, text).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(test: &str, text: Option<&str>) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moody-settings-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.toml");
        if let Some(text) = text {
            std::fs::write(&path, text).unwrap();
        }
        path
    }

    #[test]
    fn monitoring_is_tape_unless_always_and_a_file_that_says_off_reads_as_tape_without_a_problem() {
        assert_eq!(Settings::load(&file("monitoring-default", None)).text("monitoring"), "tape");
        for (stored, read) in [("off", "tape"), ("tape", "tape"), ("always", "always")] {
            let settings = Settings::load(&file("monitoring", Some(&format!("monitoring = \"{stored}\"\n"))));
            assert_eq!((settings.text("monitoring"), settings.problems.len()), (read, 0), "{stored}");
        }
        let def = def("monitoring").unwrap();
        assert!(def.parse("off").is_err(), "off is no longer a choice");
    }

    #[test]
    fn the_settle_before_rendering_is_the_plugins_own_until_the_file_says_otherwise() {
        let path = file("settle", None);
        let dir = path.parent().unwrap();
        assert_eq!(render_settle(dir), moody_plugins::RenderPlugins::SETTLE);
        std::fs::write(&path, "plugin_settle = 1.5\n").unwrap();
        assert_eq!(render_settle(dir), std::time::Duration::from_millis(1500));
    }

    #[test]
    fn the_registry_is_consistent_and_its_defaults_are_allowed() {
        let mut keys: Vec<_> = SETTINGS.iter().map(|s| s.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), SETTINGS.len());
        // Every setting is in a section the window lists, and no section is empty.
        assert!(SETTINGS.iter().all(|def| SECTIONS.contains(&def.section)));
        assert!(SECTIONS.iter().all(|section| SETTINGS.iter().any(|def| def.section == *section)));
        for def in SETTINGS {
            assert_eq!(def.id, format!("setting.{}", def.key));
            assert!(def.label.starts_with("Setting: ") && !def.doc.is_empty() && def.params.len() == 1);
            assert!(def.accept(Value::of(def.default)).is_ok(), "{}", def.key);
        }
    }

    #[test]
    fn the_file_is_laid_over_the_defaults() {
        let path = file("over", Some("theme = \"light\"\nsnap_distance = 12\nautosave_delay = 2.5\n"));
        let settings = Settings::load(&path);
        assert_eq!(settings.problems, Vec::<String>::new());
        assert_eq!((settings.text("theme"), settings.num("snap_distance"), settings.num("autosave_delay")), ("light", 12.0, 2.5));
        assert_eq!(settings.num("glide_grace"), 0.5);
        let missing = Settings::load(&path.with_file_name("none.toml"));
        assert_eq!((missing.problems.len(), missing.text("theme")), (0, "dark"));
    }

    #[test]
    fn a_file_that_still_sets_the_headers_reads_without_a_problem() {
        let path = file("retired", Some("headers = \"mix\"\ntheme = \"light\"\n"));
        let settings = Settings::load(&path);
        assert_eq!((settings.problems.len(), settings.text("theme")), (0, "light"));
        assert!(def("headers").is_none());
    }

    #[test]
    fn what_cannot_be_used_is_reported_and_the_default_stands() {
        let path = file("bad", Some("snap_distance = 500\nautosave_delay = \"soon\"\ntheme = 3\nglow = 1\nglide_grace = 1\n"));
        let settings = Settings::load(&path);
        assert_eq!(
            settings.problems,
            [
                "snap_distance: 500 is out of range (0 to 64); 8 is used",
                "autosave_delay: it must be a number; 1 is used",
                "theme: it must be text, in quotes; dark is used",
                "\"glow\" is not a setting (the palette lists them all under Setting)",
            ]
        );
        assert_eq!((settings.num("snap_distance"), settings.text("theme"), settings.num("glide_grace")), (8.0, "dark", 1.0));
        std::fs::write(&path, "theme = \n").unwrap();
        assert!(Settings::load(&path).problems[0].starts_with("line 1: "));
    }

    #[test]
    fn writing_a_setting_keeps_the_rest_of_the_file() {
        let path = file("write", None);
        let snap = def("snap_distance").unwrap();
        write(&path, snap, &Value::Num(12.0)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(HEADER), "{text}");
        assert!(text.ends_with(&format!("\n# {}\nsnap_distance = 12\n", snap.doc)), "{text}");

        std::fs::write(&path, "# mine\nsnap_distance = 3 # tight\n\n# kept\ntheme = \"light\"\n").unwrap();
        write(&path, snap, &Value::Num(5.5)).unwrap();
        write(&path, def("autosave_delay").unwrap(), &Value::Num(2.0)).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# mine\nsnap_distance = 5.5 # tight\n\n# kept\ntheme = \"light\"\n"), "{text}");
        assert!(text.contains("# Seconds after the last change"), "{text}");
        let settings = Settings::load(&path);
        assert_eq!((settings.problems.len(), settings.num("snap_distance"), settings.num("autosave_delay")), (0, 5.5, 2.0));

        std::fs::write(&path, "theme = [\n").unwrap();
        assert!(write(&path, snap, &Value::Num(1.0)).unwrap_err().contains("error to fix"));
    }

    #[test]
    fn typed_values_are_checked() {
        let snap = def("snap_distance").unwrap();
        assert_eq!(snap.parse(" 9,5 "), Ok(Value::Num(9.5)));
        assert_eq!(snap.parse("many"), Err("it must be a number".into()));
        assert!(snap.parse("-1").unwrap_err().contains("out of range"));
        assert_eq!(def("theme").unwrap().parse("light"), Ok(Value::Text("light".into())));
        assert!(def("theme").unwrap().parse("  ").is_err());
    }
}
