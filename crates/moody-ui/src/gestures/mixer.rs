//! The mixer: strips, the monitor section, the detail column, plug-in panels, the plug-in picker and typed values.
//! `App::mixer_place` (mixer/press.rs)
//! says which place a point is on.

use super::Kind::{Click, Double, Drag, Drop, Escape, Hover, Pinch, Right, Wheel};
use super::{ALT, CMD, CTRL, Gesture, Keys, Place, SHIFT, Zone, nothing, on};

const M: Zone = Zone::Mixer;
pub(crate) const EQ_THUMB: Place = Place(M, "EQ thumbnail of a strip");
pub(crate) const FX_SWITCH: Place = Place(M, "Bypass switch of an fx row");
pub(crate) const FX_NAME: Place = Place(M, "Name of an fx row");
pub(crate) const FX_ADD: Place = Place(M, "+ row of a strip's fx");
pub(crate) const SEND: Place = Place(M, "Send row");
pub(crate) const SEND_ADD: Place = Place(M, "+ of a strip's sends");
pub(crate) const OUTPUT: Place = Place(M, "Output row");
pub(crate) const FORMAT: Place = Place(M, "Format button");
pub(crate) const PAN: Place = Place(M, "Pan");
pub(crate) const PHASE: Place = Place(M, "ø button");
pub(crate) const MUTE: Place = Place(M, "M button");
pub(crate) const SOLO: Place = Place(M, "S button");
pub(crate) const ARM: Place = Place(M, "R button");
pub(crate) const FADER: Place = Place(M, "Fader");
pub(crate) const LEVEL: Place = Place(M, "Level under a fader");
pub(crate) const NAME: Place = Place(M, "Name and background of a track's strip");
pub(crate) const MASTER_REST: Place = Place(M, "Name and background of the master's strip");
pub(crate) const AROUND: Place = Place(M, "Around the strips");
pub(crate) const SHOWS: Place = Place(M, "Shown and Path buttons of the mixer's line");
pub(crate) const LINE: Place = Place(M, "The mixer's line elsewhere");
pub(crate) const MONITOR_BUTTON: Place = Place(M, "Dim, Mono, Swap and Mute of the monitor");
pub(crate) const MONITOR_FX_SWITCH: Place = Place(M, "Bypass switch of a monitor fx row");
pub(crate) const MONITOR_FX_NAME: Place = Place(M, "Name of a monitor fx row");
pub(crate) const MONITOR_FX_ADD: Place = Place(M, "+ row of the monitor's fx");
pub(crate) const MONITOR_FADER: Place = Place(M, "Monitor fader");
pub(crate) const MONITOR_REST: Place = Place(M, "Monitor section elsewhere");

const D: Zone = Zone::MixerDetail;
pub(crate) const PANEL_HEAD: Place = Place(D, "Head and frame of the panel");
pub(crate) const WINDOW_BAR: Place = Place(D, "Bar of a built-in's window");
pub(crate) const WINDOW_BYPASS: Place = Place(D, "Bypass switch in a window's bar");
pub(crate) const WINDOW_NAME: Place = Place(D, "Name of the fx in a window's bar");
pub(crate) const WINDOW_CLOSE: Place = Place(D, "Cross in a window's bar");
pub(crate) const COLUMN_WINDOW: Place = Place(D, "Into a window, at the end of the column's head");
pub(crate) const COLUMN_CLOSE: Place = Place(D, "Cross at the end of the column's head");
pub(crate) const PARAM_ROW: Place = Place(D, "Row of a built-in's parameter");
pub(crate) const PARAM_VALUE: Place = Place(D, "Value in a built-in's row");
pub(crate) const TOGGLE_ROW: Place = Place(D, "Row of a switch");
pub(crate) const CHOICE_ROW: Place = Place(D, "Row of a choice");
pub(crate) const LIST_REST: Place = Place(D, "Headings and gaps of the list, rows a plug-in only reports");
pub(crate) const EDITOR_BUTTON: Place = Place(D, "Open editor button");
pub(crate) const FILTER: Place = Place(D, "Filter of a plug-in's parameters");
pub(crate) const PLUGIN_ROW: Place = Place(D, "Row of a plug-in's parameter");

