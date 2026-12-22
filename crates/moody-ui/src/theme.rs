//! Colours. Flat, quiet chrome; colour belongs to the content (DESIGN §17). A theme is
//! one text file of tokens (`themes/dark.toml` documents the format). Two ship inside
//! the program; others are `<name>.toml` in the themes folder of the config directory,
//! listing only what they change. The app holds the active `Theme` and the drawing code
//! reads its fields (`self.theme.line`), so a change of file is a change of values.

use eframe::egui::{self, Color32, Stroke};
use std::path::Path;
use toml_edit::{DocumentMut, Item, Table};

const DARK: &str = include_str!("../themes/dark.toml");
const LIGHT: &str = include_str!("../themes/light.toml");

/// The themes that ship, and what a theme is laid over when it does not say.
pub(crate) const BUILTIN: [&str; 2] = ["dark", "light"];
const DEFAULT: &str = "dark";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Theme {
    /// What the `theme` setting calls it: the file's name without `.toml`.
    pub name: String,
    pub bg: Color32,
    pub panel: Color32,
    /// What lies over the panels and opens from them, darker than a panel in the dark
    /// themes: the header's fx and io lists.
    pub raise: Color32,
    pub lane: Color32,
    pub line: Color32,
    /// A selected line of a list.
    pub selected: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub muted: Color32,
    pub solo: Color32,
    pub armed: Color32,
    /// The zone of an item that lights up under the pointer.
    pub lit: Color32,
    /// Bar lines and grid lines in the lanes.
    pub bar_line: Color32,
    pub beat_line: Color32,
    /// What dims the window behind the palette.
    pub scrim: Color32,
    /// The tinted region over two overlapping items, and the curves in it.
    pub crossfade: Color32,
    /// Level meters: the bar, the part of it from -6 dB up, the mark for a sample at 0 dBFS,
    /// and the empty scale behind the bar.
    pub meter: Color32,
    pub meter_hot: Color32,
    pub clip: Color32,
    pub meter_back: Color32,
    /// The mixer: a strip's surface, the groove a fader or pan runs in, and the fader's cap.
    pub strip: Color32,
    pub groove: Color32,
    pub cap: Color32,
    /// A frozen track (T-7): its snowflake and its marks.
    pub frozen: Color32,
    /// The stripes over a frozen track's items.
    pub frozen_hatch: Color32,
    /// What a button stands on: at rest, under the pointer, and pressed (`kit/state.rs`).
    pub button: Color32,
    pub button_hover: Color32,
    pub button_press: Color32,
    /// The line around a lettered button at rest, and what a group of a header's buttons
    /// rests on.
    pub button_edge: Color32,
    pub button_faint: Color32,
    /// M, S and R while on: the letter, and what each is filled with. `armed` stays the
    /// ink of what is armed.
    pub on_ink: Color32,
    pub mute_fill: Color32,
    pub solo_fill: Color32,
    pub arm_fill: Color32,
    /// A track's header: selected, and a folder's. What a selected track's lane is washed with.
    pub header_selected: Color32,
    pub header_folder: Color32,
    pub lane_selected: Color32,
    /// A header's level block: its ground and the line around it, a rail's peak-hold line,
    /// and the fader's bar at rest, while pointed at or held, and the halo that keeps it
    /// apart from the fill.
    pub level_back: Color32,
    pub level_edge: Color32,
    pub level_peak: Color32,
    pub level_handle: Color32,
    pub level_handle_lit: Color32,
    pub level_halo: Color32,
    /// The editor's piano keys, and the names on the white ones: a C, and a root of the key.
    pub piano_white: Color32,
    pub piano_black: Color32,
    pub piano_ink: Color32,
    pub piano_root: Color32,
    /// A Modular's control cables and ports (◆), and its MIDI ones (■).
    pub control: Color32,
    pub midi: Color32,
    /// How much of `text` is mixed into waveforms: bright track colours need some on a
    /// pale lane.
    pub wave_ink: f32,
    /// Track colours, handed out in order to new tracks. Never empty.
    pub tracks: Vec<[u8; 3]>,
}

