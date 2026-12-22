//! The mixer (X-1, DESIGN §11), in the lower zone under the timeline: a strip for every
//! track in the order of the track tree, children beside their folder inside a tinted
//! group, and the master pinned at the right edge. Every control runs an action, so undo,
//! the palette and the context menus stay true; a drag is a preview, one undo step when
//! it is let go.

use crate::app::App;
use crate::context::Target;
use crate::field::{TextField, Typed};
use crate::fxview;
use crate::kit::State;
use crate::palette::Choice;
pub(crate) use crate::panel::LOWER_H;
use crate::panel::{DoubleClick, GRIP_H, Lower};
use crate::pointer::{Part, Pointer};
use crate::theme::tint;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use moody_dsp::fx::{ParamDesc, Unit, analyser, builtin, eq, multi_tap};
use moody_dsp::spectrum::Spectrum;
use moody_model::{AutoOwner, AutoTarget, ChannelFormat, FxId, FxKind, FxSlot, Project, SendId, Track, TrackId};
use moody_plugins::ParamInfo;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

pub(crate) mod board;
mod detail;
mod draw;
mod layout;
mod press;
mod ties;
mod window;
pub use board::{BoardLayout, BoardView, NodeBox};
pub(crate) use draw::draw_name_ground;
pub(crate) use ties::LEARN;
pub use window::FxWindowLayout;
pub(crate) use window::{OPEN_WINDOW, TOGGLE_WINDOWS};

/// The least the lower zone can be: what the shortest strip needs (`SHORTEST`) with the
/// zone's margins, so that no fader is shorter than `MIN_FADER` and nothing of a strip is cut.
pub(crate) const MIN_LOWER_H: f32 = ABOVE + SHORTEST + BELOW;

pub(crate) const STRIP_W: f32 = 88.0;
const GAP: f32 = 4.0;
/// How far a folder's group reaches out around its strips, per level of nesting.
const PAD: f32 = 4.0;
const ROW_H: f32 = 18.0;
/// The pan's knob, centred on the strip.
const PAN_H: f32 = crate::kit::knob::Knob::Strip.height();
const PAN_W: f32 = crate::kit::knob::Knob::Strip.width();
/// The channel format at the right of the output row: room for its sign.
const FORMAT_W: f32 = 16.0;
const BUTTON_H: f32 = 16.0;
const LEVEL_H: f32 = 16.0;
const NAME_H: f32 = 22.0;
pub(crate) const MIN_FADER: f32 = 70.0;
const CAP_H: f32 = 12.0;
/// The strip's scale, and the gap between it and the column of the fader and the meter.
const SCALE_W: f32 = 14.0;
const SCALE_GAP: f32 = 4.0;
/// What a strip keeps however short the zone is, its fader at `MIN_FADER`: the margins,
/// output, pan, buttons, level and name; not its EQ thumbnail and lists.
const KEEP: f32 = 6.0 + 4.0 + 6.0 + ROW_H + 4.0 + PAN_H + 4.0 + BUTTON_H + 6.0 + MIN_FADER + 6.0 + LEVEL_H + 2.0 + NAME_H;
/// The shortest a strip is: what it keeps, two rows of fx and one of sends.
const SHORTEST: f32 = KEEP + 3.0 * ROW_H;
/// The zone above the strips (its top edge) and below them (the bar of their scroll).
const ABOVE: f32 = GRIP_H + crate::panel::PAD - 2.0 + crate::panel::LINE_H + 6.0;
const BELOW: f32 = 10.0;
/// The detail column, right of the strips: as wide as a parameter list, wider for a
/// built-in whose picture wants the room (`fxview::panel_width`).
const PARAMS_W: f32 = 196.0;
const PARAMS_HEAD: f32 = 26.0;
const PARAM_H: f32 = crate::kit::param::HEIGHT;
/// A plug-in's panel: the row of its tools under the head, a parameter's row, and the
/// heading of a module of parameters.
const TOOLS_H: f32 = 26.0;
/// A line of small type under the tools.
const HINT_H: f32 = 14.0;
const PLUGIN_ROW_H: f32 = crate::kit::param::HEIGHT;
const HEADING_H: f32 = 20.0;
/// The dot that heads an EQ band's rows, its radius, and how strong the band's colour is in
/// its rule.
const BAND_DOT: f32 = 6.0;
const BAND_RULE: f32 = 0.6;
/// How long the wheel rests before a Q it set is one step.
const WHEEL_REST: f64 = 0.4;

/// The level a fader at its foot sets: silence, shown as −∞ (the law is the document's, so
/// that automation moves along it too).
pub(crate) const FLOOR_DB: f64 = moody_model::FADER_FLOOR_DB;
pub(crate) const TOP_DB: f64 = moody_model::FADER_TOP_DB;
pub use moody_model::{fader_db, fader_pos};

/// The actions the mixer runs from a gesture rather than from a menu line: with
/// `menu::IN_PLACE`, how it is known that nothing is out of reach.
#[cfg(test)]
pub(crate) const GESTURES: &[&str] = &[
    // Sound files dropped on a Drum machine's pad.
    "drums.fill_pads",
    "fx.move",
    "fx.copy",
    "fx.set_param",
    "fx.set_params",
    "fx.set_file",
    "send.set_level",
    "board.add_node",
    "board.remove_node",
    "board.move_node",
    "board.connect",
    "board.disconnect",
    "board.wire",
    "board.unwire",
    "board.connect_midi",
    "board.disconnect_midi",
    "board.toggle_node",
    // A learn ties it, on a value's menu (`ties.rs`).
    "board.tie_midi",
];

/// A level as the strips show it.
pub(crate) fn db_text(db: f64) -> String {
    if db <= FLOOR_DB + 1e-6 {
        "−∞".into()
    } else if db.abs() < 0.05 {
        "0.0".into()
    } else {
        format!("{db:+.1}").replace('-', "−")
    }
}

/// A level as typed: a number of dB ("-3", "−3,5 dB"), or "-inf" / "−∞" for silence.
pub(crate) fn parse_level(text: &str) -> Option<f64> {
    let text = text.trim().trim_end_matches("dB").trim_end_matches("db").trim().replace('−', "-").replace(',', ".");
    if text == "-∞" || text.eq_ignore_ascii_case("-inf") {
        return Some(FLOOR_DB);
    }
    let db: f64 = text.parse().ok()?;
    db.is_finite().then(|| db.clamp(FLOOR_DB, 24.0))
}

pub(crate) fn pan_text(pan: f64) -> String {
    match (pan * 100.0).round() as i64 {
        0 => "C".into(),
        n if n < 0 => format!("L{}", -n),
        n => format!("R{n}"),
    }
}

/// What a slot is called on its strip. The one place that looks at what kind of fx it is,
/// with `slot_params`, so that another kind is added here.
pub(crate) fn slot_title(slot: &FxSlot) -> String {
    match &slot.kind {
        FxKind::Builtin { name, .. } => builtin(name).map_or_else(|| name.clone(), |b| b.title.to_string()),
        FxKind::Plugin { name, .. } => name.clone(),
    }
}

/// The title of the fx of that id, wherever it is in the project.
pub(crate) fn fx_title(app: &App, fx: FxId) -> Option<String> {
    app.find_fx(fx).map(|(_, slot)| slot_title(&slot))
}

pub(crate) fn is_plugin(slot: &FxSlot) -> bool {
    matches!(slot.kind, FxKind::Plugin { .. })
}

/// Whether every word of `filter` begins a word of the parameter's module or name, as a
/// setting is found by its explanation: "band 12 q" is the Q of band 12 and not its
/// frequency.
fn param_matches(param: &ParamInfo, filter: &str) -> bool {
    crate::commands::words(&filter.to_lowercase(), &format!("{} {}", param.module, param.name)).is_some()
}

