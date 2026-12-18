//! The ruler and the lanes above the tracks: Tempo, Signature, Key and Sections.

use super::Kind::{Click, Double, Drag, Escape};
use super::{ALT, CMD, CTRL, Gesture, Keys, Place, SHIFT, Zone, nothing, on};

const Z: Zone = Zone::Ruler;
pub(crate) const UPPER: Place = Place(Z, "Ruler, upper half");
pub(crate) const LOWER: Place = Place(Z, "Ruler, lower half");
pub(crate) const BAND: Place = Place(Z, "Range band in the ruler");
pub(crate) const FLAG: Place = Place(Z, "Range edge flag in the ruler");
pub(crate) const SECTION: Place = Place(Z, "Sections lane: section body");
pub(crate) const SECTION_EDGE: Place = Place(Z, "Sections lane: section edge");
pub(crate) const MARKER: Place = Place(Z, "Sections lane: marker");
pub(crate) const SECTIONS_EMPTY: Place = Place(Z, "Sections lane: empty");
pub(crate) const SECTION_PIN: Place = Place(Z, "Sections lane: comment's pin at a section's end");
pub(crate) const COMMENT_PIN: Place = Place(Z, "Comments lane: comment's pin on a bar or a stretch");
pub(crate) const COMMENTS_EMPTY: Place = Place(Z, "Comments lane: empty");
pub(crate) const SIGNATURE: Place = Place(Z, "Signature lane: signature");
pub(crate) const SIGNATURES_EMPTY: Place = Place(Z, "Signature lane: empty");
pub(crate) const KEY: Place = Place(Z, "Key lane: key change");
pub(crate) const KEYS_EMPTY: Place = Place(Z, "Key lane: empty");
pub(crate) const TEMPO_POINT: Place = Place(Z, "Tempo lane: tempo point");
pub(crate) const TEMPO_EMPTY: Place = Place(Z, "Tempo lane: empty");
pub(crate) const TEMPO_FIELD: Place = Place(Z, "Tempo being typed in its lane");
pub(crate) const LANE_FIELD: Place = Place(Z, "Name, signature or key being typed in its lane");
pub(crate) const TEMPO_GRIP: Place = Place(Z, "Tempo label lower edge");
pub(crate) const LABELS: Place = Place(Z, "Labels left of the ruler and its lanes");
pub(crate) const LANE_EYE: Place = Place(Z, "Eye on a global lane's label");
pub(crate) const HIDDEN_LANES: Place = Place(Z, "Corner saying how many global lanes are hidden");

/// Empty lane space.
const EMPTY: &[Place] = &[SECTIONS_EMPTY, COMMENTS_EMPTY, SIGNATURES_EMPTY, KEYS_EMPTY];
const EMPTIES: &[Place] = &[SECTIONS_EMPTY, COMMENTS_EMPTY, SIGNATURES_EMPTY, KEYS_EMPTY, TEMPO_EMPTY];

const NO_ALT: Keys = Keys::PLAIN.free(CMD | SHIFT | CTRL);
const WITH_ALT: Keys = Keys::held(ALT).free(CMD | SHIFT | CTRL);
const AS_NO_BUTTON: &str = "What Escape does with no button down: deselects all, or clears the range when nothing is selected.";