/// The tokens that are colours, in the order of the built-in files.
#[cfg(test)]
const COLOURS: [&str; 51] = [
    "bg",
    "panel",
    "raise",
    "lane",
    "line",
    "selected",
    "text",
    "dim",
    "faint",
    "accent",
    "muted",
    "solo",
    "armed",
    "lit",
    "bar_line",
    "beat_line",
    "scrim",
    "crossfade",
    "meter",
    "meter_hot",
    "clip",
    "meter_back",
    "strip",
    "groove",
    "cap",
    "frozen",
    "frozen_hatch",
    "button",
    "button_hover",
    "button_press",
    "button_edge",
    "button_faint",
    "on_ink",
    "mute_fill",
    "solo_fill",
    "arm_fill",
    "header_selected",
    "header_folder",
    "lane_selected",
    "level_back",
    "level_edge",
    "level_peak",
    "level_handle",
    "level_handle_lit",
    "level_halo",
    "piano_white",
    "piano_black",
    "piano_ink",
    "piano_root",
    "control",
    "midi",
];

impl Theme {
    /// The `n`th colour of the track palette, round it again past its end.
    pub fn palette(&self, n: usize) -> [u8; 3] {
        self.tracks[n % self.tracks.len()]
    }

    /// `own`, a track's or a section's colour, or else the palette's `n`th.
    pub fn own_or_palette(&self, own: Option<moody_model::Colour>, n: usize) -> [u8; 3] {
        own.map_or(self.palette(n), |c| [c.0, c.1, c.2])
    }

    /// The colour of the track at `n` of `flat`, every track with its depth: its own, or
    /// else its folder's, and so on outwards. A track at the top with none takes the
    /// palette's by its place among the tracks at the top, so that neighbours differ and
    /// folding or hiding others changes nothing.
    pub fn track_colour(&self, flat: &[(&moody_model::Track, usize)], n: usize) -> [u8; 3] {
        let Some(&(mut track, mut depth)) = flat.get(n) else { return self.palette(0) };
        let mut at = n;
        loop {
            if let Some(c) = track.props.colour {
                return [c.0, c.1, c.2];
            }
            if depth == 0 {
                return self.palette(flat[..at].iter().filter(|(_, d)| *d == 0).count());
            }
            // The folder: the nearest row above that is less deep.
            let Some(up) = flat[..at].iter().rposition(|(_, d)| *d < depth) else { return self.palette(0) };
            at = up;
            (track, depth) = flat[up];
        }
    }

    /// As `track_colour`, of the track `id`.
    pub fn track_colour_of(&self, flat: &[(&moody_model::Track, usize)], id: moody_model::TrackId) -> [u8; 3] {
        self.track_colour(flat, flat.iter().position(|(t, _)| t.id == id).unwrap_or(0))
    }

    fn colour_mut(&mut self, token: &str) -> Option<&mut Color32> {
        Some(match token {
            "bg" => &mut self.bg,
            "panel" => &mut self.panel,
            "raise" => &mut self.raise,
            "lane" => &mut self.lane,
            "line" => &mut self.line,
            "selected" => &mut self.selected,
            "text" => &mut self.text,
            "dim" => &mut self.dim,
            "faint" => &mut self.faint,
            "accent" => &mut self.accent,
            "muted" => &mut self.muted,
            "solo" => &mut self.solo,
            "armed" => &mut self.armed,
            "lit" => &mut self.lit,
            "bar_line" => &mut self.bar_line,
            "beat_line" => &mut self.beat_line,
            "scrim" => &mut self.scrim,
            "crossfade" => &mut self.crossfade,
            "meter" => &mut self.meter,
            "meter_hot" => &mut self.meter_hot,
            "clip" => &mut self.clip,
            "meter_back" => &mut self.meter_back,
            "strip" => &mut self.strip,
            "groove" => &mut self.groove,
            "cap" => &mut self.cap,
            "frozen" => &mut self.frozen,
            "frozen_hatch" => &mut self.frozen_hatch,
            "button" => &mut self.button,
            "button_hover" => &mut self.button_hover,
            "button_press" => &mut self.button_press,
            "button_edge" => &mut self.button_edge,
            "button_faint" => &mut self.button_faint,
            "on_ink" => &mut self.on_ink,
            "mute_fill" => &mut self.mute_fill,
            "solo_fill" => &mut self.solo_fill,
            "arm_fill" => &mut self.arm_fill,
            "header_selected" => &mut self.header_selected,
            "header_folder" => &mut self.header_folder,
            "lane_selected" => &mut self.lane_selected,
            "level_back" => &mut self.level_back,
            "level_edge" => &mut self.level_edge,
            "level_peak" => &mut self.level_peak,
            "level_handle" => &mut self.level_handle,
            "level_handle_lit" => &mut self.level_handle_lit,
            "level_halo" => &mut self.level_halo,
            "piano_white" => &mut self.piano_white,
            "piano_black" => &mut self.piano_black,
            "piano_ink" => &mut self.piano_ink,
            "piano_root" => &mut self.piano_root,
            "control" => &mut self.control,
            "midi" => &mut self.midi,
            _ => return None,
        })
    }