const P: Zone = Zone::PluginPanels;
pub(crate) const EQ_POINT: Place = Place(P, "EQ band point");
pub(crate) const ANALYSER: Place = Place(P, "Analyser's picture");
pub(crate) const LOUDNESS_RESET: Place = Place(P, "Reset of the loudness meter");
pub(crate) const PICTURE: Place = Place(P, "A built-in's picture elsewhere");
pub(crate) const CONVOLUTION: Place = Place(P, "A convolution's picture");
pub(crate) const CAB: Place = Place(P, "A cab's picture");
pub(crate) const AMP: Place = Place(P, "An amp's picture");
pub(crate) const SAMPLER: Place = Place(P, "A Sampler's picture of its sound");
pub(crate) const PAD: Place = Place(P, "A pad of a Drum machine");
pub(crate) const PAD_TOOL: Place = Place(P, "Sound…, Sample…, Record… and Own track over a Drum machine's pad rows");
pub(crate) const SAMPLER_KEY: Place = Place(P, "A key under a Sampler's sound");
pub(crate) const PIANO_KEY: Place = Place(P, "A key of a Piano's face");
pub(crate) const PIANO_PEDAL: Place = Place(P, "A pedal of a Piano's face");
pub(crate) const PIANO_PRESET: Place = Place(P, "A preset over a Piano's keys");
pub(crate) const TAP: Place = Place(P, "A tap in a multi-tap's pattern");
pub(crate) const STEP: Place = Place(P, "An empty step of a multi-tap's pattern");
pub(crate) const BOARD_NODE: Place = Place(P, "A node of a pedal board, In and Out too");
pub(crate) const BOARD_LIGHT: Place = Place(P, "The light of a pedal board's node");
pub(crate) const BOARD_OUTPUT: Place = Place(P, "An output of a pedal board's node");
pub(crate) const BOARD_INPUT: Place = Place(P, "An input of a pedal board's node");
pub(crate) const BOARD_BUTTON: Place = Place(P, "+ Add, Split, Mix and Remove under a pedal board");
pub(crate) const BOARD_OPEN: Place = Place(D, "Open the board button of a pedal board in the detail column");
pub(crate) const BOARD_MARK: Place = Place(P, "The mark before a row of a pedal board's window");
pub(crate) const BOARD_VALUE: Place = Place(P, "A value of a pedal board: a row of its window or of its face, a node's light");
pub(crate) const BOARD_GROUND: Place = Place(P, "A pedal board's ground between its nodes");
pub(crate) const BOARD_HELP: Place = Place(P, "The ? under a pedal board's graph");
pub(crate) const BOARD_CABLE: Place = Place(P, "A cable of a pedal board, between an output and an input");
pub(crate) const BOARD_CONTROL_OUT: Place = Place(P, "A control out ◆ on the right edge of a node of a pedal board or Modular");
pub(crate) const BOARD_CONTROL_IN: Place = Place(P, "A control in ◆ on the top edge of a node: a value control cables move");
pub(crate) const BOARD_MIDI_PORT: Place = Place(P, "A MIDI port ■ of a node: its in on the top edge, its out on the bottom");
pub(crate) const BOARD_CONTROL_CABLE: Place = Place(P, "A control cable of a pedal board or Modular, from a ◆ out to a ◆ in");
pub(crate) const BOARD_MIDI_CABLE: Place = Place(P, "A MIDI cable of a pedal board or Modular, dotted, from a ■ out to a ■ in");

pub(crate) const PICKER: Place = Place(Zone::PluginPicker, "Fx chooser");

const V: Zone = Zone::ValueFields;
pub(crate) const FIELD: Place = Place(V, "Text field being typed in");
pub(crate) const OUTSIDE_FIELD: Place = Place(V, "Anywhere outside a text field being typed in");

/// A strip's fx rows, and the monitor's.
const FX_ROWS: &[Place] = &[FX_SWITCH, FX_NAME, FX_ADD];
const MONITOR_FX: &[Place] = &[MONITOR_FX_SWITCH, MONITOR_FX_NAME, MONITOR_FX_ADD];
/// What is on a strip, a track's or the master's, but its fx rows and its sends.
const ON_A_STRIP: &[Place] = &[EQ_THUMB, FX_ADD, SEND_ADD, OUTPUT, FORMAT, PAN, PHASE, MUTE, SOLO, ARM, FADER, LEVEL, NAME];
/// Where the wheel only moves the strips.
const STRIPS: &[Place] =
    &[EQ_THUMB, SEND, SEND_ADD, OUTPUT, FORMAT, PAN, PHASE, MUTE, SOLO, ARM, FADER, LEVEL, NAME, AROUND, SHOWS, LINE];
