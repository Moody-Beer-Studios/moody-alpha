//! Moving the view: the wheel, a pinch, the middle button, the scroll bars and the edges during a drag; the overview.
//! The middle button's drag and the scrolling at the edges are not gestures of a press's
//! place and of no kind the table has, so they are said in `when` of the wheel's line.

use super::Kind::{Click, Drag, Pinch, Wheel};
use super::{ALT, CMD, CTRL, Gesture, Keys, Place, SHIFT, Zone, nothing, on};

pub(crate) const TIMELINE: Place = Place(Zone::Navigation, "Anywhere over the timeline");
pub(crate) const SCROLL_BARS: Place = Place(Zone::Navigation, "Scroll bars");
pub(crate) const OVERVIEW: Place = Place(Zone::Overview, "Overview of the song");

pub(crate) const LINES: &[Gesture] = &[
    on(&[TIMELINE], Wheel, Keys::PLAIN.free(ALT | CTRL), "Scrolls time and the rows by the points the wheel or two fingers moved. ⌥ and ⌃ alone change nothing.")
        .when("The pointer anywhere in the timeline (lanes, headers, ruler and its lanes), not while the palette or a menu is open. It stops at time zero and where 30% of the view would be empty past the content. A real wheel's first notch waits 60 ms and is dropped when the middle button goes down. The middle button, pressed over the timeline with any keys, grabs the view and moves it both ways with the pointer (Grabbing), and the wheel is not read meanwhile. A drag near or past an edge of the lanes scrolls the view that way, from 24 points inside the edge, faster the further, at most 1200 points a second: along time and across the rows for an item's body, a take moved and the rubber band; along time only for trims, fades, crossfades, folder blocks, cuts, the range, a swipe, automation, warp markers and what is dragged in the lanes above the tracks; never for a header, a height, the pan or an item's level. Any press held keeps the view from paging to the playhead, and for 0.5 s after"),
    on(&[TIMELINE], Wheel, Keys::held(SHIFT).free(CTRL), "A wheel with no sideways axis scrolls time instead of the rows; two fingers scroll as without ⇧."),
    on(&[TIMELINE], Wheel, Keys::held(CMD).free(SHIFT), "Zooms time about the pointer; up or away zooms out (in, with the setting Invert horizontal zoom), as far as the song filling 0.7 of the lanes.")
        .when("Once ⌘ is let go the rest of the gesture, its momentum too, is swallowed"),
    on(&[TIMELINE], Wheel, Keys::held(CMD | ALT).free(SHIFT), "Zooms the common track height, 24 to 260 points (up or away lower, taller with the setting Invert vertical zoom), about the selected track when it is in sight, else about the pointer. Tracks with a height of their own scale with it."),
    on(&[TIMELINE], Wheel, Keys::held(ALT | SHIFT).free(CTRL), "Changes how tall waveforms are drawn, 0.25 to 8 times: a look, not a level."),
    on(&[TIMELINE], Pinch, Keys::PLAIN.free(CMD | SHIFT | CTRL), "Zooms time about the pointer.")
        .when("The pointer anywhere in the timeline, not while the palette or a menu is open"),
    on(&[TIMELINE], Pinch, Keys::held(ALT).free(CMD | SHIFT | CTRL), "Zooms the common track height about the selected track when it is in sight, else about the pointer."),
    nothing(&[SCROLL_BARS], Drag, Keys::ANY, "there are none in the timeline; the thin bars beside the lists of the lower zone say where a list is and are not pressed"),
    nothing(&[OVERVIEW], Click, Keys::ANY, "there is no overview strip or map of the song; a folder's row shows the items inside it as blocks, which are the lanes'"),
];