    /// A colour token as written in a file.
    pub fn token(&self, token: &str) -> Option<String> {
        let mut theme = self.clone();
        let [r, g, b, a] = theme.colour_mut(token)?.to_srgba_unmultiplied();
        Some(if a == 255 { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}{a:02x}") })
    }

    /// Whether the chrome is lighter than it is dark.
    pub fn is_light(&self) -> bool {
        let [r, g, b, _] = self.bg.to_array();
        (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000 >= 128
    }

    /// What selected text in a field is drawn on: the accent, faintly, over the field.
    pub fn selection(&self) -> Color32 {
        let [r, g, b, _] = self.accent.to_array();
        Color32::from_rgba_unmultiplied(r, g, b, 90)
    }

    /// A waveform colour, `colour` with the theme's ink worked in.
    pub fn wave(&self, colour: Color32) -> Color32 {
        let mix = |a: u8, b: u8| (a as f32 * (1.0 - self.wave_ink) + b as f32 * self.wave_ink) as u8;
        Color32::from_rgb(mix(colour.r(), self.text.r()), mix(colour.g(), self.text.g()), mix(colour.b(), self.text.b()))
    }

    /// An item's colours in the lanes (the Proposal's `.tit`): the track's `colour` over the
    /// lane. `quiet` is a muted item, or one on a muted track: grey and faint.
    pub fn item(&self, colour: [u8; 3], selected: bool, quiet: bool) -> ItemLook {
        let (colour, strength) = if quiet { (grey(colour, ITEM_QUIET_GREY), ITEM_QUIET) } else { (colour, 1.0) };
        let lift = if selected { ITEM_SELECTED } else { 0.0 };
        let over = |amount: f32| tint(colour, (amount + lift) * strength, self.lane);
        let [r, g, b] = colour;
        ItemLook {
            colour,
            strength,
            body: over(ITEM_BODY),
            strip: over(ITEM_STRIP_INK),
            edge: Color32::from_rgba_unmultiplied(r, g, b, (ITEM_EDGE * strength * 255.0) as u8),
            wave: self.wave(tint(colour, strength, self.lane)),
            name: tint([self.text.r(), self.text.g(), self.text.b()], strength, over(ITEM_STRIP_INK)),
            band: tint(colour, ITEM_BAND * strength, self.lane),
            band_end: tint(colour, strength, self.lane),
        }
    }

    /// What egui's own widgets, text and window background look like.
    pub fn visuals(&self) -> egui::Visuals {
        let mut v = if self.is_light() { egui::Visuals::light() } else { egui::Visuals::dark() };
        v.panel_fill = self.panel;
        v.window_fill = self.panel;
        v.extreme_bg_color = self.bg;
        v.faint_bg_color = self.lane;
        v.window_stroke = Stroke::new(1.0, self.line);
        // egui's own falls 6 to the right and 10 down, too far off a tooltip.
        v.popup_shadow = crate::kit::menu::SHADOW;
        v.hyperlink_color = self.accent;
        v.warn_fg_color = self.accent;
        v.error_fg_color = self.armed;
        v.selection.bg_fill = self.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, self.accent);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = self.panel;
        w.noninteractive.weak_bg_fill = self.panel;
        w.noninteractive.bg_stroke = Stroke::new(1.0, self.line);
        w.noninteractive.fg_stroke = Stroke::new(1.0, self.text);
        for state in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.bg_fill = self.line;
            state.weak_bg_fill = self.line;
            state.bg_stroke = Stroke::new(1.0, self.line);
        }
        w.inactive.fg_stroke = Stroke::new(1.0, self.dim);
        for state in [&mut w.hovered, &mut w.active, &mut w.open] {
            state.fg_stroke = Stroke::new(1.0, self.text);
            state.bg_fill = self.selected;
            state.weak_bg_fill = self.selected;
        }
        v
    }