pub(crate) const LINES: &[Gesture] = &[
    // The ruler.
    on(&[UPPER], Click, Keys::ANY, "Places the playhead at the snapped time, at the press. ⌘: not snapped.")
        .when("The top 14 points of the ruler, right of the labels"),
    nothing(&[UPPER], Drag, Keys::ANY, "the upper half only places the playhead: no scrub and no range"),
    on(&[UPPER], Click, Keys::held(ALT), "Held, plays the whole mix from the pointer, snapped as the playhead is; let go, the transport is as it was, stopped or playing, and the playhead where it was.")
        .when("⌥ alone at the press"),
    on(&[UPPER], Drag, Keys::held(ALT), "Starts again from the pointer each time it has gone 4 points sideways; let go, as the ⌥-click."),
    on(&[LOWER], Click, Keys::ANY, "Places the playhead on the grid, at the press. ⌘: not snapped.")
        .when("The lower 14 points, beside the range's band and flags"),
    on(&[LOWER], Drag, Keys::ANY, "Places the playhead at the press and draws the time range from there to the pointer, both ends snapped to the grid; with the pointer down on a track, the end is drawn to the edges of that track's items within reach. The view scrolls along time at the lanes' edges. ⌘, read every frame: not snapped.")
        .when("Starts after 3 points"),
    on(&[BAND], Click, Keys::ANY, "Turns the range off, of which a faint outline stays, or on again, when let go; the playhead stays.")
        .when("The lower half of the ruler between the range's ends, or those of the range that was turned off"),
    on(&[BAND], Drag, Keys::ANY, "Draws a new range from the press to the pointer, snapped as a drag in the lower half is; the playhead stays. ⌘: not snapped.")
        .when("Starts after 3 points"),
    on(&[FLAG], Drag, Keys::ANY, "Moves that edge of the range, snapped to the grid, or to the edges of the items of the track the pointer is down on; the far edge and the playhead stay. ⌘: not snapped.")
        .when("Within 6 points of an edge of the range, in the lower half of the ruler; the nearer flag where both are in reach. It wins over the band and over placing the playhead")
        .cursor("ResizeHorizontal"),
    nothing(&[FLAG], Click, Keys::ANY, "a press on a flag that is let go where it was leaves the range and the playhead"),
    on(&[LOWER, BAND, FLAG], Escape, Keys::ANY, "Puts the range back as it was before the drag, and ends the drag."),
    on(&[UPPER], Escape, Keys::ANY, AS_NO_BUTTON),
    // Sections and markers.
    on(&[SECTION, SECTION_EDGE], Click, Keys::ANY, "Picks the section, at the press: Backspace and Delete then remove it. The playhead stays.")
        .when("A section is hit 2 points beyond its top and bottom; markers are found before the section under them"),
    on(&[SECTION, SECTION_EDGE], Double, NO_ALT, "Sets the time range to the section, at the second press.")
        .when("In all these lanes a double click is two presses of the same thing within 6 points and 0.5 s, and the playhead goes back to where the first found it"),
    on(&[SECTION, SECTION_EDGE], Double, WITH_ALT, "Opens the section's name for editing in place.")
        .when("⌥ at the second press"),
    on(&[SECTION], Drag, NO_ALT, "Moves the section with its time, everything in it on all tracks, to where a line shows it will land: an edge of another section when the pointer is over one or within 16 points of an edge, else the snapped time under it (⌘: not snapped). It goes there when let go.")
        .when("Starts after 3 points. The view scrolls along time at the lanes' edges")
        .cursor("Grab"),
    on(&[SECTION], Drag, WITH_ALT, "Places a copy of the section and its time where it is let go; the line says '+' and its name.")
        .when("⌥ is read at the press only"),
    on(&[SECTION_EDGE], Drag, Keys::ANY, "Resizes the section from that edge, snapped to the grid, item edges and the edges of other sections, as one undo step. ⌘: not snapped.")
        .when("Within 6 points of an end of a section at least 14 points wide")
        .cursor("ResizeHorizontal"),
    on(&[SECTION], Escape, Keys::ANY, "A section being dragged stays where it is and the drag is over. Before the drag has started: what Escape does with no button down."),
    on(&[MARKER], Click, Keys::ANY, "Picks the marker, at the press, and places the playhead at the snapped time when let go. ⌘ at the press: not snapped.")
        .when("Its flag, as wide as its name in the top 12 points, or its pole, 7 points wide down the lane"),
    on(&[MARKER], Double, Keys::ANY, "Opens the marker's name for editing in place."),
    on(&[MARKER], Drag, Keys::ANY, "Moves the marker in time, snapped to the grid and pulled to the edges of items and sections, as one undo step. ⌘: not snapped; ⌥ changes nothing.")
        .when("Starts after 3 points")
        .cursor("Grab"),
    on(&[SECTIONS_EMPTY], Double, Keys::ANY, "Adds a section at the bar under the pointer and picks it."),
    // Signatures, key changes and tempo points.
    on(&[SIGNATURE, KEY], Click, Keys::ANY, "Picks it, at the press (Backspace removes it), and places the playhead at the snapped time when let go. ⌘ at the press: not snapped.")
        .when("Hit by its label"),
    on(&[TEMPO_POINT], Click, Keys::ANY, "Picks the point, at the press (Backspace removes it; taps on the top bar's tempo then set it), and places the playhead at the snapped time when let go.")
        .when("Hit by its label and by 10 × 10 points around its dot"),
    on(&[TEMPO_POINT], Click, WITH_ALT, "Takes the point round, at the press: step, ramp per second, ramp per beat. The playhead stays, and no drag or double click follows."),
    on(&[SIGNATURE, KEY], Double, Keys::ANY, "Opens it for typing in place: a signature as 6/8 or 6 8, a key as a root and a scale (A minor)."),
    on(&[TEMPO_POINT], Double, NO_ALT, "Opens the point's tempo for typing in place."),
    on(&[SIGNATURE, KEY], Drag, NO_ALT, "Carries it to the nearest bar that has none, as one undo step.")
        .when("Starts after 3 points. The first signature cannot be moved: a drag on it does nothing")
        .cursor("Grab"),
    on(&[SIGNATURE, KEY], Drag, WITH_ALT, "Carries a copy of it to the nearest bar that has none; the first signature can be copied.")
        .when("⌥ is read at the press only"),
    on(&[TEMPO_POINT], Drag, Keys::ANY, "Sideways moves the point to another bar that has none, up and down changes its tempo by 0.5 bpm a point, as one undo step. The first point keeps its place in time.")
        .when("Starts after 3 points")
        .cursor("Grab"),
    on(&[SECTION_EDGE, MARKER, SIGNATURE, KEY, TEMPO_POINT], Escape, Keys::ANY, "Takes the drag back: nothing is changed, and the drag does not start again. Before the drag has started: what Escape does with no button down."),
    // Empty space in these lanes.
    on(EMPTY, Click, Keys::ANY, "Places the playhead at the snapped time when let go, and unpicks what was picked. ⌘ at the press: not snapped.")
        .when("Also when the pointer moved meanwhile: nothing is dragged from here"),
    on(&[TEMPO_EMPTY], Click, NO_ALT, "Places the playhead at the snapped time when let go, and unpicks what was picked. ⌘ at the press: not snapped."),
    on(&[TEMPO_EMPTY], Click, WITH_ALT, "Adds a tempo point at the bar nearest the pointer, at the tempo of the pointer's height, at the press; the playhead stays.")
        .when("⌥ at the press: the pencil"),
    on(&[SIGNATURES_EMPTY, KEYS_EMPTY], Double, Keys::ANY, "Opens a field at the bar under the pointer to type a new signature or key change."),
    on(&[COMMENTS_EMPTY], Double, Keys::ANY, "Opens a new comment there: on the range when the place is in it, else on that place, snapped as the playhead is (⌘ at the press: not snapped). The playhead goes back to where the first click found it. Nothing is kept until the first message is sent."),
    // A comment's pin in the global lanes (`comments.rs`).
    on(&[COMMENT_PIN, SECTION_PIN], Click, Keys::ANY, "Opens its conversation under the pin, at the press: it picks nothing and leaves the playhead where it is."),
    nothing(&[COMMENT_PIN, SECTION_PIN], Drag, Keys::ANY, "the press is the pin's: a drag from it moves no section and draws nothing"),
    on(&[TEMPO_EMPTY], Double, Keys::ANY, "Adds a tempo point at the bar under the pointer with the tempo in force there, and picks it."),
    nothing(EMPTIES, Drag, Keys::ANY, "nothing is there to take hold of: the press stays a click"),
    on(EMPTIES, Escape, Keys::ANY, AS_NO_BUTTON),
    // A value being typed.
    on(&[TEMPO_FIELD], Click, Keys::ANY, "A tap: from the second tap of a run the point's tempo follows the taps' pace, and the field shows it.")
        .when("A run ends after 2 s without a tap, and is one undo step. A press anywhere else keeps what was typed, and then does what it does anyway"),
    nothing(&[LANE_FIELD], Click, Keys::ANY, "a press in the text being typed is left to the text and does nothing"),
    // The labels, and the lower edge of the Tempo lane's.
    on(&[TEMPO_GRIP], Drag, Keys::ANY, "Sets the height of the Tempo lane, 20 to 240 points.")
        .when("The lowest 4 points of the Tempo lane's label, not along the lane")
        .cursor("ResizeVertical"),
    on(&[TEMPO_GRIP], Double, Keys::ANY, "Puts the Tempo lane back to its default height, at the second press.")
        .when("Second press within 0.5 s"),
    nothing(&[TEMPO_GRIP], Click, Keys::ANY, "a press on the edge that is let go where it was leaves the height"),
    on(&[TEMPO_GRIP], Escape, Keys::ANY, "Puts the Tempo lane back to the height it had at the press."),
    on(&[LANE_EYE], Click, Keys::ANY, "Hides that lane, at the press: the lanes under it and the tracks move up. Its signature or tempo changes stay in sight in the ruler.")
        .when("Drawn while the pointer is on the lane's label, at its right end"),
    on(&[HIDDEN_LANES], Click, Keys::ANY, "Lists the four global lanes, a tick by each that is shown, and ⌃G, at the press: a line shows or hides its lane.")
        .when("Left of the ruler, above the headers, while a lane is hidden; it says how many are"),
    nothing(&[LABELS], Click, Keys::ANY, "the labels of the ruler and of its lanes are only read"),
    nothing(&[LABELS], Drag, Keys::ANY, "the labels of the ruler and of its lanes are only read"),
    on(&[LABELS, LANE_EYE, HIDDEN_LANES], Escape, Keys::ANY, AS_NO_BUTTON),
];
