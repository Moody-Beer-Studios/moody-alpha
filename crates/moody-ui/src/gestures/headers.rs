//! Track headers: the name, the buttons, the pan, the level block, the grips, the edge that
//! sets their width, and the foot of the list.
//! The header of a take's row, the takes control and the headers of automation rows are in
//! `takes` and `automation`.

use super::Kind::{Click, Double, Drag, Escape, Hover, Right};
use super::{ALT, CMD, CTRL, Gesture, Keys, Place, SHIFT, Zone, nothing, on};

const Z: Zone = Zone::Headers;
pub(crate) const BACKGROUND: Place = Place(Z, "Header background");
pub(crate) const NAME: Place = Place(Z, "Track name");
pub(crate) const NAME_FIELD: Place = Place(Z, "Name being edited");
pub(crate) const TRIANGLE: Place = Place(Z, "Fold triangle");
pub(crate) const AS_ONE: Place = Place(Z, "Edit-as-one switch");
pub(crate) const MUTE: Place = Place(Z, "Mute button");
pub(crate) const SOLO: Place = Place(Z, "Solo button");
pub(crate) const ARM: Place = Place(Z, "Arm button");
pub(crate) const INPUT: Place = Place(Z, "Input label");
pub(crate) const FREEZE: Place = Place(Z, "Snowflake before the name");
pub(crate) const INSTRUMENT: Place = Place(Z, "Instrument button");
pub(crate) const FX: Place = Place(Z, "Fx button");
pub(crate) const FX_DOT: Place = Place(Z, "Chain dot beside the fx button");
pub(crate) const IO: Place = Place(Z, "Io button");
pub(crate) const MONITOR: Place = Place(Z, "Monitor button");
pub(crate) const PAN: Place = Place(Z, "Pan bar");
pub(crate) const LEVEL: Place = Place(Z, "Level block");
pub(crate) const CLIP: Place = Place(Z, "Clip mark of the level block");
pub(crate) const AUTO_ROWS: Place = Place(Z, "Automation icon");
pub(crate) const AUTO_MODE: Place = Place(Z, "Automation mode");
pub(crate) const MORE: Place = Place(Z, "More buttons (+n)");
pub(crate) const EDGE: Place = Place(Z, "Header right edge");
pub(crate) const GRIP: Place = Place(Z, "Header lower edge");
pub(crate) const BELOW: Place = Place(Z, "Empty space below the last header");
pub(crate) const FOOT: Place = Place(Z, "Foot of the track list");
pub(crate) const INPUT_ROW: Place = Place(Z, "Input menu row");
pub(crate) const INPUT_BESIDE: Place = Place(Z, "Beside the open input menu");
pub(crate) const COMMENT_PIN: Place = Place(Z, "Comment's pin after the name");
pub(crate) const PIN_MASTER: Place = Place(Z, "Name and background of the master's pinned row");
pub(crate) const PIN_MASTER_LEVEL: Place = Place(Z, "Level block of the master's pinned row");
pub(crate) const PIN_MASTER_FX: Place = Place(Z, "Fx button of the master's pinned row");
pub(crate) const PIN_MONITOR: Place = Place(Z, "Name and background of the monitor's pinned row");
pub(crate) const PIN_MONITOR_LEVEL: Place = Place(Z, "Level block of the monitor's pinned row");
pub(crate) const PIN_MONITOR_BUTTON: Place = Place(Z, "Mute, Dim, Mono and Swap of the monitor's pinned row");
pub(crate) const PIN_GRIP: Place = Place(Z, "Upper edge of a pinned row");
pub(crate) const PIN_LANES: Place = Place(Z, "Beside the pinned rows, under the lanes");

/// The pinned rows where nothing is held or pressed.
const PIN_DEAD: &[Place] = &[PIN_MASTER, PIN_MONITOR, PIN_LANES];
/// Where the right button opens the monitor's menu, the master's, or that of the row an edge is of.
const PIN_MENUS: &[Place] =
    &[PIN_MASTER, PIN_MASTER_LEVEL, PIN_MASTER_FX, PIN_MONITOR, PIN_MONITOR_LEVEL, PIN_MONITOR_BUTTON, PIN_GRIP];
const PIN_LEVELS: &[Place] = &[PIN_MASTER_LEVEL, PIN_MONITOR_LEVEL];

