//! Automation rows: their headers with their own controls, the row under them where one
//! is added, their points, curves and empty space.
//!
//! A `⇧⌥`-press outside the time range draws the range as anywhere in the lanes
//! (`lanes::RANGED`), and files dropped on an automation row find no track there
//! (`lanes::LANE_ROW`). The mode chip is a button of the track's header.

use super::Kind::{Click, Double, Drag, Escape, Hover};
use super::{ALT, CMD, CTRL, Gesture, Keys, Place, SHIFT, Zone, nothing, on};

const Z: Zone = Zone::Automation;
pub(crate) const HEAD: Place = Place(Z, "Rest of an automation row's header");
pub(crate) const DOT: Place = Place(Z, "Automation row's bypass dot");
pub(crate) const NAME: Place = Place(Z, "Automation row's name");
pub(crate) const WRITE: Place = Place(Z, "Automation row's W");
pub(crate) const HIDE: Place = Place(Z, "Automation row's cross");
pub(crate) const VALUE: Place = Place(Z, "Automation row's value bar");
pub(crate) const ROW_EDGE: Place = Place(Z, "Automation row's lower edge");
pub(crate) const ADD: Place = Place(Z, "Add automation");
pub(crate) const SHOW_ALL: Place = Place(Z, "Show all, in the row where automation is added");
pub(crate) const ADD_ROW: Place = Place(Z, "Rest of the row where automation is added");
pub(crate) const POINT: Place = Place(Z, "Automation point");
pub(crate) const SEGMENT: Place = Place(Z, "Curve between two points, with ⌥");
pub(crate) const LINE: Place = Place(Z, "Line between two points");
pub(crate) const TILT_LEFT: Place = Place(Z, "Selected points' handle at the box's top left");
pub(crate) const TILT_RIGHT: Place = Place(Z, "Selected points' handle at the box's top right");
pub(crate) const SCALE: Place = Place(Z, "Selected points' handle at the box's top middle");
pub(crate) const SQUEEZE: Place = Place(Z, "Selected points' handle at the box's right middle");
pub(crate) const TYPED: Place = Place(Z, "Box an automation row's selected value is typed in");
pub(crate) const EMPTY: Place = Place(Z, "Empty space of an automation row");

/// The buttons of a row's header and of the row under them: pressed, never dragged.
const BUTTONS: &[Place] = &[DOT, NAME, WRITE, HIDE, ADD, SHOW_ALL];
/// The row in the lanes.
const ROW: &[Place] = &[POINT, SEGMENT, LINE, EMPTY];
/// Where no point is: the curve is the line without `⌥` and the segment with it.
const BESIDE: &[Place] = &[SEGMENT, LINE, EMPTY];
/// Off the curve, or on it with `⌥`: where a drag is a rubber band.
const BAND: &[Place] = &[SEGMENT, EMPTY];
/// The handles on the box around two or more selected points of a row.
const HANDLES: &[Place] = &[TILT_LEFT, TILT_RIGHT, SCALE, SQUEEZE];

const PLAIN: Keys = Keys::PLAIN;
/// Whatever is down but `⌥`.
const NOT_ALT: Keys = Keys::PLAIN.free(CMD | SHIFT | CTRL);

