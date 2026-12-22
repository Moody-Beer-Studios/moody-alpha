//! The command palette (A-2): type a few letters of what you want, run it with Enter.
//! It lists every action and command with its key, puts what applies right now first,
//! asks for arguments where an action takes them, and binds a key on the spot.

use crate::app::App;
use crate::commands::{Entry, fuzzy, words};
use crate::field::TextField;
use crate::gestures::Kind as Gest;
use crate::gestures::overlays as places;
use crate::keymap::{Chord, is_modifier, write_bind};
use crate::settings;
use crate::timeline::Press;
use eframe::egui::{self, Align2, Color32, FontId, Key, Modifiers, Rect, Stroke, pos2, vec2};
use moody_core::{Args, Context, Kind, Lit, Param};
use serde_json::{Map, Value, json};

const WIDTH: f32 = 560.0;
const QUERY_H: f32 = 38.0;
const ROW_H: f32 = 26.0;
const HINT_H: f32 = 24.0;
/// The room kept for what is typed into an argument's field, before its explanation.
const FIELD_W: f32 = 120.0;
/// How many matches are shown at once.
const ROWS: usize = 10;
/// How many of the last used commands lead the list before anything is typed.
const RECENT: usize = 8;
/// How many of a field's choices its explanation names.
const CHOICES_SHOWN: usize = 6;

/// Something an argument can be, as the palette offers it.
#[derive(Clone, Debug)]
pub(crate) struct Choice {
    pub title: String,
    /// Shown dimmed beside the title, and found by a search as well: an effect's vendor.
    pub note: String,
    /// What the argument then is.
    pub value: String,
}

impl Choice {
    pub fn new(title: impl Into<String>, value: impl Into<String>) -> Self {
        Choice { title: title.into(), note: String::new(), value: value.into() }
    }

    /// With a dimmed note beside it.
    pub fn noted(self, note: &str) -> Self {
        Choice { note: note.to_string(), ..self }
    }
}

pub(crate) struct Palette {
    query: TextField,
    /// The highlighted match, and how far the list is scrolled, in points.
    selected: usize,
    scroll: f32,
    mode: Mode,
    /// What the palette has to say about the last thing done in it.
    note: String,
    /// Where the lines were drawn last frame, and the whole palette.
    rows: Vec<Rect>,
    frame: Rect,
    /// Where the pointer was last frame: a move over a line highlights it.
    /// `None` until the first frame.
    seen: Option<Option<egui::Pos2>>,
}

enum Mode {
    Search,
    /// Filling in the arguments of an action.
    Options {
        entry: Entry,
        values: Vec<TextField>,
        field: usize,
        /// What each argument can be, where that is known: a field of these is completed
        /// to the best match of what is typed, and lists them.
        choices: Vec<Option<Vec<Choice>>>,
    },
    /// Choosing the one argument an action still needs from what it can be: an fx's kind,
    /// a send's target. `given` are the arguments it already has.
    Choose {
        entry: Entry,
        given: Value,
        param: &'static str,
        choices: Vec<Choice>,
        query: TextField,
        /// The choices were made while plug-ins were being scanned: more may come.
        scanning: bool,
    },
    /// Ticking rows of a list (`ticks.rs`): several of a choice.
    Tick(crate::ticks::Ticks),
    /// Waiting for the key to bind an action to. `taken` is a key that was pressed and
    /// already does something else, with what it does: pressing it again moves it.
    Bind {
        entry: Entry,
        taken: Option<(Chord, String)>,
    },
}

/// The choice `typed` stands for: the one of that title, else the best match.
fn completed<'a>(typed: &str, choices: &'a [Choice]) -> Option<&'a Choice> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    let exact = choices.iter().find(|c| c.title.eq_ignore_ascii_case(typed));
    exact.or_else(|| App::chosen(typed, choices).first().map(|&n| &choices[n]))
}

/// The arguments typed into the fields of an action, checked. An empty field leaves the
/// argument at its default; a field with choices is the one its text matches best.
fn arguments(params: &[Param], values: &[TextField], choices: &[Option<Vec<Choice>>]) -> Result<Value, String> {
    let mut args = Map::new();
    for (n, (param, typed)) in params.iter().zip(values).enumerate() {
        let typed = typed.text().trim();
        if typed.is_empty() {
            continue;
        }
        let choice = choices.get(n).and_then(Option::as_deref).and_then(|choices| completed(typed, choices));
        let value = match param.kind {
            Kind::Number => {
                json!(typed.replace(',', ".").parse::<f64>().map_err(|_| format!("{} must be a number", param.title()))?)
            }
            Kind::Bool => match typed.to_lowercase().as_str() {
                "yes" | "y" | "true" | "on" | "1" => json!(true),
                "no" | "n" | "false" | "off" | "0" => json!(false),
                _ => return Err(format!("{} must be yes or no", param.title())),
            },
            Kind::Text => json!(choice.map_or(typed, |c| c.value.as_str())),
        };
        args.insert(param.name.to_string(), value);
    }
    let args = Value::Object(args);
    Args::parse(params, &args)?;
    Ok(args)
}

/// What an empty field stands for, shown faint in it.
fn default_of(param: &Param) -> String {
    match param.default {
        Some(Lit::Num(n)) if n.is_nan() => "keep".into(),
        Some(Lit::Num(n)) => format!("{n}"),
        Some(Lit::Bool(b)) => if b { "yes" } else { "no" }.into(),
        Some(Lit::Text("")) => String::new(),
        Some(Lit::Text(t)) => t.into(),
        None => "required".into(),
    }
}

/// What a field's explanation says under it: the doc, then for a field with choices those
/// that what is typed matches, as many as fit a line.
fn about_of(param: &Param, typed: &str, choices: Option<&[Choice]>) -> String {
    let mut about = param.doc.to_string();
    if param.kind == Kind::Bool {
        about.push_str(" · yes or no");
    }
    if let Some(choices) = choices {
        let found = App::chosen(typed, choices);
        let names: Vec<&str> = found.iter().take(CHOICES_SHOWN).map(|&n| choices[n].title.as_str()).collect();
        about.push('\n');
        about.push_str(&match (names.is_empty(), found.len().saturating_sub(CHOICES_SHOWN)) {
            (true, _) => "Nothing matches".to_string(),
            (false, 0) => names.join(" · "),
            (false, more) => format!("{} · and {more} more", names.join(" · ")),
        });
    }
    about
}