/// A line of a plug-in's panel: the heading of a module, or a parameter.
enum PanelLine<'a> {
    Heading(&'a str),
    Param(&'a ParamInfo),
}

impl PanelLine<'_> {
    fn height(&self) -> f32 {
        match self {
            PanelLine::Heading(_) => HEADING_H,
            PanelLine::Param(_) => PLUGIN_ROW_H,
        }
    }
}

/// The parameters in the plug-in's own order, with a heading wherever the module changes:
/// a plug-in orders them as its own panel does, so they are not sorted.
fn panel_lines<'a>(params: impl Iterator<Item = &'a ParamInfo>) -> Vec<PanelLine<'a>> {
    let mut lines = Vec::new();
    let mut module: Option<&str> = None;
    for param in params {
        if module != Some(param.module.as_str()) && (module.is_some() || !param.module.is_empty()) {
            lines.push(PanelLine::Heading(&param.module));
        }
        module = Some(&param.module);
        lines.push(PanelLine::Param(param));
    }
    lines
}

/// The parameters a slot has, with the values it stores: those of a built-in Moody knows.
fn slot_params(slot: &FxSlot) -> Option<(&'static [ParamDesc], &BTreeMap<String, f64>)> {
    match &slot.kind {
        FxKind::Builtin { name, params } => builtin(name).map(|b| (b.params, params)),
        FxKind::Plugin { .. } => None,
    }
}

/// What a right click on an fx opens: a plug-in's menu, a pedal board's, or an fx's.
pub(crate) fn fx_target(app: &App, fx: FxId) -> Target {
    match app.find_fx(fx) {
        Some((_, slot)) if is_plugin(&slot) => Target::Plugin(fx),
        Some((_, slot)) if moody_core::board::is_board(&slot) => Target::Board(fx),
        _ => Target::Fx(fx),
    }
}

/// A built-in's name, when the slot holds one Moody knows.
fn builtin_name(slot: &FxSlot) -> Option<&'static str> {
    match &slot.kind {
        FxKind::Builtin { name, .. } => builtin(name).map(|b| b.name),
        FxKind::Plugin { .. } => None,
    }
}

/// The value of each parameter of a built-in by its id, as the slot stores it or its default.
fn value_of<'a>(descs: &'a [ParamDesc], values: &'a BTreeMap<String, f64>) -> impl Fn(u32) -> f64 + 'a {
    move |id| descs.iter().find(|d| d.id == id).map_or(0.0, |d| values.get(d.name).copied().unwrap_or(d.default))
}

/// The bands of the EQ in `slot`, as it is set.
fn eq_bands(slot: &FxSlot) -> Option<[eq::BandSettings; eq::BANDS]> {
    match builtin_name(slot) {
        Some("eq") => slot_params(slot).map(|(descs, values)| eq::settings(value_of(descs, values))),
        _ => None,
    }
}

/// A strip: a track's, or the master's (`track` is None).
#[derive(Clone, Debug)]
pub struct StripLayout {
    pub track: Option<TrackId>,
    pub rect: Rect,
    /// The thumbnail of its first EQ, at the top: a click opens it, or adds one. Nothing
    /// (`Rect::NOTHING`) when the zone is too short for it.
    pub eq: Rect,
    /// The rows of the fx list, a row per slot shown, the "+" row after them, and where
    /// they all are (an fx is dropped there).
    pub fx: Vec<(FxId, Rect)>,
    pub fx_add: Rect,
    pub fx_area: Rect,
    /// Where the list is scrolled to when the chain has more slots than fit: the place in
    /// the chain of the first slot shown, and how many are not shown.
    pub fx_first: usize,
    pub fx_hidden: usize,
    /// The rows of the sends and their "+" row; the master has none. When the zone is too
    /// short for them all, one line says how many there are (`sends_summary`) with the "+"
    /// at its end, and `sends` is empty.
    pub sends: Vec<(SendId, Rect)>,
    pub send_add: Option<Rect>,
    pub sends_summary: Option<Rect>,
    /// Where it goes: the master, its folder, or device outputs (T-5); a click on it
    /// chooses outputs.
    pub output: Rect,
    /// A track's channel format, at the right of the output's row (E-8); a click switches it.
    pub format: Option<Rect>,
    pub pan: Option<Rect>,
    /// ø, M, S and R.
    pub buttons: Option<[Rect; 4]>,
    /// Where the fader is dragged: its scale and the column.
    pub fader: Rect,
    /// The column of the fader and the meter: the level fills the travel, the handle a
    /// line across it.
    pub meter: Rect,
    pub level: Rect,
    pub name: Rect,
    /// In Path, why a strip that is not of a selected track is there: "folder" or "send".
    pub why: Option<&'static str>,
    /// Whether any of it is in sight: a track's strip scrolled out of the area is neither
    /// drawn nor pressed, and one at the area's edge is cut by it.
    pub shown: bool,
}

impl StripLayout {
    /// The fader's travel: the height of the cap's centre at the foot and at the top.
    pub fn travel(&self) -> (f32, f32) {
        (self.fader.bottom() - CAP_H * 0.5 - 2.0, self.fader.top() + CAP_H * 0.5 + 2.0)
    }

    /// The x of the middle of the fader's column.
    pub fn groove_x(&self) -> f32 {
        self.meter.center().x
    }
}

/// Where a row's value is written: a click there lets it be typed.
pub fn value_rect(row: Rect) -> Rect {
    crate::kit::param::value_rect(row)
}

/// The switch at the left of an fx row, which bypasses it.
pub fn bypass_switch(row: Rect) -> Rect {
    Rect::from_min_size(row.min, vec2(14.0, row.height()))
}

/// The inline parameters of the fx being worked on.
#[derive(Clone, Debug)]
pub struct ParamsLayout {
    pub fx: FxId,
    pub rect: Rect,
    /// A built-in's picture of itself, above its rows.
    pub view: Option<Rect>,
    /// A built-in's: a row per parameter in sight, by the name it is stored under, within
    /// `list`, with the headings of its groups.
    pub rows: Vec<(&'static str, Rect)>,
    /// A running plug-in's: a row per parameter in sight (by its id) and the headings of
    /// its modules, both within `list`, where they scroll; `list_h` is how tall they are
    /// all together. Above them its tools: the button that opens its editor, and the
    /// filter when there are more parameters than fit.
    pub plugin_rows: Vec<(u32, Rect)>,
    pub headings: Vec<(String, Rect)>,
    pub list: Rect,
    pub list_h: f32,
    pub editor: Option<Rect>,
    pub filter: Option<Rect>,
    /// The detail column's: at the end of its head, into a window and close, as a panel's.
    pub to_window: Option<Rect>,
    pub close: Option<Rect>,
    /// A pedal board's window: its graph and buttons, and the node whose rows are shown.
    pub board: Option<board::BoardLayout>,
    /// A pedal board in the detail column: the button that opens its window. Its rows are
    /// the values shown on its face, or In's and Out's while it shows none.
    pub open_board: Option<Rect>,
    pub node: u32,
    /// A Drum machine's: the buttons of its selected pad, over its rows.
    pub pad_tools: Vec<(PadTool, Rect)>,
    /// The selected pad's picture of its sound, under its buttons.
    pub pad_picture: Option<Rect>,
    /// A Piano's: its pedals by their controller, and its presets' buttons (`view` is its keys).
    pub pedals: Vec<(u8, Rect)>,
    pub presets: Vec<(usize, Rect)>,
}

/// The buttons of a Drum machine's selected pad: what it plays and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadTool {
    /// A sound one of Moody's kits makes, chosen in the palette.
    Kit,
    /// A sound file, chosen in the system's chooser.
    Sample,
    /// What comes in at the device's first inputs, until clicked again.
    Record,
    /// On a track of its own, or back in the kit.
    Out,
}

impl PadTool {
    pub const ALL: [PadTool; 4] = [PadTool::Kit, PadTool::Sample, PadTool::Record, PadTool::Out];
}

/// A pad's picture, and what it was made from (its sound and values).
pub(crate) type PadOutline = (String, std::rc::Rc<moody_dsp::fx::drums::Outline>);