pub(crate) const LINES: &[Gesture] = &[
    // The header.
    on(&[HEAD, ADD_ROW], Click, Keys::ANY, "Selects the row's track alone and makes it the one a ⇧-click extends from, on the press.")
        .when("Where none of the header's controls is; ⌘ and ⇧ do not add as they do on a track's header. The row under a track's automation rows, header and lane alike"),
    nothing(&[HEAD, ADD_ROW], Drag, Keys::ANY, "an automation row's header is not dragged"),
    on(&[DOT], Click, Keys::ANY, "Bypasses that row, or switches it back on, as one undo step: bypassed, the parameter stays where its control has it and the points wait. Its track becomes the selection. On a frozen track a row of the chain's parameters only selects: it is baked into the render, and the tooltip says so. So does every row of a track inside a frozen folder, its volume and pan too, but the level of a send that leaves the folder.")
        .when("The 8-point dot before the name, in a room of 16; on the press"),
    on(&[NAME], Click, Keys::ANY, "Opens the list of what the row can move instead, with Delete this row and its points at its foot; its track becomes the selection. Only a row without points moves to another parameter: with points the list says so and offers the deletion alone. On a frozen track a row of the chain's parameters only selects, as does every row of a track inside a frozen folder but the level of a send that leaves it.")
        .when("The name and the triangle after it; on the press"),
    on(&[WRITE], Click, Keys::ANY, "Switches its track between reading and writing its automation: to touch when it reads or is off, to read when it writes. The mode is the track's, so every row's W lights with it; its track becomes the selection.")
        .when("Not on a frozen track's row of the chain's parameters, nor on a row of a track inside a frozen folder, which have a snowflake there; on the press"),
    on(&[HIDE], Click, Keys::ANY, "Hides that row, points and all, until Show all or the automation icon brings it back; hiding a track's last row hides its rows, and none of them stays hidden. No undo step: it is the view's.")
        .when("Drawn while the pointer is on the row; on the press"),
    on(&[VALUE], Drag, PLAIN.free(CMD | ALT | CTRL), "Sets the parameter, along its control's law over the bar's width (never less than 40 points), measured from the press: as its own control does, one undo step, written to the row while its track writes and plays, and left where the automation has it while the row plays points and nothing writes.")
        .when("The bar in the level's column; its track becomes the selection. Not on a frozen track's row of the chain's parameters, nor on a row of a track inside a frozen folder")
        .cursor("ResizeHorizontal"),
    on(&[VALUE], Drag, Keys::held(SHIFT).free(CMD | ALT | CTRL), "Ten times finer. ⇧ is read every frame: what was dragged before it went down or up stays."),
    on(&[VALUE], Click, Keys::ANY, "With points of the row selected, opens a box over the value to type the first one's in the parameter's unit: Return sets it and moves the others by the same difference, one undo step; Escape leaves it, a press elsewhere sets it as Return does. Without, changes nothing but the selection.")
        .when("On the press; the bar and the value under it show the first selected point's, in the accent, while points of the row are selected"),
    on(&[TYPED], Click, Keys::ANY, "Leaves the box open: the typing goes on."),
    nothing(&[TYPED], Drag, Keys::ANY, "the box is typed in, not dragged"),
    on(&[TYPED], Escape, Keys::ANY, "Does what Escape does with no button down."),
    on(&[VALUE], Escape, Keys::ANY, "Puts the value back where it was and ends the drag."),
    on(&[VALUE], Hover, Keys::ANY, "The pointer says that the bar is dragged sideways.").cursor("ResizeHorizontal"),
    on(&[ROW_EDGE], Drag, Keys::ANY, "Sets that row's height, 24 to 120 points; within 6 of 24, 48 and 68 it lands on them. No undo step: it is the view's, kept with it.")
        .when("The lowest 4 points of the row, across the header; it wins over the row's controls. It holds from the press")
        .cursor("ResizeVertical"),
    on(&[ROW_EDGE], Double, Keys::ANY, "Puts the row's height back to 48, at the second press.")
        .when("Second press on the same row's edge within 0.5 s"),
    on(&[ROW_EDGE], Escape, Keys::ANY, "Puts the row's height back to what it was at the press."),
    on(&[ROW_EDGE], Hover, Keys::ANY, "The pointer says that the edge is dragged up and down.").cursor("ResizeVertical"),
    on(&[ADD], Click, Keys::ANY, "Opens the list of what can be automated on that track: its hidden rows first, with Show all, then every parameter that has no row yet; choosing one adds its row. Its track becomes the selection.")
        .when("In the 24-point row under a track's automation rows, shown while the track's rows are; on the press"),
    on(&[SHOW_ALL], Click, Keys::ANY, "Shows every hidden row of that track again. While none with points is hidden it only selects the track.")
        .when("At the right of the same row, on a track that has rows; on the press"),
    nothing(BUTTONS, Drag, Keys::ANY, "a button of an automation row is pressed, not dragged"),
    on(BUTTONS, Hover, Keys::ANY, "The button lifts. After a rest a tooltip says what it does."),
    on(BUTTONS, Escape, Keys::ANY, "Does what Escape does with no button down: deselects all, or clears the range when nothing is selected."),
    // Points.
    on(&[POINT], Click, PLAIN, "Selects only this point, in every lane: at the press when it was not selected, on release when it was one of several.")
        .when("Within 6 points of it, the nearest; a point wins over the curve and over drawing with ⌥")
        .cursor("Grab"),
    on(&[POINT], Click, Keys::held(CMD), "Toggles the point in the selection: added at the press, taken out on release when it was in it."),
    on(&[POINT], Click, Keys::held(ALT).free(CMD | CTRL), "Deletes the point, on the press, and deselects all points.")
        .when("⌥ at the press; with ⇧ too it toggles the point instead"),
    nothing(&[POINT], Drag, Keys::held(ALT).free(CMD | CTRL), "the ⌥-press has deleted the point"),
    on(&[POINT], Click, Keys::held(SHIFT).free(CMD | ALT | CTRL), "Toggles the point in the selection at once, on the press. No drag can follow."),
    on(&[POINT], Drag, Keys::ANY, "Moves the point in time, snapped to the grid, and in value, which is written beside it; with several selected all of them, those of other lanes too, by the same time and the same part of their travel. One undo step; the moved points stay selected. ⌘: not snapped. ⇧: the value moves a tenth as far, from where it is when ⇧ goes down, and on at the full rate from where it is when ⇧ is let go.")
        .when("Starts after 3 points. ⌘ and ⇧ are read every frame; ⇧ at the press toggles instead and no drag follows")
        .cursor("Grabbing"),
    // The curve, with `⌥`.
    on(&[SEGMENT], Drag, Keys::held(ALT).free(CMD | SHIFT | CTRL), "Bends the curve between the two points, the curve following the hand: 80 points for the whole way. ⇧: a tenth as fast, from where it is when ⇧ goes down or up.")
        .when("⌥ at the press, within 6 points of the curve and of no point; not on a stepped lane or one drawn as blocks, a level stretch or a jump")
        .cursor("ResizeVertical"),
    on(&[SEGMENT], Double, Keys::held(ALT).free(CMD | SHIFT | CTRL), "Straightens the curve between the two points.")
        .when("Second ⌥-click on the same stretch within 0.5 s"),
    nothing(&[SEGMENT], Click, Keys::held(ALT).free(CMD | SHIFT | CTRL), "a single ⌥-click on the curve only waits for a second"),
    on(&[SEGMENT], Hover, Keys::held(ALT).free(CMD | SHIFT | CTRL), "The pointer says that a drag would bend the curve.").cursor("ResizeVertical"),
    // Beside the points.
    on(BESIDE, Click, PLAIN, "Deselects the points of every lane, on the press, and places the playhead there, snapped to the grid. The selected items stay selected.")
        .when("On the line too, as a click; with ⌥ the curve is the segment"),
    on(BESIDE, Click, Keys::held(SHIFT).free(CTRL), "Places the playhead there, snapped; the points stay selected."),
    on(BESIDE, Click, Keys::held(CMD).free(SHIFT), "Places the playhead there, not snapped; the points stay selected."),
    on(&[EMPTY], Click, Keys::held(ALT).free(CMD | SHIFT | CTRL), "Adds a point at the pointer's time and value, ⌘: not snapped.")
        .when("⌥ at the press; also on the curve of a stepped lane, which cannot be bent"),
    on(BAND, Drag, PLAIN.free(CTRL), "A rubber band over the points of every automation row it crosses: they become the selection. The playhead stays.")
        .when("Starts after 3 points"),
    on(BAND, Drag, Keys::held(SHIFT).free(CMD | CTRL), "A rubber band that adds the points it holds to those selected at the press.")
        .when("⇧ or ⌘ is read at the press only, unlike for the band over items"),
    on(BAND, Drag, Keys::held(CMD).free(CTRL), "As with ⇧: here ⌘ adds, and has nothing to do with snap."),
    // The line, without `⌥`.
    on(&[LINE], Drag, NOT_ALT, "Lifts the line up or down: the selected points of the row when both its ends are selected, else its two points, which become the selection; all by the same part of the control's travel, the change written beside the pointer as the value there before and now. A new point 10 ms before the first and after the last of them holds the curve beyond where it was, so the rest stays and each edge is a short ramp; where a point that stays lies that near already, it does that. One undo step; the lifted points stay selected. ⇧: a tenth as far, from where it is when ⇧ goes down, read every frame.")
        .when("Within 6 points of the curve between two points, on no point and no handle; not on a row drawn as blocks. Starts after 3 points")
        .cursor("ResizeVertical"),
    on(&[LINE], Hover, NOT_ALT, "The line a drag would lift is drawn in the accent, with a tag that says what it lifts.").cursor("ResizeVertical"),
    on(&[LINE], Escape, NOT_ALT, "Takes the lift back: nothing is changed, there is no undo step and the press is over. Before the drag has begun it does what Escape does with no button down."),
    // The handles on the box around the selected points.
    on(&[TILT_LEFT], Drag, Keys::ANY, "Tilts the selected points of the row from their right end: the first moves as far as the pointer, the last stays, those between in proportion to their time. One undo step. ⇧: a tenth as far, read every frame.")
        .when("Drawn while two or more points of the row are selected, 7 points square on the corners and middles of the dashed box around them, taken within 9 points; before a point")
        .cursor("ResizeVertical"),
    on(&[TILT_RIGHT], Drag, Keys::ANY, "Tilts them from their left end: the last moves as far as the pointer, the first stays. One undo step. ⇧: a tenth as far.")
        .cursor("ResizeVertical"),
    on(&[SCALE], Drag, Keys::ANY, "Scales them toward the foot of the row: the highest follows the pointer, each keeps its part of the way down. One undo step. ⇧: a tenth as far.")
        .cursor("ResizeVertical"),
    on(&[SQUEEZE], Drag, Keys::ANY, "Squeezes them toward the middle of their span, down, or spreads them from it, up: a compressor for a curve. One undo step. ⇧: a tenth as far.")
        .cursor("ResizeVertical"),
    nothing(HANDLES, Click, Keys::ANY, "a handle is dragged; a click on it changes nothing"),
    on(HANDLES, Hover, Keys::ANY, "The handle fills, and a tag says what it does.").cursor("ResizeVertical"),
    on(HANDLES, Escape, Keys::ANY, "Takes the shaping back: nothing is changed, there is no undo step and the press is over."),
    on(&[EMPTY], Drag, Keys::held(ALT).free(CMD | SHIFT | CTRL), "Draws a stretch, ⌘: points wherever the hand went."),
    // `⇧⌥` inside the time range.
    on(ROW, Drag, Keys::held(SHIFT | ALT).free(CMD | CTRL), "Moves the automation of that row inside the time range, and the range with it, snapped to the grid. ⌘: not snapped.")
        .when("The press is at a time within the range, its ends included. Outside it ⇧⌥ draws the range as anywhere in the lanes"),
    nothing(ROW, Click, Keys::held(SHIFT | ALT).free(CMD | CTRL), "a ⇧⌥-click inside the range leaves it and the automation as they are"),
    on(ROW, Escape, Keys::held(SHIFT | ALT).free(CMD | CTRL), "Takes the move back and puts the range where it was."),
    on(&[POINT], Hover, Keys::ANY, "The point's ring grows, and its bar, beat and value are written beside it.")
        .cursor("Grab"),
    // Escape while the button is down.
    on(&[POINT], Escape, Keys::ANY, "Takes the move back: nothing is changed, there is no undo step and the press is over. Before the drag has begun it does what Escape does with no button down."),
    on(BAND, Escape, NOT_ALT, "Does not end a rubber band: it does what Escape does with no button down (deselects all items, or clears the range when none is selected), and the band goes on at the next move."),
    on(BESIDE, Escape, Keys::held(ALT).free(CMD | SHIFT | CTRL), "Takes the bend or the stretch drawn back, and the press is over. Before the drag has begun it does what Escape does with no button down."),
    on(&[HEAD, ADD_ROW], Escape, Keys::ANY, "Does what Escape does with no button down: deselects all, or clears the range when nothing is selected."),
];