    /// The tokens of `table` laid over this theme. Tokens that were set are added to
    /// `seen`; what cannot be used is reported and skipped.
    fn apply(&mut self, table: &Table, problems: &mut Vec<String>, seen: &mut Vec<String>) {
        for (key, item) in table.iter() {
            match key {
                // The file's own name is the file's name; `base` is read before this.
                "name" | "base" => {}
                "wave_ink" => match item.as_float().or_else(|| item.as_integer().map(|n| n as f64)) {
                    Some(n) if (0.0..=1.0).contains(&n) => self.wave_ink = n as f32,
                    Some(n) => problems.push(format!("wave_ink: {n} is not between 0 and 1")),
                    None => problems.push("wave_ink must be a number from 0 to 1".into()),
                },
                "tracks" => match tracks(item) {
                    Ok(colours) => self.tracks = colours,
                    Err(why) => problems.push(format!("tracks: {why}")),
                },
                token => match self.colour_mut(token) {
                    Some(slot) => match item.as_str().map(colour) {
                        Some(Ok(colour)) => *slot = colour,
                        Some(Err(why)) => problems.push(format!("{token}: {why}")),
                        None => problems.push(format!("{token} must be a colour written like \"#1b1d25\"")),
                    },
                    None => {
                        problems.push(format!("\"{token}\" is not a theme token (see dark.toml in the program for the list)"));
                        continue;
                    }
                },
            }
            seen.push(key.to_string());
        }
    }
}

/// `"#rrggbb"` or `"#rrggbbaa"`.
fn colour(text: &str) -> Result<Color32, String> {
    let bad = || format!("\"{text}\" is not a colour (write #rrggbb, or #rrggbbaa with transparency)");
    let hex = text.strip_prefix('#').filter(|hex| hex.is_ascii()).ok_or_else(bad)?;
    let byte = |n: usize| u8::from_str_radix(&hex[n * 2..n * 2 + 2], 16).map_err(|_| bad());
    match hex.len() {
        6 => Ok(Color32::from_rgb(byte(0)?, byte(1)?, byte(2)?)),
        8 => Ok(Color32::from_rgba_unmultiplied(byte(0)?, byte(1)?, byte(2)?, byte(3)?)),
        _ => Err(bad()),
    }
}

fn tracks(item: &Item) -> Result<Vec<[u8; 3]>, String> {
    let list = item.as_array().ok_or("must be a list of colours, like [\"#f0876a\", \"#6aa9f2\"]")?;
    let colours = list
        .iter()
        .enumerate()
        .map(|(n, value)| {
            let found = colour(value.as_str().ok_or("must be texts")?).map_err(|why| format!("colour {}: {why}", n + 1))?;
            Ok([found.r(), found.g(), found.b()])
        })
        .collect::<Result<Vec<_>, String>>()?;
    if colours.is_empty() { Err("needs at least one colour".into()) } else { Ok(colours) }
}