impl App {
    pub(crate) fn open_palette(&mut self) {
        self.session.commit_preview();
        self.press = Press::None;
        self.input_menu = None;
        self.close_fx_list();
        self.close_io_list();
        self.close_colour_picker();
        self.context = None;
        self.settings_window = None;
        self.about = None;
        self.feedback = None;
        self.palette = Some(Palette {
            query: TextField::default(),
            selected: 0,
            scroll: 0.0,
            mode: Mode::Search,
            note: String::new(),
            rows: Vec::new(),
            frame: Rect::NOTHING,
            seen: None,
        });
    }

    /// Opens the palette with `query` typed: what a menu's filter found nothing for.
    pub(crate) fn open_palette_with(&mut self, query: &str) {
        self.open_palette();
        if let Some(palette) = &mut self.palette {
            palette.query = TextField::new(query);
        }
    }

    /// Asks a question in the palette: `question` over `choices`, the one chosen running
    /// `id` with `given` and it as `param`. Escape answers nothing, and nothing runs.
    pub(crate) fn ask_choice(&mut self, id: &str, given: Value, param: &'static str, choices: Vec<Choice>, question: String) {
        let Some(entry) = self.entry_of(id) else { return };
        self.open_palette();
        if let Some(palette) = &mut self.palette {
            palette.mode = Mode::Choose { entry, given, param, choices, query: TextField::default(), scanning: false };
            palette.note = question;
        }
    }

    /// Asks a question whose rows are ticked (`ticks.rs`): `question` over `rows`, the
    /// ticked members going to `param` as a list and the rows that stand for an argument
    /// setting it, when Enter runs `id` with `given`. Escape answers nothing.
    pub(crate) fn ask_ticks(
        &mut self,
        id: &str,
        given: Value,
        param: &'static str,
        rows: Vec<crate::ticks::Tick>,
        question: String,
        counted: &'static str,
    ) {
        let Some(entry) = self.entry_of(id) else { return };
        self.open_palette();
        if let Some(palette) = &mut self.palette {
            palette.mode = Mode::Tick(crate::ticks::Ticks::new(entry, given, param, rows, question, counted));
        }
    }

    /// How the palette asks for what `entry` still needs besides `given`: a list to choose
    /// from when that is one argument whose values are known, else the fields of all of
    /// them, with those in `given` filled in.
    fn ask(&self, entry: Entry, given: &Value) -> Mode {
        // The selected points' value starts as the first one's, ready to be typed over.
        let prefilled;
        let given = match self.selected_value_text() {
            Some(text) if entry.id == crate::commands::SET_POINT_VALUES && given.get("value").is_none() => {
                prefilled = json!({ "value": text });
                &prefilled
            }
            _ => given,
        };
        let missing: Vec<&Param> = entry.params.iter().filter(|p| p.default.is_none() && given.get(p.name).is_none()).collect();
        if let [param] = missing[..]
            && let Some(choices) = self.param_choices(entry.id, param.name, given)
        {
            let given = if given.is_object() { given.clone() } else { json!({}) };
            let scanning = entry.id == "fx.add" && self.plugins.is_scanning();
            return Mode::Choose { entry, given, param: param.name, choices, query: TextField::default(), scanning };
        }
        let mut mode = self.filled(entry, given);
        if let Mode::Options { values, field, .. } = &mut mode {
            // The first field that is still empty is the one to type into.
            *field = values.iter().position(|v| v.is_empty()).unwrap_or(0);
        }
        mode
    }

    /// The fields of `entry`, those in `given` filled in.
    fn filled(&self, entry: Entry, given: &Value) -> Mode {
        let mut mode = self.options(entry, given);
        if let Mode::Options { values, choices, .. } = &mut mode {
            for ((param, value), choices) in entry.params.iter().zip(values.iter_mut()).zip(choices.iter()) {
                if let Some(given) = given.get(param.name) {
                    let given = given.as_str().map_or_else(|| given.to_string(), str::to_string);
                    // A choice is shown by its title, as it would be typed.
                    let shown = choices.iter().flatten().find(|c| c.value == given).map_or(given, |c| c.title.clone());
                    *value = TextField::selected(shown);
                }
            }
        }
        mode
    }

    /// What argument `param` of `id` can be, where the window knows.
    fn param_choices(&self, id: &str, param: &str, given: &Value) -> Option<Vec<Choice>> {
        self.choices(id, param, given)
            .or_else(|| self.grid_choices(id, param))
            .or_else(|| self.lane_choices(id, param))
            .or_else(|| self.channel_choices(id, param))
            .or_else(|| self.render_choices(id, param))
            .or_else(|| self.audio_choices(id, param))
            .or_else(|| self.assistant_choices(id, param))
            .or_else(|| self.visibility_choices(id, param))
            .or_else(|| self.layout_choices(id, param))
            .or_else(|| self.arrangement_choices(id, param))
            .or_else(|| self.monitor_fx_choices(id, param))
            .or_else(|| self.guide_choices(id, param))
            .or_else(|| self.template_name_choices(id, param))
    }

