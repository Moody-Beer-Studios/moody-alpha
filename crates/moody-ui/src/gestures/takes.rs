//! Take lanes: a take's row under its track, its header, and the cut between two pieces in the own row of a track with takes.
//!
//! What is not here is in the lanes' lines: empty space in a take's row or the "New take"
//! row is empty lane space (`lanes::EMPTY`), and a piece in the own row of a track with
//! takes is an item there. Files dropped on a take's row land on its track
//! (`lanes::LANE_ROW`).

use super::Kind::{Click, Double, Drag, Escape, Hover};
use super::{ALT, CMD, CTRL, Gesture, Keys, Place, SHIFT, Zone, nothing, on};

const Z: Zone = Zone::TakeLanes;
pub(crate) const TAKE_BODY: Place = Place(Z, "Take body");
pub(crate) const TAKE_EDGE: Place = Place(Z, "Take edge");
pub(crate) const TAKE_FADE: Place = Place(Z, "Take fade corner");
pub(crate) const TAKE_GAIN: Place = Place(Z, "Take gain handle");
pub(crate) const ROW_EMPTY: Place = Place(Z, "Empty space in a take's row");
pub(crate) const CUT: Place = Place(Z, "Cut between two pieces in the track's own row");
pub(crate) const DISCLOSURE: Place = Place(Z, "Takes control in a track's header");
pub(crate) const LANE_NAME: Place = Place(Z, "Take row's name");
pub(crate) const LANE_SOLO: Place = Place(Z, "Take row's S button");
pub(crate) const LANE_HEAD: Place = Place(Z, "Rest of a take row's header");
pub(crate) const NEW_HEAD: Place = Place(Z, "New take row's header");
pub(crate) const LANE_EDGE: Place = Place(Z, "Take row's lower edge");

/// Every zone of a take.
const TAKE: &[Place] = &[TAKE_BODY, TAKE_EDGE, TAKE_FADE, TAKE_GAIN];
/// Those a click on which selects it alone.
const TAKE_BUT_GAIN: &[Place] = &[TAKE_BODY, TAKE_EDGE, TAKE_FADE];
/// Where a swipe can begin.
/// The header of a take's row and of the empty one under them.
const HEADS: &[Place] = &[LANE_NAME, LANE_SOLO, LANE_HEAD, NEW_HEAD];

const PLAIN: Keys = Keys::PLAIN;
/// Whatever is down but `⌥`.
const NOT_ALT: Keys = Keys::PLAIN.free(CMD | SHIFT | CTRL);