/// How tall the selected pad's picture is.
pub(crate) const PAD_PICTURE_H: f32 = 52.0;

/// How wide a Drum machine's window is: its pads beside the selected pad's values.
pub(crate) const DRUMS_WINDOW_W: f32 = 620.0;
/// A Piano's window: its 52 white keys a finger wide, and its rows in three columns under them.
pub(crate) const PIANO_WINDOW_W: f32 = 680.0;

/// Where everything in the mixer is.
#[derive(Clone, Debug)]
pub struct MixerLayout {
    pub zone: Rect,
    /// The line above the strips: the buttons of what the mixer shows, and the cross.
    /// The top edge that resizes the zone: nothing in a window of its own.
    pub(crate) grip: Rect,
    pub line: Rect,
    /// The buttons Shown and Path.
    pub shows: [Rect; 2],
    /// The button before the cross: into a window of its own, or back.
    pub window: Rect,
    pub close: Rect,
    /// Where the strips of the tracks scroll; the master is right of it.
    pub area: Rect,
    /// The tracks' strips in track order, then the master's.
    pub strips: Vec<StripLayout>,
    /// The tinted groups of the folders: the folder, and the rect around it and its tracks.
    pub groups: Vec<(TrackId, Rect)>,
    /// The detail column, between the strips and the master, while an fx is open in it.
    pub params: Option<ParamsLayout>,
    /// The monitor section, right of the master (X-8).
    pub monitor: crate::audio::MonitorLayout,
    /// How wide all the tracks' strips are together, and how far they are scrolled (as
    /// asked; they are drawn from the start of the strip nearest).
    pub content_w: f32,
    pub scroll_x: f32,
    /// Where each track's strip starts and ends along what scrolls, for `scroll::Spans`.
    pub(crate) spans: Vec<(f32, f32)>,
}

impl MixerLayout {
    pub fn strip(&self, track: Option<TrackId>) -> Option<&StripLayout> {
        self.strips.iter().find(|s| s.track == track)
    }

    /// The strip under `p`: the master's, or the part of a track's that is in sight.
    fn strip_at(&self, p: Pos2) -> Option<&StripLayout> {
        self.strips.iter().find(|s| s.rect.contains(p) && s.shown && (s.track.is_none() || self.area.contains(p)))
    }

    /// The top edge of the zone, which is dragged to resize it.
    pub fn grip(&self) -> Rect {
        self.grip
    }
}

/// A control clicked, to tell a second click soon after: a double click resets it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Clicked {
    Fader(Option<TrackId>),
    Pan(TrackId),
    Send(SendId),
    Param(FxId, &'static str),
    PluginParam(FxId, u32),
    EqBand(FxId, usize),
    Fx(FxId),
    Thumbnail(Option<TrackId>),
    Name(TrackId),
    BoardNode(FxId, u32),
    BoardGround(FxId),
    BoardCable(FxId),
    Monitor,
}

/// A press in the mixer, followed until it is let go.
pub(crate) enum MixPress {
    None,
    /// The second press of a double click on a strip's name: let go, it edits the name.
    Rename(TrackId),
    /// M, S or R of a strip (`n` among its buttons), swiped over others of its kind.
    Switch {
        n: usize,
        swipe: crate::timeline::header::Swipe,
    },
    Fader {
        track: Option<TrackId>,
        at: f32,
        orig: f64,
        span: f32,
    },
    /// The monitor level: this machine's, not the document's, so no undo step.
    Monitor {
        at: f32,
        orig: f64,
        span: f32,
    },
    Pan {
        track: TrackId,
        at: Pos2,
        orig: f64,
    },
    Send {
        send: SendId,
        at: f32,
        orig: f64,
        span: f32,
    },
    /// A built-in's parameter, dragged on its unit's law; `on_value` when pressed on
    /// its value, which a click then lets be typed.
    Param {
        fx: FxId,
        desc: ParamDesc,
        at: f32,
        orig: f64,
        span: f32,
        on_value: bool,
    },
    /// An EQ band's handle: dragged it sets frequency and gain, or with ⌥ its Q up and
    /// down, as one step. `orig` is its frequency, gain and Q when pressed.
    EqBand {
        fx: FxId,
        band: usize,
        at: Pos2,
        orig: (f64, f64, f64),
        plot: fxview::Plot,
    },
    /// A key of a Piano's face, held down until let go; a drag plays the keys it passes.
    PianoKey {
        fx: FxId,
        key: u8,
        view: Rect,
    },
    /// A Piano's pedal, held down until let go.
    PianoPedal {
        fx: FxId,
        cc: u8,
        /// When it was pressed: let go sooner than `PEDAL_LATCH_SECS`, it stays down.
        since: f64,
    },
    /// A multi-tap's tap, dragged up or down for its level as one step. `n` is its step
    /// from 0; `orig` its level when pressed, percent; `down` whether a drag down is louder
    /// (a tap to the right hangs down); `reach` how far a full level reaches, points.
    Tap {
        fx: FxId,
        n: usize,
        at: Pos2,
        orig: f64,
        down: bool,
        reach: f32,
    },
    /// A plug-in's parameter, set on the plug-in as it is dragged: no undo step, as a
    /// plug-in's own panel is not one either. `value` is what it was last set to.
    PluginParam {
        fx: FxId,
        id: u32,
        at: f32,
        orig: f64,
        value: f64,
        range: (f64, f64),
        stepped: bool,
        span: f32,
    },
    /// A "+" row, which runs `action` with `given` when it is let go over it: the palette
    /// it opens to choose from must not take this press as one outside it.
    Plus {
        action: &'static str,
        given: Value,
        rect: Rect,
    },
    /// An fx row: let go where it was it opens the parameters; dragged it goes to `drop`,
    /// or with ⌥ held a copy of it does. `now` is where the pointer is; `refused` is set
    /// over a place that takes no fx this way (the monitor).
    Fx {
        fx: FxId,
        at: Pos2,
        now: Pos2,
        moved: bool,
        copy: bool,
        drop: Option<FxDrop>,
        refused: bool,
    },
    /// A node of a pedal board's window: let go where it was it is selected, dragged it
    /// moves on the grid. `grab` is where in its box it was pressed, `to` where its box is.
    BoardNode {
        fx: FxId,
        node: u32,
        grab: egui::Vec2,
        at: Pos2,
        to: Pos2,
        moved: bool,
        movable: bool,
    },
    /// The ground of a pedal board's graph: dragged, it moves the view from `from`.
    BoardPan {
        fx: FxId,
        at: Pos2,
        from: egui::Vec2,
        moved: bool,
    },
    /// A cable being drawn from an output (`from`, node and port) to where the pointer is
    /// (`now`); `unplug` the cable it was pulled off an input as, when it was.
    BoardWire {
        fx: FxId,
        from: (u32, u8),
        unplug: Option<moody_model::board::Cable>,
        now: Pos2,
    },
    /// A control cable (from a node's control out) or a MIDI cable (from its MIDI out) being
    /// drawn; `unplug` the one it was pulled off as, when it was.
    BoardLead {
        fx: FxId,
        from: (u32, u8),
        midi: bool,
        unplug: Option<board::Lead>,
        now: Pos2,
    },
    /// A control cable pressed: dragged up or down, its amount goes from `from` to `to`.
    BoardAmount {
        fx: FxId,
        place: usize,
        at: Pos2,
        from: f64,
        to: f64,
        moved: bool,
    },
}

/// Where a dragged fx would go: the chain (a track's, or the master's) and the place in it
/// as it is now, from 0 to its length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FxDrop {
    chain: Option<TrackId>,
    place: usize,
}

/// A level being typed in place, under a fader.
pub(crate) struct LevelEdit {
    pub track: Option<TrackId>,
    pub text: TextField,
    /// When it is a built-in's parameter being typed in its row, not a level.
    pub param: Option<(FxId, ParamDesc)>,
}