    /// The tracks a timing action can follow: those that hold none of the selected items
    /// first, as the guide is another track.
    fn guide_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        if !matches!((id, param), ("item.align_to_track" | "item.quantize_transients", "reference")) {
            return None;
        }
        let (project, view) = (self.session.project(), self.session.view());
        let tracks = project.tracks_flat();
        let holds = |t: &moody_model::Track| t.items().any(|i| view.selection.items.contains(&i.id));
        let parent = |t: &moody_model::Track| tracks.iter().find(|(p, _)| p.children.iter().any(|c| c.id == t.id));
        let line = |t: &moody_model::Track| {
            let note = match (holds(t), parent(t)) {
                (true, _) => "holds the selected items".to_string(),
                (false, Some((p, _))) => format!("in {}", p.props.name),
                (false, None) => String::new(),
            };
            Choice::new(t.props.name.clone(), t.id.to_string()).noted(&note)
        };
        let (held, others): (Vec<_>, Vec<_>) = tracks.iter().map(|(t, _)| *t).partition(|t| holds(t));
        Some(others.into_iter().chain(held).map(line).collect())
    }

    /// The choices of a `Choose`, as `query` finds them by title or by note, best first:
    /// their places in `choices`.
    pub(crate) fn chosen(query: &str, choices: &[Choice]) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        let score = |c: &Choice| fuzzy(&query, &c.title).max(fuzzy(&query, &c.note).map(|score| score - 3));
        let mut found: Vec<(i32, usize)> = choices.iter().enumerate().filter_map(|(n, c)| Some((score(c)?, n))).collect();
        if !query.is_empty() {
            found.sort_by_key(|(score, n)| (-score, *n));
        }
        found.into_iter().map(|(_, n)| n).collect()
    }

    /// The fields of `entry`: empty, or for a setting holding its current value.
    fn options(&self, entry: Entry, given: &Value) -> Mode {
        let current = settings::by_id(entry.id).and_then(|def| self.settings.get(def.key)).map(|value| value.show());
        let values = vec![TextField::selected(current.unwrap_or_default()); entry.params.len()];
        let choices = entry.params.iter().map(|p| self.param_choices(entry.id, p.name, given)).collect();
        Mode::Options { entry, values, field: 0, choices }
    }

    /// What `query` finds, best first. What has something to work on right now comes
    /// before what has not; with nothing typed, what was used last leads.
    fn matches(&self, query: &str) -> Vec<Entry> {
        let query = query.trim().to_lowercase();
        let mut found: Vec<(i32, usize, Entry)> = Vec::new();
        // A line per effect there is to add and per fx of the project, when something is
        // typed: there may be hundreds, and they would bury the commands.
        let effects = match query.is_empty() {
            true => Vec::new(),
            false => self.effect_entries().into_iter().chain(self.fx_window_entries()).collect(),
        };
        // Settings' places come first, so that one wins a tie: "shortcuts" opens Keys.
        let places = match query.is_empty() {
            true => Vec::new(),
            false => self.place_entries(),
        };
        for (n, mut entry) in places.into_iter().chain(self.entries()).chain(effects).enumerate() {
            let score = if query.is_empty() {
                Some(self.recent.iter().position(|id| *id == entry.id).map_or(0, |used| (RECENT - used) as i32))
            } else {
                // The title counts for most, then the other names, then the id.
                let named = fuzzy(&query, entry.title).max(fuzzy(&query, entry.id).map(|score| score - 5));
                let others = entry.also.split(',').map(str::trim).filter(|other| !other.is_empty());
                let other = others.filter_map(|other| Some((fuzzy(&query, other)? - 3, other)));
                // A setting is also found by the words of its explanation.
                let doc = settings::by_id(entry.id).and_then(|def| Some((words(&query, def.doc)? - 3, def.doc)));
                let other = other.chain(doc).max_by_key(|(score, _)| *score);
                match other {
                    Some((score, other)) if Some(score) > named => {
                        entry.via = Some(other);
                        Some(score)
                    }
                    _ => named,
                }
            };
            if let Some(score) = score {
                found.push((score, n, entry));
            }
        }
        found.sort_by_key(|(score, n, entry)| (!entry.enabled, -score, *n));
        found.into_iter().map(|(_, _, entry)| entry).collect()
    }

    /// The key that runs `id`, as shown to the user.
    pub(crate) fn key_label(&self, id: &str) -> Option<String> {
        self.keymap.key_for(id, Context::Timeline).map(|chord| chord.to_string()).or_else(|| self.set_key(id))
    }

    /// What the palette shows at the right of a line: the key that runs it, or for a
    /// setting its value.
    fn shown(&self, id: &str) -> Option<String> {
        match settings::by_id(id) {
            Some(def) => self.settings.get(def.key).map(|value| value.show()),
            None => self.key_label(id),
        }
    }

    fn run_from_palette(&mut self, entry: Entry, args: Value) {
        self.recent.retain(|id| *id != entry.id);
        self.recent.insert(0, entry.id);
        self.recent.truncate(RECENT);
        self.message.clear();
        if !self.add_effect(entry.id)
            && !self.open_fx_window_line(entry.id)
            && !self.recall_set_line(entry.id)
            && !self.choose_arrangement_line(entry.id)
            && !self.open_place_line(entry.id)
        {
            self.run_command(entry.id, args);
        }
        if !entry.enabled && self.message.is_empty() {
            self.message = format!("{}: there is nothing to work on", entry.title);
        }
    }

    /// Enter or a click on a match: runs it, or asks for the arguments it cannot do
    /// without. Returns whether the palette stays open.
    fn choose(&mut self, palette: &mut Palette, entry: Entry) -> bool {
        // A setting is always asked for its value, which it already holds.
        if entry.params.iter().any(|p| p.default.is_none()) || settings::by_id(entry.id).is_some() {
            palette.mode = self.ask(entry, &Value::Null);
            return true;
        }
        self.run_from_palette(entry, Value::Null);
        false
    }

    /// Runs `entry` with `given` as far as it goes: at once when nothing is missing, else
    /// the palette opens on it with those arguments filled in, to ask for the rest. What a
    /// menu does when a row is chosen, as Enter does on a match.
    pub(crate) fn run_or_ask(&mut self, entry: Entry, given: Value) {
        let missing = entry.params.iter().any(|p| p.default.is_none() && given.get(p.name).is_none());
        if !missing && settings::by_id(entry.id).is_none() {
            self.run_from_palette(entry, given);
            return;
        }
        self.open_palette();
        let mode = self.ask(entry, &given);
        if let Some(palette) = &mut self.palette {
            palette.mode = mode;
        }
    }

    /// While the palette is open, all typing goes to it.
    pub(crate) fn palette_input(&mut self, events: &[egui::Event]) {
        let Some(mut palette) = self.palette.take() else { return };
        // A key pressed to be bound also arrives as the letter it types: that letter is
        // not for the search.
        let binding = matches!(palette.mode, Mode::Bind { .. });
        for event in events {
            let open = match event {
                egui::Event::Text(_) if binding => true,
                egui::Event::Text(text) | egui::Event::Paste(text) => {
                    let text = text.replace(['\n', '\r'], " ");
                    match &mut palette.mode {
                        Mode::Search => {
                            palette.query.insert(&text);
                            palette.selected = 0;
                        }
                        Mode::Options { values, field, .. } => values[*field].insert(&text),
                        Mode::Choose { query, .. } => {
                            query.insert(&text);
                            palette.selected = 0;
                        }
                        // Space ticks the lit row; the rest narrows.
                        Mode::Tick(ticks) if text == " " => {
                            if let Some(&n) = ticks.shown().get(palette.selected) {
                                ticks.toggle(n);
                            }
                        }
                        Mode::Tick(ticks) => {
                            ticks.query.insert(&text);
                            palette.selected = 0;
                        }
                        Mode::Bind { .. } => {}
                    }
                    palette.note.clear();
                    true
                }
                egui::Event::Key { key, physical_key, pressed: true, repeat, modifiers } => {
                    self.palette_key(&mut palette, physical_key.unwrap_or(*key), *modifiers, *repeat)
                }
                _ => true,
            };
            if !open {
                return;
            }
        }
        let shown = match &palette.mode {
            Mode::Choose { query, choices, .. } => Self::chosen(query.text(), choices).len(),
            Mode::Tick(ticks) => ticks.shown().len(),
            _ => self.matches(palette.query.text()).len(),
        };
        palette.selected = palette.selected.min(shown.saturating_sub(1));
        self.palette = Some(palette);
    }

    /// A key pressed in the palette. Returns whether it stays open.
    fn palette_key(&mut self, palette: &mut Palette, key: Key, modifiers: Modifiers, repeat: bool) -> bool {
        let mut next = None;
        match &mut palette.mode {
            Mode::Search => {
                let found = self.matches(palette.query.text());
                let entry = found.get(palette.selected).copied();
                let typed = palette.query.text().len();
                if palette.query.key(key, modifiers) {
                    if palette.query.text().len() != typed {
                        palette.selected = 0;
                    }
                    return true;
                }
                match (key, entry) {
                    (Key::Escape, _) => return false,
                    (Key::ArrowDown, _) => palette.selected = (palette.selected + 1).min(found.len().saturating_sub(1)),
                    (Key::ArrowUp, _) => palette.selected = palette.selected.saturating_sub(1),
                    (Key::Enter, Some(entry)) => return self.choose(palette, entry),
                    (Key::Tab, Some(entry)) if !entry.params.is_empty() => next = Some(self.options(entry, &Value::Null)),
                    (Key::Tab, Some(entry)) => palette.note = format!("{} has no options", entry.title),
                    (Key::B, Some(entry)) if modifiers.command => {
                        if settings::by_id(entry.id).is_some() {
                            palette.note = "a setting takes a value: bind a key to it in the keymap file with args".into();
                        } else if entry.params.iter().any(|p| p.default.is_none()) {
                            palette.note = format!("{} needs arguments: bind it in the keymap file", entry.title);
                        } else {
                            next = Some(Mode::Bind { entry, taken: None });
                        }
                    }
                    _ => {}
                }
            }
            Mode::Options { entry, values, field, choices } => {
                let fields = values.len();
                if values[*field].key(key, modifiers) {
                    return true;
                }
                match key {
                    Key::Escape => next = Some(Mode::Search),
                    Key::ArrowUp => *field = (*field + fields - 1) % fields,
                    Key::Tab if modifiers.shift => *field = (*field + fields - 1) % fields,
                    Key::Tab | Key::ArrowDown => {
                        // Tab takes what the field was completed to.
                        let found = choices[*field].as_deref().and_then(|c| completed(values[*field].text(), c));
                        if let Some(choice) = found.filter(|_| key == Key::Tab) {
                            values[*field] = TextField::new(choice.title.clone());
                        }
                        *field = (*field + 1) % fields
                    }
                    Key::Enter => {
                        let args = arguments(entry.params, values, choices);
                        match args.and_then(|args| self.check(entry.id, &args).map(|()| args)) {
                            Ok(args) => {
                                let entry = *entry;
                                self.run_from_palette(entry, args);
                                return false;
                            }
                            Err(why) => palette.note = why,
                        }
                    }
                    _ => {}
                }
            }
            Mode::Choose { entry, given, param, choices, query, .. } => {
                let found = Self::chosen(query.text(), choices);
                let typed = query.text().len();
                if query.key(key, modifiers) {
                    if query.text().len() != typed {
                        palette.selected = 0;
                    }
                    return true;
                }
                match key {
                    Key::Escape => return false,
                    Key::ArrowDown => palette.selected = (palette.selected + 1).min(found.len().saturating_sub(1)),
                    Key::ArrowUp => palette.selected = palette.selected.saturating_sub(1),
                    // The other options of an action that has them, with this choice made.
                    Key::Tab if entry.params.len() > 1 => {
                        let mut args = given.clone();
                        if let Some(&n) = found.get(palette.selected) {
                            args[*param] = json!(choices[n].value);
                        }
                        let (entry, param) = (*entry, *param);
                        let mut mode = self.filled(entry, &args);
                        if let Mode::Options { field, .. } = &mut mode {
                            let at = entry.params.iter().position(|p| p.name == param).unwrap_or(0);
                            *field = (at + 1) % entry.params.len();
                        }
                        next = Some(mode);
                    }
                    Key::Enter => {
                        if let Some(&n) = found.get(palette.selected) {
                            let mut args = given.clone();
                            args[*param] = json!(choices[n].value);
                            let entry = *entry;
                            self.run_from_palette(entry, args);
                            return false;
                        }
                    }
                    _ => {}
                }
            }
            Mode::Tick(ticks) => {
                let shown = ticks.shown().len();
                if key == Key::A && modifiers.command {
                    ticks.toggle_all();
                    return true;
                }
                let typed = ticks.query.text().len();
                if key != Key::Space && ticks.query.key(key, modifiers) {
                    if ticks.query.text().len() != typed {
                        palette.selected = 0;
                    }
                    return true;
                }
                match key {
                    Key::Escape => {
                        let (id, given) = (ticks.entry.id, ticks.given.clone());
                        self.palette = None;
                        self.ticks_escaped(id, &given);
                        return false;
                    }
                    Key::ArrowDown => palette.selected = (palette.selected + 1).min(shown.saturating_sub(1)),
                    Key::ArrowUp => palette.selected = palette.selected.saturating_sub(1),
                    Key::Enter => match ticks.answer() {
                        Ok(args) => {
                            let entry = ticks.entry;
                            self.run_from_palette(entry, args);
                            return false;
                        }
                        Err(why) => palette.note = why,
                    },
                    _ => {}
                }
            }
            Mode::Bind { entry, taken } => {
                if key == Key::Escape {
                    next = Some(Mode::Search);
                } else if !repeat && !is_modifier(key) {
                    let chord = Chord::of(modifiers, key);
                    let other = self.keymap.lookup(chord, Context::Timeline).filter(|bind| bind.action != entry.id);
                    let asked = taken.as_ref().is_some_and(|(asked, _)| *asked == chord);
                    match other.map(|bind| bind.action.clone()) {
                        // The key does something else: say so, and take it only when it
                        // is pressed a second time.
                        Some(action) if !asked => {
                            let title = self.entries().iter().find(|e| e.id == action).map_or(action.clone(), |e| e.title.into());
                            *taken = Some((chord, title));
                        }
                        _ => {
                            palette.note = match write_bind(&self.keymap_path, chord, entry.id) {
                                Ok(()) => format!("{chord} is now {}", entry.title),
                                Err(why) => why,
                            };
                            self.load_keymap();
                            next = Some(Mode::Search);
                        }
                    }
                }
            }
        }
        if let Some(mode) = next {
            palette.mode = mode;
        }
        true
    }

    /// Draws the palette over the window and takes the clicks on it. A click anywhere
    /// else closes it.
    pub(crate) fn palette_ui(&mut self, ctx: &egui::Context) {
        let Some(mut palette) = self.palette.take() else { return };
        let t = self.theme.clone();
        let screen = ctx.content_rect();
        // Effects found by a scan that ended while the list was open are offered too.
        if let Mode::Choose { entry, given, param, choices, scanning: scanning @ true, .. } = &mut palette.mode
            && !self.plugins.is_scanning()
        {
            *choices = self.choices(entry.id, param, given).unwrap_or_default();
            *scanning = false;
        }
        let found = self.matches(palette.query.text());
        let chosen = match &palette.mode {
            Mode::Choose { query, choices, .. } => Self::chosen(query.text(), choices),
            Mode::Tick(ticks) => ticks.shown(),
            _ => Vec::new(),
        };
        let count = match &palette.mode {
            Mode::Search => found.len(),
            Mode::Choose { .. } | Mode::Tick(_) => chosen.len(),
            _ => 0,
        };
        // The wheel scrolls a long list by points; the highlight stays among the lines
        // wholly in sight.
        let pointer = self.pointer_in(crate::pointer::Part::Palette, screen);
        let turned = {
            let events = self.turned(&pointer);
            let points = events.iter().filter_map(|event| match event {
                egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                    egui::MouseWheelUnit::Point => delta.y,
                    egui::MouseWheelUnit::Line => delta.y * ROW_H,
                    egui::MouseWheelUnit::Page => delta.y * ROW_H * ROWS as f32,
                }),
                _ => None,
            });
            points.sum::<f32>()
        };
        let room = ROW_H * ROWS as f32;
        let most = ROW_H * count.saturating_sub(ROWS) as f32;
        if turned != 0.0 {
            if matches!(palette.mode, Mode::Search | Mode::Choose { .. } | Mode::Tick(_)) {
                self.did(places::PALETTE_OPEN, Gest::Wheel);
            }
            palette.scroll = (palette.scroll - turned).clamp(0.0, most);
            let first = (palette.scroll / ROW_H - 0.01).ceil().max(0.0) as usize;
            let last = ((palette.scroll + room) / ROW_H + 0.01).floor() as usize;
            palette.selected = palette.selected.clamp(first, last.saturating_sub(1).max(first)).min(count.saturating_sub(1));
        }
        let at = palette.selected as f32 * ROW_H;
        palette.scroll = palette.scroll.min(at).max(at + ROW_H - room).clamp(0.0, most);
        // The first match in sight, and how much of it the top of the list cuts.
        let top_n = (palette.scroll / ROW_H).floor() as usize;
        let cut = palette.scroll - top_n as f32 * ROW_H;
        let lines = match &palette.mode {
            Mode::Search => found.len().saturating_sub(top_n).min(ROWS + 1),
            Mode::Choose { .. } | Mode::Tick(_) => chosen.len().saturating_sub(top_n).min(ROWS + 1),
            Mode::Options { entry, .. } => entry.params.len(),
            Mode::Bind { .. } => 0,
        };
        let scrolled = matches!(palette.mode, Mode::Search | Mode::Choose { .. } | Mode::Tick(_));
        let width = WIDTH.min(screen.width() - 16.0);
        let (left, top) = (screen.center().x - width * 0.5, screen.top() + (screen.height() * 0.14).max(48.0));
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("palette")));
        let (body, small) = (FontId::proportional(13.0), FontId::proportional(11.0));
        // Where the arguments' fields start, after the longest of their names.
        let field_x = match &palette.mode {
            Mode::Options { entry, .. } => {
                let named = entry.params.iter().map(|p| painter.layout_no_wrap(p.title(), body.clone(), t.dim).size().x);
                left + 14.0 + named.fold(76.0, f32::max) + 10.0
            }
            _ => left,
        };
        // What an argument is, laid out: right of its field when it fits beside what is
        // typed, else wrapped on lines of its own under the field, so a long one can be
        // read whole and covers nothing. A field with choices lists those it matches on a
        // line of their own, brighter.
        let abouts: Vec<(std::sync::Arc<egui::Galley>, bool)> = match &palette.mode {
            Mode::Options { entry, values, choices, .. } => (entry.params.iter().zip(values).zip(choices))
                .map(|((param, value), choices)| {
                    let about = about_of(param, value.text(), choices.as_deref());
                    let line = painter.layout_no_wrap(about.clone(), small.clone(), t.faint);
                    let room = left + width - 14.0 - field_x;
                    if choices.is_none() && line.size().x <= room - FIELD_W {
                        return (line, false);
                    }
                    let mut job = egui::text::LayoutJob::default();
                    let (doc, list) = about.split_once('\n').unwrap_or((&about, ""));
                    let format = |colour| egui::TextFormat::simple(small.clone(), colour);
                    job.append(doc, 0.0, format(t.faint));
                    if !list.is_empty() {
                        job.append(&format!("\n{list}"), 0.0, format(t.dim));
                    }
                    job.wrap.max_width = room;
                    (painter.layout_job(job), true)
                })
                .collect(),
            _ => Vec::new(),
        };
        let heights: Vec<f32> = (0..lines)
            .map(|n| match abouts.get(n) {
                Some((about, true)) => ROW_H + about.size().y + 6.0,
                _ => ROW_H,
            })
            .collect();
        // A scrolled list is as tall as the lines it shows whole, those at its edges cut.
        let list_h = match scrolled {
            true => ROW_H * count.min(ROWS) as f32,
            false => heights.iter().sum::<f32>(),
        };
        let frame = Rect::from_min_size(pos2(left, top), vec2(width, QUERY_H + list_h + HINT_H));
        let list = Rect::from_min_size(pos2(left, top + QUERY_H), vec2(width, list_h));
        let mut y = list.top() - if scrolled { cut } else { 0.0 };
        palette.rows = (heights.iter())
            .map(|h| {
                y += h;
                Rect::from_min_size(pos2(left, y - h), vec2(width, *h))
            })
            .filter(|row| row.intersects(list))
            .collect();
        palette.frame = frame;
        // The pointer moved onto a line wholly in sight: the highlight follows it, as the
        // arrows move it. Where it rests as the palette opens highlights nothing.
        let moved = palette.seen.is_some_and(|seen| seen != pointer.over);
        palette.seen = Some(pointer.over);
        if let Some(p) = pointer.over.filter(|_| moved && scrolled)
            && let Some(row) = palette.rows.iter().position(|r| list.contains_rect(*r) && r.contains(p))
        {
            palette.selected = (top_n + row).min(count.saturating_sub(1));
        }

        if let Some(p) = pointer.press() {
            if !frame.contains(p) {
                self.did(places::PALETTE_BESIDE, Gest::Click);
                return;
            }
            let row = palette.rows.iter().position(|row| row.intersect(list).contains(p));
            match (&mut palette.mode, row) {
                (Mode::Options { field, .. }, Some(row)) => {
                    self.did(places::PALETTE_ARGUMENT, Gest::Click);
                    *field = row;
                }
                (Mode::Search, Some(row)) => {
                    self.did(places::PALETTE_ACTION, Gest::Click);
                    palette.selected = top_n + row;
                    let entry = found[palette.selected];
                    if !self.choose(&mut palette, entry) {
                        return;
                    }
                }
                (Mode::Choose { entry, given, param, choices, .. }, Some(row)) => {
                    let mut args = given.clone();
                    args[*param] = json!(choices[chosen[top_n + row]].value);
                    let entry = *entry;
                    self.did(places::PALETTE_CHOICE, Gest::Click);
                    self.run_from_palette(entry, args);
                    return;
                }
                (Mode::Tick(ticks), Some(row)) => {
                    self.did(places::PALETTE_TICK, Gest::Click);
                    palette.selected = top_n + row;
                    if let Some(&n) = chosen.get(palette.selected) {
                        ticks.toggle(n);
                    }
                }
                _ => self.press_on(places::PALETTE_REST),
            }
        }

        painter.rect_filled(screen, 0.0, t.scrim);
        painter.rect_filled(frame, 8.0, t.panel);
        painter.rect_stroke(frame, 8.0, Stroke::new(1.0, t.line), egui::StrokeKind::Outside);
        let painter = painter.with_clip_rect(frame);
        // The lines of a scrolled list are cut by its edges.
        let rows = crate::scroll::view(&painter, list, crate::scroll::Axis::Down);
        let row_text =
            |at: egui::Pos2, align: Align2, text: &str, font: FontId, colour: Color32| rows.text(at, align, text, font, colour);
        let text = |at: egui::Pos2, align: Align2, text: &str, font: FontId, colour: Color32| {
            painter.text(at, align, text, font, colour)
        };
        // The caret stands at `x`, as tall as the line `shown`.
        let caret = |x: f32, shown: Rect| {
            painter.line_segment([pos2(x, shown.top()), pos2(x, shown.bottom())], Stroke::new(1.0, t.accent))
        };
        let head = pos2(left + 14.0, top + QUERY_H * 0.5);
        painter.line_segment([pos2(left, top + QUERY_H), pos2(left + width, top + QUERY_H)], Stroke::new(1.0, t.line));

        let hint = match &palette.mode {
            Mode::Search => {
                let font = FontId::proportional(15.0);
                if palette.query.is_empty() {
                    let placeholder = text(head, Align2::LEFT_CENTER, "Search actions", font, t.faint);
                    caret(placeholder.left() - 2.0, placeholder);
                } else {
                    let typed = text(head, Align2::LEFT_CENTER, palette.query.text(), font.clone(), t.text);
                    caret(typed.left() + palette.query.caret_offset(&painter, &font) + 1.0, typed);
                }
                for (row, entry) in palette.rows.iter().zip(&found[top_n..]) {
                    let (painter, text) = (&rows, &row_text);
                    if found.get(palette.selected).is_some_and(|selected| selected.id == entry.id) {
                        painter.rect_filled(row.shrink2(vec2(4.0, 1.0)), 4.0, t.line);
                    }
                    let colour = if entry.enabled { t.text } else { t.faint };
                    let title = text(pos2(left + 14.0, row.center().y), Align2::LEFT_CENTER, entry.title, body.clone(), colour);
                    // Found under another name: say which, so the match makes sense.
                    let after = match entry.via {
                        Some(via) => {
                            text(pos2(title.right() + 8.0, row.center().y), Align2::LEFT_CENTER, via, small.clone(), t.dim)
                        }
                        None => title,
                    };
                    text(
                        pos2(after.right() + 10.0, row.center().y + 1.0),
                        Align2::LEFT_CENTER,
                        entry.id,
                        FontId::monospace(10.0),
                        t.faint,
                    );
                    if let Some(key) = self.shown(entry.id) {
                        text(pos2(left + width - 14.0, row.center().y), Align2::RIGHT_CENTER, &key, small.clone(), t.dim);
                    }
                }
                let bind = if cfg!(target_os = "macos") { "⌘B" } else { "Ctrl+B" };
                match found.is_empty() {
                    true => "Nothing matches".to_string(),
                    false => format!("Enter runs · Tab asks for options · {bind} binds a key · Esc closes"),
                }
            }
            Mode::Options { entry, values, field, choices } => {
                text(head, Align2::LEFT_CENTER, entry.title, FontId::proportional(15.0), t.text);
                for (n, ((((row, param), value), (about, below)), choices)) in
                    palette.rows.iter().zip(entry.params).zip(values).zip(&abouts).zip(choices).enumerate()
                {
                    if n == *field {
                        painter.rect_filled(row.shrink2(vec2(4.0, 1.0)), 4.0, t.line);
                    }
                    let y = row.top() + ROW_H * 0.5;
                    text(pos2(left + 14.0, y), Align2::LEFT_CENTER, &param.title(), body.clone(), t.dim);
                    let at = pos2(field_x, y);
                    let shown = match below {
                        true => pos2(at.x, row.top() + ROW_H - 3.0),
                        false => pos2(left + width - 14.0 - about.size().x, y - about.size().y * 0.5),
                    };
                    painter.galley(shown, about.clone(), t.faint);
                    if let Some(r) = value.selection_rect(&painter, at, &body) {
                        painter.rect_filled(r.with_min_y(y - 9.0).with_max_y(y + 9.0), 2.0, t.selection());
                    }
                    let typed = text(at, Align2::LEFT_CENTER, value.text(), body.clone(), t.text);
                    if value.is_empty() {
                        // What an empty field stands for.
                        text(at, Align2::LEFT_CENTER, &default_of(param), body.clone(), t.faint);
                    } else if n == *field
                        && let Some(choice) = choices.as_deref().and_then(|c| completed(value.text(), c))
                        && !choice.title.eq_ignore_ascii_case(value.text().trim())
                    {
                        // What the field is completed to, as Tab or Enter takes it: the rest
                        // of the name when it begins with what is typed.
                        let rest = choice
                            .title
                            .get(value.text().len()..)
                            .filter(|_| choice.title.to_lowercase().starts_with(&value.text().to_lowercase()));
                        let ghost = rest.map_or_else(|| format!("  → {}", choice.title), str::to_string);
                        text(pos2(typed.right(), y), Align2::LEFT_CENTER, &ghost, body.clone(), t.faint);
                    }
                    if n == *field && !value.is_selected() {
                        let x = if value.is_empty() { at.x } else { at.x + value.caret_offset(&painter, &body) + 1.0 };
                        caret(x, Rect::from_min_max(pos2(x, typed.top().min(y - 8.0)), pos2(x, typed.bottom().max(y + 8.0))));
                    }
                }
                match choices[*field].is_some() && !values[*field].is_empty() {
                    true => "Enter runs · Tab takes the name and moves on · Esc goes back".to_string(),
                    false => "Enter runs · Tab moves on · Esc goes back".to_string(),
                }
            }
            Mode::Choose { entry, choices, query, scanning, .. } => {
                let font = FontId::proportional(15.0);
                let title = text(head, Align2::LEFT_CENTER, entry.title, font.clone(), t.dim);
                let at = pos2(title.right() + 12.0, head.y);
                if query.is_empty() {
                    let placeholder = text(at, Align2::LEFT_CENTER, "type to narrow", font, t.faint);
                    caret(placeholder.left() - 2.0, placeholder);
                } else {
                    let typed = text(at, Align2::LEFT_CENTER, query.text(), font.clone(), t.text);
                    caret(typed.left() + query.caret_offset(&painter, &font) + 1.0, typed);
                }
                for (n, (row, choice)) in palette.rows.iter().zip(&chosen[top_n..]).enumerate() {
                    let (painter, text) = (&rows, &row_text);
                    if top_n + n == palette.selected {
                        painter.rect_filled(row.shrink2(vec2(4.0, 1.0)), 4.0, t.line);
                    }
                    let choice = &choices[*choice];
                    let y = row.center().y;
                    let title = text(pos2(left + 14.0, y), Align2::LEFT_CENTER, &choice.title, body.clone(), t.text);
                    if !choice.note.is_empty() {
                        // A note longer than the row ends in "…" instead of at the palette's edge.
                        let room = left + width - 14.0 - (title.right() + 8.0);
                        let fits = |s: &str| painter.layout_no_wrap(s.to_string(), small.clone(), t.faint).size().x <= room;
                        let mut note = choice.note.clone();
                        while !fits(&note) && note.chars().count() > 1 {
                            let kept = note.chars().count() - 2;
                            note = note.chars().take(kept).collect::<String>().trim_end().to_string() + "…";
                        }
                        text(pos2(title.right() + 8.0, y), Align2::LEFT_CENTER, &note, small.clone(), t.faint);
                    }
                }
                // How far down a list longer than the palette is.
                if chosen.len() > ROWS {
                    let track = Rect::from_min_max(
                        pos2(left + width - 5.0, list.top() + 2.0),
                        pos2(left + width - 3.0, list.bottom() - 2.0),
                    );
                    let total = ROW_H * chosen.len() as f32;
                    let (part, from) = (list_h / total, palette.scroll / total);
                    let thumb = Rect::from_min_max(
                        pos2(track.left(), track.top() + track.height() * from),
                        pos2(track.right(), track.top() + track.height() * (from + part)),
                    );
                    painter.rect_filled(thumb, 1.0, t.faint);
                }
                let mut foot = match chosen.is_empty() {
                    true => "Nothing to choose".to_string(),
                    false if chosen.len() > ROWS => format!("{} to choose from · Enter chooses · Esc closes", chosen.len()),
                    false => "Enter chooses · Esc closes".to_string(),
                };
                if entry.params.len() > 1 && !chosen.is_empty() {
                    foot = foot.replace("Enter chooses", "Enter chooses · Tab sets the other options");
                }
                if *scanning {
                    foot = format!("Plug-ins are still being scanned · {foot}");
                }
                foot
            }
            Mode::Tick(ticks) => {
                let font = FontId::proportional(15.0);
                let title = text(head, Align2::LEFT_CENTER, &ticks.head(), FontId::proportional(13.0), t.text);
                let at = pos2(title.right() + 12.0, head.y);
                if ticks.query.is_empty() {
                    let placeholder = text(at, Align2::LEFT_CENTER, "type to narrow", font, t.faint);
                    caret(placeholder.left() - 2.0, placeholder);
                } else {
                    let typed = text(at, Align2::LEFT_CENTER, ticks.query.text(), font.clone(), t.text);
                    caret(typed.left() + ticks.query.caret_offset(&painter, &font) + 1.0, typed);
                }
                for (n, (row, &at)) in palette.rows.iter().zip(&chosen[top_n..]).enumerate() {
                    let (painter, text) = (&rows, &row_text);
                    if top_n + n == palette.selected {
                        painter.rect_filled(row.shrink2(vec2(4.0, 1.0)), 4.0, t.line);
                    }
                    let tick = &ticks.rows[at];
                    let y = row.center().y;
                    if tick.apart && top_n + n > 0 {
                        painter.line_segment([pos2(left, row.top()), pos2(left + width, row.top())], Stroke::new(1.0, t.line));
                    }
                    // The box: filled in the accent when ticked, a dash when some inside are.
                    let side = 14.0;
                    let boxed = Rect::from_center_size(pos2(left + 14.0 + side * 0.5, y), vec2(side, side));
                    let some = ticks.some(at);
                    let fill = if tick.fixed { t.accent.gamma_multiply(0.45) } else { t.accent };
                    if tick.on || some {
                        painter.rect_filled(boxed, 3.0, fill);
                        let mark = if tick.on { "✓" } else { "–" };
                        text(boxed.center(), Align2::CENTER_CENTER, mark, FontId::proportional(10.0), t.panel);
                    } else {
                        painter.rect_stroke(boxed, 3.0, Stroke::new(1.0, t.faint), egui::StrokeKind::Inside);
                    }
                    let mut x = boxed.right() + 10.0 + tick.depth as f32 * 16.0;
                    if let Some(colour) = tick.colour {
                        painter.circle_filled(pos2(x + 3.0, y), 3.0, colour);
                        x += 12.0;
                    }
                    let colour = if ticks.holds(at) || tick.arg.is_some() { t.text } else { t.dim };
                    let title = text(pos2(x, y), Align2::LEFT_CENTER, &tick.title, body.clone(), colour);
                    if !tick.note.is_empty() {
                        text(pos2(title.right() + 8.0, y), Align2::LEFT_CENTER, &tick.note, small.clone(), t.faint);
                    }
                }
                match chosen.is_empty() {
                    true => "Nothing matches".to_string(),
                    false if ticks.counted.is_empty() => "Space ticks · Enter goes on · Esc goes back".to_string(),
                    false => "Space ticks · ⌘A all or none · type to narrow · Enter goes on · Esc goes back".to_string(),
                }
            }
            Mode::Bind { entry, taken } => {
                let ask = format!("Press the key for {}", entry.title);
                text(head, Align2::LEFT_CENTER, &ask, FontId::proportional(15.0), t.text);
                match taken {
                    Some((chord, title)) => {
                        format!("{chord} is {title}. Press it again to move it here, or another key · Esc goes back")
                    }
                    None => "Esc goes back".to_string(),
                }
            }
        };
        let problems = self.config_problems();
        let (hint, colour) = match (palette.note.is_empty(), problems.first()) {
            (false, _) => (palette.note.clone(), t.text),
            (true, Some(first)) if matches!(palette.mode, Mode::Search) && palette.query.is_empty() => (first.clone(), t.muted),
            _ => (hint, t.faint),
        };
        text(pos2(left + 14.0, frame.bottom() - HINT_H * 0.5), Align2::LEFT_CENTER, &hint, small, colour);
        self.palette = Some(palette);
    }

    /// The ids of what the open palette lists, best first.
    pub fn palette(&self) -> Option<Vec<&'static str>> {
        let palette = self.palette.as_ref()?;
        Some(self.matches(palette.query.text()).iter().map(|entry| entry.id).collect())
    }

    /// Where the lines of the open palette were drawn: the matches, or the fields of the
    /// action being given its arguments.
    pub fn palette_rows(&self) -> Vec<Rect> {
        self.palette.as_ref().map(|palette| palette.rows.clone()).unwrap_or_default()
    }

    /// The highlighted line of the open palette's list, counted from the first match.
    pub fn palette_selected(&self) -> Option<usize> {
        self.palette.as_ref().map(|palette| palette.selected)
    }

    /// Where the open palette was drawn.
    pub fn palette_rect(&self) -> Option<Rect> {
        self.palette.as_ref().map(|palette| palette.frame)
    }

    /// What is typed in the open palette's search, or in the argument field being filled
    /// in, with the caret as a byte offset into it.
    pub fn palette_field(&self) -> Option<(&str, usize)> {
        let palette = self.palette.as_ref()?;
        let field = match &palette.mode {
            Mode::Options { values, field, .. } => &values[*field],
            Mode::Choose { query, .. } => query,
            Mode::Tick(ticks) => &ticks.query,
            _ => &palette.query,
        };
        Some((field.text(), field.caret()))
    }

    /// What the open palette offers to choose from, as shown, when it asks for a choice.
    pub fn palette_choices(&self) -> Option<Vec<String>> {
        let Mode::Choose { choices, query, .. } = &self.palette.as_ref()?.mode else { return None };
        Some(Self::chosen(query.text(), choices).into_iter().map(|n| choices[n].title.clone()).collect())
    }

    /// The dimmed notes beside the choices of the open palette, as shown: an effect's vendor.
    pub fn palette_notes(&self) -> Option<Vec<String>> {
        let Mode::Choose { choices, query, .. } = &self.palette.as_ref()?.mode else { return None };
        Some(Self::chosen(query.text(), choices).into_iter().map(|n| choices[n].note.clone()).collect())
    }

    /// The first match the open palette shows, counted from the top of its list: the one
    /// the top edge cuts, when it cuts one.
    pub fn palette_top(&self) -> Option<usize> {
        self.palette.as_ref().map(|palette| (palette.scroll / ROW_H).floor() as usize)
    }

    /// The rows of the open palette's list to tick, as shown: each title with whether it
    /// is ticked, and its first line.
    pub fn palette_ticks(&self) -> Option<(String, Vec<(String, bool)>)> {
        let Mode::Tick(ticks) = &self.palette.as_ref()?.mode else { return None };
        let rows = ticks.shown().into_iter().map(|n| (ticks.rows[n].title.clone(), ticks.rows[n].on)).collect();
        Some((ticks.head(), rows))
    }

    /// What the open palette last had to say.
    pub fn palette_note(&self) -> &str {
        self.palette.as_ref().map_or("", |palette| &palette.note)
    }
}