pub(crate) const LINES: &[Gesture] = &[
    // A take.
    on(TAKE_BUT_GAIN, Click, PLAIN.free(CTRL), "Selects only this take: at the press when it was not selected or was pressed on an edge or a fade corner, on release when its body was one of several selected.")
        .when("The last take of the row under the pointer"),
    on(&[TAKE_GAIN], Click, PLAIN.free(CTRL), "Selects the take alone when it was not selected; one of several selected leaves the selection as it is.")
        .cursor("ResizeVertical"),
    on(TAKE, Click, Keys::held(ALT).free(CTRL), "Chooses the take, and selects it alone: it plays over its own length, or, playing already, is glued to the pieces beside it that carry on.")
        .when("On release, the pointer within 3 points of the press; a drag from the body copies instead"),
    on(TAKE, Click, Keys::held(CMD).free(ALT), "Toggles the take in the selection: added at the press, taken out on release when it was in it."),
    on(TAKE, Click, Keys::held(SHIFT).free(CMD | ALT | CTRL), "Toggles the take in the selection at once, on the press. No drag can follow."),
    nothing(TAKE, Click, Keys::held(CTRL), "⌃ alone is a right click: the menu opens on release. The press has selected the take as a plain press does"),
    on(&[TAKE_BODY, TAKE_EDGE], Double, PLAIN.free(CMD | CTRL), "Opens the Editor on the take: a MIDI take in its piano roll or drum grid, an audio take in the view last used on its track (Waveform the first time).")
        .when("Second click within 0.5 s on the same take"),
    on(&[TAKE_FADE], Double, PLAIN.free(CMD | CTRL), "Cycles the fade's shape to the next one, as one undo step, selects only this take and opens the Editor on it as well.")
        .when("The fade has a length"),
    on(&[TAKE_GAIN], Double, PLAIN.free(CMD | CTRL), "Puts every selected take back to 0 dB; an unselected take is selected alone first."),
    on(&[TAKE_BODY], Drag, PLAIN.free(SHIFT), "Sideways it swipes the comp: the take's lane plays over the stretch swept, snapped, as one undo step, no audio moves and the selection goes back to what it was. Up or down it lifts the take, and the selected takes of its track with it, to the row level with the pointer: a row of its own track or of another's takes, the New take row for a lane of its own, another track's own row for the first lane free there. Once lifted it moves in time too after 8 points sideways, snapped.")
        .when("The first 6 points decide between the swipe and the lift, and the drag does not change its mind; ⇧ at the press toggles instead and no drag follows")
        .cursor("PointingHand until decided and while swiping, Grab once lifted"),
    on(&[TAKE_BODY], Drag, Keys::held(CMD).free(SHIFT), "As the plain drag, not snapped: ⌘ is read every frame. The press has added the take to the selection, which a swipe takes back."),
    on(&[TAKE_BODY], Drag, Keys::held(ALT).free(CMD | SHIFT), "Places a copy of the take, and of the selected takes of its track, in the row it is dragged to and leaves them; never a swipe. ⌘: not snapped.")
        .when("⌥ is read at the press only; starts after 3 points")
        .cursor("Grab"),
    on(&[TAKE_BODY], Drag, Keys::held(CTRL).free(ALT | CMD | SHIFT), "Slips the take's contents inside its edges by the distance dragged, not snapped; the take keeps its row and its place.")
        .when("⌃ is read every frame and wins over ⌥; held from the press it is never a swipe")
        .cursor("Grab"),
    on(&[TAKE_EDGE], Drag, Keys::ANY, "Trims that end of the take, the audio staying where it is; snaps to item edges, the standing playhead, shown transients and the grid. ⌘: not snapped.")
        .when("The 6 points at an end, below the fade corner; a take under 24 points wide has no zones and is all body")
        .cursor("ResizeHorizontal"),
    on(&[TAKE_FADE], Drag, Keys::ANY, "Sets the fade's length; up or down past 6 points bends it, in the same undo step. Not snapped.")
        .when("The corner at the top of an end of a take at least 48 points wide in a row that leaves it 24 high; the dot where a fade ends does not take hold here, unlike in a track's own row")
        .cursor("Crosshair"),
    on(&[TAKE_GAIN], Drag, Keys::ANY, "Changes the level of every selected take by 0.1 dB a point, up louder.")
        .when("The middle 40% of the top of a take wider than 60 points")
        .cursor("ResizeVertical"),
    on(&[DISCLOSURE], Hover, Keys::ANY, "After a rest a tooltip gives its name, its key and its action."),
    on(&[TAKE_BODY], Hover, Keys::ANY, "The pointing hand says that a drag along the row would choose the take for the comp; with ⌥ or ⌃ the open hand, for a copy or a slip.")
        .cursor("PointingHand; Grab with ⌥ or ⌃"),
    on(&[TAKE_EDGE, TAKE_FADE, TAKE_GAIN], Hover, Keys::ANY, "The zone under the pointer lights up before the press.")
        .cursor("ResizeHorizontal on an edge, Crosshair on a fade corner, ResizeVertical on the gain handle"),
    // Beside the takes of a lane row, with `⌥`: a plain press there is empty lane space.
    on(&[ROW_EMPTY], Click, Keys::held(ALT).free(CMD), "Places the playhead there, snapped to the grid; the selection stays. ⌘: not snapped.")
        .when("⌥ at the press, in a take's row where no take is"),
    on(&[ROW_EMPTY], Drag, Keys::held(ALT).free(CMD), "Swipes the comp: the row's lane plays over the stretch swept, snapped at both ends, as one undo step; back where it began nothing is changed. ⌘: not snapped."),
    // The cut between two pieces that play.
    on(&[CUT], Click, Keys::ANY, "Selects the two pieces that meet there, in place of what was selected, on the press.")
        .when("Within 5 points of the cut or anywhere on its crossfade, the nearest cut; it wins over the pieces' edges. None while a lane is heard alone")
        .cursor("ResizeHorizontal"),
    on(&[CUT], Double, NOT_ALT, "Cycles the crossfade's shape between linear and equal power.")
        .when("The cut has a crossfade; second click within 0.5 s"),
    on(&[CUT], Double, Keys::held(ALT).free(CMD | SHIFT | CTRL), "Takes the crossfade away: the pieces meet on the cut again.")
        .when("The cut has a crossfade; ⌥ on the second click"),
    on(&[CUT], Drag, NOT_ALT, "Moves the cut: both pieces are trimmed and no audio moves; snaps to item edges, the standing playhead and the grid. ⌘: not snapped.")
        .when("Starts after 3 points"),
    on(&[CUT], Drag, Keys::held(ALT).free(CMD | SHIFT | CTRL), "Makes a crossfade over the cut of twice the distance dragged, 10 s at most; back at the cut there is none.")
        .when("⌥ is read at the press only"),
    on(&[CUT], Hover, Keys::ANY, "The cut lights up.").cursor("ResizeHorizontal"),
    // The headers.
    on(&[DISCLOSURE], Click, Keys::ANY, "Selects that track alone and shows or hides its take rows, on the press.")
        .when("A track with takes; ⌃ alone is a right click and does not reach it"),
    on(&[LANE_SOLO], Click, Keys::ANY, "Hears that lane alone in place of what plays, or stops hearing it alone, on the press.")
        .when("⌃ alone is a right click and does not reach it"),
    on(&[LANE_NAME], Double, Keys::ANY, "Opens the name for editing in place, all of it selected.")
        .when("Second press within 0.5 s on the same name"),
    nothing(&[LANE_NAME], Click, Keys::ANY, "a single click on the name only waits for a second"),
    nothing(&[LANE_HEAD, NEW_HEAD], Click, Keys::ANY, "nothing is on that part of the header"),
    nothing(HEADS, Drag, Keys::ANY, "a take row's header is not dragged: a lane is moved from its menu"),
    // The lower edge of a take's row.
    on(&[LANE_EDGE], Drag, Keys::ANY, "Sets that take row's height, 18 to 120 points; within 6 of 24, 48 and 68 it lands on them. No undo step: it is the view's, kept with it.")
        .when("The lowest 4 points of a take's row, across the header; it wins over the name and S. Not on the New take row. It holds from the press")
        .cursor("ResizeVertical"),
    on(&[LANE_EDGE], Double, Keys::ANY, "Gives the row the height it has by its track's again, six tenths of it, at the second press.")
        .when("Second press on the same row's edge within 0.5 s"),
    on(&[LANE_EDGE], Escape, Keys::ANY, "Puts the row's height back to what it was at the press."),
    on(&[LANE_EDGE], Hover, Keys::ANY, "The pointer says that the edge is dragged up and down.").cursor("ResizeVertical"),
    // Escape while the button is down.
    on(&[TAKE_BODY, TAKE_EDGE, TAKE_FADE, TAKE_GAIN, ROW_EMPTY, CUT], Escape, Keys::ANY, "Takes the drag back: nothing is changed, there is no undo step and the press is over. Before the drag has begun it does what Escape does with no button down (deselects all, or clears the range when nothing is selected)."),
    on(&[DISCLOSURE, LANE_NAME, LANE_SOLO, LANE_HEAD, NEW_HEAD], Escape, Keys::ANY, "Does what Escape does with no button down: deselects all, or clears the range when nothing is selected."),
];
