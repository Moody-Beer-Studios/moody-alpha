//! The list the io button of a track's header opens (`iolist.rs`): the track's input, what
//! it gets, its sends and its output. It lies over the window as the fx list does: a press
//! beside it closes it and goes on to what it lands on.

use super::Kind::{Click, Double, Drag, Escape, Hover, Right};
use super::{ALT, CMD, CTRL, Gesture, Keys, Place, SHIFT, Zone, nothing, on};

const Z: Zone = Zone::IoList;
pub(crate) const IOLIST_INPUT: Place = Place(Z, "The input's line");
pub(crate) const IOLIST_INPUT_CHOICE: Place = Place(Z, "Line of the choice of inputs");
pub(crate) const IOLIST_SEND_DOT: Place = Place(Z, "Dot before a send");
pub(crate) const IOLIST_SEND_NAME: Place = Place(Z, "Where a send goes");
pub(crate) const IOLIST_SEND_LEVEL: Place = Place(Z, "Level block of a send");
pub(crate) const IOLIST_SEND_REMOVE: Place = Place(Z, "Cross at the end of a send's line");
pub(crate) const IOLIST_ADD: Place = Place(Z, "The line Add a send");
pub(crate) const IOLIST_DEST: Place = Place(Z, "Line of a track a send can go to");
pub(crate) const IOLIST_FORMAT: Place = Place(Z, "Format button in the heading");
pub(crate) const IOLIST_PHASE: Place = Place(Z, "Polarity button in the heading");
pub(crate) const IOLIST_OUT: Place = Place(Z, "Where the track plays to");
pub(crate) const IOLIST_LEVEL: Place = Place(Z, "The track's own level block");
pub(crate) const IOLIST_REST: Place = Place(Z, "Io list elsewhere");
pub(crate) const IOLIST_FROZEN: Place = Place(Z, "Line of a frozen track that is in its files");

/// The two kinds of level block.
const LEVELS: &[Place] = &[IOLIST_SEND_LEVEL, IOLIST_LEVEL];
/// Where a press acts at once or does nothing: nothing is held that Escape could let go.
const ACTED: &[Place] = &[
    IOLIST_INPUT,
    IOLIST_INPUT_CHOICE,
    IOLIST_SEND_DOT,
    IOLIST_SEND_NAME,
    IOLIST_SEND_REMOVE,
    IOLIST_ADD,
    IOLIST_DEST,
    IOLIST_FORMAT,
    IOLIST_PHASE,
    IOLIST_OUT,
    IOLIST_REST,
    IOLIST_FROZEN,
];
const ALL: &[Place] = &[
    IOLIST_INPUT,
    IOLIST_INPUT_CHOICE,
    IOLIST_SEND_DOT,
    IOLIST_SEND_NAME,
    IOLIST_SEND_LEVEL,
    IOLIST_SEND_REMOVE,
    IOLIST_ADD,
    IOLIST_DEST,
    IOLIST_FORMAT,
    IOLIST_PHASE,
    IOLIST_OUT,
    IOLIST_LEVEL,
    IOLIST_REST,
    IOLIST_FROZEN,
];

const PLAIN: Keys = Keys::PLAIN.free(CMD | ALT | CTRL);
const FINE: Keys = Keys::held(SHIFT).free(CMD | ALT | CTRL);