/// A built-in theme, which must say everything (the tests see to that).
pub(crate) fn builtin(name: &str) -> Option<Theme> {
    let text = match name {
        "dark" => DARK,
        "light" => LIGHT,
        _ => return None,
    };
    let blank = Theme {
        name: name.to_string(),
        bg: Color32::TRANSPARENT,
        panel: Color32::TRANSPARENT,
        raise: Color32::TRANSPARENT,
        lane: Color32::TRANSPARENT,
        line: Color32::TRANSPARENT,
        selected: Color32::TRANSPARENT,
        text: Color32::TRANSPARENT,
        dim: Color32::TRANSPARENT,
        faint: Color32::TRANSPARENT,
        accent: Color32::TRANSPARENT,
        muted: Color32::TRANSPARENT,
        solo: Color32::TRANSPARENT,
        armed: Color32::TRANSPARENT,
        lit: Color32::TRANSPARENT,
        bar_line: Color32::TRANSPARENT,
        beat_line: Color32::TRANSPARENT,
        scrim: Color32::TRANSPARENT,
        crossfade: Color32::TRANSPARENT,
        meter: Color32::TRANSPARENT,
        meter_hot: Color32::TRANSPARENT,
        clip: Color32::TRANSPARENT,
        meter_back: Color32::TRANSPARENT,
        strip: Color32::TRANSPARENT,
        groove: Color32::TRANSPARENT,
        cap: Color32::TRANSPARENT,
        frozen: Color32::TRANSPARENT,
        frozen_hatch: Color32::TRANSPARENT,
        button: Color32::TRANSPARENT,
        button_hover: Color32::TRANSPARENT,
        button_press: Color32::TRANSPARENT,
        button_edge: Color32::TRANSPARENT,
        button_faint: Color32::TRANSPARENT,
        on_ink: Color32::TRANSPARENT,
        mute_fill: Color32::TRANSPARENT,
        solo_fill: Color32::TRANSPARENT,
        arm_fill: Color32::TRANSPARENT,
        header_selected: Color32::TRANSPARENT,
        header_folder: Color32::TRANSPARENT,
        lane_selected: Color32::TRANSPARENT,
        level_back: Color32::TRANSPARENT,
        level_edge: Color32::TRANSPARENT,
        level_peak: Color32::TRANSPARENT,
        level_handle: Color32::TRANSPARENT,
        level_handle_lit: Color32::TRANSPARENT,
        level_halo: Color32::TRANSPARENT,
        piano_white: Color32::TRANSPARENT,
        piano_black: Color32::TRANSPARENT,
        piano_ink: Color32::TRANSPARENT,
        piano_root: Color32::TRANSPARENT,
        control: Color32::TRANSPARENT,
        midi: Color32::TRANSPARENT,
        wave_ink: 0.0,
        tracks: Vec::new(),
    };
    let (theme, problems) = parse(text, blank);
    debug_assert!(problems.is_empty(), "built-in theme {name}: {problems:?}");
    Some(theme)
}

/// What is missing from the built-in theme `name`, for its test.
#[cfg(test)]
fn missing(name: &str) -> Vec<String> {
    let text = if name == "dark" { DARK } else { LIGHT };
    let doc = text.parse::<DocumentMut>().unwrap();
    let mut seen = Vec::new();
    builtin(name).unwrap().apply(doc.as_table(), &mut Vec::new(), &mut seen);
    let wanted = COLOURS.iter().copied().chain(["wave_ink", "tracks"]);
    wanted.filter(|token| !seen.iter().any(|s| s == token)).map(String::from).collect()
}

fn syntax_problem(text: &str, e: &toml_edit::TomlError) -> String {
    let line = e.span().map_or(1, |span| text[..span.start.min(text.len())].lines().count().max(1));
    format!("line {line}: {}", e.message())
}

/// `text` laid over `base`. Problems are what could not be used.
fn parse(text: &str, base: Theme) -> (Theme, Vec<String>) {
    let mut theme = base;
    let mut problems = Vec::new();
    match text.parse::<DocumentMut>() {
        Ok(doc) => theme.apply(doc.as_table(), &mut problems, &mut Vec::new()),
        Err(e) => problems.push(syntax_problem(text, &e)),
    }
    (theme, problems)
}

/// Where the theme called `name` is read from, when it is a file of the user's.
pub(crate) fn file(dir: &Path, name: &str) -> std::path::PathBuf {
    dir.join(format!("{name}.toml"))
}