/// The mixer's own state: view state, not the document.
pub(crate) struct Mixer {
    /// Which strips there are, and in Path whose path: the tracks selected when the
    /// selection last changed outside the mixer. `own` is the selection as the mixer
    /// itself left it, which the path does not follow: the strips stay under the pointer.
    pub shows: Shows,
    pub path: BTreeSet<TrackId>,
    own: Option<BTreeSet<TrackId>>,
    pub scroll_x: f32,
    /// The built-ins' windows (`window.rs`).
    pub(crate) windows: window::FxWindows,
    /// What the detail column showed before the last click on an fx or a thumbnail: a
    /// double click puts it back.
    was_open: Option<FxId>,
    pub press: MixPress,
    /// Where the pointer is over the mixer and whether its button is down, for the
    /// buttons it lifts.
    pub pointed: Option<(Pos2, bool)>,
    /// The mixer's pointer this frame, for the tooltips.
    pub seen: Option<crate::pointer::Pointer>,
    /// The fx whose parameters are open beside its strip.
    pub open_fx: Option<FxId>,
    pub edit: Option<LevelEdit>,
    clicked: DoubleClick<Clicked>,
    /// How far the fx list of a strip is scrolled, in points, where it has more than fit.
    fx_scroll: HashMap<Option<TrackId>, f32>,
    /// The parameters of the open fx when it is a running plug-in, as it described them
    /// this frame; how far they are scrolled; what they are filtered by, and whether
    /// typing goes to that filter.
    plugin_params: Vec<ParamInfo>,
    param_scroll: f32,
    pub filter: TextField,
    pub filtering: bool,
    /// The spectra of the open built-ins that show one, kept for their averages and peaks.
    spectra: HashMap<FxId, Spectrum>,
    /// What the open tuners and gates last showed, to hold a note and to know when to draw.
    watched: HashMap<FxId, detail::Watch>,
    /// A Q being set by the wheel over an EQ's handle: the band, its Q before, and when
    /// the wheel last moved; it is one step once the wheel rests.
    wheel_q: Option<(FxId, usize, f64, f64)>,
    /// What `⇧` has made of the drag of a value since its press.
    pub(super) finer: crate::finer::Finer,
    /// An fx just opened in the detail column: its strip is scrolled into sight, as the
    /// column takes width from the strips.
    reveal: bool,
    /// How far the monitor's fx list is scrolled, in points.
    monitor_scroll: f32,
    /// The node each pedal board's window shows the rows of.
    pub(crate) board_sel: HashMap<FxId, u32>,
    /// The pad each Drum machine shows the values of, from 0.
    pub(crate) pad_sel: HashMap<FxId, usize>,
    /// The keys of the pads clicked, last 32, as the Editor keeps the notes it sounded.
    pub(crate) played: Vec<u8>,
    /// The Piano whose face was played last and its track, which hears Moody's own port
    /// while the face is open; the track the engine was last told hears it (the trackpad's
    /// first); the preset each Piano was last given.
    pub(crate) piano_face: Option<(FxId, TrackId)>,
    pub(crate) pad_routed: Option<TrackId>,
    pub(crate) piano_preset: HashMap<FxId, usize>,
    /// Piano pedals left down by a click, until the next press on them.
    pub(crate) piano_latched: std::collections::HashSet<(FxId, u8)>,
    /// The pad recording what comes in, and the file it is written to.
    pub(crate) pad_recording: Option<(FxId, usize, std::path::PathBuf)>,
    /// The pad the system's chooser is choosing a sound file for.
    choosing_pad: Option<(FxId, usize)>,
    /// Each pad's picture, with what it was made from (its sound and values), and the
    /// sound files read for them, by the pad's sound.
    pub(crate) pad_outlines: std::cell::RefCell<HashMap<(FxId, usize), PadOutline>>,
    pub(crate) pad_sounds: std::cell::RefCell<HashMap<String, moody_dsp::fx::drums::Sound>>,
    /// How each board's graph is seen in its window: moved and zoomed.
    pub(crate) board_view: HashMap<FxId, board::BoardView>,
    /// A board's value waiting for the controller or note to tie it to (`ties.rs`); whether
    /// the engine keeps what comes in; what MIDI moved in the preview, and when last.
    learning: Option<(FxId, String)>,
    listening: bool,
    midi_moved: Option<(FxId, BTreeMap<String, f64>, f64)>,
    /// The fx (and node of a board, or 0) the system's chooser is choosing a file for, and
    /// what it chose, taken on the next frame.
    choosing: Option<(FxId, u32)>,
    /// The board whose graph was pressed last: Backspace and Delete remove its node.
    pub(crate) board_keys: Option<FxId>,
    /// The cable of a board that was clicked: Backspace and Delete take it away.
    pub(crate) board_cable: Option<(FxId, board::Lead)>,
    pub(crate) chosen: std::rc::Rc<std::cell::RefCell<Vec<std::path::PathBuf>>>,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            shows: Shows::Shown,
            path: BTreeSet::new(),
            own: None,
            scroll_x: 0.0,
            windows: Default::default(),
            was_open: None,
            press: MixPress::None,
            pointed: None,
            seen: None,
            open_fx: None,
            edit: None,
            clicked: DoubleClick::default(),
            fx_scroll: HashMap::new(),
            plugin_params: Vec::new(),
            param_scroll: 0.0,
            filter: TextField::default(),
            filtering: false,
            spectra: HashMap::new(),
            watched: HashMap::new(),
            wheel_q: None,
            finer: Default::default(),
            reveal: false,
            monitor_scroll: 0.0,
            board_sel: HashMap::new(),
            pad_sel: HashMap::new(),
            played: Vec::new(),
            piano_face: None,
            pad_routed: None,
            piano_preset: HashMap::new(),
            piano_latched: Default::default(),
            pad_recording: None,
            choosing_pad: None,
            pad_outlines: Default::default(),
            pad_sounds: Default::default(),
            board_view: HashMap::new(),
            learning: None,
            listening: false,
            midi_moved: None,
            choosing: None,
            board_keys: None,
            board_cable: None,
            chosen: Default::default(),
        }
    }
}

/// Which strips the mixer has (the design page's `mixer`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Shows {
    /// Those of the tracks the timeline shows.
    #[default]
    Shown,
    /// The selected tracks and everything their sound goes through.
    Path,
}

impl Shows {
    /// As the view file and `view.mixer_shows` say it.
    pub fn name(self) -> &'static str {
        match self {
            Shows::Shown => "shown",
            Shows::Path => "path",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        [Shows::Shown, Shows::Path].into_iter().find(|shows| shows.name() == name)
    }
}

/// The tracks on the path of `of`, in track order with their depth, and why each is there
/// that is not one of them: the folders above a track, the tracks it sends to, and so on
/// from each of those. A track with outputs of its own does not go on through its folders.
pub(crate) fn path_tracks<'a>(project: &'a Project, of: &BTreeSet<TrackId>) -> Vec<(&'a Track, usize, Option<&'static str>)> {
    fn parents(tracks: &[Track], above: Option<TrackId>, out: &mut HashMap<TrackId, TrackId>) {
        for track in tracks {
            out.extend(above.map(|folder| (track.id, folder)));
            parents(&track.children, Some(track.id), out);
        }
    }
    let mut folder_of = HashMap::new();
    parents(&project.tracks, None, &mut folder_of);
    let mut why: HashMap<TrackId, Option<&'static str>> = of.iter().map(|id| (*id, None)).collect();
    let mut todo: Vec<TrackId> = of.iter().copied().collect();
    while let Some(id) = todo.pop() {
        let Some(track) = project.track(id) else { continue };
        let folder = folder_of.get(&id).filter(|_| track.props.output.is_none()).map(|folder| (*folder, "folder"));
        for (next, tag) in folder.into_iter().chain(track.props.sends.iter().map(|send| (send.to, "send"))) {
            if let std::collections::hash_map::Entry::Vacant(new) = why.entry(next) {
                new.insert(Some(tag));
                todo.push(next);
            }
        }
    }
    let flat = project.tracks_flat().into_iter();
    flat.filter_map(|(track, depth)| why.get(&track.id).map(|tag| (track, depth, *tag))).collect()
}

