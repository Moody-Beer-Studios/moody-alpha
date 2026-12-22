//! The left zone's track list: the whole tree of tracks, hidden ones included, with an eye
//! on each row that is the hide of `⌃H`, and the visibility sets as chips at its top. Like
//! the inspector it is a zone, not a list over the window: nothing closes it but its button
//! and `⌃T`.

use super::Kind::{Click, Double, Drag, Escape, Right, Wheel};
use super::{ALT, CMD, Gesture, Keys, Place, SHIFT, Zone, nothing, on};

const L: Zone = Zone::TrackList;

pub(crate) const EYE: Place = Place(L, "Eye of a track's row");
pub(crate) const ALL: Place = Place(L, "The chip All");
pub(crate) const SET: Place = Place(L, "Chip of a visibility set");
pub(crate) const SAVE: Place = Place(L, "The chip + that saves a set");
pub(crate) const ROW: Place = Place(L, "A shown track's row");
pub(crate) const HIDDEN_ROW: Place = Place(L, "A hidden track's row");
pub(crate) const LANE_EYE: Place = Place(L, "Eye of a global lane's row");
pub(crate) const END_EYE: Place = Place(L, "Eye of the master's or the monitor's row");
pub(crate) const END_ROW: Place = Place(L, "The master's or the monitor's row");
pub(crate) const FILTER: Place = Place(L, "Filter field");
pub(crate) const REST: Place = Place(L, "Track list elsewhere");
pub(crate) const ANYWHERE: Place = Place(L, "Anywhere in the track list");

pub(crate) const LINES: &[Gesture] = &[
    on(
        &[EYE],
        Click,
        Keys::PLAIN.free(CMD | SHIFT),
        "Hides that track, or shows it when it is out of sight: a track inside a hidden folder comes back with the folder, alone in it. As ⌃H and Show a hidden track do, whatever is selected. On the press.",
    )
    .when("Open while the track is shown, struck through while it or a folder above it is hidden"),
    on(
        &[EYE],
        Click,
        Keys::held(ALT).free(CMD | SHIFT),
        "Shows only that track, what is in it and the folders above it, as Show only the selected tracks does. On the press.",
    ),
    on(&[ALL], Click, Keys::ANY, "Shows all tracks, as ⌃0 does. On the press.")
        .when("Lit while no set is chosen and nothing is hidden"),
    on(&[SET], Click, Keys::ANY, "Shows that set, as ⌃1…9 do. On the press.")
        .when("Lit while it is the set last shown; it says changed once a track has been hidden or shown on top of it"),
    on(&[SAVE], Click, Keys::ANY, "Saves a set of the selected tracks and shows it, as ⌥⌘V does. On the press.")
        .when("With no track selected it says so in the status line"),
    on(&[ROW], Click, Keys::PLAIN.free(ALT), "Selects just that track, at the press, and makes it the anchor for ⇧-click, as a click on its header does. The timeline scrolls up or down just far enough that its row is in sight; not at all when it is.")
        .when("Anywhere on the row but its eye. The row of a selected track is lit as its header is. A track inside a folded folder has no row to bring into sight: the folder stays folded"),
    on(&[ROW], Click, Keys::held(CMD).free(SHIFT | ALT), "Toggles that track in the selection of tracks, at the press, and makes it the anchor. Added to the selection, its row is brought into sight in the timeline as a plain click does."),
    on(&[ROW], Click, Keys::held(SHIFT).free(ALT), "Adds the shown tracks from the anchor (the track last clicked plain or with ⌘, here or on a header) to this one, in the order of the list, to the selection, at the press. The row of the track clicked is brought into sight in the timeline."),
    on(&[ROW], Double, Keys::PLAIN, "Opens the track's name for editing, all of it selected, in the row and in its header at once, as a double click on the header's name does. Return keeps it, Escape leaves it as it was, a press elsewhere keeps it.")
        .when("A second plain press on the same row within 0.5 s"),
    on(&[ROW], Drag, Keys::ANY, "Moves the track, or all selected tracks with the tracks inside them when it is one of them, to where it is let go, as one undo step, as a drag of its header does: onto the middle half of a row, into that folder (outlined); above or below it, beside it (a line set in to its depth). Let go where they are, nothing moves.")
        .when("Past 4 points from the press. A folder's tracks are listed under it whether or not it is folded"),
    on(&[ROW], Right, Keys::ANY, "Opens the track's menu, as a right click on its header does. A track that was not selected is selected alone first."),
    nothing(&[HIDDEN_ROW], Click, Keys::ANY, "a track out of sight cannot be selected, as nothing out of sight can: its eye brings it back"),
    on(&[END_EYE], Click, Keys::ANY, "Hides the master's or the monitor's row under the tracks, or shows it again. On the press.")
        .when("At the end of the list, after the tracks; the filter narrows them too"),
    nothing(&[END_ROW], Click, Keys::ANY, "the master and the monitor are not tracks: they are not selected, renamed or moved"),
    on(&[END_ROW], Right, Keys::ANY, "Opens the Master menu or the Monitor's, as a right click on its row under the tracks does."),
    on(&[FILTER], Click, Keys::ANY, "On the press: the window's keys go to the filter, which narrows the rows to the tracks whose name has what is typed, and the folders above them. No key binding runs meanwhile: letters, digits and space type. Return leaves it keeping the text, Escape empties it and leaves it, and a press anywhere else leaves it keeping the text.")
        .when("The text stays while the list is open, and is not kept with the view"),
    on(&[LANE_EYE], Click, Keys::ANY, "Hides that global lane (Sections, Signature, Key or Tempo), or shows it when it is hidden, at the press, as view.toggle_lane does.")
        .when("In the list's part Global lanes, above the tracks; the filter leaves it whole"),
    nothing(&[REST], Click, Keys::ANY, "the title, the headings and a global lane's name only say"),
    on(&[ANYWHERE], Wheel, Keys::ANY, "Scrolls the list by points, when it is taller than the zone.")
        .when("Not while the palette, the settings window or a menu is open"),
    on(&[ROW], Escape, Keys::ANY, "Ends a drag of the row that was going on: nothing moves."),
    on(
        &[EYE, HIDDEN_ROW, LANE_EYE, END_EYE, END_ROW, FILTER, ALL, SET, SAVE, REST],
        Escape,
        Keys::ANY,
        "Takes nothing back, as the press has acted or does nothing: Escape goes to what is open now, or does what it does with no button down.",
    ),
    nothing(&[EYE, HIDDEN_ROW, LANE_EYE, END_EYE, FILTER, ALL, SET, SAVE, REST], Right, Keys::ANY, "the right button is not read there"),
];