/// What a drag moves the track by.
const BODY: &[Place] = &[BACKGROUND, NAME];
/// What acts at the press and is not dragged.
const NOT_SWIPED: &[Place] = &[AS_ONE, INPUT, MONITOR, FREEZE, INSTRUMENT, FX, FX_DOT, IO, AUTO_ROWS, AUTO_MODE, MORE];
/// Where `⇧` works on the selection of tracks. A `⌃`-press alone reaches no header (`overlays::CTRL_PRESS`).
const SELECTS: &[Place] =
    &[BACKGROUND, NAME, AS_ONE, MUTE, SOLO, ARM, INPUT, FREEZE, INSTRUMENT, FX, FX_DOT, IO, AUTO_ROWS, AUTO_MODE, MORE];
/// Where `⌘` does: M, S and R have a meaning of their own for it.
const CMD_SELECTS: &[Place] = &[BACKGROUND, NAME, AS_ONE, INPUT, FREEZE, INSTRUMENT, FX, FX_DOT, IO, AUTO_ROWS, AUTO_MODE, MORE];

/// No `⌘` and no `⇧`.
const PLAIN: Keys = Keys::PLAIN.free(ALT | CTRL);
/// No `⇧`: on M and R `⌘` presses the button as a plain press does, as in Cubase.
const SWITCHED: Keys = Keys::PLAIN.free(CMD | ALT | CTRL);