/// The rows that open a chooser when let go.
const CHOOSERS: &[Place] = &[FX_ADD, SEND_ADD, OUTPUT, MONITOR_FX_ADD];
/// Values dragged as previews: one undo step when let go.
const PREVIEWED: &[Place] = &[FADER, PAN, SEND, PARAM_ROW, PARAM_VALUE, EQ_POINT, TAP];
/// Values dragged, which ⇧ makes finer.
const DRAGGED: &[Place] = &[FADER, MONITOR_FADER, PAN, SEND, PARAM_ROW, PARAM_VALUE, PLUGIN_ROW];
/// What acts at every press.
const AT_ONCE: &[Place] = &[
    SHOWS,
    BOARD_OPEN,
    BOARD_MARK,
    BOARD_LIGHT,
    BOARD_BUTTON,
    WINDOW_BYPASS,
    WINDOW_NAME,
    WINDOW_CLOSE,
    FX_SWITCH,
    FORMAT,
    PHASE,
    MUTE,
    SOLO,
    ARM,
    MONITOR_BUTTON,
    MONITOR_FX_SWITCH,
    MONITOR_FX_NAME,
    TOGGLE_ROW,
    CHOICE_ROW,
    EDITOR_BUTTON,
    ANALYSER,
    LOUDNESS_RESET,
    STEP,
    PIANO_PRESET,
];
/// Where a press does nothing at all.
const DEAD: &[Place] = &[MASTER_REST, AROUND, LINE, MONITOR_REST, PANEL_HEAD, LIST_REST, PICTURE];
/// A pedal board's graph, which the wheel moves and a pinch zooms.
const GRAPH: &[Place] = &[
    BOARD_NODE,
    BOARD_LIGHT,
    BOARD_OUTPUT,
    BOARD_INPUT,
    BOARD_GROUND,
    BOARD_CABLE,
    BOARD_CONTROL_OUT,
    BOARD_CONTROL_IN,
    BOARD_MIDI_PORT,
    BOARD_CONTROL_CABLE,
    BOARD_MIDI_CABLE,
];
/// The rows of the detail column's list.
const LIST: &[Place] = &[PARAM_ROW, PARAM_VALUE, TOGGLE_ROW, CHOICE_ROW, LIST_REST, PLUGIN_ROW];
const NO_MENU: &[Place] = &[
    BOARD_OPEN,
    BOARD_MARK,
    BOARD_NODE,
    BOARD_LIGHT,
    BOARD_OUTPUT,
    BOARD_INPUT,
    BOARD_BUTTON,
    BOARD_GROUND,
    BOARD_CABLE,
    BOARD_HELP,
    BOARD_CONTROL_OUT,
    BOARD_CONTROL_IN,
    BOARD_MIDI_PORT,
    BOARD_CONTROL_CABLE,
    BOARD_MIDI_CABLE,
    WINDOW_BAR,
    WINDOW_BYPASS,
    WINDOW_NAME,
    WINDOW_CLOSE,
    AROUND,
    SHOWS,
    LINE,
    MONITOR_BUTTON,
    MONITOR_FX_SWITCH,
    MONITOR_FX_NAME,
    MONITOR_FX_ADD,
    MONITOR_FADER,
    MONITOR_REST,
    PANEL_HEAD,
    PARAM_ROW,
    PARAM_VALUE,
    TOGGLE_ROW,
    CHOICE_ROW,
    LIST_REST,
    EDITOR_BUTTON,
    FILTER,
    PLUGIN_ROW,
    EQ_POINT,
    TAP,
    STEP,
    ANALYSER,
    LOUDNESS_RESET,
    PICTURE,
    CONVOLUTION,
    CAB,
    AMP,
    SAMPLER,
    SAMPLER_KEY,
    PAD_TOOL,
    PIANO_KEY,
    PIANO_PEDAL,
    PIANO_PRESET,
];

/// Where the press is over once it has acted, or never was one.
const OVER: &[Place] = &[
    PAD_TOOL,
    PIANO_PRESET,
    SAMPLER_KEY,
    STEP,
    BOARD_OPEN,
    BOARD_MARK,
    BOARD_LIGHT,
    BOARD_BUTTON,
    BOARD_CABLE,
    BOARD_HELP,
    BOARD_MIDI_CABLE,
    WINDOW_BYPASS,
    WINDOW_NAME,
    WINDOW_CLOSE,
    COLUMN_WINDOW,
    COLUMN_CLOSE,
    EQ_THUMB,
    FX_SWITCH,
    FORMAT,
    PHASE,
    NAME,
    MASTER_REST,
    AROUND,
    SHOWS,
    LINE,
    MONITOR_BUTTON,
    MONITOR_FX_SWITCH,
    MONITOR_FX_NAME,
    MONITOR_REST,
    PANEL_HEAD,
    TOGGLE_ROW,
    CHOICE_ROW,
    LIST_REST,
    EDITOR_BUTTON,
    ANALYSER,
    LOUDNESS_RESET,
    PICTURE,
    CONVOLUTION,
    CAB,
    AMP,
    SAMPLER,
    SAMPLER_KEY,
    PAD,
    PAD_TOOL,
];

const ANY: Keys = Keys::ANY;
/// ⇧ makes a drag finer and no other key is read.
const COARSE: Keys = Keys::PLAIN.free(CMD | ALT | CTRL);
const FINE: Keys = Keys::held(SHIFT).free(CMD | ALT | CTRL);
/// ⌥ is the only key read.
const NO_ALT: Keys = Keys::PLAIN.free(CMD | SHIFT | CTRL);
/// `⌘` up: on S it solos alone.
const NO_CMD: Keys = Keys::PLAIN.free(SHIFT | ALT | CTRL);
const WITH_ALT: Keys = Keys::held(ALT).free(CMD | SHIFT | CTRL);

