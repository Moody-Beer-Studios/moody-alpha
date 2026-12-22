//! The lanes: items in a track's own row, crossfades, a folder's blocks, empty lane space,
//! the range drawn with `⇧⌥` and the stretch with `⌘⌥` (design page `#tools`).

use super::Kind::{Click, Double, Drag, Drop, Escape, Hover};
use super::{ALT, CMD, CTRL, Gesture, Keys, Place, SHIFT, Zone, nothing, on};

const Z: Zone = Zone::Lanes;
pub(crate) const XFADE_BODY: Place = Place(Z, "Crossfade body");
pub(crate) const XFADE_EDGE: Place = Place(Z, "Crossfade edge");
pub(crate) const ITEM_BODY: Place = Place(Z, "Item body");
pub(crate) const ITEM_EDGE: Place = Place(Z, "Item edge");
pub(crate) const FADE: Place = Place(Z, "Fade corner or handle");
pub(crate) const GAIN: Place = Place(Z, "Gain handle");
pub(crate) const WARP_MARKER: Place = Place(Z, "Warp marker");
pub(crate) const EMPTY: Place = Place(Z, "Empty lane");
pub(crate) const BLOCK_BODY: Place = Place(Z, "Folder block");
pub(crate) const BLOCK_EDGE: Place = Place(Z, "Folder block edge");
pub(crate) const BLOCK_GAIN: Place = Place(Z, "Folder block gain handle");
pub(crate) const RANGED: Place = Place(Z, "Anywhere in the lanes, with ⇧⌥");
pub(crate) const RANGE_EDGE: Place = Place(Z, "Range edge in the lanes");
pub(crate) const LANE_ROW: Place = Place(Z, "Lane row of a track");
pub(crate) const OUTSIDE: Place = Place(Z, "Timeline outside the lanes");
pub(crate) const COMMENT_PIN: Place = Place(Z, "Comment's pin on an item");

const XFADE: &[Place] = &[XFADE_BODY, XFADE_EDGE];
/// Every zone of an item.
const ITEM: &[Place] = &[ITEM_BODY, ITEM_EDGE, FADE, GAIN];
/// Those a click on which selects it alone.
const ITEM_BUT_GAIN: &[Place] = &[ITEM_BODY, ITEM_EDGE, FADE];
const BLOCK: &[Place] = &[BLOCK_BODY, BLOCK_EDGE, BLOCK_GAIN];

const PLAIN: Keys = Keys::PLAIN;
/// `⌘` there only takes the snap away, and the line says so.
const SNAPPED: Keys = Keys::PLAIN;
const UNSNAPPED: Keys = Keys::held(CMD);