/// The fx chain of a strip.
fn chain_of(app: &App, track: Option<TrackId>) -> &[FxSlot] {
    let project = app.session.project();
    match track {
        Some(id) => project.track(id).map_or(&[][..], |t| &t.props.fx),
        None => &project.props.master.fx,
    }
}

/// How a strip's height is shared out: the same in every strip, so that they line up.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Budget {
    eq: bool,
    /// The rows of the fx list, its "+" row among them.
    fx_rows: usize,
    /// The rows of the sends, the "+" row among them; `folded` when they are one line
    /// that counts them.
    send_rows: usize,
    folded: bool,
}

/// What strips `height` tall show when the most fx on one is `most_fx` and the most sends
/// `most_sends`: all of it while there is room; else room is given up in this order: the
/// sends fold to a line that counts them, the EQ thumbnail goes, the fx list shrinks to
/// two rows (it scrolls). The fader has what is left, and never less than `MIN_FADER`
/// in a zone as tall as `MIN_LOWER_H`.
fn strip_budget(height: f32, most_fx: usize, most_sends: usize) -> Budget {
    let room = height - KEEP;
    let need = |b: &Budget| if b.eq { fxview::THUMB_H + 4.0 } else { 0.0 } + (b.fx_rows + b.send_rows) as f32 * ROW_H;
    let mut b = Budget { eq: true, fx_rows: (most_fx + 1).max(2), send_rows: most_sends + 1, folded: false };
    if need(&b) > room && b.send_rows > 1 {
        b.send_rows = 1;
        b.folded = true;
    }
    if need(&b) > room {
        b.eq = false;
    }
    if need(&b) > room {
        let fit = ((room - b.send_rows as f32 * ROW_H) / ROW_H).floor().max(0.0) as usize;
        b.fx_rows = fit.max(2);
    }
    b
}

/// How an action names a chain.
fn chain_arg(track: Option<TrackId>) -> String {
    track.map_or_else(|| "master".into(), |id| id.to_string())
}

/// A line of the fx chooser for an effect. The same plug-in is often installed in two
/// formats: the note tells them apart. A built-in's note is its sort, so that a search for "reverb" finds every reverb.
fn effect_choice(e: moody_plugins::Effect) -> Choice {
    let note = match e.format {
        Some(f) => format!("{} · {}", e.vendor, f.title()),
        None => builtin(&e.key).map_or(String::new(), |b| b.sort().to_string()),
    };
    Choice { title: e.name, note, value: e.key }
}

/// What a node of the Modular's own does, in the palette.
fn module_note(name: &str) -> &'static str {
    match name {
        "osc" => "Modular · a saw, square, triangle or sine",
        "noise" => "Modular · white or pink",
        "filter" => "Modular · low, band or high pass",
        "vca" => "Modular · as loud as its level, an envelope wired to it",
        "env" => "Modular · control: attack, decay, sustain, release",
        "lfo" => "Modular · control: a slow wave, or a note of the tempo",
        "random" => "Modular · control: sample and hold, or smooth",
        "slew" => "Modular · control: a value that glides",
        "follower" => "Modular · control: the level of the sound through it",
        "voices" => "Modular · sums the voices before it",
        "midi_in" => "Modular · the notes the track plays",
        "midi_cv" => "Modular · notes into pitch, gate and velocity",
        "sequencer" => "Modular · control: up to 16 steps of pitch and gate, on the tempo",
        "quantize" => "Modular · control: a pitch put on the song's key, or one chosen",
        "cv_midi" => "Modular · pitch and gate into notes",
        "midi_out" => "Modular · notes for other tracks to hear",
        _ => "Modular",
    }
}

/// Moody's own instruments, as `track.add_instrument` and `fx.replace` name them.
fn own_instruments() -> Vec<Choice> {
    let modular = Choice::new("Modular", moody_core::board::MODULAR).noted("Moody's own: a synth patched from nodes");
    let drums = Choice::new("Drum machine", moody_core::drums::DRUMS).noted("Moody's own: 16 pads, the Moody kit or samples");
    let sampler = Choice::new("Sampler", moody_core::drums::SAMPLER).noted("Moody's own: one sound over the keys");
    let piano =
        Choice::new("Piano", moody_core::drums::PIANO).noted("Moody's own: a grand modelled from its strings, no samples");
    let kits = moody_dsp::fx::drums::Kit::ALL[1..].iter().map(|k| {
        Choice::new(format!("Drum machine, {}", k.title()), format!("{}:{}", moody_core::drums::DRUMS, k.name())).noted(k.about())
    });
    [piano, drums].into_iter().chain(kits).chain([sampler, modular]).collect()
}

/// A line for an instrument, its note led by `lead`.
fn instrument_choice(e: moody_plugins::Effect, lead: &str) -> Choice {
    let format = e.format.map_or("", |f| f.title());
    Choice { title: e.name, note: format!("{lead}{} · {format}", e.vendor), value: e.key }
}

impl App {
    /// Where the mixer is, while it is shown.
    pub fn mixer_layout(&self) -> Option<MixerLayout> {
        self.shown_zone(Lower::Mixer).map(|zone| self.mixer_layout_in(zone))
    }

    /// The convolution, cab or amp whose picture in the detail column is at `p`, and its place: a
    /// file dropped there is its response, not a track.
    pub(crate) fn file_taker_at(&self, p: Pos2) -> Option<(FxId, crate::gestures::Place)> {
        let params = self.mixer_layout()?.params?;
        let (fx, _, place) = self.file_taker_in(&params, p)?;
        Some((fx, place))
    }

    /// The convolution, cab or amp whose picture in `params` is at `p`: the fx, the node of
    /// a board it is (0 for none), and its place.
    pub(crate) fn file_taker_in(&self, params: &ParamsLayout, p: Pos2) -> Option<(FxId, u32, crate::gestures::Place)> {
        if !params.view.is_some_and(|v| v.contains(p)) {
            return None;
        }
        let (slot, node) = self.pictured(params)?;
        let place = match builtin_name(&slot) {
            Some("convolution") => crate::gestures::mixer::CONVOLUTION,
            Some("cab") => crate::gestures::mixer::CAB,
            Some("amp") => crate::gestures::mixer::AMP,
            Some("sampler") => crate::gestures::mixer::SAMPLER,
            _ => return None,
        };
        Some((params.fx, node, place))
    }

    /// The Drum machine's pad under `p` in the picture of `params`: the fx and the pad, from 0.
    pub(crate) fn pad_in(&self, params: &ParamsLayout, p: Pos2) -> Option<(FxId, usize)> {
        let view = params.view.filter(|v| v.contains(p) && params.board.is_none())?;
        let (_, slot) = self.find_fx(params.fx)?;
        (builtin_name(&slot) == Some(moody_dsp::fx::drums::NAME)).then_some(())?;
        Some((params.fx, fxview::pad_at(view, p)?))
    }

    /// The Drum machine's pad under `p` in the detail column.
    pub(crate) fn pad_at(&self, p: Pos2) -> Option<(FxId, usize)> {
        self.pad_in(&self.mixer_layout()?.params?, p)
    }

    /// Sound files dropped on pad `pad` of `fx`: the first is its sound, the rest go on the
    /// empty pads after it, one undo step. The pad is selected.
    pub(crate) fn drop_on_pad(&mut self, fx: FxId, pad: usize, paths: Vec<std::path::PathBuf>) {
        if paths.is_empty() {
            return;
        }
        self.did(crate::gestures::mixer::PAD, crate::gestures::Kind::Drop);
        self.select_pad(fx, pad);
        let paths = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\n");
        self.run_command("drums.fill_pads", json!({ "fx": fx.to_string(), "pad": pad + 1, "paths": paths }));
    }