pub(crate) const LINES: &[Gesture] = &[
    // The mixer's line.
    on(&[SHOWS], Click, ANY, "Chooses which strips the mixer has: those of the tracks the timeline shows, or the path of the selected tracks. On the press.")
        .when("The button of what it shows already is lit, and a press on it changes nothing"),
    // A strip: its EQ thumbnail, fx list and sends.
    on(&[EQ_THUMB], Click, ANY, "On the press: opens the strip's first EQ in the detail column, or closes it when it is open there. A strip with no EQ gets one at the head of its chain, opened, and its track is selected alone.")
        .when("Shown only while the strips are tall enough for it; the master's too"),
    on(&[FX_SWITCH, MONITOR_FX_SWITCH], Click, ANY, "Toggles the bypass of that fx, on the press.")
        .when("The left 14 points of the row"),
    on(&[FX_NAME], Click, ANY, "On release, when it was not dragged: opens the fx's parameters in the detail column, or closes them when they are open there.")
        .when("A track's fx or the master's"),
    on(&[FX_NAME], Double, ANY, "On a plug-in: opens the plug-in's own editor window, and its panel stays open. On a built-in: opens its window inside the main one, and the detail column is as it was before the first click.")
        .when("Second press within 0.5 s on the same fx"),
    on(&[EQ_THUMB], Double, ANY, "Opens the window of the strip's first EQ, and the detail column is as it was before the first click.")
        .when("Second press within 0.5 s on the same thumbnail, of a strip that had an EQ"),
    // A built-in's window: the panel of the detail column under a bar.
    on(&[WINDOW_BAR], Drag, ANY, "Moves the window, which comes to the front at the press. Its bar stays where it can be reached."),
    on(&[WINDOW_BAR], Click, ANY, "Brings the window to the front, as every press in it does."),
    on(&[WINDOW_BAR], Escape, ANY, "Leaves the window where it is: Escape does what it does with no button down."),
    on(&[WINDOW_BYPASS], Click, ANY, "Toggles the bypass of the window's fx, on the press."),
    on(&[WINDOW_NAME], Click, ANY, "Opens the field under the name that asks what replaces the fx where it stands, *Replace Delay with…*, and what it finds under it; pressed again, lets it go. A pedal board in a window of its own asks in the palette. On the press.")
        .when("Its arrow after the name says it opens a list"),
    on(&[WINDOW_CLOSE], Click, ANY, "Closes the window, on the press. The fx stays."),
    on(&[COLUMN_WINDOW], Click, ANY, "Opens the fx's window and closes the column, on the press: the same panel, kept open while you go elsewhere."),
    on(&[COLUMN_CLOSE], Click, ANY, "Closes the column, on the press, as Escape does. The fx stays."),
    on(&[FX_NAME], Drag, NO_ALT, "Picks the fx up and moves it to where it is let go: the row marked in the fx list of the strip under the pointer, a track's or the master's, or last in that chain when let go elsewhere on the strip. Let go off every strip or where it was, nothing moves; over the monitor section it is refused and the status line says why.")
        .when("Starts after 4 points")
        .cursor("Grabbing"),
    on(&[FX_NAME], Drag, WITH_ALT, "As the plain drag, but a copy of the fx with its settings goes there and the fx stays; a copy may land beside its source too.")
        .when("⌥ is read every frame: what counts is whether it is held when the fx is let go")
        .cursor("Copy"),
    on(CHOOSERS, Click, ANY, "On release over the row: opens the palette to choose from. The fx list's + adds an fx to that chain, the sends' + selects the track alone and adds a send, the output row chooses the outputs (or the MIDI port of a track that plays to one, selected alone first), the monitor's + adds a monitor fx.")
        .when("Let go off the row, nothing opens. The output row of a track inside a folder does nothing: it plays through its folder"),
    nothing(CHOOSERS, Drag, ANY, "the row only waits to be let go"),
    on(&[SEND], Double, ANY, "Puts the send's level back to 0 dB.")
        .when("Second press within 0.5 s on the same send"),
    on(&[SEND], Drag, COARSE, "Sets the send's level along the fader's law across the row's width: a preview, one undo step when let go. Written as automation where the send has a lane that plays.")
        .cursor("ResizeHorizontal"),
    nothing(&[SEND, FADER, PAN, MONITOR_FADER, PARAM_ROW, PLUGIN_ROW], Click, ANY, "a press let go where it was leaves the value, and selects nothing"),
    // A strip: output, pan, buttons, fader, level, name.
    on(&[FORMAT], Click, ANY, "Switches the track between mono and stereo, on the press: on all selected tracks when its track is one of them, else its track is selected alone first.")
        .when("The 16 points at the right of a track's output row"),
    on(&[PAN], Double, ANY, "Selects the track alone and centres the pan.")
        .when("Second press within 0.5 s on the same pan"),
    on(&[PAN], Drag, COARSE, "Turns the pan knob and selects the track alone: up or right turns it right, 52 points from hard left to hard right; a preview, one undo step when let go. Written as automation where the pan has a lane that plays.")
        .cursor("ResizeVertical"),
    on(&[PAN], Hover, ANY, "The knob lifts and its ring and position come up to the text's colour, while no press is held in the mixer."),
    on(&[PHASE], Click, ANY, "Toggles polarity, on the press: on all selected tracks when its track is one of them, else its track is selected alone first."),
    on(&[MUTE], Click, ANY, "Toggles mute, on the press so that a swipe can carry on: on all selected tracks when its track is one of them, else its track is selected alone first. Every key is a plain press here."),
    on(&[SOLO], Click, NO_CMD, "Toggles solo, on the press so that a swipe can carry on: on all selected tracks when its track is one of them, else its track is selected alone first."),
    on(&[SOLO], Click, Keys::held(CMD).free(SHIFT | ALT | CTRL), "Solos this track alone: every other track's solo goes off, as one undo step. The selection stays as it is."),
    on(&[ARM], Click, ANY, "Toggles the arm of its track alone, on the press so that a swipe can carry on, and selects nothing.")
        .when("A click track has none: its place is strip background"),
    on(&[MUTE, SOLO, ARM], Drag, ANY, "Swipes: the same button of each strip the pointer passes over takes the state the press gave, as one undo step with the press. A press on a selected track's M or S set all the selected; the swipe adds what it passes.")
        .when("Back over a strip already passed changes nothing; not on a click track's R"),
    nothing(&[PHASE], Drag, ANY, "polarity is switched one strip at a time"),
    on(&[PHASE, MUTE, SOLO, ARM], Hover, ANY, "The button under the pointer lifts, while no press is held in the mixer; after a rest a tooltip gives its name, its key and its action."),
    on(&[FX_ADD, SEND_ADD, OUTPUT, FORMAT], Hover, ANY, "After a rest a tooltip gives its name, its key and its action, while no press is held in the mixer."),
    on(&[FADER], Hover, ANY, "The handle lights in the text's colour, while no press is held in the mixer."),
    on(&[PARAM_ROW, PARAM_VALUE, PLUGIN_ROW], Hover, ANY, "The row lifts and its name comes up to the text's colour, while no press is held in the mixer.")
        .when("Not a parameter the plug-in only reports"),
    on(&[TOGGLE_ROW, CHOICE_ROW], Hover, ANY, "The row's button lifts and its name comes up to the text's colour, while no press is held in the mixer."),
    on(&[FADER], Double, ANY, "Puts the gain back to 0 dB; a track is selected alone.")
        .when("Second press within 0.5 s on the same fader; a track's or the master's"),
    on(&[FADER], Drag, COARSE, "Sets the gain of the track, or of the master, along the fader's law, and selects a track alone: a preview, one undo step when let go. Written as automation where the gain has a lane that plays.")
        .when("The fader's scale and its column, whose travel the meter fills: a press anywhere there takes the handle")
        .cursor("ResizeVertical"),
    on(DRAGGED, Drag, FINE, "As the drag without ⇧, ten times finer. ⇧ is read every frame: what was dragged before it went down or up stays, so the value never jumps."),
    on(&[LEVEL], Click, ANY, "On the press: the level is typed in place, its text selected. Enter sets it, Escape leaves it, a press anywhere else sets it.")
        .when("A track's or the master's"),
    on(&[NAME], Click, Keys::PLAIN.free(SHIFT | ALT | CTRL), "Selects its track alone, on the press, as its header does.")
        .when("The name, a folded line of sends and every gap of a track's strip"),
    on(&[NAME], Click, Keys::held(CMD).free(SHIFT | ALT | CTRL), "Toggles its track in the selection, on the press."),
    on(&[NAME], Double, Keys::ANY, "On the name at the strip's foot: opens the track's name for editing, all of it selected, in the strip and in its header at once, as a double click on the header's name does, when it is let go. Return keeps it, Escape leaves it as it was, a press elsewhere keeps it. In a gap of the strip it is two clicks.")
        .when("A track's strip; the master's name is not a track's"),
    nothing(DEAD, Click, ANY, "nothing is there to press"),
    nothing(AT_ONCE, Double, ANY, "each press acts: a double click is two clicks"),
    // The monitor section.
    on(&[MONITOR_BUTTON], Click, ANY, "Toggles dim, mono, swap or mute of the monitor, on the press."),
    on(&[MONITOR_FX_NAME], Click, ANY, "On the press: opens the monitor fx's parameters in the detail column, or closes them when they are open there."),
    nothing(&[MONITOR_FX_NAME], Drag, ANY, "the monitor's fx are not picked up"),
    on(&[MONITOR_FADER], Double, ANY, "Puts the monitor level back to 0 dB.")
        .when("Second press within 0.5 s"),
    on(&[MONITOR_FADER], Drag, COARSE, "Sets the monitor level: this machine's, kept when let go, and not an undo step.")
        .cursor("ResizeVertical"),
    // Right clicks.
    on(&[FX_SWITCH, FX_NAME], Right, ANY, "Opens the menu of that fx: the Fx menu, or the Plug-in menu for a plug-in. The track is not selected.")
        .when("A track's fx or the master's"),
    on(&[SEND], Right, ANY, "Opens the Send menu. The track is not selected."),
    on(ON_A_STRIP, Right, ANY, "On a track's strip: selects the track when it was not selected, and opens the Strip menu. On the master's strip: opens the Master menu.")
        .when("The faders and buttons included"),
    on(&[MASTER_REST], Right, ANY, "Opens the Master menu."),
    nothing(NO_MENU, Right, ANY, "no menu there; a level being typed is set"),
    // The wheel.
    on(FX_ROWS, Wheel, ANY, "On a strip with more fx than fit, a turn more up-down than sideways scrolls its fx list by rows. Else the tracks' strips go sideways, as around it."),
    on(STRIPS, Wheel, ANY, "Scrolls the tracks' strips sideways, by a sideways turn or else an up-down one; the master and the monitor stay.")
        .when("The strips are wider than their room; over the master's strip, nothing"),
    on(MONITOR_FX, Wheel, ANY, "Scrolls the monitor's fx list.")
        .when("It has more fx than fit"),
    on(LIST, Wheel, ANY, "Scrolls the rows of the panel.")
        .when("They do not all fit"),
    on(&[EQ_POINT], Wheel, ANY, "Sets the band's Q. Turns that follow each other are one undo step once the wheel has rested 0.4 s.")
        .cursor("Grab"),
    // The detail column.
    on(&[PARAM_VALUE], Click, ANY, "On release, when it was not dragged: the value is typed in place, its text selected. Enter sets it, Escape leaves it, a press anywhere else sets it.")
        .when("The 72 × 20 points at the right of the row"),
    on(&[PARAM_ROW, PARAM_VALUE], Double, ANY, "Puts the parameter back to its default, and leaves the typing the first click began.")
        .when("Second press within 0.5 s on the same row"),
    on(&[PARAM_ROW, PARAM_VALUE], Drag, COARSE, "Sets the value along the parameter's law across the row's width, a frequency by octaves and a time by doublings: a preview, one undo step when let go. Written as automation where the parameter has a lane that plays.")
        .cursor("ResizeHorizontal"),
    on(&[TOGGLE_ROW], Click, ANY, "Flips the switch, on the press.")
        .when("Anywhere in the row"),
    on(&[CHOICE_ROW], Click, ANY, "Steps to the next choice, round to the first, on the press.")
        .when("Anywhere in the row; there is no step back"),
    on(&[EDITOR_BUTTON], Click, ANY, "Opens the plug-in's own editor window, on the press; the status line says so when it has none."),
    on(&[FILTER], Click, ANY, "On the press: typing goes to the filter of the parameters, by name or module. Enter or Escape leaves it keeping the text, and so does a press anywhere else.")
        .when("Shown when the parameters do not all fit, or a filter is set")
        .cursor("Text"),
    on(&[PLUGIN_ROW], Double, ANY, "Puts the parameter back to the plug-in's default.")
        .when("Second press within 0.5 s on the same row"),
    on(&[PLUGIN_ROW], Drag, COARSE, "Sets the parameter across the row's width, a stepped one by whole steps. It is set on the plug-in at once and is not an undo step; written as automation where it has a lane that plays.")
        .when("Not a parameter the plug-in only reports")
        .cursor("ResizeHorizontal"),
    // A built-in's picture.
    on(&[EQ_POINT], Click, ANY, "On the press: the rows of the panel scroll to that band's.")
        .when("Within 9 points of a band's handle, the nearest"),
    on(&[EQ_POINT], Double, ANY, "Puts the band's parameters back to their defaults, as one undo step.")
        .when("Second press within 0.5 s on the same band"),
    on(&[EQ_POINT], Drag, NO_ALT, "Moves the band's frequency sideways and its gain up and down, as one undo step; a type with no gain moves sideways only. ⇧: ten times finer.")
        .when("Frequency within 20 Hz and 20 kHz, gain within ±24 dB")
        .cursor("Grab, Grabbing while dragged"),
    on(&[EQ_POINT], Drag, WITH_ALT, "Up and down sets the band's Q, narrower upwards; frequency and gain stay where the drag has them. ⇧: ten times finer.")
        .when("⌥ is read every frame"),
    on(&[STEP], Click, ANY, "On the press: puts a tap there, at 70 % in the middle, as one undo step.")
        .when("A step of the pattern with no tap; the steps past the Steps row are not drawn"),
    on(&[TAP], Click, COARSE, "On release, when it was not dragged: takes the tap away, as one undo step.")
        .when("Anywhere in the step's cell"),
    on(&[TAP], Click, FINE, "On the press: moves the tap to the next side, middle, left, right and round, as one undo step."),
    on(&[TAP], Drag, COARSE, "Sets the tap's level, its bar's end following the pointer: up for a tap in the middle or to the left, down for one to the right. One undo step when let go, written as automation where the step has a lane that plays. ⇧ (read every frame): ten times finer.")
        .when("From 1 % to 100 %: a drag never takes the tap away")
        .cursor("ResizeVertical"),
    on(&[ANALYSER], Click, ANY, "Lets go the peaks the analyser holds, on the press.")
        .when("Anywhere in the picture"),
    on(&[LOUDNESS_RESET], Click, ANY, "Starts the loudness meter's reading anew, on the press."),
    on(&[CONVOLUTION], Drop, ANY, "Takes the first WAV file dropped as the convolution's response (Response: File), an undo step. Another kind of file is refused with a message, and is not imported as a track."),
    on(&[AMP], Drop, ANY, "Takes the first .nam file dropped as the amp's capture (Model: Capture), an undo step. Another kind of file is refused with a message, and is not imported as a track."),
    on(&[SAMPLER], Drop, ANY, "Takes the first file dropped as the sound the Sampler plays (any sound file Moody reads), an undo step. It is not imported as a track."),
    on(&[PAD], Click, ANY, "On the press: selects the pad, whose values the rows below then show, and sounds its key through the track.")
        .when("An empty pad too, which sounds nothing"),
    on(&[PAD], Drop, ANY, "Puts the first sound file dropped on the pad, an undo step; on an empty pad, several files fill it and the empty pads after it, one undo step. Nothing is imported as a track."),
    on(&[PAD], Right, ANY, "Selects the pad and opens its menu: its sound (a voice of the Moody kit, or none), rename it, its key, its choke group, play it on a track of its own or in the kit again, empty it; and load a whole kit into the machine."),
    on(&[PAD_TOOL], Click, ANY, "On the press, for the selected pad: Sound… asks in the palette for a sound one of Moody's kits makes; Sample… opens the system's chooser for a sound file (where there is none, a message says to drop it on the pad); Record… records the device's first inputs, and Stop puts the take on the pad, an undo step; Own track plays the pad on a new track that hears the kit's MIDI, Back to kit removes it again, an undo step each."),
    on(&[PIANO_KEY], Click, ANY, "On the press: plays the key on the Piano's track until it is let go, softest pressed at the top of the key and loudest at its front. While Moody records it is recorded on that track, armed or not; stopped, it only sounds.")
        .when("In the detail column or the Piano's window"),
    on(&[PIANO_KEY], Drag, ANY, "A glissando: each key the pointer passes is played at an even velocity as the one before is let go; recorded as a key pressed is."),
    on(&[PIANO_PEDAL], Click, ANY, "On the press: holds the pedal down on the Piano's track (Soft is CC 67, Sostenuto CC 66, Sustain CC 64) until it is let go; a quick click leaves it down until the next press on it. Recorded as a key is."),
    nothing(&[PIANO_PEDAL], Drag, ANY, "the pedal stays down until it is let go"),
    nothing(&[PIANO_KEY, PIANO_PEDAL], Double, ANY, "each press plays: two presses are two notes"),
    on(&[PIANO_KEY, PIANO_PEDAL], Escape, ANY, "Lets the key or the pedal go, as letting go of the button does."),
    on(&[PIANO_PRESET], Click, ANY, "On the press: sets every row of the Piano to the preset's values, one undo step. The preset is lit, with a dot after its name once a row is changed."),
    on(&[SAMPLER_KEY], Click, ANY, "On the press: sounds the key through the Sampler's track for a moment, as a note clicked in the Editor is heard. Nothing is recorded."),
    on(&[CONVOLUTION, CAB, AMP, SAMPLER], Click, ANY, "Opens the system's chooser for the file it plays (a WAV for the convolution and the cab, a .nam for the amp, a sound file for the Sampler), on the press; what is chosen is taken as a dropped file is, an undo step. Where there is no chooser, a message says to drop the file there.")
        .when("In the detail column, an fx's window, or under a pedal board for its node"),
    on(&[CAB], Drop, ANY, "Takes the first WAV file dropped as the cab's Response A (File), an undo step: a cab IR from a pack. Another kind of file is refused with a message, and is not imported as a track."),
    // Escape while the button is down.
    on(&[MUTE, SOLO, ARM], Escape, ANY, "Takes the press and its swipe back: every switch is as it was and there is no undo step."),
    on(PREVIEWED, Escape, ANY, "Takes the drag back: the value is what it was and there is no undo step. The button may stay down without the drag starting again."),
    on(&[PLUGIN_ROW], Escape, ANY, "Puts the parameter back to its value at the press, and ends the drag."),
    on(&[FX_NAME], Escape, ANY, "Ends the drag: the fx stays where it is, and letting go opens nothing."),
    on(CHOOSERS, Escape, ANY, "Takes the press back: letting go over the row opens nothing."),
    on(&[MONITOR_FADER], Escape, ANY, "Takes the drag back: the monitor level is what it was at the press."),
    on(&[LEVEL], Escape, ANY, "Leaves the typing the press began: the level is what it was."),
    on(&[FILTER], Escape, ANY, "Leaves the filter the press began typing in, keeping its text."),
    on(OVER, Escape, ANY, "As Escape with no button down, since the press is over: closes the detail column when an fx is open in it; else deselects all, or clears the range when nothing is selected."),
    // A pedal board: in the detail column the values shown on its face, in its window its graph.
    on(&[BOARD_MARK], Click, ANY, "Shows the row's value on the board's face, in the mixer's detail column for the board, or takes it off, on the press: one undo step. Eight at most.")
        .when("Full while it is shown"),
    on(&[BOARD_VALUE], Right, ANY, "Opens the menu of that value: Control by MIDI… (the next controller moved or note struck plays it; Escape stops waiting), its MIDI range, untie it, show it on the board's face or name it there.")
        .when("A row of a pedal board's window or of its face in the detail column, or a node's light (its on and off)"),
    on(&[BOARD_OPEN], Click, ANY, "Opens the pedal board's window, or brings it to the front, on the press; the column stays."),
    // A pedal board's window: its graph above the selected node's rows.
    on(&[BOARD_NODE], Click, ANY, "On release, when it was not dragged: selects the node, and its rows are shown under the board (In's and Out's their own).")
        .when("A plug-in node has no rows here yet"),
    on(&[BOARD_NODE], Double, ANY, "On a plug-in's node: opens the plug-in's own editor window. On another node it is two clicks.")
        .when("Second press within 0.5 s on the same node"),
    nothing(&[BOARD_OUTPUT, BOARD_INPUT], Double, ANY, "two presses: each starts a cable"),
    on(&[BOARD_NODE], Drag, ANY, "Moves the node on a grid of 8, its cables following; one undo step when let go, and it is selected. In and Out stay at the board's ends.")
        .cursor("Grab"),
    on(&[BOARD_LIGHT], Click, ANY, "Switches the node on or off, on the press, as one undo step: off, its sound goes past it held back as long as the node would.")
        .when("Split and Mix have no light"),
    on(&[BOARD_OUTPUT], Drag, ANY, "Draws a cable from the output; let go on an input, or on a node's box (its first free input), it joins them as one undo step. Let go on the ground or a cable: opens the palette, and the fx chosen goes there with the cable into it, one undo step. A cable that would go round in a loop is refused with a message. An output can feed many inputs.")
        .cursor("Crosshair"),
    on(&[BOARD_INPUT], Drag, ANY, "Pulls the last cable plugged into the input off it: let go on another input or a node's box, it is plugged in there; let go anywhere else, it is taken away. One undo step either way, none when let go where it was.")
        .when("An input with a cable in it")
        .cursor("Crosshair"),
    nothing(&[BOARD_OUTPUT, BOARD_INPUT], Click, ANY, "a port is wired by a drag; its node is selected by a click on the box"),
    on(&[BOARD_BUTTON], Click, ANY, "On the press. Fit: zooms and moves the view so the whole graph shows, at most as large as it first opens. + Add: opens the palette to choose an fx, which goes after the selected node in its cable out. Split: a Split goes there. Mix: a Mix goes before the selected node, in its cable in. Each one undo step, placed in a free spot of the grid. Remove: takes the selected node away, its way kept whole, one undo step; In and Out stay."),
    on(&[BOARD_CONTROL_OUT], Drag, ANY, "Draws a control cable from the ◆: let go on a node's ◆ in, it moves that value at 50 %; let go on a node's box, the palette chooses which of its values it moves. One undo step. A cable that would go round in a loop is refused with a message.")
        .cursor("Crosshair"),
    on(&[BOARD_CONTROL_IN], Drag, ANY, "Pulls the last control cable onto that value off: let go anywhere but there, it is taken away, one undo step; let go there, nothing changes.")
        .cursor("Crosshair"),
    on(&[BOARD_MIDI_PORT], Drag, ANY, "From a MIDI out ■: draws a MIDI cable; let go on a node that takes MIDI (its ■ or its box), they are joined, one undo step. From a MIDI in ■: pulls its last MIDI cable off, and let go anywhere but there it is taken away.")
        .cursor("Crosshair"),
    nothing(&[BOARD_CONTROL_OUT, BOARD_CONTROL_IN, BOARD_MIDI_PORT], Click, ANY, "a port is wired by a drag; its node is selected by a click on the box"),
    nothing(&[BOARD_CONTROL_OUT, BOARD_CONTROL_IN, BOARD_MIDI_PORT], Double, ANY, "two presses: each starts a cable"),
    on(&[BOARD_CONTROL_CABLE, BOARD_MIDI_CABLE], Click, ANY, "Selects the cable, on the press: it is drawn thicker, and Backspace or Delete then takes it away as one undo step. A press anywhere else lets go of it.")
        .when("The cable passes within 7 points of the press; a node's box and its ports come first"),
    on(&[BOARD_CONTROL_CABLE], Drag, ANY, "Sets the cable's amount, from −100 % to 100 %: up is more, 100 points a whole range; the cable shows it as it goes, and it is one undo step when let go.")
        .cursor("ResizeVertical"),
    nothing(&[BOARD_MIDI_CABLE], Drag, ANY, "a MIDI cable has no amount"),
    nothing(&[BOARD_CONTROL_CABLE, BOARD_MIDI_CABLE], Double, ANY, "two clicks: no fx goes into a control or MIDI cable"),
    on(&[BOARD_NODE, BOARD_OUTPUT, BOARD_INPUT, BOARD_GROUND, BOARD_CONTROL_OUT, BOARD_CONTROL_IN, BOARD_MIDI_PORT, BOARD_CONTROL_CABLE], Escape, ANY, "Takes the drag back: the node stays where it was, the cable is as it was, or the view is where it was."),
    on(&[BOARD_GROUND], Click, ANY, "Lets go of the selected cable."),
    on(&[BOARD_GROUND], Drag, ANY, "Moves the view of the graph with the pointer; not an undo step.").cursor("Grab"),
    on(GRAPH, Wheel, ANY, "Moves the view of the graph; with ⌘ zooms it about the pointer, from 40 % to 200 %. Not an undo step."),
    on(GRAPH, Pinch, ANY, "Zooms the view of the graph about the pointer, from 40 % to 200 %."),
    nothing(&[BOARD_HELP], Click, ANY, "the ? says how the board is played while the pointer is on it"),
    on(&[BOARD_HELP], Hover, ANY, "Shows how the board is played, over the graph."),
    on(&[BOARD_GROUND], Double, ANY, "Opens the palette to choose an fx, built-in or plug-in, placed where the board was pressed, on the grid, joined to nothing. One undo step.")
        .when("Second press within 0.5 s on the ground"),
    on(&[BOARD_CABLE], Click, ANY, "Selects the cable, on the press: it is drawn thicker, and Backspace or Delete then takes it away as one undo step. A press anywhere else lets go of it.")
        .when("The cable passes within 7 points of the press; a node's box and its ports come first"),
    on(&[BOARD_CABLE], Double, ANY, "Opens the palette to choose an fx, which goes into the cable where it was pressed, on the grid. One undo step.")
        .when("Second press within 0.5 s on a cable"),
    nothing(&[BOARD_MARK, BOARD_BUTTON, BOARD_HELP], Wheel, ANY, "the line under the graph does not scroll"),
    // The plug-in picker.
    nothing(&[PICKER], Click, ANY, "there is no picker of its own: the + rows open the palette, with Moody's built-ins, then the effects by name with vendor and format, then the instruments, and its gestures are the palette's"),
    // Typed values. A press outside a field goes on to its own place, which claims it.
    on(&[OUTSIDE_FIELD], Click, ANY, "Sets what was typed, and the press goes on to what is under it.")
        .when("A level or a parameter's value in the mixer, the name of a track or a take, a value of a global lane"),
    on(&[OUTSIDE_FIELD], Right, ANY, "Sets what was typed, and opens the menu of what is under the pointer."),
    on(&[FIELD], Click, ANY, "On a level being typed under a fader: the typing starts anew from the level as it is, its text selected, and what was typed is dropped.")
        .when("The caret is not placed by the pointer in any field"),
    nothing(&[FIELD], Drag, ANY, "a field is a line of text changed by keys only: values are dragged on controls of their own (pan, faders, rows of parameters, a tempo point)"),
];