pub(crate) const LINES: &[Gesture] = &[
    // The input.
    on(&[IOLIST_INPUT], Click, Keys::ANY, "Opens the choice of inputs under the line, or closes it: No input, then the device's inputs, or on a track that takes MIDI the ports it can hear. A track with no input is given one again here. On the press; the list stays open.")
        .when("First line, under In; not on a click track. Red and marked 'armed' while the track is armed"),
    on(&[IOLIST_INPUT_CHOICE], Click, Keys::ANY, "Gives the track that input, or none (No input: no R, no input in its header, nothing recorded on it), as one undo step, selects it alone and closes the list. On the press.")
        .when("While the choice is open; the input it has is in the accent and ticked"),
    // The sends.
    on(&[IOLIST_SEND_DOT], Click, Keys::ANY, "Switches that send off, or back on, as one undo step. On the press; the list stays open.")
        .when("Full while the send is on; a ring while it is off, its name struck through and its level dim. On a track inside a frozen folder only the dot of a send that leaves the folder"),
    nothing(&[IOLIST_SEND_NAME], Click, Keys::ANY, "the name only says where the send goes; the press stays the list's"),
    on(&[IOLIST_SEND_NAME, IOLIST_OUT], Hover, Keys::ANY, "The name goes amber and the header of the track it goes to is outlined in amber.")
        .when("A send's target; the folder a track plays through. A top-level track's output outlines nothing"),
    on(&[IOLIST_SEND_LEVEL], Drag, PLAIN, "Sets the level of that send, as one undo step, to a tenth of a dB: right is louder, on the level block's law over its 96 points, measured from the press; written to its automation lane when that is being written.")
        .when("After the send's name: a level block as the track's own, its fill what the send passes on. On a track inside a frozen folder only the level of a send that leaves the folder")
        .cursor("ResizeHorizontal"),
    on(&[IOLIST_LEVEL], Drag, PLAIN, "Sets the volume of the track, which becomes the selection, as one undo step, to a tenth of a dB: the same value as the level block of its header, dragged the same way.")
        .when("At the end of the output's line")
        .cursor("ResizeHorizontal"),
    on(LEVELS, Drag, FINE, "Ten times finer. ⇧ is read every frame: what was dragged before it went down or up stays."),
    on(&[IOLIST_SEND_LEVEL], Double, Keys::ANY, "Puts the level of that send back to 0 dB, at the second press.")
        .when("Two presses within 0.5 s; one that moved more than 2 points is not the first of two"),
    on(&[IOLIST_LEVEL], Double, Keys::ANY, "Puts the volume of the track, which becomes the selection, back to 0 dB, at the second press.")
        .when("Two presses within 0.5 s; one that moved more than 2 points is not the first of two"),
    nothing(LEVELS, Click, Keys::ANY, "a single click changes nothing"),
    on(LEVELS, Escape, Keys::ANY, "Puts the level back where it was and ends the drag; the list stays open."),
    on(LEVELS, Hover, Keys::ANY, "The level is written in the block (−9.0); also while it is dragged.")
        .cursor("ResizeHorizontal"),
    on(&[IOLIST_SEND_REMOVE], Click, Keys::ANY, "Removes that send, and its automation with it, as one undo step. On the press; the list stays open.")
        .when("Drawn while the pointer is on the line"),
    on(&[IOLIST_ADD], Click, Keys::ANY, "Lists in its place the tracks a send can go to: every track but the track itself, one whose signal comes back to it, a folder it plays through already and one it sends to already. On the press.")
        .when("Under the sends"),
    on(&[IOLIST_DEST], Click, Keys::ANY, "Adds a send to that track at 0 dB, after the fader, as one undo step; the track becomes the selection and 'Add a send' comes back. On the press; the list stays open."),
    // The output.
    on(&[IOLIST_FORMAT], Click, Keys::ANY, "Switches the track between mono and stereo, as one undo step; the track becomes the selection. On the press; the list stays open.")
        .when("In the heading, at its right, before the polarity: one ring for mono, two for stereo. At half strength on a frozen track, where the press does nothing"),
    on(&[IOLIST_PHASE], Click, Keys::ANY, "Inverts the polarity of the track, or puts it back, as one undo step; the track becomes the selection. On the press.")
        .when("Last in the heading; in the accent while inverted. At half strength on a frozen track, where the press does nothing"),
    on(&[IOLIST_OUT], Click, Keys::ANY, "On a top-level track: closes the list and asks in the palette for the device outputs the track plays to, or the master. On a track in a folder nothing: it plays through the folder.")
        .when("'→ Master', the outputs of its own, or the folder's name"),
    nothing(&[IOLIST_REST], Click, Keys::ANY, "the heading, the words and what the track gets only say; the press stays the list's. A press beside the list closes it and goes to what it lands on"),
    nothing(&[IOLIST_FROZEN], Click, Keys::ANY, "on a track inside a frozen folder its input, its format, its polarity, its own level, its output, Add a send and the sends to tracks of the same folder are in the folder's files: the press stays the list's and the status line says where to unfreeze. The dot and the level of a send that leaves the folder act as ever. On a track that is itself frozen its format and its polarity are in its file: the press does nothing and the status line says to unfreeze it"),
    // What holds for all of them.
    on(ACTED, Escape, Keys::ANY, "Takes nothing back, as the press has acted or does nothing: Escape closes the list."),
    nothing(ALL, Right, Keys::ANY, "the right button is not read there; it goes no further"),
];