    /// The fx whose picture `params` shows: a board's selected node (and its number), or the fx.
    pub(crate) fn pictured(&self, params: &ParamsLayout) -> Option<(FxSlot, u32)> {
        let (_, slot) = self.find_fx(params.fx)?;
        if params.board.is_some() {
            let node = slot.board().node(params.node).map(|n| slot.node_slot(n))?;
            return Some((node, params.node));
        }
        Some((slot, 0))
    }

    /// Opens the system's chooser for the file the convolution, cab or amp `fx` (its node
    /// `node` on a board) plays; what is chosen is set on a later frame (`take_chosen`).
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    pub(crate) fn choose_fx_file(&mut self, fx: FxId, node: u32, place: crate::gestures::Place) {
        let amp = place == crate::gestures::mixer::AMP;
        let sampler = place == crate::gestures::mixer::SAMPLER;
        if self.finder {
            #[cfg(target_os = "macos")]
            if let Some(ctx) = self.imports_ctx() {
                let sounds = [&["wav", "wave"][..], &moody_engine::decode::extensions()].concat();
                let (message, extensions): (&str, &[&str]) = match (amp, sampler) {
                    (true, _) => ("Choose a .nam capture for the amp", &["nam"]),
                    (_, true) => ("Choose the sound the Sampler plays", &sounds),
                    _ => ("Choose a WAV file for the impulse response", &["wav", "wave"]),
                };
                self.mixer.chosen.borrow_mut().clear();
                if crate::picker::choose_files(&ctx, message, "Choose", extensions, self.mixer.chosen.clone()) {
                    self.mixer.choosing = Some((fx, node));
                    return;
                }
            }
        }
        self.message = match (amp, sampler) {
            (true, _) => "drop a .nam file on the amp's picture".into(),
            (_, true) => "drop a sound file on the Sampler's picture".into(),
            _ => "drop a WAV file on the picture".into(),
        };
    }

    /// What the chooser chose, set as the file of the fx it was opened for.
    pub(crate) fn take_chosen(&mut self) {
        let Some(path) = self.mixer.chosen.borrow_mut().drain(..).next() else { return };
        if let Some((fx, pad)) = self.mixer.choosing_pad.take() {
            let given = json!({ "fx": fx.to_string(), "pad": pad + 1, "sound": path.to_string_lossy() });
            return self.run_command("drums.set_pad_sound", given);
        }
        let Some((fx, node)) = self.mixer.choosing.take() else { return };
        self.run_command("fx.set_file", json!({ "fx": fx.to_string(), "path": path.to_string_lossy(), "node": node }));
    }

    /// Opens the system's chooser for the sound pad `pad` of Drum machine `fx` plays.
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    pub(crate) fn choose_pad_file(&mut self, fx: FxId, pad: usize) {
        if self.finder {
            #[cfg(target_os = "macos")]
            if let Some(ctx) = self.imports_ctx() {
                let sounds = [&["wav", "wave"][..], &moody_engine::decode::extensions()].concat();
                self.mixer.chosen.borrow_mut().clear();
                if crate::picker::choose_files(
                    &ctx,
                    "Choose the sound the pad plays",
                    "Choose",
                    &sounds,
                    self.mixer.chosen.clone(),
                ) {
                    self.mixer.choosing_pad = Some((fx, pad));
                    return;
                }
            }
        }
        self.message = "drop a sound file on the pad".into();
    }

    /// Whether the lower zone shows the mixer.
    pub fn mixer_shown(&self) -> bool {
        self.panel_shown(Lower::Mixer)
    }

    /// The master's level meter.
    pub fn master_meter(&self) -> crate::MeterReading {
        self.master_meter.reading(self.meter_at)
    }

    /// The keys of the Drum machine's pads clicked, the last 32.
    pub fn pads_played(&self) -> &[u8] {
        &self.mixer.played
    }

    /// Where pad `pad` (from 0) of the Drum machine open in the detail column is.
    pub fn pad_rect(&self, pad: usize) -> Option<Rect> {
        let params = self.mixer_layout()?.params?;
        let (_, slot) = self.find_fx(params.fx)?;
        (builtin_name(&slot) == Some(moody_dsp::fx::drums::NAME) && params.board.is_none()).then_some(())?;
        fxview::pad_cells(params.view?).get(pad).copied()
    }

    /// The pad of Drum machine `fx` whose values its panel shows, from 0.
    pub fn pad_shown(&self, fx: FxId) -> usize {
        self.selected_pad(fx)
    }

    /// The fx whose parameters are open in the mixer.
    pub fn open_fx(&self) -> Option<FxId> {
        self.mixer.open_fx
    }

    /// The level being typed under a fader.
    pub fn level_typed(&self) -> Option<&str> {
        self.mixer.edit.as_ref().map(|e| e.text.text())
    }

    /// Why the fx in `slot` does nothing, if that is so: a plug-in that is not installed or
    /// failed to load, a built-in this Moody does not have.
    pub(crate) fn why_missing(&self, slot: &FxSlot) -> Option<String> {
        match &slot.kind {
            FxKind::Builtin { name, .. } => builtin(name).is_none().then(|| format!("this Moody has no built-in “{name}”")),
            FxKind::Plugin { .. } => self.plugins.why_missing(slot),
        }
    }

    /// The slot `fx` and the strip whose chain holds it (none for the master's, and for
    /// the monitor's, whose panel opens beside the master's too).
    pub(crate) fn find_fx(&self, fx: FxId) -> Option<(Option<TrackId>, FxSlot)> {
        let project = self.session.project();
        let tracks = project.tracks_flat().into_iter().map(|(t, _)| Some(t.id));
        let found =
            tracks.chain([None]).find_map(|track| chain_of(self, track).iter().find(|s| s.id == fx).map(|s| (track, s.clone())));
        found.or_else(|| self.monitor_slot(fx).map(|s| (None, s.clone())))
    }