pub(crate) const LINES: &[Gesture] = &[
    // The selection of tracks, from anywhere on a header but the pan, the triangle and the lower edge.
    on(BODY, Click, PLAIN, "Selects just that track and makes it the anchor for ⇧-click: an unselected track at the press, one of several selected when it is let go.")
        .when("Anything in the header that is not a control: the colour bar, the indent, the meter, the empty room, the name"),
    on(CMD_SELECTS, Click, Keys::held(CMD).free(SHIFT | ALT), "Toggles that track in the selection of tracks, at the press, and makes it the anchor. A button under the pointer does not run, and no drag follows."),
    on(SELECTS, Click, Keys::held(SHIFT).free(ALT | CTRL), "Adds the rows from the anchor (the track last clicked plain or with ⌘) to this one to the selection, at the press. A button under the pointer does not run, and no drag follows."),
    on(&[NAME], Double, Keys::ANY, "Opens the name for editing in place, all of it selected.")
        .when("Two clicks on the name of one track within 0.5 s, both pressed plain and let go without a drag; they are counted when let go. A press anywhere outside the name being edited keeps what was typed, and then does what it does anyway"),
    nothing(&[NAME_FIELD], Click, Keys::ANY, "a press in the name being edited, a track's or a take's, is left to the text and does nothing"),
    on(BODY, Drag, Keys::ANY, "Moves the track, or all selected tracks with the tracks inside them when it is one of them, to where it is let go, as one undo step: onto the middle half of a row as the last track inside it, on its upper or lower quarter before or after it (as the first inside an open folder), below the last row to the end of the list. A line or a lit header shows where.")
        .when("Starts after 4 points, from a press without ⌘ or ⇧. No drop on itself or inside itself. The view does not scroll at the edges"),
    nothing(NOT_SWIPED, Drag, Keys::ANY, "a button acts at the press and is not dragged"),
    on(&[MUTE, SOLO, ARM], Drag, SWITCHED, "Swipes: each header's same button the pointer passes over takes the state the press gave, as one undo step with the press. A press on a selected track's M or S set all the selected; the swipe adds what it passes. R arms its own track and those passed.")
        .when("Over the same button of other headers, in any order; back over one already passed changes nothing. Not on a click track's R"),
    on(BODY, Escape, Keys::ANY, "Ends the drag: no track moves, and the click that would select does not happen either."),
    // The buttons, at the press.
    on(&[MUTE], Click, SWITCHED, "Toggles mute on the track, or on all selected tracks when it is one of them; an unselected track becomes the selection first. On the press, so a swipe can carry on; ⌘ is a plain press here.")
        .when("On line 1 of every row, in the same column at every depth of folders"),
    on(&[SOLO], Click, PLAIN, "Toggles solo on the track, or on all selected tracks when it is one of them; an unselected track becomes the selection first. On the press, so a swipe can carry on."),
    on(&[SOLO], Click, Keys::held(CMD).free(ALT | CTRL), "Solos this track alone: every other track's solo goes off, as one undo step. The selection stays as it is."),
    on(&[ARM], Click, SWITCHED, "Toggles record-arm on that track alone and leaves the selection of tracks as it is. On the press, so a swipe can carry on; ⌘ is a plain press here.")
        .when("Not on a click track, not on a frozen one and not on a track inside a frozen folder: its room stays empty, so the columns keep their place"),
    on(&[AS_ONE], Click, PLAIN, "Toggles whether the tracks inside the folder are edited as one, on all selected tracks when it is one of them; an unselected folder becomes the selection first.")
        .when("On a folder, among the buttons of line 2"),
    on(&[FREEZE], Click, PLAIN, "Unfreezes the selected tracks when all are frozen, a folder with every track inside it; an unselected track becomes the selection first. While a freeze or a render in place is under way the button fills with its progress, and a press stops it. On a frozen track that plays live (its file is lost or stale: a red edge) the press freezes it again. Freezing itself is in the header's right-click menu.")
        .when("On line 1, after a folder's triangle and before the name, 18 points wide: only on a track or a folder that is itself frozen, or being frozen or rendered in place. Not on a track frozen with its folder, which is unfrozen there"),
    on(&[INSTRUMENT], Click, PLAIN, "Opens the window of that track's instrument plug-in; an unselected track becomes the selection first.")
        .when("Among the buttons of line 2, on a track with an instrument plug-in"),
    on(&[FX], Click, PLAIN, "Opens the list of that track's fx under the button, or closes it when it is that track's that is open; an unselected track becomes the selection first.")
        .when("First of the buttons of line 2; not on a click track. Its rack lights a unit for each fx that runs, up to three, and is dim, border and all, while the chain is bypassed, the track is frozen or it is inside a frozen folder"),
    on(&[FX_DOT], Click, PLAIN, "Bypasses that track's whole fx chain, or switches it back on, as one undo step: each fx keeps its own switch for when the chain comes back. An unselected track becomes the selection first. On a frozen track, and on a track inside a frozen folder, the press only selects: its chain plays as rendered audio, and the tooltip says so.")
        .when("Right after the fx button, on a track whose chain is not empty; it wraps with the button. Green while the chain is on, an amber ring while it is bypassed, grey on a frozen track and on a track inside a frozen folder"),
    on(&[IO], Click, PLAIN, "Opens the io list under the button: the track's input, what it gets, its sends and its output. A press on the button of the open list closes it; an unselected track becomes the selection first.")
        .when("Line 2, after fx; not on a click track. Its lower arrow is amber while the track sends, its upper green while it gets a send and red while it is armed"),
    on(&[AUTO_ROWS], Click, PLAIN, "Shows or hides that track's own automation rows and, under them, the row where one is added: a track without automation shows that row alone. Showing them brings back the rows hidden one by one. The key shows or hides every track's. An unselected track becomes the selection first."),
    on(&[AUTO_MODE], Click, PLAIN, "Steps the automation mode of the selected tracks on to the one after this track's: off, read, touch, latch; an unselected track becomes the selection first.")
        .when("The word after the automation icon, on a track with automation lanes"),
    on(&[MORE], Click, PLAIN, "Makes that track's row tall enough to show every button: 68 points from 48, or taller. No undo step: it is the view's. An unselected track becomes the selection first.")
        .when("At the end of the last line shown, in a row whose buttons wrap past the lines it has room for; it says how many are hidden"),
    on(&[INPUT], Click, PLAIN, "Selects just that track and opens the menu of its inputs under the name.")
        .when("Among the buttons of line 2, on an armed track"),
    on(&[MONITOR], Click, Keys::ANY, "Switches whether that track hears its input, on that track alone and whatever is held, as one undo step; the selection of tracks stays as it is, as with R.")
        .when("After the input, on an armed track that records audio: not on a track that takes MIDI, nor on a click track. Lit in the accent while it is on; disarming the track by hand switches it off"),
    on(&[MUTE, SOLO, ARM], Escape, Keys::ANY, "Takes the press and its swipe back: every switch is as it was and there is no undo step."),
    on(NOT_SWIPED, Escape, Keys::ANY, "On a button held: what Escape does with no button down (deselects all, or clears the range when nothing is selected)."),
    // The menu of inputs, which has every press while it is open.
    on(&[INPUT_ROW], Click, Keys::ANY, "Gives the track that input (an audio input, or a MIDI port, channel or device map; the first line, No input, takes its R, its input and its monitor away), selects the track alone and closes the menu. A MIDI output's port shows its channels in the same place instead.")
        .when("While the menu of inputs is open"),
    on(&[INPUT_BESIDE], Click, Keys::ANY, "Closes the menu and selects its track alone; the press goes no further.")
        .when("Anywhere in the window but on a row of the menu"),
    on(&[INPUT_ROW], Hover, Keys::ANY, "The row under the pointer lights up."),
    on(&[IO], Hover, Keys::ANY, "The button lifts, and the headers of the tracks it is connected to are outlined: amber where it sends to, green where it gets a send from, by sends that are on. After a rest a tooltip gives its name.")
        .when("While nothing is held"),
    on(&[MUTE, SOLO, ARM, AS_ONE, FREEZE, INSTRUMENT, FX, FX_DOT, AUTO_ROWS, AUTO_MODE, MORE, INPUT, MONITOR], Hover, Keys::ANY, "The button lifts. After a rest a tooltip gives its name, its key and its action."),
    // The pan.
    on(&[PAN], Drag, Keys::PLAIN.free(CMD | ALT | CTRL), "Turns the pan knob of that track alone, which becomes the selection, as one undo step: up or right turns it right, 52 points from hard left to hard right, measured from the press; written to its automation lane when that is being written.")
        .when("Line 1, between R and the level, in a header at least 232 points wide. ⌘ and ⇧ do not select here. Not on a track inside a frozen folder, whose pan is in the folder's files: the press does nothing there, and the tooltip and the status line say where to unfreeze")
        .cursor("ResizeVertical"),
    on(&[PAN], Drag, Keys::held(SHIFT).free(CMD | ALT | CTRL), "Pans ten times finer. ⇧ is read every frame: what was dragged before it went down or up stays, and only what follows goes at the new rate, so the value never jumps."),
    on(&[PAN], Double, Keys::ANY, "Centres the pan of that track, which becomes the selection, at the second press.")
        .when("Two presses within 0.5 s; one that moved more than 2 points is not the first of two"),
    nothing(&[PAN], Click, Keys::ANY, "a single click changes nothing, not even the selection"),
    on(&[PAN], Escape, Keys::ANY, "Puts the pan back where it was and ends the drag."),
    on(&[PAN], Hover, Keys::ANY, "Its position (C, L30, R100) is written under the level, in a row of two lines; also while it is dragged.")
        .cursor("ResizeVertical"),
    // The level block: the meter and the volume in one.
    on(&[LEVEL], Drag, Keys::PLAIN.free(CMD | ALT | CTRL), "Sets the volume of that track alone, which becomes the selection, as one undo step, to a tenth of a dB: right is louder on the block, up on the thin meter, on the block's law over its width (never less than 60 points; 30 up the meter), measured from the press; written to its automation lane when that is being written.")
        .when("At the right end of line 1: 64 points wide in a header of 300 or more, 40 from 236, and below that a thin meter the row's height. ⌘ and ⇧ do not select here. Not on a track inside a frozen folder, whose volume is in the folder's files: the press does nothing there, and the tooltip and the status line say where to unfreeze")
        .cursor("ResizeHorizontal; ResizeVertical on the thin meter"),
    on(&[LEVEL], Drag, Keys::held(SHIFT).free(CMD | ALT | CTRL), "Ten times finer. ⇧ is read every frame: what was dragged before it went down or up stays."),
    on(&[LEVEL], Double, Keys::ANY, "Puts the volume of that track, which becomes the selection, back to 0 dB, at the second press.")
        .when("Two presses within 0.5 s; one that moved more than 2 points is not the first of two"),
    nothing(&[LEVEL], Click, Keys::ANY, "a single click changes nothing, not even the selection"),
    on(&[LEVEL], Escape, Keys::ANY, "Puts the volume back where it was and ends the drag."),
    on(&[LEVEL], Hover, Keys::ANY, "The volume is written under the block (−4.0 dB), in a row of two lines and a block of 40 points or more; also while it is dragged.")
        .cursor("ResizeHorizontal; ResizeVertical on the thin meter"),
    on(&[CLIP], Click, Keys::ANY, "Clears the clip mark of that track, at the press; the selection stays.")
        .when("The last 4 points of the block, the top 3 of the thin meter; lit from a sample at full scale until it is clicked"),
    nothing(&[CLIP], Drag, Keys::ANY, "the press is the mark's: no volume is dragged from it"),
    // A folder's triangle.
    on(&[TRIANGLE], Click, Keys::ANY, "Folds or unfolds the folder, at the press; the selection stays.")
        .when("On a track with tracks inside it; it wins over the name and the header's drag, and loses to the lower edge"),
    on(&[TRIANGLE, CLIP], Escape, Keys::ANY, "What Escape does with no button down: deselects all, or clears the range when nothing is selected."),
    // The lower edge.
    on(&[GRIP], Drag, Keys::ANY, "Sets that track's own height, 24 to 520 points, or the height of all selected tracks when it is one of them; within 2 points of the common height it lands on it, and within 6 of 24, 48 and 68, the heights of one, two and three whole lines. No undo step: it is the view's.")
        .when("The lowest 4 points of a track's own row, across the header; it wins over the triangle, the buttons and the header's drag. It holds from the press, with no distance to start: a press alone already gives every selected track the height of the one pressed")
        .cursor("ResizeVertical"),
    on(&[GRIP], Double, Keys::ANY, "Puts the height of the track, or of all selected tracks when it is one of them, back to the common height, at the second press.")
        .when("Second press on the same track's edge within 0.5 s"),
    on(&[GRIP], Escape, Keys::ANY, "Puts every track's height back to what it was at the press."),
    // The right edge, which sets the width of every header.
    on(&[EDGE], Drag, Keys::ANY, "Sets the width of the headers, 196 to 520 points, and of the take rows', the automation rows' and the global lanes' headers with them. No undo step: it is the view's.")
        .when("The last 4 points of the headers, at their right edge, as high as the timeline: beside the ruler and the global lanes' labels, the tracks' rows, the empty space under the last of them and the foot. It wins over the lower edges (a track's, the Tempo lane's), the labels and the foot, and leaves the lanes alone, where an item at the left end is trimmed. It holds from the press")
        .cursor("ResizeColumn"),
    on(&[EDGE], Double, Keys::ANY, "Puts the width back to 248 points, at the second press.")
        .when("Second press on the edge within 0.5 s"),
    on(&[EDGE], Escape, Keys::ANY, "Puts the width back to what it was at the press."),
    on(&[EDGE], Hover, Keys::ANY, "The edge lights up in the accent colour from the ruler to the foot; also while it is dragged.")
        .cursor("ResizeColumn"),
    // Under the last header, and the foot.
    on(&[BELOW], Double, Keys::ANY, "Clears the selection of tracks and adds a track at the bottom of the list, at the second press.")
        .when("Two presses under the last row within 0.5 s, here or in the lanes"),
    nothing(&[BELOW], Click, Keys::ANY, "a single click under the last header selects and deselects nothing"),
    nothing(&[BELOW], Drag, Keys::ANY, "nothing is there to take hold of"),
    on(&[BELOW, FOOT], Escape, Keys::ANY, "What Escape does with no button down: deselects all, or clears the range when nothing is selected."),
    on(&[FOOT], Click, Keys::ANY, "Shows every hidden track again, and the master's and the monitor's rows, at the press.")
        .when("A bar pinned under the headers while tracks, or the master's or the monitor's row, are hidden or a visibility set is shown; it takes every press on it, and with no track hidden the press does nothing"),
    on(&[FOOT], Hover, Keys::ANY, "The foot lights up, and 'Show all' with it.")
        .when("While tracks are hidden"),
    // The master and the monitor, pinned under the headers (`timeline/pinned.rs`): every
    // press there is theirs, and none reaches a track scrolled beneath them.
    on(&[PIN_MASTER_LEVEL], Drag, Keys::PLAIN.free(CMD | ALT | CTRL), "Sets the master's volume as one undo step, to a tenth of a dB, as its fader in the mixer: right is louder on the block, up on the thin meter; written to its lane while its automation writes.")
        .when("The master's row, pinned under the tracks' headers with the monitor's under it: the tracks scroll beneath them. Its level block stands in the tracks' column and shows the master's meter")
        .cursor("ResizeHorizontal; ResizeVertical on the thin meter"),
    on(&[PIN_MONITOR_LEVEL], Drag, Keys::PLAIN.free(CMD | ALT | CTRL), "Sets the monitor level: this machine's, kept when let go, and not an undo step.")
        .when("The monitor's row, the last: its block has the level and no meter, as its strip in the mixer")
        .cursor("ResizeHorizontal; ResizeVertical on the thin meter"),
    on(PIN_LEVELS, Drag, Keys::held(SHIFT).free(CMD | ALT | CTRL), "Ten times finer. ⇧ is read every frame: what was dragged before it went down or up stays."),
    on(&[PIN_MASTER_LEVEL], Double, Keys::ANY, "Puts the master's volume back to 0 dB, at the second press.")
        .when("Two presses within 0.5 s; one that moved more than 2 points is not the first of two"),
    on(&[PIN_MONITOR_LEVEL], Double, Keys::ANY, "Puts the monitor level back to 0 dB, at the second press."),
    nothing(PIN_LEVELS, Click, Keys::ANY, "a press let go where it was leaves the value, and selects nothing"),
    on(&[PIN_MASTER_LEVEL], Escape, Keys::ANY, "Puts the master's volume back where it was and ends the drag."),
    on(&[PIN_MONITOR_LEVEL], Escape, Keys::ANY, "Takes the drag back: the monitor level is what it was at the press."),
    on(PIN_LEVELS, Hover, Keys::ANY, "The level is written under the block, in a row of two lines and a block of 40 points or more; also while it is dragged.")
        .cursor("ResizeHorizontal; ResizeVertical on the thin meter"),
    on(&[PIN_MASTER_FX], Click, Keys::ANY, "Opens the list of the master's fx under the button, or closes it when it is open: the list a track's fx button opens, without the chain's switch. On the press.")
        .when("Line 2 of the master's row, in a row of 48 points: until it has a height of its own a row is 48 high while the tracks' common height is 48 or more, else 24"),
    on(&[PIN_MONITOR_BUTTON], Click, Keys::ANY, "Toggles mute, dim, mono or swap of the monitor, on the press.")
        .when("Mute is the M in the tracks' M column; Dim, Mono and Swap are words on line 2, in a row of 48 points"),
    nothing(&[PIN_MASTER_FX, PIN_MONITOR_BUTTON], Drag, Keys::ANY, "a button acts at the press and is not dragged"),
    on(&[PIN_MASTER_FX, PIN_MONITOR_BUTTON], Hover, Keys::ANY, "The button lifts. After a rest a tooltip gives its name."),
    on(&[PIN_MASTER_FX, PIN_MONITOR_BUTTON], Escape, Keys::ANY, "On a button held: what Escape does with no button down (deselects all, or clears the range when nothing is selected)."),
    nothing(PIN_DEAD, Click, Keys::ANY, "the master and the monitor are not tracks: a press selects nothing, as on their strips, and reaches no track scrolled beneath them"),
    nothing(PIN_DEAD, Double, Keys::ANY, "their names are not edited, and no track is added from there"),
    nothing(PIN_DEAD, Drag, Keys::ANY, "nothing is there to take hold of: the rows do not move, and no band is drawn from beside them"),
    on(PIN_DEAD, Escape, Keys::ANY, "What Escape does with no button down: deselects all, or clears the range when nothing is selected."),
    on(&[PIN_GRIP], Drag, Keys::ANY, "Sets the height of that row alone, the master's or the monitor's, 24 to 520 points and never more than leaves the tracks 72: up is higher. Within 2 points of the height it has without one of its own it goes back to that, and within 6 of 24, 48 and 68 it lands on it. No undo step: it is the view's.")
        .when("The line over the row and its highest 4 points, across the header: the rows stand on the timeline's end, so it is their upper edge that moves. It holds from the press")
        .cursor("ResizeVertical"),
    on(&[PIN_GRIP], Double, Keys::ANY, "Puts the row's height back to the one that follows the tracks', at the second press.")
        .when("Second press on the same row's edge within 0.5 s"),
    on(&[PIN_GRIP], Escape, Keys::ANY, "Puts the row's height back to what it was at the press."),
    on(PIN_MENUS, Right, Keys::ANY, "Opens the menu of that row, which hides it among other things: the Master menu, as a right click on the master's strip does, or the Monitor's."),
    nothing(&[PIN_LANES], Right, Keys::ANY, "the right button is not read there: no menu opens from under the pinned rows"),
    // A comment's pin on the track, after its name (`comments.rs`).
    on(&[COMMENT_PIN], Click, Keys::PLAIN.free(CMD | SHIFT | ALT), "Opens its conversation under the pin: it selects nothing and moves nothing. On the press. A press on another pin opens that one instead.")
        .cursor("Stays an arrow"),
    nothing(&[COMMENT_PIN], Drag, Keys::ANY, "the press is the pin's: a drag from it moves no track"),
];