/// The theme called `name`: the user's file in `dir` when there is one, else the
/// built-in of that name. Whatever cannot be used is reported, and the rest still applies;
/// when nothing is found the dark theme stands in.
pub(crate) fn load(name: &str, dir: &Path) -> (Theme, Vec<String>) {
    let fallback = || builtin(DEFAULT).expect("the default theme ships");
    if name.is_empty() || name.contains(['/', '\\']) || name.starts_with('.') {
        return (fallback(), vec![format!("\"{name}\" is not a theme name")]);
    }
    let path = file(dir, name);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return match builtin(name) {
                Some(theme) => (theme, Vec::new()),
                None => (
                    fallback(),
                    vec![format!(
                        "there is no theme \"{name}\": {} is not there, and the built-in ones are {}",
                        path.display(),
                        BUILTIN.join(" and ")
                    )],
                ),
            };
        }
        Err(e) => return (fallback(), vec![format!("{}: {e}", path.display())]),
    };
    let mut problems = Vec::new();
    let mut base = if BUILTIN.contains(&name) { name } else { DEFAULT }.to_string();
    if let Some(item) = text.parse::<DocumentMut>().ok().and_then(|doc| doc.get("base").cloned()) {
        match item.as_str().filter(|b| BUILTIN.contains(b)) {
            Some(named) => base = named.to_string(),
            None => problems.push(format!("base must be one of {}", BUILTIN.join(" and "))),
        }
    }
    let base = builtin(&base).expect("the built-in themes ship");
    let (mut theme, more) = parse(&text, base);
    theme.name = name.to_string();
    problems.extend(more);
    (theme, problems)
}

/// An item's corner, and the height of the strip its name stands in, which a row has from
/// `ITEM_STRIP_FROM` of height on.
pub const ITEM_R: f32 = 3.0;
pub const ITEM_STRIP: f32 = 15.0;
pub const ITEM_STRIP_FROM: f32 = 40.0;
/// How much of the track's colour an item's body, its name's strip, the line inside it and a
/// folder's band are; what a selected item's grounds gain.
const ITEM_BODY: f32 = 0.22;
const ITEM_STRIP_INK: f32 = 0.33;
const ITEM_EDGE: f32 = 0.62;
const ITEM_BAND: f32 = 0.47;
const ITEM_SELECTED: f32 = 0.18;
/// A muted item: how much of its colour goes, and how strong what is left is drawn.
const ITEM_QUIET_GREY: f32 = 0.85;
const ITEM_QUIET: f32 = 0.64;

/// What an item is drawn in (`Theme::item`).
#[derive(Clone, Copy)]
pub struct ItemLook {
    /// The track's colour as the item has it (grey when quiet) and how strong it is drawn:
    /// for the marks that are mixes of their own.
    pub colour: [u8; 3],
    pub strength: f32,
    pub body: Color32,
    /// The strip the name stands in, and the name.
    pub strip: Color32,
    pub name: Color32,
    /// The line inside the body.
    pub edge: Color32,
    /// Its waveform or notes.
    pub wave: Color32,
    /// A folder's band over the items inside it, and the band's two ends.
    pub band: Color32,
    pub band_end: Color32,
}

/// `colour` with `amount` of its saturation taken away, by its luminance (as CSS's `grayscale`).
fn grey(colour: [u8; 3], amount: f32) -> [u8; 3] {
    let [r, g, b] = colour.map(|c| c as f32);
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    [r, g, b].map(|c| (c + (luma - c) * amount) as u8)
}