    /// What an argument of an action can be, where the window knows: the palette offers
    /// these to choose from. The kinds of fx, and the tracks the selected ones can send to.
    pub(crate) fn choices(&self, id: &str, param: &str, given: &Value) -> Option<Vec<Choice>> {
        match (id, param) {
            // Moody's own first, then the plug-ins by name with their vendors and formats,
            // then the instruments, a group of their own (M5).
            ("fx.add", "kind") => {
                let instruments = self.plugins.instruments().into_iter().map(|e| instrument_choice(e, "instrument · "));
                Some(self.plugins.effects().into_iter().map(effect_choice).chain(instruments).collect())
            }
            // A value of a pedal board to show on its face, or one shown there to rename.
            ("board.toggle_exposed" | "board.rename_exposed", "key") => {
                let fx = given.get("fx").and_then(Value::as_str).and_then(|f| f.parse::<FxId>().ok())?;
                let (_, slot) = self.find_fx(fx)?;
                let board = slot.board();
                let shown = |key: &str| board.exposed.iter().any(|e| e.key == key);
                let keys =
                    moody_core::board::keys(&slot).into_iter().filter(|(key, _)| id == "board.toggle_exposed" || shown(key));
                Some(
                    keys.map(|(key, title)| Choice::new(title, &key).noted(if shown(&key) { "shown on its face" } else { "" }))
                        .collect(),
                )
            }
            // A pedal board's node: an effect (no board inside a board), or a Split or a Mix.
            ("board.add_node", "kind") => {
                let routes = [
                    Choice::new("Split", "split").noted("one sound into two ways"),
                    Choice::new("Mix", "mix").noted("up to four ways into one"),
                ];
                let effects =
                    self.plugins.effects().into_iter().map(effect_choice).filter(|c| c.value != moody_model::board::BOARD);
                // The Modular's own nodes, last.
                let modules =
                    moody_dsp::fx::modular::NODES.iter().map(|b| Choice::new(b.title, b.name).noted(module_note(b.name)));
                Some(effects.chain(routes).chain(modules).collect())
            }
            // The value of a node a control cable moves.
            ("board.wire", "value") => {
                let fx = given.get("fx").and_then(Value::as_str).and_then(|f| f.parse::<FxId>().ok())?;
                let to = given.get("to").and_then(Value::as_f64)? as u32;
                let (_, slot) = self.find_fx(fx)?;
                let board = slot.board();
                let FxKind::Builtin { name, .. } = &board.node(to)?.kind else { return Some(Vec::new()) };
                let known = moody_dsp::fx::builtin_or_node(name)?;
                Some(known.params.iter().map(|d| Choice::new(d.title, d.name).noted(&format!("of {}", known.title))).collect())
            }
            // What a pad plays: a voice of one of Moody's kits, or nothing. A file comes by a drop.
            ("drums.set_pad_sound", "sound") => {
                let voices =
                    moody_dsp::fx::drums::Voice::ALL.iter().map(|v| Choice::new(v.title(), v.name()).noted(v.kit().title()));
                Some(voices.chain([Choice::new("None", "none").noted("an empty pad")]).collect())
            }
            ("drums.set_kit", "kit") => {
                Some(moody_dsp::fx::drums::Kit::ALL.iter().map(|k| Choice::new(k.title(), k.name()).noted(k.about())).collect())
            }
            ("drums.set_pad_choke", "choke") => {
                let groups = (1..=4).map(|n| Choice::new(format!("Group {n}"), n.to_string()).noted("a hit cuts the others"));
                Some([Choice::new("None", "0").noted("rings over the others")].into_iter().chain(groups).collect())
            }
            // An instrument track: an instrument, or none for one that only records MIDI.
            (crate::midi::GIVE_INSTRUMENT, "kind") => {
                Some(self.plugins.instruments().into_iter().map(|e| instrument_choice(e, "")).collect())
            }
            ("track.add_instrument", "kind") => {
                let none = Choice { title: "No instrument".into(), note: "records MIDI, silent".into(), value: String::new() };
                let sequencer = Choice::new("Modular sequencer", moody_core::board::MODULAR_SEQUENCER)
                    .noted("plays itself in the song's key, and a second Modular");
                let own = own_instruments().into_iter().chain([sequencer, none]);
                Some(self.plugins.instruments().into_iter().map(|e| instrument_choice(e, "")).chain(own).collect())
            }
            // What takes an fx's place: an fx for an fx, an instrument for an instrument
            // (`fx.replace` refuses the rest), the one there now said to be so.
            ("fx.replace", "kind") => {
                let fx = given.get("fx").and_then(Value::as_str).and_then(|f| f.parse::<FxId>().ok())?;
                let (_, slot) = self.find_fx(fx)?;
                let now = slot.kind.key();
                let choices: Vec<Choice> = match moody_core::replace::plays_notes(self.session.installed(), &slot) {
                    true => self
                        .plugins
                        .instruments()
                        .into_iter()
                        .map(|e| instrument_choice(e, ""))
                        .chain(own_instruments())
                        .collect(),
                    false => {
                        let own = [moody_core::drums::DRUMS, moody_core::drums::SAMPLER, moody_core::drums::PIANO];
                        self.plugins
                            .effects()
                            .into_iter()
                            .map(effect_choice)
                            .filter(|c| !own.contains(&c.value.as_str()))
                            .collect()
                    }
                };
                Some(choices.into_iter().map(|c| if c.value == now { c.noted("in its place now") } else { c }).collect())
            }
            ("automation.add" | "automation.set_target", "target") => Some(self.automation_choices()),
            ("track.add_from_preset" | "track.apply_preset" | "track.remove_preset", "preset") => {
                Some(self.track_preset_choices())
            }
            ("track.set_midi_output", "port") | ("track.set_device_map", "map") => Some(self.midi_out_palette(id)),
            ("track.set_format", "format") => Some(vec![
                Choice { title: "Mono".into(), note: "one channel, placed by the pan".into(), value: "mono".into() },
                Choice { title: "Stereo".into(), note: "left and right".into(), value: "stereo".into() },
            ]),
            (crate::commands::MIXER_SHOWS, "what") => Some(vec![
                Choice::new("Shown", "shown").noted("the strips of the tracks the timeline shows"),
                Choice::new("Path", "path").noted("the selected tracks and everything their sound goes through"),
            ]),
            (crate::panelwindow::UNDOCK | crate::panelwindow::DOCK, "panel") => Some(vec![
                Choice::new("Mixer", "mixer").noted(if self.out.of(Lower::Mixer).is_some() {
                    "in a window of its own"
                } else {
                    "in the main window"
                }),
                Choice::new("Editor", "editor").noted(if self.out.of(Lower::Editor).is_some() {
                    "in a window of its own"
                } else {
                    "in the main window"
                }),
            ]),
            (crate::properties::SELECT_ITEMS | crate::properties::REVEAL, "source") => {
                let rows = self.media_rows().into_iter();
                Some(rows.map(|row| Choice::new(row.name, row.source.id.to_string()).noted(&row.source.path)).collect())
            }
            ("send.add", "to") => {
                let project = self.session.project();
                let from = &self.session.view().selection.tracks;
                let tracks = project.tracks_flat().into_iter().map(|(t, _)| t);
                // Not a track itself, nor one whose signal comes back to it.
                let can = |to: TrackId| from.iter().all(|f| *f != to && !project.reaches(to, *f));
                Some(tracks.filter(|t| can(t.id)).map(|t| Choice::new(t.props.name.clone(), t.id.to_string())).collect())
            }
            _ => None,
        }
    }

    /// The path is of the tracks selected, unless the mixer selected them itself.
    pub(crate) fn follow_selection(&mut self) {
        let selected = &self.session.view().selection.tracks;
        if self.mixer.own.as_ref() != Some(selected) {
            self.mixer.path = selected.clone();
            self.mixer.own = None;
        }
    }

    /// `view.mixer_shows`: the strips of the tracks shown, or the path of the selection.
    pub(crate) fn mixer_shows(&mut self, what: &str) {
        match Shows::named(what) {
            Some(shows) => {
                self.set_mixer_shows(shows);
                if !self.mixer_shown() {
                    self.toggle_lower(Lower::Mixer);
                }
            }
            None => self.message = format!("the mixer shows \"shown\" or \"path\", not \"{what}\""),
        }
    }

    /// The mixer shows `shows` from its start, whether it is open or not.
    pub(crate) fn set_mixer_shows(&mut self, shows: Shows) {
        (self.mixer.shows, self.mixer.own, self.mixer.scroll_x) = (shows, None, 0.0);
        self.follow_selection();
    }

    fn select_only(&mut self, track: TrackId) {
        self.session.view_mut().selection.tracks = [track].into();
        self.track_anchor = Some(track);
    }

    /// Whether this press is the second of a double click on `what`; else it is the first.
    fn double(&mut self, what: Clicked, now: f64) -> bool {
        self.mixer.clicked.second(what, now)
    }

    /// Sets the level of a strip, as one step; or writes it, or keeps it where its
    /// automation has it (X-7).
    fn set_level(&mut self, track: Option<TrackId>, db: f64, drag: bool) {
        let owner = crate::automation::owner(track);
        let had =
            if drag { self.automate(owner, &AutoTarget::Gain, db) } else { self.automate_once(owner, &AutoTarget::Gain, db) };
        if had {
            return;
        }
        let (id, args) = match track {
            Some(id) => {
                self.select_only(id);
                ("track.set_gain", json!({ "db": db }))
            }
            None => ("master.set_gain", json!({ "db": db })),
        };
        if drag { self.preview(id, args) } else { self.act(id, args) }
    }

    /// The level a strip shows: its automation's while that plays, else its fader's.
    fn level_of(&self, track: Option<TrackId>) -> f64 {
        if let Some(db) = self.automated_value(crate::automation::owner(track), &AutoTarget::Gain) {
            return db;
        }
        let project = self.session.project();
        match track {
            Some(id) => project.track(id).map_or(0.0, |t| t.props.gain_db),
            None => project.props.master.gain_db,
        }
    }