pub(crate) const LINES: &[Gesture] = &[
    // Crossfades.
    on(XFADE, Click, Keys::ANY, "Selects the two items of the crossfade, in place of what was selected."),
    on(XFADE, Double, Keys::ANY.free(ALT), "Cycles the crossfade's shape between linear and equal power, for both sides.")
        .when("Second click within 0.5 s"),
    on(XFADE, Double, Keys::held(ALT).free(CMD | SHIFT | CTRL), "Takes the crossfade away: the overlap goes.")
        .when("⌥ on the second click"),
    on(&[XFADE_BODY], Drag, Keys::ANY, "Slides the crossfade: both items are trimmed together and no audio moves. ⌘: not snapped.")
        .cursor("Grab"),
    on(&[XFADE_EDGE], Drag, Keys::ANY, "Trims the one item whose edge it is, which changes the crossfade's length. ⌘: not snapped.")
        .cursor("ResizeHorizontal"),
    // Items.
    on(ITEM_BUT_GAIN, Click, PLAIN, "Selects only this item: at the press when it was not selected, on release when it was one of several.")
        .cursor("Grab on the body, ResizeHorizontal on an edge, Crosshair on a fade corner"),
    on(&[GAIN], Click, PLAIN, "Selects the item alone when it was not selected; one of several selected leaves the selection as it is.")
        .cursor("ResizeVertical"),
    on(ITEM, Click, Keys::held(CMD).free(ALT), "Toggles the item in the selection: added at the press, taken out on release when it was in it."),
    on(ITEM, Click, Keys::held(ALT), "Cuts the item at the pointer: snapped, and near where a note begins just before its attack; with the snap off, exactly there. In the own row of a track with takes every take there is cut at one point. The later piece stays selected.")
        .when("On release, the pointer within 3 points of the press; a drag from the body copies instead"),
    on(ITEM, Click, Keys::held(SHIFT).free(CMD | ALT | CTRL), "Toggles the item in the selection at once, on the press. No drag can follow."),
    nothing(ITEM, Click, Keys::held(CTRL), "⌃ alone is a right click: the menu opens on release"),
    on(&[ITEM_BODY, ITEM_EDGE], Double, PLAIN.free(CMD), "Opens the Editor on the item: a MIDI item in its piano roll or drum grid, an audio item in the view last used on its track (Waveform the first time), fitted to it; a click region in its bars.")
        .when("Second click within 0.5 s on the same item"),
    on(&[FADE], Double, PLAIN.free(CMD), "Cycles the fade's shape to the next one, as one undo step, selects only this item and opens the Editor on it as well.")
        .when("The fade has a length"),
    on(&[GAIN], Double, PLAIN.free(CMD), "Puts every selected item back to 0 dB; an unselected item is selected alone first."),
    on(&[ITEM_BODY], Drag, SNAPPED, "Moves the selected items in time and across tracks, by the rows crossed; either end snaps to item edges, shown transients, the standing playhead and the grid.")
        .when("Starts after 3 points; ⇧ at the press toggles instead and no drag follows")
        .cursor("Grab"),
    on(&[ITEM_BODY], Drag, UNSNAPPED, "As the plain drag, not snapped. ⌘ is read every frame: it may be pressed or let go while dragging."),
    on(&[ITEM_BODY], Drag, Keys::held(ALT).free(CMD), "Places copies of the selected items where they are dragged and leaves the items. ⌘: not snapped.")
        .when("⌥ is read at the press only"),
    on(&[ITEM_BODY], Drag, Keys::held(CTRL).free(ALT | CMD), "Slips the item's contents inside its edges by the distance dragged, not snapped.")
        .when("⌃ is read every frame, so it turns a move into a slip while dragging; it wins over ⌥"),
    on(&[ITEM_EDGE], Drag, PLAIN.free(CMD | SHIFT | ALT), "Trims the start or the end of the selected items; snaps to item edges, the standing playhead, shown transients and the grid. ⌘: not snapped.")
        .when("The 6 points at an end, below the fade corner; the whole height on an item under 48 points wide or 24 high")
        .cursor("ResizeHorizontal"),
    on(&[ITEM_EDGE], Drag, Keys::held(CTRL).free(CMD | SHIFT | ALT), "Stretches the whole item from that edge, the other edge staying; the ratio is written beside the pointer. ⌘: not snapped.")
        .when("An audio item; a MIDI item's edge trims as without ⌃. REAPER's ⌥ on an edge with its modifiers"),
    on(&[FADE], Drag, Keys::ANY, "Sets the fade's length; up or down past 6 points bends it, in the same undo step. Not snapped.")
        .when("The corner, 14 × 12 points at the top of an end of an item at least 48 points wide and 24 high, or the dot where a fade ends")
        .cursor("Crosshair"),
    on(&[GAIN], Drag, Keys::ANY, "Changes the level of every selected item by 0.1 dB a point, up louder.")
        .when("The middle 40% of the top of an item wider than 60 points")
        .cursor("ResizeVertical"),
    on(ITEM, Hover, Keys::ANY, "The zone under the pointer lights up before the press."),
    on(ITEM, Hover, Keys::held(ALT), "A badge beside the pointer shows scissors: a click cuts here (`kit::pencil`)."),
    on(ITEM, Hover, Keys::held(CMD | ALT), "On an audio item a badge beside the pointer shows the stretch arrows: a click adds or removes a warp marker."),
    on(&[EMPTY], Hover, Keys::held(ALT), "In the own row of a track that takes MIDI a badge beside the pointer shows a pencil: a click or a drag draws an item."),
    on(&[XFADE_BODY, XFADE_EDGE, ITEM_BODY, ITEM_EDGE, FADE, GAIN, EMPTY], Hover, Keys::held(SHIFT | ALT).free(CMD), "A badge beside the pointer shows the range: a drag draws it."),
    // `⌘⌥` on an audio item: stretching.
    on(&[ITEM_BODY, FADE, GAIN], Click, Keys::held(CMD | ALT), "Adds a warp marker at the pointer, on a shown transient when one is near, and selects the item alone.")
        .when("An audio item, no marker within 4 points; on a MIDI item as ⌘ without ⌥"),
    on(&[ITEM_BODY, FADE, GAIN], Drag, Keys::held(CMD | ALT), "Adds a warp marker where pressed and drags it, as one undo step, snapped."),
    on(&[ITEM_EDGE], Drag, Keys::held(CMD | ALT), "Stretches the whole item from that edge (and as ⌃ does)."),
    nothing(&[ITEM_EDGE], Click, Keys::held(CMD | ALT), "a press on an edge that is let go where it was stretches nothing"),
    on(&[WARP_MARKER], Click, Keys::held(CMD | ALT), "Removes the marker, when let go where it was.")
        .when("Within 4 points of a marker of an audio item, anywhere down the item"),
    on(&[WARP_MARKER], Drag, Keys::held(CMD | ALT), "Moves the marker and the audio under it, the markers beside it staying, as one undo step; snapped once ⌘ is let go, read every frame.")
        .cursor("ResizeHorizontal"),
    // A warp marker's handle: the square at its foot.
    nothing(&[WARP_MARKER], Click, PLAIN, "a marker is only taken hold of; the item is selected alone"),
    on(&[WARP_MARKER], Drag, PLAIN.free(CMD), "Moves the marker and the audio under it, the markers beside it staying. ⌘: not snapped.")
        .when("With Select, within 4 points of a marker of an audio item and in the lowest 10 points of the row, where its square is")
        .cursor("ResizeHorizontal"),
    on(&[WARP_MARKER], Click, Keys::held(ALT), "Removes the marker, on the press: ⌥ takes away what was drawn by hand."),
    nothing(&[WARP_MARKER], Drag, Keys::held(ALT), "the ⌥-press has removed the marker"),
    // Empty lane space.
    on(&[EMPTY], Click, SNAPPED.free(SHIFT | ALT), "Deselects all items and places the playhead there, snapped to item edges, shown transients and the grid."),
    on(&[EMPTY], Click, UNSNAPPED.free(SHIFT | ALT), "As the plain click, with the playhead not snapped."),
    on(&[EMPTY], Click, Keys::held(ALT).free(SHIFT), "Makes an empty MIDI item a bar long at the snapped time, on release.")
        .when("In the own row of a track that takes MIDI; elsewhere as the plain click"),
    on(&[EMPTY], Click, Keys::held(ALT | CMD).free(SHIFT), "Makes the empty MIDI item where the pointer is, not snapped; elsewhere as the plain click."),
    on(&[EMPTY], Drag, Keys::held(ALT), "Makes the empty MIDI item as long as the stretch dragged, both ends snapped. One undo step.")
        .when("In the own row of a track that takes MIDI; elsewhere a rubber band, as without ⌥"),
    on(&[EMPTY], Drag, Keys::held(ALT | CMD), "As the ⌥-drag, the end not snapped. ⌘ is read every frame."),
    on(&[EMPTY], Drag, PLAIN.free(CTRL), "A rubber band: selects every item it touches, in place of what was selected; touching none, it takes the automation points inside it. In the own row of a track with takes it touches what lies there in every take, shown or not.")
        .when("Starts after 3 points"),
    on(&[EMPTY], Drag, Keys::held(SHIFT).free(CMD | CTRL), "A rubber band that adds what it touches to what was selected at the press. ⇧ is read every frame."),
    on(&[EMPTY], Drag, Keys::held(CMD).free(CTRL), "As with ⇧: here ⌘ adds, and has nothing to do with snap."),
    on(&[EMPTY], Double, Keys::ANY, "Under the last track: adds a track at the bottom of the list.")
        .when("Second click within 0.5 s, both under the last row"),
    // A folder's overview.
    on(BLOCK, Click, PLAIN, "Selects the items of every track inside the folder under the block, in place of what was selected.")
        .when("A block of the overview of a folder with no item of its own there"),
    on(&[BLOCK_BODY], Click, Keys::held(ALT), "Cuts every item under the block there, snapped as an ⌥-click on an item is, as one undo step; the later pieces end up selected."),
    on(&[BLOCK_EDGE, BLOCK_GAIN], Click, Keys::held(ALT), "As the plain click: selects the items under the block."),
    on(BLOCK, Click, Keys::held(CMD).free(ALT), "Toggles the block's items in the selection: added at the press, taken out on release when all were in it."),
    on(BLOCK, Click, Keys::held(SHIFT).free(CMD | ALT | CTRL), "Adds the block's items to the selection, or takes them all out when all were in it, on the press."),
    on(&[BLOCK_BODY, BLOCK_EDGE], Double, PLAIN, "Folds or unfolds the folder."),
    on(&[BLOCK_GAIN], Double, PLAIN, "Puts the levels of the items under the block back to 0 dB."),
    on(&[BLOCK_BODY], Drag, PLAIN.free(CMD), "Moves the items under the block in time, never across tracks, snapped as an item is. ⌘: not snapped.")
        .cursor("Grab"),
    on(&[BLOCK_BODY], Drag, Keys::held(ALT).free(CMD), "Copies the items under the block to where it is dragged; the copies end up selected.")
        .when("⌥ at the press"),
    on(&[BLOCK_EDGE], Drag, Keys::ANY, "Trims the items that start or end at that edge of the block.")
        .when("The block is selected whole")
        .cursor("ResizeHorizontal"),
    on(&[BLOCK_GAIN], Drag, Keys::ANY, "Changes the level of all items under the block by 0.1 dB a point.")
        .when("The block is selected whole and wider than 60 points")
        .cursor("ResizeVertical"),
    // The range with `⇧⌥`.
    on(&[RANGED], Click, Keys::held(SHIFT | ALT).free(CMD), "Clears the time range; the playhead and the selection stay.")
        .when("⇧⌥ at the press, anywhere in the lanes but an automation row: on items and takes too"),
    on(&[RANGED], Drag, Keys::held(SHIFT | ALT), "Draws the time range from the press to the pointer over all tracks, both ends snapped; items under it are not touched."),
    on(&[RANGED], Drag, Keys::held(SHIFT | ALT | CMD), "Draws the range not snapped."),
    on(&[RANGE_EDGE], Drag, Keys::held(SHIFT | ALT).free(CMD), "Moves that edge of the range; the far edge stays. ⌘: not snapped.")
        .when("Within 5 points of the range's start or end"),
    nothing(&[RANGE_EDGE], Click, Keys::held(SHIFT | ALT).free(CMD), "a press on an edge that is let go where it was leaves the range"),
    // Escape while the button is down.
    on(&[XFADE_BODY, XFADE_EDGE, ITEM_BODY, ITEM_EDGE, FADE, GAIN, WARP_MARKER, BLOCK_BODY, BLOCK_EDGE, BLOCK_GAIN], Escape, Keys::ANY, "Takes the drag back: nothing is changed and there is no undo step. The button may stay down without the drag starting again."),
    on(&[RANGED, RANGE_EDGE], Escape, Keys::ANY, "Puts the range back as it was before the drag, and ends the drag."),
    on(&[EMPTY], Escape, Keys::ANY, "Does not end a rubber band: it does what Escape does with no button down (deselects all, or clears the range when nothing is selected), and the band goes on at the next move."),
    // Files.
    on(&[LANE_ROW], Drop, Keys::ANY, "Imports the files at the time under the pointer, snapped (⌘: not): audio as an item on the track under it, a MIDI file by its tracks. Under the last track, each onto a new track. A REAPER project opens instead, brought over beside it."),
    on(&[OUTSIDE], Drop, Keys::ANY, "Imports the files at the playhead on new tracks. A REAPER project opens instead, brought over beside it.")
        .when("The pointer is in the timeline but not in the lanes, or is not known"),
    on(&[LANE_ROW], Hover, Keys::ANY, "While files are held over the window: a ghost of each where the drop would put it, and a ghost row for each new track."),
    // A comment's pin, in the item's lower right corner (`comments.rs`).
    on(&[COMMENT_PIN], Click, Keys::PLAIN.free(CMD | SHIFT | ALT), "Opens its conversation under the pin: it selects nothing and moves nothing. On the press. A press on another pin opens that one instead.")
        .when("A ⌃-press there is the item's, which opens its menu")
        .cursor("Stays an arrow"),
    nothing(&[COMMENT_PIN], Drag, Keys::ANY, "the press is the pin's: a drag from it moves nothing"),
];