/// `colour` laid over `over` at `amount` opacity.
pub fn tint(colour: [u8; 3], amount: f32, over: Color32) -> Color32 {
    let mix = |a: u8, b: u8| (a as f32 * amount + b as f32 * (1.0 - amount)) as u8;
    Color32::from_rgb(mix(colour[0], over.r()), mix(colour[1], over.g()), mix(colour[2], over.b()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("moody-theme-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_built_in_themes_say_everything() {
        for name in BUILTIN {
            assert_eq!(missing(name), Vec::<String>::new(), "{name}");
            let theme = builtin(name).unwrap();
            assert_eq!(theme.tracks.len(), 6);
            assert!(theme.is_light() == (name == "light"));
        }
    }

    #[test]
    fn the_dark_theme_is_the_refined_header_s() {
        let dark = builtin("dark").unwrap();
        let tokens: Vec<_> = ["bg", "panel", "lane", "line", "text", "dim", "faint", "accent", "muted", "solo", "armed"]
            .iter()
            .map(|token| dark.token(token).unwrap())
            .collect();
        // The surfaces, the text and the armed ink are the Proposal's of 2026-12-15 (`docs/design/track-controls`).
        let was = ["13141a", "242933", "151920", "10141b", "f4f6fb", "c5cfdd", "a6b3c5", "f4b63f", "e06c5a", "e3bd55", "ff7985"];
        assert_eq!(tokens, was.iter().map(|hex| format!("#{hex}")).collect::<Vec<_>>());
        assert_eq!(dark.tracks[0], [0xf0, 0x87, 0x6a]);
        // What used to be written into the drawing code.
        assert_eq!(dark.bar_line, Color32::from_rgba_unmultiplied(0x87, 0x95, 0xae, 0x30));
        assert_eq!(dark.beat_line, Color32::from_rgba_unmultiplied(0x87, 0x95, 0xae, 0x15));
        assert_eq!(dark.scrim, Color32::from_black_alpha(110));
        assert_eq!(dark.lit, Color32::from_rgba_unmultiplied(0xf4, 0xb6, 0x3f, 150));
        assert_eq!(dark.selected, Color32::from_rgb(0x2d, 0x30, 0x3e));
        // M, S and R are lit alike on both themes, and read in one ink.
        let light = builtin("light").unwrap();
        for token in ["mute_fill", "solo_fill", "arm_fill", "on_ink"] {
            assert_eq!(dark.token(token), light.token(token), "{token}");
        }
        assert_eq!(dark.token("arm_fill").as_deref(), Some("#ff6677"));
    }

    #[test]
    fn colours_are_read_with_and_without_transparency() {
        assert_eq!(colour("#f4b63f"), Ok(Color32::from_rgb(0xf4, 0xb6, 0x3f)));
        assert_eq!(colour("#f4b63f80"), Ok(Color32::from_rgba_unmultiplied(0xf4, 0xb6, 0x3f, 0x80)));
        for bad in ["f4b63f", "#f4b6", "#gg0000", "red", "#é4b63f", ""] {
            assert!(colour(bad).unwrap_err().contains("is not a colour"), "{bad}");
        }
    }

    #[test]
    fn a_user_theme_lists_only_what_it_changes() {
        let dir = dir("user");
        std::fs::write(dir.join("mine.toml"), "accent = \"#00ff00\"\ntracks = [\"#010203\"]\n").unwrap();
        let (theme, problems) = load("mine", &dir);
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!((theme.name.as_str(), theme.token("accent").as_deref()), ("mine", Some("#00ff00")));
        assert_eq!(theme.tracks, [[1, 2, 3]]);
        assert_eq!(theme.bg, builtin("dark").unwrap().bg);

        std::fs::write(dir.join("mine.toml"), "base = \"light\"\nlane = \"#ffffff\"\n").unwrap();
        let (theme, problems) = load("mine", &dir);
        assert_eq!(
            (problems.len(), theme.token("lane").as_deref(), theme.bg),
            (0, Some("#ffffff"), builtin("light").unwrap().bg)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_cannot_be_used_is_reported_and_the_rest_applies() {
        let dir = dir("problems");
        std::fs::write(
            dir.join("odd.toml"),
            "bg = \"#000001\"\nline = \"blue\"\ntext = 3\nglow = \"#ffffff\"\nwave_ink = 2\ntracks = [\"#010203\", \"nope\"]\nbase = \"sepia\"\n",
        )
        .unwrap();
        let (theme, problems) = load("odd", &dir);
        assert_eq!(
            problems,
            [
                "base must be one of dark and light",
                "line: \"blue\" is not a colour (write #rrggbb, or #rrggbbaa with transparency)",
                "text must be a colour written like \"#1b1d25\"",
                "\"glow\" is not a theme token (see dark.toml in the program for the list)",
                "wave_ink: 2 is not between 0 and 1",
                "tracks: colour 2: \"nope\" is not a colour (write #rrggbb, or #rrggbbaa with transparency)",
            ]
        );
        let dark = builtin("dark").unwrap();
        assert_eq!((theme.token("bg").as_deref(), theme.line, theme.tracks.len()), (Some("#000001"), dark.line, 6));

        std::fs::write(dir.join("broken.toml"), "bg = \n").unwrap();
        let (theme, problems) = load("broken", &dir);
        assert!(problems[0].starts_with("line 1: "), "{problems:?}");
        assert_eq!(theme.bg, dark.bg);

        let (theme, problems) = load("nothing", &dir);
        assert!(problems[0].starts_with("there is no theme \"nothing\""), "{problems:?}");
        assert_eq!(theme.name, "dark");
        assert_eq!(load("../x", &dir).1.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn waveforms_take_ink_from_the_text_colour() {
        let (dark, light) = (builtin("dark").unwrap(), builtin("light").unwrap());
        let colour = Color32::from_rgb(200, 100, 50);
        // The Proposal's: 12% towards white on the dark theme, 24% towards black on the light.
        assert_eq!(dark.wave(colour), Color32::from_rgb(205, 117, 74));
        assert!(light.wave(colour).r() < colour.r());
    }

    #[test]
    fn a_quiet_item_is_grey_and_faint() {
        let dark = builtin("dark").unwrap();
        let (quiet, loud) = (dark.item([200, 100, 50], false, true), dark.item([200, 100, 50], false, false));
        let spread = |c: [u8; 3]| c.iter().max().unwrap() - c.iter().min().unwrap();
        assert!(spread(quiet.colour) < 30 && spread(loud.colour) == 150, "{:?}", quiet.colour);
        assert!(quiet.strength < 1.0 && quiet.edge.a() < loud.edge.a());
    }

    #[test]
    fn a_colour_of_its_own_wins_and_the_palette_goes_round_again_past_its_end() {
        let dark = builtin("dark").unwrap();
        let n = dark.tracks.len();
        assert_eq!(dark.palette(n + 1), dark.tracks[1]);
        assert_eq!(dark.own_or_palette(None, n), dark.tracks[0]);
        assert_eq!(dark.own_or_palette(Some(moody_model::Colour(1, 2, 3)), 4), [1, 2, 3]);
    }

    #[test]
    fn a_track_takes_its_folder_s_colour_unless_it_has_its_own() {
        use moody_model::{Colour, Track};
        let dark = builtin("dark").unwrap();
        let named = |name: &str| Track::new(name.to_string());
        let (drums, kick, mut snare, bass, mut keys, pad) =
            (named("Drums"), named("Kick"), named("Snare"), named("Bass"), named("Keys"), named("Pad"));
        snare.props.colour = Some(Colour(1, 2, 3));
        keys.props.colour = Some(Colour(4, 5, 6));
        let flat = [(&drums, 0), (&kick, 1), (&snare, 1), (&bass, 0), (&keys, 0), (&pad, 1)];
        let colours: Vec<_> = (0..flat.len()).map(|n| dark.track_colour(&flat, n)).collect();
        // Kick as Drums; Snare its own; Bass the next of the palette, not the fourth; Pad as Keys.
        assert_eq!(colours, [dark.tracks[0], dark.tracks[0], [1, 2, 3], dark.tracks[1], [4, 5, 6], [4, 5, 6]]);
        assert_eq!(dark.track_colour_of(&flat, pad.id), [4, 5, 6]);
    }

    #[test]
    fn the_piano_keys_are_the_theme_s_to_colour() {
        let (theme, problems) = parse("piano_white = \"#fff8e0\"\npiano_root = \"#800000\"\n", builtin("dark").unwrap());
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!((theme.piano_white, theme.piano_root), (Color32::from_rgb(0xff, 0xf8, 0xe0), Color32::from_rgb(0x80, 0, 0)));
        assert_eq!(theme.piano_black, builtin("dark").unwrap().piano_black);
    }
}