    /// Ends the typing of a level, setting what was typed when `keep`.
    pub(crate) fn finish_level_edit(&mut self, keep: bool) {
        let Some(edit) = self.mixer.edit.take() else { return };
        if edit.param.is_some() {
            // A click after typing is a click of its own, not the second of a double.
            self.mixer.clicked.forget();
        }
        if !keep {
            return;
        }
        if let Some((fx, desc)) = edit.param {
            match fxview::parse_value(&desc, edit.text.text()) {
                Some(value) => self.act("fx.set_param", json!({ "fx": fx.to_string(), "param": desc.name, "value": value })),
                None => self.message = format!("not a value for {}: \"{}\"", desc.title, edit.text.text()),
            }
            return;
        }
        match parse_level(edit.text.text()) {
            Some(db) if db != self.level_of(edit.track) => self.set_level(edit.track, db, false),
            Some(_) => {}
            None => self.message = format!("not a level: \"{}\" (a number of dB, or -inf)", edit.text.text()),
        }
    }

    /// While a level is typed, all typing goes to it.
    pub(crate) fn level_input(&mut self, events: &[egui::Event]) {
        for event in events {
            let Some(edit) = &mut self.mixer.edit else { return };
            match edit.text.feed(event) {
                Typed::Enter => self.finish_level_edit(true),
                Typed::Escape => self.finish_level_edit(false),
                Typed::Edited | Typed::Nothing => {}
            }
        }
    }

    /// Escape: ends a drag in the mixer as it began, or closes the open parameters.
    /// Returns whether it did either.
    pub(crate) fn mixer_escape(&mut self) -> bool {
        if self.stop_learning() {
            return true;
        }
        self.mixer_let_go();
        match std::mem::replace(&mut self.mixer.press, MixPress::None) {
            MixPress::None => {
                let open = self.mixer.open_fx.is_some();
                self.open_params(None);
                open
            }
            MixPress::PluginParam { fx, id, orig, value, .. } => {
                if value != orig {
                    self.plugins.set_param(fx, id, orig);
                }
                true
            }
            MixPress::BoardPan { fx, from, .. } => {
                if let Some(view) = self.mixer.board_view.get_mut(&fx) {
                    view.pan = from;
                }
                true
            }
            // A key or pedal held is let go: nothing is left sounding.
            MixPress::PianoKey { fx, key, .. } => {
                self.piano_send(fx, [0x80, key, 64]);
                true
            }
            MixPress::PianoPedal { fx, cc, .. } => {
                self.piano_send(fx, [0xb0, cc, 0]);
                true
            }
            // The monitor's level is this machine's and has no preview to take back.
            MixPress::Monitor { orig, .. } => {
                self.set_monitor(|m| m.level_db = orig, false);
                true
            }
            _ => {
                self.session.cancel_preview();
                true
            }
        }
    }

    /// The lower zone, when it shows the mixer: takes the pointer, then draws.
    pub(crate) fn mixer(&mut self, ui: &mut egui::Ui, painter: &Painter, zone: Rect) {
        self.follow_selection();
        self.mixer_pointer(ui, zone);
        // What the mixer selected itself is not followed: no strip moves under the pointer.
        let selected = &self.session.view().selection.tracks;
        if *selected != self.mixer.path {
            self.mixer.own = Some(selected.clone());
        }
        self.mixer.plugin_params = match self.mixer.open_fx {
            Some(fx) if self.plugins.is_running(fx) => self.plugins.params(fx),
            _ => Vec::new(),
        };
        if !self.mixer.plugin_params.is_empty() {
            // What the plug-in changes itself (its automation, a preset) shows up unasked.
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
        if std::mem::take(&mut self.mixer.reveal) {
            self.reveal_open_strip(zone);
        }
        let layout = self.mixer_layout_in(zone);
        self.draw_mixer(painter, &layout);
        if let Some(pointer) = self.mixer.seen.filter(|_| matches!(self.mixer.press, MixPress::None)) {
            self.mixer_tips(&pointer, &layout);
        }
    }

    /// A strip's buttons name themselves after a rest, with their key and action.
    fn mixer_tips(&self, pointer: &crate::pointer::Pointer, layout: &MixerLayout) {
        self.line_end_tips(pointer, crate::panel::Lower::Mixer, layout.close);
        for strip in &layout.strips {
            let Some(track) = strip.track.and_then(|id| self.session.project().track(id)) else {
                // The master's.
                self.tip_of(pointer, strip.fx_add, "fx.add");
                self.tip_of(pointer, strip.output, "track.set_output");
                continue;
            };
            if let Some(buttons) = strip.buttons {
                let actions = ["track.toggle_phase", "track.toggle_mute", "track.toggle_solo", "track.toggle_arm"];
                let shown = if crate::app::can_arm(track) { 4 } else { 3 };
                for (rect, action) in buttons.into_iter().zip(actions).take(shown) {
                    self.tip_of(pointer, rect, action);
                }
            }
            self.tip_of(pointer, strip.fx_add, "fx.add");
            if let Some(rect) = strip.send_add {
                self.tip_of(pointer, rect, "send.add");
            }
            self.tip_of(pointer, strip.output, "track.set_output");
            if let Some(rect) = strip.format {
                let mono = track.props.format == ChannelFormat::Mono;
                self.tip(pointer, rect, if mono { "Mono: make it stereo" } else { "Stereo: make it mono" }, "track.set_format");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fader_law_gives_most_of_its_travel_to_minus_24_to_plus_6_db_and_ends_in_silence() {
        assert_eq!(fader_db(0.0), FLOOR_DB);
        assert_eq!(fader_db(1.0), TOP_DB);
        assert!(fader_pos(6.0) - fader_pos(-24.0) > 0.7);
        for db in [-150.0, -90.0, -60.0, -24.0, -3.0, 0.0, 6.0, 12.0] {
            assert!((fader_db(fader_pos(db)) - db).abs() < 1e-9, "{db}");
        }
        let steps: Vec<f64> = (0..=100).map(|n| fader_db(n as f64 / 100.0)).collect();
        assert!(steps.windows(2).all(|w| w[1] > w[0]), "it only rises");
    }

    #[test]
    fn a_short_zone_folds_the_sends_then_drops_the_eq_then_shrinks_the_fx_and_keeps_the_fader() {
        let tall = strip_budget(600.0, 3, 2);
        assert_eq!(tall, Budget { eq: true, fx_rows: 4, send_rows: 3, folded: false });
        // Room for everything but the sends: they fold first.
        let h = KEEP + fxview::THUMB_H + 4.0 + 7.0 * ROW_H;
        assert_eq!(strip_budget(h - 1.0, 3, 2), Budget { eq: true, fx_rows: 4, send_rows: 1, folded: true });
        assert_eq!(strip_budget(KEEP + 5.0 * ROW_H, 3, 2), Budget { eq: false, fx_rows: 4, send_rows: 1, folded: true });
        assert_eq!(strip_budget(KEEP + 4.0 * ROW_H, 3, 2), Budget { eq: false, fx_rows: 3, send_rows: 1, folded: true });
        // The shortest zone holds the shortest strip, its fader at its least.
        let shortest = strip_budget(MIN_LOWER_H - ABOVE - BELOW, 12, 6);
        assert_eq!(shortest, Budget { eq: false, fx_rows: 2, send_rows: 1, folded: true });
    }

    #[test]
    fn a_level_is_shown_and_read_as_typed() {
        assert_eq!(
            (db_text(0.0), db_text(-3.04), db_text(2.5), db_text(FLOOR_DB)),
            ("0.0".into(), "−3.0".into(), "+2.5".into(), "−∞".into())
        );
        assert_eq!(parse_level("-3"), Some(-3.0));
        assert_eq!(parse_level("−4,5 dB"), Some(-4.5));
        assert_eq!(parse_level("-inf"), Some(FLOOR_DB));
        assert_eq!(parse_level("−∞"), Some(FLOOR_DB));
        assert_eq!(parse_level("-500"), Some(FLOOR_DB));
        assert_eq!(parse_level("loud"), None);
        assert_eq!((pan_text(0.0), pan_text(-0.3), pan_text(1.0)), ("C".into(), "L30".into(), "R100".into()));
    }
}
