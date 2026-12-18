//! The Editor: the piano roll, its keys, the velocity lane, the drum grid and its ruler;
//! and on an audio item the Waveform view (16a): its gain line, its waveform and its stretch;
//! and the Pitch view's notes found.
//!
//! A press takes the first of these that is under it: the key chooser while it is open,
//! the head's buttons, an end of the item, the ruler, the keys, the velocity lane, the
//! notes. Every press in the Editor gives it the keys (the note shortcuts); a press
//! outside it gives them back to the timeline. The Editor's top edge is the lower zone's
//! (`panels`). `⌥` is the pencil: it draws where nothing is, and takes away what is drawn
//! (design page `#tools`).

use super::Kind::{Click, Double, Drag, Escape, Hover, Pinch, Right, Wheel};
use super::{ALT, CMD, CTRL, Gesture, Keys, Place, SHIFT, Zone, nothing, on};

const Z: Zone = Zone::Editor;
pub(crate) const ANYWHERE: Place = Place(Z, "Anywhere in the Editor");
pub(crate) const REST: Place = Place(Z, "Editor head and the space between its parts");
pub(crate) const PIANO_BUTTON: Place = Place(Z, "Editor button: Piano roll");
pub(crate) const GRID_BUTTON: Place = Place(Z, "Editor button: Drum grid");
pub(crate) const MAP_BUTTON: Place = Place(Z, "Editor button: the drum map's name");
pub(crate) const QUANTIZE: Place = Place(Z, "Editor button: Quantize");
pub(crate) const STRENGTH: Place = Place(Z, "Editor button: a Quantize strength");
pub(crate) const STEP: Place = Place(Z, "Editor button: Step");
pub(crate) const KEY_BUTTON: Place = Place(Z, "Editor button: Key");
pub(crate) const GRID_CHOICE: Place = Place(Z, "Editor button: Grid");
pub(crate) const CHANNEL_BUTTON: Place = Place(Z, "Editor button: the channel shown");
pub(crate) const CHANNEL_NOTE: Place = Place(Z, "Note of a channel not shown");
pub(crate) const KEY_NONE: Place = Place(Z, "Key chooser: No key");
pub(crate) const KEY_ROOT: Place = Place(Z, "Key chooser: a root");
pub(crate) const KEY_SCALE: Place = Place(Z, "Key chooser: a scale");
pub(crate) const KEY_FRAME: Place = Place(Z, "Key chooser: between its buttons");
pub(crate) const KEY_BESIDE: Place = Place(Z, "Anywhere in the Editor beside the open key chooser");
pub(crate) const RULER: Place = Place(Z, "Editor ruler");
pub(crate) const END_TAB: Place = Place(Z, "Item end in the Editor's ruler");
pub(crate) const END_LINE: Place = Place(Z, "Item end line in the notes");
pub(crate) const PIANO_KEY: Place = Place(Z, "Piano key");
pub(crate) const DRUM_ROW: Place = Place(Z, "Drum row's name");
pub(crate) const VELOCITY_BAR: Place = Place(Z, "Velocity bar");
pub(crate) const VELOCITY_LANE: Place = Place(Z, "Velocity lane beside the bars");
pub(crate) const LANE_NAME: Place = Place(Z, "Name of a lane under the notes");
pub(crate) const LANE_FIELD: Place = Place(Z, "Name or value being typed in a lane");
pub(crate) const LANE_BORDER: Place = Place(Z, "Border over a lane under the notes");
pub(crate) const CONTROL_EVENT: Place = Place(Z, "Controller event in the lane");
pub(crate) const CONTROL_LANE: Place = Place(Z, "Controller lane off its events");
pub(crate) const NOTE_BODY: Place = Place(Z, "Note body");
pub(crate) const NOTE_END: Place = Place(Z, "Note end");
pub(crate) const HIT: Place = Place(Z, "Hit of the drum grid");
pub(crate) const ROLL_EMPTY: Place = Place(Z, "Empty space of the piano roll");
pub(crate) const ROLL_GHOST: Place = Place(Z, "Ghost note in the piano roll");
pub(crate) const DRUM_EMPTY: Place = Place(Z, "Empty space of the drum grid");
pub(crate) const DRUM_GHOST: Place = Place(Z, "Ghost hit in the drum grid");
pub(crate) const VIEW_BUTTON: Place = Place(Z, "Editor button: Waveform or Pitch");
pub(crate) const GAIN_MENU: Place = Place(Z, "Editor button: Gain line ▾");
pub(crate) const GAIN_POINT: Place = Place(Z, "Gain point in the Waveform view");
pub(crate) const GAIN_LINE: Place = Place(Z, "Gain line between its points");
pub(crate) const WAVEFORM: Place = Place(Z, "Waveform off the gain line");
pub(crate) const WAVE_FADE: Place = Place(Z, "Fade corner or end in the Waveform view");
pub(crate) const WAVE_GAIN: Place = Place(Z, "Item gain handle in the Waveform view");
pub(crate) const WAVE_MARKER: Place = Place(Z, "Warp marker in the Waveform view");
pub(crate) const PITCH_NOTE: Place = Place(Z, "Note found in the Pitch view");
pub(crate) const PITCH_GROUND: Place = Place(Z, "Pitch view off the notes");
pub(crate) const PITCH_CUT: Place = Place(Z, "Cut between two notes in the Pitch view");
pub(crate) const PITCH_NOTE_END: Place = Place(Z, "End of a note in the Pitch view");
pub(crate) const PITCH_HANDLE: Place = Place(Z, "Ends' handle of a selected note in the Pitch view");
pub(crate) const PITCH_FORMANT: Place = Place(Z, "Formant handle of a selected note in the Pitch view");
pub(crate) const PITCH_WAVE: Place = Place(Z, "Editor button: Wave");
pub(crate) const PITCH_DO: Place = Place(Z, "Editor button: Correct, Vibrato, Ends or As sung");
pub(crate) const PITCH_AMOUNT: Place = Place(Z, "Editor button: an amount of Correct, Vibrato or Ends");
// The Follow view of a drum part that follows a track (16b).
pub(crate) const FOLLOW_VIEW: Place = Place(Z, "Editor button: Follow or Drum grid, of a part that follows");
pub(crate) const FOLLOW_SOURCE: Place = Place(Z, "Follow view button: Follows ▾");
pub(crate) const FOLLOW_BUTTON: Place = Place(Z, "Follow view button: Another take or Keep as notes");
pub(crate) const FOLLOW_CHOICE: Place = Place(Z, "Follow view chip: a drum it plays, its fills, its feel");
pub(crate) const FOLLOW_TIGHT: Place = Place(Z, "Follow view groove: how closely it follows");
pub(crate) const FOLLOW_DOT: Place = Place(Z, "Section's dot on the pad");
pub(crate) const FOLLOW_PAD: Place = Place(Z, "The pad away from the dots");
pub(crate) const FOLLOW_REST: Place = Place(Z, "Follow view elsewhere: the settings' words, the hits");
// The Trackpad view in the drum grid (16c) and the piano roll (16d). Fingers on the trackpad
// are not the pointer and have no line: the view says what they do.
pub(crate) const TRACKPAD_BUTTON: Place = Place(Z, "Editor button: Trackpad, in the drum grid and the piano roll");
pub(crate) const TRACKPAD_MODE: Place = Place(Z, "Trackpad view button: Fingers play, or Set pads (drums) or Pointer (notes)");
pub(crate) const TRACKPAD_CHOICE: Place =
    Place(Z, "Trackpad view chip: a layout, Step input, a drum for the chosen pad; the notes' octave, holding and moving");
pub(crate) const TRACKPAD_PAD: Place = Place(Z, "Pad in the Trackpad view's picture");
pub(crate) const TRACKPAD_REST: Place = Place(Z, "Trackpad view elsewhere: around the picture, the settings' words");

const BUTTONS: &[Place] = &[
    PIANO_BUTTON,
    GRID_BUTTON,
    MAP_BUTTON,
    QUANTIZE,
    STRENGTH,
    STEP,
    KEY_BUTTON,
    GRID_CHOICE,
    CHANNEL_BUTTON,
    VIEW_BUTTON,
    GAIN_MENU,
    PITCH_WAVE,
    PITCH_DO,
    PITCH_AMOUNT,
    FOLLOW_VIEW,
    FOLLOW_SOURCE,
    FOLLOW_BUTTON,
    FOLLOW_CHOICE,
    TRACKPAD_BUTTON,
    TRACKPAD_MODE,
    TRACKPAD_CHOICE,
];
/// The gain line: a point of it is within 6 points of the pointer, the line within 5.
const GAIN: &[Place] = &[GAIN_POINT, GAIN_LINE];
const WAVE: &[Place] = &[GAIN_POINT, GAIN_LINE, WAVEFORM];
const CHOOSER: &[Place] = &[KEY_NONE, KEY_ROOT, KEY_SCALE, KEY_FRAME, KEY_BESIDE];
const ENDS: &[Place] = &[END_TAB, END_LINE];
const ROW_NAMES: &[Place] = &[PIANO_KEY, DRUM_ROW];
/// A note of the piano roll: its ends are the 4 points inside each end of one at least 12 wide.
const NOTE: &[Place] = &[NOTE_BODY, NOTE_END];
const NOTES: &[Place] = &[NOTE_BODY, NOTE_END, HIT];
/// A ghost, a note of another item of the lane, is pressed as a note of that item (#editor-neighbours).
const IN_ROLL: &[Place] = &[ROLL_EMPTY];
const IN_DRUMS: &[Place] = &[DRUM_EMPTY];
const EMPTY: &[Place] = &[ROLL_EMPTY, DRUM_EMPTY];
const GHOSTS: &[Place] = &[ROLL_GHOST, DRUM_GHOST];
/// Every place but a drum's name, which has its row's menu.
/// Where a right click opens no menu (a drum row's name has its own line).
const NO_MENU: &[Place] = &[
    REST,
    PIANO_BUTTON,
    GRID_BUTTON,
    MAP_BUTTON,
    QUANTIZE,
    STRENGTH,
    STEP,
    KEY_BUTTON,
    GRID_CHOICE,
    CHANNEL_BUTTON,
    CHANNEL_NOTE,
    KEY_NONE,
    KEY_ROOT,
    KEY_SCALE,
    KEY_FRAME,
    KEY_BESIDE,
    RULER,
    END_TAB,
    END_LINE,
    PIANO_KEY,
    VELOCITY_BAR,
    VELOCITY_LANE,
    LANE_NAME,
    LANE_FIELD,
    LANE_BORDER,
    CONTROL_LANE,
    VIEW_BUTTON,
    GAIN_MENU,
    GAIN_POINT,
    GAIN_LINE,
    WAVEFORM,
    WAVE_FADE,
    WAVE_GAIN,
    WAVE_MARKER,
    PITCH_NOTE,
    PITCH_GROUND,
    PITCH_CUT,
    PITCH_NOTE_END,
    PITCH_HANDLE,
    PITCH_FORMANT,
    PITCH_WAVE,
    PITCH_DO,
    PITCH_AMOUNT,
    FOLLOW_VIEW,
    FOLLOW_SOURCE,
    FOLLOW_BUTTON,
    FOLLOW_CHOICE,
    FOLLOW_TIGHT,
    FOLLOW_DOT,
    FOLLOW_PAD,
    FOLLOW_REST,
    TRACKPAD_BUTTON,
    TRACKPAD_MODE,
    TRACKPAD_CHOICE,
    TRACKPAD_PAD,
    TRACKPAD_REST,
];

/// The controller lane: an event is within 6 points of its dot.
const CONTROL: &[Place] = &[CONTROL_EVENT, CONTROL_LANE];

/// `⌘` there only takes the snap away, and the line says so.
const SNAPPED: Keys = Keys::PLAIN.free(SHIFT | ALT | CTRL);
const UNSNAPPED: Keys = Keys::held(CMD).free(SHIFT | ALT | CTRL);
const PLAIN: Keys = Keys::PLAIN.free(ALT | CTRL);
/// No key but `⌃`: `⌥` alone is the pencil on a note, which deletes it.
const NOT_ALT: Keys = Keys::PLAIN.free(CTRL);
const SHIFTED: Keys = Keys::held(SHIFT).free(ALT | CTRL);
const COMMAND: Keys = Keys::held(CMD).free(SHIFT | ALT | CTRL);
/// A drag that `⌥` at the press does not change: `⌘` only takes the snap away.
const DRAGGED: Keys = Keys::PLAIN.free(CMD | SHIFT | CTRL);
const WITH_ALT: Keys = Keys::held(ALT).free(CMD | SHIFT | CTRL);

const AS_NO_BUTTON: &str = "Nothing is held there: it does what Escape does with no button down (deselects all items and tracks, or clears the time range when none is selected).";
const SELECT_ONE: &str = "Selects the note alone and sounds it through the track's instrument: at the press when it was not selected, on release when it was one of several.";
const SELECT_ADD: &str = "Adds the note to the selection at the press and sounds it. One that was selected stays selected with the others: ⇧ never takes one out.";
const SELECT_TOGGLE: &str = "Toggles the note in the selection and sounds it: added at the press, taken out on release when it was in it. With ⇧ as well it is the same.";
const SELECT_ROW: &str = "Selects every note of that pitch from this one to the item's end.";
const MOVE: &str = "Moves the selected notes in time, on the Editor's grid, and in pitch by the rows crossed, heard at each new pitch, as one undo step; a label says the row and the position. Near the sides of the notes the view scrolls along. ⌘: not snapped, read every frame.";
const COPY: &str = "Places copies of the selected notes where they are dragged and leaves the notes. ⌘: not snapped.";

pub(crate) const LINES: &[Gesture] = &[
    // Anywhere: the wheel and the pinch, and what is not there.
    on(&[ANYWHERE], Wheel, Keys::PLAIN.free(ALT | CTRL), "Scrolls time sideways and the rows up and down, by points. Scrolling time until the playhead is out of sight stops the view following it. The Waveform view has no rows: a wheel that turns only up and down scrolls its time.")
        .when("Over the head, the keys, the ruler, the notes and the velocity lane alike"),
    on(&[ANYWHERE], Wheel, Keys::held(SHIFT).free(ALT | CTRL), "A wheel that turns only up and down scrolls time sideways, not the rows."),
    on(&[ANYWHERE], Wheel, Keys::held(CMD).free(SHIFT | CTRL), "Zooms time about the pointer, from 4 to 4000 points a second; up or away zooms out (in, with the setting Invert horizontal zoom); on an audio item to 16 points a sample of its source."),
    on(&[ANYWHERE], Wheel, Keys::held(CMD | ALT).free(SHIFT | CTRL), "Zooms the rows' height about the row under the pointer, from 6 to 36 points, up or away lower (taller, with the setting Invert vertical zoom); the piano roll and the drum grid each keep their own, and the Pitch view has the piano roll's. In the Waveform view it zooms the waveform's height, 1 to 64 times its level: how it is drawn, never the gain, and the scale's numbers follow."),
    on(&[ANYWHERE], Pinch, Keys::PLAIN.free(CMD | SHIFT | CTRL), "Zooms time about the pointer."),
    on(&[ANYWHERE], Pinch, WITH_ALT, "Zooms the rows' height about the row under the pointer, or the waveform's height."),
    on(&[NOTE_BODY, NOTE_END, HIT], Right, Keys::ANY, "Opens the notes' menu: cut, copy, paste, duplicate, quantize, transpose, mute, channel, a Velocity submenu and delete, for the selected notes. A note that was not selected is selected alone first; one of several selected keeps the selection, as an item does."),
    on(&[ROLL_EMPTY, ROLL_GHOST, DRUM_EMPTY, DRUM_GHOST], Right, Keys::ANY, "Opens the menu of the notes' empty space: Paste notes, Select all, Add a note. The selection stays."),
    on(&[CONTROL_EVENT], Right, Keys::ANY, "Opens the events' menu: cut, copy, paste, set the value, to automation, delete, for the selected events. An event that was not selected is selected alone first."),
    nothing(NO_MENU, Right, Keys::ANY, "the Editor has no menu there"),
    on(&[REST], Click, Keys::ANY, "Gives the keys to the Editor, as every press in it does, and nothing else.")
        .when("The head beside its buttons, the gaps between the parts, a row of keys that is not there, the Waveform view's level scale, the Pitch view's keys, and the whole Editor while it shows no item"),
    nothing(&[REST], Drag, Keys::ANY, "nothing is there to take"),
    // A part that follows (16b): its two views, and the Follow view.
    on(&[FOLLOW_VIEW], Click, Keys::ANY, "Shows the part in that view, on the press, and keeps it for the track: its parts open in that view from then on. The Drum grid shows the hits made, as any drum item's; a change to one makes the part plain notes.")
        .when("On a part that follows a track; the button of the view shown does nothing"),
    on(&[FOLLOW_SOURCE], Click, Keys::ANY, "Opens the menu of what the part follows, under the button, on the press: every other track, the one followed ticked, and Nothing: its own groove. A line makes the part follow it, one undo step."),
    on(&[FOLLOW_BUTTON], Click, Keys::ANY, "Another take re-rolls what the source leaves open, the same point giving other hits; Keep as notes stops following and leaves the hits as the item's own notes. On the press, one undo step."),
    on(&[FOLLOW_CHOICE], Click, Keys::ANY, "Plays or leaves out that drum, or chooses where the fills go or the feel. The hits change at once, one undo step."),
    on(&[FOLLOW_TIGHT], Click, Keys::ANY, "Takes the groove: the drag after it sets how closely the part follows. Nothing changes until it moves.")
        .when("While the part follows a track; with nothing to follow the groove rests"),
    on(&[FOLLOW_TIGHT], Drag, Keys::ANY, "Sets how closely the kick and the accents keep to the source's hits, 0 to 100 %, by the width of the groove, the hits made again as it moves; one undo step when let go."),
    on(&[FOLLOW_TIGHT], Double, Keys::ANY, "Puts how closely back to 70 %."),
    on(&[FOLLOW_DOT], Click, Keys::PLAIN.free(CMD | ALT | CTRL), "Chooses that section: the settings and the hits show it. Nothing changes."),
    on(&[FOLLOW_DOT], Drag, Keys::PLAIN.free(CMD | ALT | CTRL), "Moves the section's point where the pointer goes, the hits made again as it moves; one undo step when let go."),
    on(&[FOLLOW_DOT, FOLLOW_PAD], Drag, Keys::held(SHIFT).free(CMD | ALT | CTRL), "Moves every section's point by the way the pointer goes, keeping how they lie to each other; one undo step when let go."),
    on(&[FOLLOW_DOT, FOLLOW_PAD], Click, Keys::held(SHIFT).free(CMD | ALT | CTRL), "Takes every section's point for the drag after it. Nothing changes until it moves."),
    on(&[FOLLOW_PAD], Click, Keys::PLAIN.free(CMD | ALT | CTRL), "Puts the chosen section's point there, the hits made again; the drag after it goes on moving it. One undo step.")
        .when("Further than 12 points from every dot"),
    on(&[FOLLOW_PAD], Drag, Keys::PLAIN.free(CMD | ALT | CTRL), "Moves the chosen section's point with the pointer, as one undo step with the press."),
    on(&[FOLLOW_PAD], Double, Keys::ANY, "Puts the chosen section's point back in the middle of the pad."),
    on(&[FOLLOW_DOT, FOLLOW_PAD, FOLLOW_TIGHT], Escape, Keys::ANY, "Takes the drag back: the points and how closely are as they were before the press."),
    nothing(&[FOLLOW_REST], Click, Keys::ANY, "the settings' words and the hits are shown only: hits are edited in the Drum grid"),
    nothing(&[FOLLOW_REST], Drag, Keys::ANY, "nothing is there to take"),
    // The Trackpad view (16c).
    on(&[TRACKPAD_BUTTON], Click, Keys::ANY, "Shows or hides the Trackpad view, on the press: the trackpad drawn as the pads it is cut into, their settings, and the drum grid or piano roll beside them, narrower. Shown, the trackpad plays (Fingers play): the kit through the drum map, or the notes of the key at the playhead."),
    on(&[TRACKPAD_MODE], Click, Keys::ANY, "Fingers play: the trackpad is the pads, the pointer held still, its taps and scrolls drums; Escape, Set pads or Moody leaving the front gives it back. Set pads (Pointer on notes): the trackpad is the pointer again, and a click on a pad chooses it. On the press."),
    on(&[TRACKPAD_CHOICE], Click, Keys::ANY, "A layout cuts the trackpad into those pads, each layout keeping its own; Off and On are Step input, as the Step button; a drum gives the chosen pad that row of the map, or Nothing. A change to the pads is a change to the drum map, one undo step. On notes: a layout, − and + an octave, what a held finger does and what moving it sends, kept with the track, one undo step each."),
    on(&[TRACKPAD_PAD], Click, Keys::ANY, "Chooses the pad (outlined in Set pads, where the settings list what it can play) and sounds its drum, or its note or chord, through the track's instrument."),
    nothing(&[TRACKPAD_PAD, TRACKPAD_REST], Drag, Keys::ANY, "the pads are played with fingers on the trackpad, not dragged"),
    nothing(&[TRACKPAD_REST], Click, Keys::ANY, "the picture's frame and the settings' words are shown only"),
    // The head's buttons.
    on(&[PIANO_BUTTON], Click, Keys::ANY, "Clears the track's drum map, on the press: the Editor shows the piano roll.")
        .when("While the drum grid is shown; on the piano roll the button does nothing"),
    on(&[GRID_BUTTON], Click, Keys::ANY, "Sets the track's drum map to General MIDI, on the press, and shows the drum grid from its first row.")
        .when("Not while the drum grid is shown: the press then does nothing"),
    on(&[MAP_BUTTON], Click, Keys::ANY, "Opens the drum maps' menu under the button, on the press: the maps, the one in use ticked and General MIDI marked built in (a line puts the track on that map); New map from this one… and New map from the notes in this item…, which ask for a name in the palette and put the track on the new map; Rename map…, Delete map and Show the file, for a map of your own. Each change is written to the map's file at once and is a step of the undo history.")
        .when("In the drum grid only, where it fits"),
    on(&[QUANTIZE], Click, Keys::ANY, "Quantises the selected notes, or all of them when none is selected, to the Editor's grid at the strength chosen, on the press."),
    on(&[STRENGTH], Click, Keys::ANY, "Chooses the strength Quantize works at (100, 75 or 50); no note is changed."),
    on(&[STEP], Click, Keys::ANY, "Turns step input on or off, on the press: notes played on the track's MIDI input are written at the playhead, a grid step each."),
    on(&[KEY_BUTTON], Click, Keys::ANY, "Opens the key chooser under the button, on the press.")
        .when("Piano roll only"),
    on(&[GRID_CHOICE], Click, Keys::ANY, "Opens the grid's menu under the button, on the press: Follows the zoom or a note value from 1/1 to 1/64, then Straight, Dotted, Triplets, Quintuplets, Septuplets or Other tuplet…, which asks in the palette.")
        .when("On a MIDI item, where it fits"),
    on(&[CHANNEL_BUTTON], Click, Keys::ANY, "Opens the channel menu under the button, on the press: All channels, then each channel the item uses with how many notes and events it has, then Other channel…, which asks in the palette; then Set channel of the selection…, which asks for the channel the selected notes move to, and Show the other channels faintly. With one channel shown its notes are edited as always and the others are grey ghosts behind; new notes and events are written on it. Kept per item with the view.")
        .when("On a MIDI item, piano roll and drum grid alike, where it fits"),
    on(&[CHANNEL_NOTE], Click, Keys::held(ALT).free(SHIFT | CMD | CTRL), "Shows that note's channel, on the press: its notes become the ones edited, and the notes selected of other channels are let go of.")
        .when("While one channel is shown and its ghosts are drawn; without ⌥ the press passes through, as on empty space"),
    nothing(&[CHANNEL_NOTE], Drag, Keys::ANY, "the channel is changed at the press"),
    on(&[VIEW_BUTTON], Click, Keys::ANY, "Shows the audio item in that view, on the press, and keeps it for the track: its audio items open in that view from then on. The Pitch view finds the item's pitch the first time it is shown on a file, and says how far it has got meanwhile.")
        .when("On an audio item: Waveform | Pitch, after its name"),
    on(&[GAIN_MENU], Click, Keys::ANY, "Opens the gain line's menu under it, on the press: Clear the gain line (back to 0 dB) and Even out words (the words between the item's transients moved towards their median level), each one undo step. The item shown becomes the selection.")
        .when("In the Waveform view"),
    on(&[PITCH_WAVE], Click, Keys::ANY, "Shows or hides the item's sound behind the notes, faint, on the press; kept with the view.")
        .when("In the Pitch view"),
    on(&[PITCH_DO], Click, Keys::ANY, "Correct centres the selected notes (all when none) at the strength chosen and sends each to a semitone; Vibrato and Ends set their vibrato, or the amounts of their In and Out, to the amount chosen; As sung puts them back. On the press, one undo step.")
        .when("In the Pitch view, each where it fits"),
    on(&[PITCH_AMOUNT], Click, Keys::ANY, "Chooses the amount the button before it acts at (Correct 100, 75 or 50; Vibrato 100, 50 or 0; Ends 0, 50, 100 or 150); no note is changed."),
    nothing(BUTTONS, Drag, Keys::ANY, "a button acts at the press and does not follow the pointer"),
    // The key chooser, which has every press while it is open.
    on(&[KEY_NONE], Click, Keys::ANY, "Sets no key from the bar at the playhead on, and closes the chooser."),
    on(&[KEY_ROOT], Click, Keys::ANY, "Sets that root for the key in force at the playhead, from where that key began (from bar 1 where there is none); the chooser stays open."),
    on(&[KEY_SCALE], Click, Keys::ANY, "Sets that scale for the key in force at the playhead, from where that key began; the chooser stays open."),
    nothing(&[KEY_FRAME], Click, Keys::ANY, "the chooser's own ground: it stays open, and nothing under it is pressed"),
    on(&[KEY_BESIDE], Click, Keys::ANY, "Closes the chooser and takes the press: nothing under it is pressed.")
        .when("Anywhere in the Editor but its top edge, the Key button too; Escape with no button down closes it as well"),
    nothing(CHOOSER, Drag, Keys::ANY, "the chooser acts at the press and does not follow the pointer"),
    // The ruler.
    on(&[RULER], Click, SNAPPED, "Places the playhead at the pointer, on the Editor's grid, on the press.")
        .when("The 16 points above the notes, off the item's ends"),
    on(&[RULER], Click, UNSNAPPED, "Places the playhead exactly at the pointer."),
    on(&[RULER], Drag, SNAPPED, "Drags the playhead along, on the grid. No loop and no range is made here."),
    on(&[RULER], Drag, UNSNAPPED, "Drags the playhead not snapped. ⌘ is read every frame."),
    // The item's ends.
    on(&[END_TAB], Click, SNAPPED, "Selects the item alone in the timeline, at the press, and on release places the playhead there on the grid: still a click on the ruler.")
        .when("Within 5 points of the item's start or end anywhere in the ruler's height, the nearer of the two; it wins over the ruler")
        .cursor("ResizeHorizontal"),
    on(&[END_TAB], Click, UNSNAPPED, "As the plain click, with the playhead exactly at the pointer. ⌘ is read on release."),
    on(&[END_LINE], Click, Keys::ANY, "Selects the item alone in the timeline, at the press; the playhead stays and so do the selected notes.")
        .when("Within 3 points of the item's start or end in the notes where no note is under the pointer; it wins over the rubber band. With ⌥ alone the line is empty space, where the pencil draws")
        .cursor("ResizeHorizontal"),
    on(ENDS, Drag, SNAPPED, "Trims the item by that end, as its edge in the timeline: onto an edge of another item or the playhead when one is within the snap distance, else onto the Editor's grid; a label says Start or End and the position. The item is selected alone at the press.")
        .when("Starts after 3 points sideways")
        .cursor("ResizeHorizontal"),
    on(ENDS, Drag, UNSNAPPED, "Trims the item by that end exactly, not snapped. ⌘ is read every frame."),
    on(ENDS, Hover, Keys::ANY, "The end's line and its tab in the ruler light up.")
        .cursor("ResizeHorizontal"),
    // The keys and the drums' names.
    on(ROW_NAMES, Click, PLAIN, "Selects every heard note of that row, in place of the notes selected, and sounds its pitch for 0.3 s, on the press.")
        .when("The keyboard left of the piano roll, the names left of the drum grid"),
    on(ROW_NAMES, Click, SHIFTED, "Adds every note of that row to the selection and sounds its pitch; none is taken out."),
    on(ROW_NAMES, Click, COMMAND, "As with ⇧: adds the row's notes to the selection and never takes them out."),
    nothing(&[PIANO_KEY], Drag, Keys::ANY, "a key acts at the press: dragging over the keys selects and plays no more"),
    on(&[DRUM_ROW], Drag, Keys::ANY, "Moves the drum's row up or down the map, where a line shows, on release: written to the map's file as one undo step, the hits staying on their pitch and so moving with their row. General MIDI is copied to General MIDI copy first and the track put on it. A pitch the map leaves out has no row to move, and the status line says so.")
        .when("Starts after 3 points up or down; the row's hits are selected at the press, as by a click"),
    on(&[DRUM_ROW], Double, Keys::ANY, "Types the row's name in place: Enter keeps it, Tab keeps it and goes on to the next row, Escape leaves it, a press elsewhere keeps it. On a pitch the map leaves out, adds it to the map, named by its note, and types its name.")
        .when("The second press on the same name within 0.5 s"),
    on(&[DRUM_ROW], Right, Keys::ANY, "Opens the row's menu: Rename row (in place), Change pitch… (asks in the palette: a number or a note such as C1; the hits stay where they are), Add row below… (asks for its pitch, then types its name) and Remove row (the map keeps at least one); on a pitch the map leaves out, Add to the map."),
    // The velocity lane.
    on(&[VELOCITY_BAR], Click, DRAGGED, "Sets the note's velocity to the pointer's height (1 to 127), on the press, and selects the note alone. On one of several selected notes all change by as much and stay selected.")
        .when("The bar whose middle is within 4 points of the pointer sideways, anywhere in the lane's height; the nearest wins, a selected note's first"),
    on(&[VELOCITY_BAR], Click, WITH_ALT, "On one of several selected notes that do not all start together: tilts their velocities about the middle of their time until this bar is at the pointer. Otherwise as the plain click."),
    on(&[VELOCITY_BAR], Drag, DRAGGED, "The note's velocity follows the pointer and the other selected notes change by as much, as one undo step; a label says the velocity.")
        .cursor("ResizeVertical"),
    on(&[VELOCITY_BAR], Drag, WITH_ALT, "Tilts the velocities of the selected notes about the middle of their time; a label says the tilt.")
        .when("Several selected notes that do not all start together, else a plain drag; ⌥ is read at the press only")
        .cursor("ResizeVertical"),
    nothing(&[VELOCITY_LANE], Click, Keys::ANY, "no bar is within 4 points of the pointer"),
    nothing(&[VELOCITY_LANE], Drag, Keys::ANY, "no bar was taken at the press"),
    // The lane's name and the controller lane (`editor/lane.rs`).
    on(&[LANE_NAME], Click, Keys::ANY, "Opens the lane's menu on the press: Velocity, the controllers the item has events of (a dot and how many), those the track's device map names, Pitch bend and Pressure, then Other controller…, which asks in the palette with all 128; a kind another lane shows is left out. Then Add a lane below and Remove lane (not the last). Which lanes a track shows is kept with the view.")
        .when("Left of the lane, under the keys or the drums' names"),
    nothing(&[LANE_NAME], Drag, Keys::ANY, "the menu opens at the press"),
    on(&[LANE_BORDER], Drag, Keys::ANY, "Drags the lane's height, from 32 to 160 points, as far as the grid keeps six rows; a label says the height. Kept per track with the view.")
        .when("The gap over the lane, from its name to the Editor's right edge; starts after 2 points")
        .cursor("ResizeVertical"),
    nothing(&[LANE_BORDER], Click, Keys::ANY, "the border only drags"),
    nothing(&[LANE_FIELD], Click, Keys::ANY, "a press in the name or the value being typed is left to the text; one anywhere else keeps what was typed"),
    on(&[LANE_BORDER], Escape, Keys::ANY, "Gives the lane back the height it had at the press."),
    on(&[CONTROL_EVENT], Click, PLAIN, "Selects the event alone, and no notes: at the press when it was not selected, on release when it was one of several.")
        .when("The dot nearest the pointer within 6 points, while the lane shows a controller"),
    on(&[CONTROL_EVENT], Click, SHIFTED, "Adds the event to the selection, or takes it out, at the press."),
    on(&[CONTROL_EVENT], Click, COMMAND, "As with ⇧: toggles the event in the selection at the press."),
    on(&[CONTROL_EVENT], Drag, PLAIN, "Moves the selected events in time, on the Editor's grid, and in value, as one undo step; a label says the controller, the value and the position. ⇧ is finer in value, read every frame; ⌘: not snapped, read every frame. An event stays inside the item.")
        .when("Starts after 3 points; ⇧ or ⌘ at the press toggles instead and no drag follows")
        .cursor("Grabbing"),
    on(&[CONTROL_EVENT], Double, PLAIN, "Types the event's value in a box beside its dot: Enter sets it, as one undo step, Escape leaves it; a press elsewhere sets it too.")
        .when("The second press on the same event"),
    on(&[CONTROL_LANE], Double, Keys::PLAIN.free(CTRL), "Adds an event at the Editor's grid step under the pointer, at the value held there (that of the event before it, else the one after, else the pointer's height), and selects it.")
        .when("The second press off the events in the same lane; ⌘ at the press: not snapped"),
    on(&[CONTROL_LANE], Click, Keys::PLAIN.free(CTRL), "Lets go of the events, on release.")
        .when("Off the dots, while the lane shows a controller"),
    on(&[CONTROL_LANE], Click, Keys::held(SHIFT).free(CMD | CTRL), "Keeps the events selected: a drag from here adds those it takes."),
    on(&[CONTROL_LANE], Click, Keys::held(CMD).free(CTRL), "As with ⇧: the events selected stay."),
    on(&[CONTROL_LANE], Drag, Keys::PLAIN.free(CTRL), "A rubber band: selects the events whose dots it takes, in place of those selected.")
        .when("Starts after 3 points"),
    on(&[CONTROL_LANE], Drag, Keys::held(SHIFT).free(CMD | CTRL), "A rubber band that adds the events it takes to those selected."),
    on(&[CONTROL_LANE], Drag, Keys::held(CMD).free(CTRL), "As with ⇧: the band adds to the selection."),
    on(&[CONTROL_LANE], Click, Keys::held(ALT).free(SHIFT | CMD | CTRL), "Draws: an event at the grid step under the pointer, at its height."),
    on(&[CONTROL_LANE], Drag, Keys::held(ALT).free(SHIFT | CMD | CTRL), "Draws: an event at every grid step passed."),
    on(&[CONTROL_EVENT], Click, Keys::held(ALT).free(CTRL), "Deletes the event, on the press.")
        .when("⌥ at the press, on an event; on the lane beside one ⌥ draws"),
    on(&[CONTROL_EVENT], Drag, Keys::held(ALT).free(CTRL), "Deletes every event the pointer passes within 6 points of, as one undo step."),
    // Notes.
    on(NOTE, Click, NOT_ALT, SELECT_ONE)
        .when("The latest drawn of the notes under the pointer; a note outside the item's window is not there. Draw works as Select on a note of the piano roll"),
    on(NOTE, Click, SHIFTED, SELECT_ADD),
    on(NOTE, Click, COMMAND, SELECT_TOGGLE)
        .when("Taking out waits for the release because ⌘ also takes the snap away in a drag"),
    on(&[HIT], Click, NOT_ALT, SELECT_ONE)
        .when("A hit is 7 to 14 points wide, centred on its start; it has no ends"),
    on(&[HIT], Click, SHIFTED, SELECT_ADD),
    on(&[HIT], Click, COMMAND, SELECT_TOGGLE),
    on(NOTE, Click, Keys::held(ALT).free(CTRL), "Deletes the note, on release.")
        .when("⌥ alone at the press, let go within 3 points; a drag copies instead. With REAPER's modifiers ⌥ on a note means nothing"),
    on(&[HIT], Click, Keys::held(ALT).free(CTRL), "Deletes the hit, on release."),
    on(NOTE, Double, Keys::held(SHIFT).free(CMD | ALT | CTRL), SELECT_ROW)
        .when("Second press within 0.5 s on the same note, with ⇧ down at the second"),
    on(&[HIT], Double, Keys::held(SHIFT).free(CMD | ALT | CTRL), SELECT_ROW),
    nothing(NOTES, Double, Keys::ANY, "without ⇧ the second press is a press like the first"),
    on(&[NOTE_BODY], Drag, DRAGGED, MOVE)
        .when("Starts after 3 points; an unselected note is selected alone first, or added with ⇧ or ⌘. ⇧ locks no axis")
        .cursor("Grabbing"),
    on(&[NOTE_BODY], Drag, WITH_ALT, COPY)
        .when("⌥ is read at the press only")
        .cursor("Grabbing"),
    on(&[HIT], Drag, DRAGGED, MOVE)
        .when("The pitch follows the drum row under the pointer")
        .cursor("Grabbing"),
    on(&[HIT], Drag, WITH_ALT, COPY)
        .cursor("Grabbing"),
    on(&[HIT], Drag, Keys::held(CMD | ALT).free(SHIFT | CTRL), "With several hits selected: spreads them in time, the first or the last staying put as the pressed hit is the first or another; a label says the factor. With one selected it copies, as ⌥ does.")
        .when("⌘⌥ at the press, as on a warp marker in the timeline")
        .cursor("Grabbing"),
    on(&[NOTE_END], Drag, Keys::PLAIN.free(CMD | CTRL), "Resizes every selected note by that end, on the Editor's grid; each keeps its own other end. ⌘: not snapped.")
        .when("The 4 points inside an end of a note at least 12 points wide, the end first where both reach; a narrower note is all body")
        .cursor("ResizeHorizontal"),
    on(&[NOTE_END], Drag, Keys::held(SHIFT).free(CMD | CTRL), "Strums each chord of the selection (#strum), the notes that start together, by that end: dragged right its notes start (by the end: let go) one after another from low to high, left from high to low, 2 ms a point at any zoom, evenly between, the first staying on its time; added to the strum it had. By a start the ends stay, by an end the starts. Not snapped; a label says how long; one undo step.")
        .when("⇧ at the press, an unselected note added first; in the piano roll; a selection with no chord is refused and the status line says so")
        .cursor("ResizeHorizontal"),
    on(&[NOTE_END], Drag, WITH_ALT, "With several notes selected: stretches them together, the selection's other end staying; a label says the factor (1/64 to 64) and a line marks the end that stays. With one selected it is a plain resize. ⌘: not snapped.")
        .when("⌥ is read at the press only")
        .cursor("ResizeHorizontal"),
    on(&[NOTE_BODY, HIT], Hover, Keys::ANY, "The pointer becomes a hand; nothing lights up.")
        .cursor("Grab"),
    on(NOTES, Hover, Keys::held(ALT), "A badge beside the pointer shows an eraser: a click deletes the note (`kit::pencil`)."),
    on(EMPTY, Hover, Keys::held(ALT), "A badge beside the pointer shows a pencil: a click or a drag draws.")
        .when("In the item's span or a neighbouring MIDI item's on the lane; beyond them no badge, as a press draws nothing there"),
    on(GHOSTS, Hover, Keys::held(ALT), "A badge beside the pointer shows an eraser: a click goes over to the ghost's item and deletes the note."),
    on(&[NOTE_END], Hover, Keys::ANY, "The pointer shows that the end can be dragged.")
        .cursor("ResizeHorizontal"),
    // Empty space. The ghosts of the other items' notes are pressed as notes of their items.
    on(EMPTY, Click, Keys::PLAIN.free(SHIFT | CTRL), "Deselects the item's notes and places the playhead at the pointer, on the Editor's grid, on release. ⇧ keeps nothing selected here.")
        .when("A press let go within 3 points"),
    on(EMPTY, Click, Keys::held(CMD).free(SHIFT | CTRL), "As the plain click, with the playhead exactly at the pointer. ⌘ is read on release."),
    on(EMPTY, Drag, Keys::PLAIN.free(CTRL), "A rubber band: selects the notes its rectangle touches, in place of the notes selected. Ghosts are never taken, and the view does not scroll at the sides.")
        .when("Starts after 3 points"),
    on(EMPTY, Drag, Keys::held(SHIFT).free(CMD | CTRL), "A rubber band that adds what it touches to what was selected at the press.")
        .when("⇧ is read at the press only"),
    on(EMPTY, Drag, Keys::held(CMD).free(CTRL), "As with ⇧: here ⌘ adds, and has nothing to do with snap."),
    on(IN_ROLL, Click, WITH_ALT, "Draws a note: a grid step long at the step under the pointer, velocity 100, heard. ⌘: not snapped. In the span of another MIDI item of the lane the Editor first goes over to that item, selected alone, the view staying, and draws in it; going over is no undo step.")
        .when("⌥ at the press; beyond every item the status line says notes are drawn inside an item"),
    on(IN_ROLL, Drag, WITH_ALT, "Sets the length of the note drawn with ⌥.")
        .when("⌥ is read at the press only"),
    on(IN_DRUMS, Click, WITH_ALT, "Toggles a hit: paints one on the nearest grid line of the row, or clears the one there. In the span of another MIDI item of the lane the Editor first goes over to it, as in the piano roll.")
        .when("⌥ at the press"),
    on(IN_DRUMS, Drag, WITH_ALT, "Paints or clears hits along the row.")
        .when("⌥ is read at the press only"),
    on(GHOSTS, Click, Keys::PLAIN.free(SHIFT | CMD | ALT), "The Editor goes over to the ghost's item, selected alone, the view staying, at the press; then the press is one on that note of it, as on a note or a hit: it selects (⇧ or ⌘ adds), ⌥ deletes it on release.")
        .when("Where no note of the edited item is under the pointer: the item's own note wins"),
    on(GHOSTS, Drag, Keys::PLAIN.free(SHIFT | CMD | ALT), "Goes over to the ghost's item, as the click, then drags that note as on a note or a hit: moves it with the others selected, ⌥ copies, by an end resizes."),
    // The Waveform view of an audio item (16a): the gain line and the waveform under it.
    on(&[GAIN_LINE], Click, Keys::ANY, "Gives the keys to the Editor; the line and the points selected stay as they are.")
        .when("Within 5 points of the line, inside the item, off its points; the line wins over an end of the item"),
    on(&[GAIN_POINT], Click, Keys::PLAIN.free(ALT | CTRL), "Selects the point alone and gives the keys to the Editor: at the press when it was not selected, on release when it was one of several. The line stays as it is.")
        .when("Within 6 points of a gain point; a press let go within 2 points up or down"),
    on(&[GAIN_POINT], Click, Keys::held(CMD).free(ALT | CTRL), "Toggles the point in the selection: added at the press, taken out on release when it was in it."),
    on(&[GAIN_POINT], Click, Keys::held(SHIFT).free(CMD | ALT | CTRL), "Toggles the point in the selection at once, on the press, as on an automation point. No drag follows.")
        .when("⇧ wins over ⌘"),
    nothing(&[GAIN_POINT], Drag, Keys::held(SHIFT).free(CMD | ALT | CTRL), "⇧ at the press toggles the point; ⇧ pressed after it makes the drag finer"),
    on(&[GAIN_POINT], Drag, Keys::PLAIN.free(CMD | ALT | CTRL), "Moves every gain point selected (the one pressed is selected first; ⌘ adds it to them) up or down by as much, 0.1 dB a point, as one undo step: the line is drawn 10 points a dB, so the point pressed stays under the pointer. While ⇧ is held it goes finer, 0.01 dB a point. A label says the level, and how many points move: +2.0 dB · 3 points.")
        .when("Starts after 2 points up or down; a point under the waveform's foot starts from the level drawn there; ⇧ is read every frame, and what was dragged before it changed stays")
        .cursor("ResizeVertical"),
    on(&[GAIN_LINE], Drag, Keys::PLAIN.free(SHIFT | CMD | ALT | CTRL), "Moves the two points either side of the line pressed (the one at an end of the line), or every point selected when those two are, up or down by 0.1 dB a point, as one undo step. While ⇧ is held it goes finer, 0.01 dB a point. A label says the level. On a line with no points it makes one where it was pressed.")
        .when("Starts after 2 points up or down; ⇧ is read every frame, and what was dragged before it changed stays")
        .cursor("ResizeVertical"),
    on(GAIN, Hover, Keys::ANY, "The pointer shows that the line goes up and down.")
        .cursor("ResizeVertical"),
    on(&[WAVEFORM], Click, Keys::ANY, "Lets go of the stretch and the gain points selected and places the playhead at the pointer, on the Editor's grid, on release; ⌘: exactly at the pointer, read on release.")
        .when("A press let go within 3 points"),
    on(&[WAVEFORM], Drag, Keys::PLAIN.free(ALT | CTRL), "Selects a stretch of time inside the item, lit, from the press to the pointer and not snapped: what ⌥↑ and ⌥↓ raise and lower the gain line over and ⌫ puts back to 0 dB. The gain points inside it are selected, in place of those selected: a drag on one moves them all. A label says 0.900 s · 4 points. The playhead stays.")
        .when("Starts after 3 points sideways"),
    on(&[WAVEFORM], Drag, Keys::held(SHIFT).free(CMD | ALT | CTRL), "As the plain drag, the points inside added to those selected at the press; the stretch is the new one.")
        .when("⇧ or ⌘ is read at the press only"),
    on(&[WAVEFORM], Drag, Keys::held(CMD).free(ALT | CTRL), "As with ⇧: ⌘ adds."),
    // The item's own handles in the Waveform view (16a): its fades, its gain and, with ⌘⌥, its warp markers.
    on(&[WAVE_FADE, WAVE_GAIN], Click, Keys::ANY, "Selects the item alone in the timeline, at the press, and gives the keys to the Editor; nothing changes.")
        .when("The fade's corner, 18 × 16 points at the top of an end of the item, or within 6 points of the dot where the fade ends; the gain tab, 64 × 16 at the top in the middle of the item in sight. The handles win over the gain line and the item's ends"),
    on(&[WAVE_FADE], Double, Keys::ANY, "Cycles the fade's shape to the next one (logarithmic, equal power, linear, S-curve), as one undo step.")
        .when("Second press within 0.5 s on the same fade, which has a length; without one the status line says to drag it"),
    on(&[WAVE_GAIN], Double, Keys::ANY, "Puts the item's gain back to 0 dB, as one undo step.")
        .when("Second press within 0.5 s on the gain tab"),
    on(&[WAVE_FADE], Drag, Keys::ANY, "Sets the fade's length, at the Editor's zoom; up or down past 6 points bends it, in the same undo step. Not snapped. A label says the length: Fade in · 0.250 s.")
        .when("Starts after 3 points")
        .cursor("Crosshair"),
    on(&[WAVE_GAIN], Drag, Keys::ANY, "Changes the item's gain by 0.1 dB a point, up louder, as one undo step; the tab, lit, says the level as it goes (+1.5 dB), with no label beside the pointer to cover it.")
        .when("Starts after 3 points")
        .cursor("ResizeVertical"),
    on(&[WAVE_FADE], Hover, Keys::ANY, "The corner lights up, and the fade's curve and dot are drawn brighter.")
        .cursor("Crosshair"),
    on(&[WAVE_GAIN], Hover, Keys::ANY, "The gain tab lights up.")
        .cursor("ResizeVertical"),
    // The Pitch view (16a, steps 3 to 5): the notes found are selected, shifted, cut and stretched.
    on(&[PITCH_NOTE], Click, PLAIN, "Selects the note alone, on release: its name, how far its centre is from it and its vibrato, as heard, are written beside it.")
        .when("A press let go within 3 points"),
    on(&[PITCH_NOTE], Click, SHIFTED, "Adds the note to the selection at the press, or takes a selected one out on release."),
    on(&[PITCH_NOTE], Click, COMMAND, "Adds the note to the selection at the press, or takes a selected one out on release."),
    on(&[PITCH_NOTE], Drag, Keys::PLAIN.free(SHIFT | ALT | CTRL), "Moves the selected notes (the one pressed among them) in pitch and in time, as one undo step. Up and down a semitone a row: every semitone, not the key's. Sideways the note pressed starts on the Editor's grid and the sound is stretched: warp markers at the notes' edges move, and at their neighbours' near ends (far ends where they touch) stay, so the notes beside give way and nothing outside them moves. A label says where the note lands and by how much: A3 · +2 · +0.25 s. ⇧ held keeps the direction the pointer has gone further.")
        .when("Starts after 3 points; ⇧ at the press adds the note to the selection first; ⇧ is read every frame after")
        .cursor("Grabbing"),
    on(&[PITCH_NOTE], Drag, Keys::held(CMD).free(SHIFT | ALT | CTRL), "As the plain drag, to the cent and not snapped in time: A3 +12 ct · +1.12 · +0.237 s.")
        .when("⌘ is read every frame, as against snapping")
        .cursor("Grabbing"),
    on(&[PITCH_HANDLE], Drag, Keys::ANY, "Sets that end of the selected notes, every one by as much, as one undo step: up and down how far the pitch strays there, 1% a point (up exaggerates, down smooths, 0 to 200%); sideways how long it takes, away from the note longer, 2 ms a point (0 to 300 ms). A label says In 140% · 120 ms. ⇧ while dragging keeps the direction the pointer has gone further.")
        .when("A handle sits on the pitch line at each end of a selected note; a press within 6 points takes it; ⇧ is read every frame"),
    on(&[PITCH_HANDLE], Click, Keys::ANY, "Gives the keys to the Editor; the notes stay as they are."),
    on(&[PITCH_HANDLE], Double, Keys::ANY, "Puts both values of that end of the selected notes back as sung, as one undo step."),
    on(&[PITCH_FORMANT], Drag, Keys::PLAIN.free(SHIFT | CMD | ALT | CTRL), "Moves the formants of the selected notes, every one by as much, as one undo step: up 0.05 semitones a point (a smaller voice), down a bigger one, ±12 at most; the pitch stays. While ⇧ is held it goes finer, 0.01 semitones a point. A label says Formant +1.50 st · smaller.")
        .when("A diamond sits 8 points under the middle of a selected note's bar; a press within 6 points takes it; ⇧ is read every frame, and what was dragged before it changed stays")
        .cursor("ResizeVertical"),
    on(&[PITCH_FORMANT], Click, Keys::ANY, "Gives the keys to the Editor; the notes stay as they are."),
    on(&[PITCH_FORMANT], Double, Keys::ANY, "Puts the formants of the selected notes back as sung, as one undo step."),
    on(&[PITCH_FORMANT], Hover, Keys::ANY, "The pointer shows that the formants go up and down.")
        .cursor("ResizeVertical"),
    on(&[PITCH_NOTE], Click, Keys::held(ALT).free(CTRL), "Cuts the note at the pointer, on the press.")
        .when("⌥ alone at the press: audio is cut, never drawn"),
    nothing(&[PITCH_NOTE], Drag, Keys::held(ALT).free(CTRL), "the ⌥-press has cut the note"),
    on(&[PITCH_CUT], Click, Keys::PLAIN.free(CMD | CTRL), "The first press of a double click; nothing changes.")
        .when("Within 3 points of the line drawn across the join of two notes that touch; ⌥ and ⇧ are the note's"),
    on(&[PITCH_CUT], Double, Keys::PLAIN.free(CMD | CTRL), "Removes the cut: the two notes become one with the first's values, as G does, as one undo step."),
    on(&[PITCH_CUT], Drag, Keys::PLAIN.free(CMD | CTRL), "Moves the cut sideways, not snapped, as one undo step: the two notes are found again either side of it, each at least 40 ms. A label says where.")
        .when("Starts after 3 points sideways")
        .cursor("ResizeHorizontal"),
    on(&[PITCH_CUT, PITCH_NOTE_END], Hover, Keys::ANY, "The pointer shows that the cut or the end moves sideways.")
        .cursor("ResizeHorizontal"),
    on(&[PITCH_NOTE_END], Click, Keys::PLAIN.free(CMD | CTRL), "Selects the note alone, on release.")
        .when("Within 4 points inside an end of a note at least 12 points long; ⌥ and ⇧ are the note's. A selected note's handles win over its ends: ⌘⌥ takes the end over them"),
    on(&[PITCH_NOTE_END], Click, Keys::held(CMD | ALT).free(CTRL), "Selects the note alone, on release, as the plain click."),
    on(&[PITCH_NOTE_END], Drag, Keys::held(CMD | ALT).free(CTRL), "As the plain drag, not snapped, and over the handle of a selected note.")
        .when("⌘⌥ at the press, as a stretch in the timeline"),
    on(&[PITCH_NOTE_END], Drag, Keys::PLAIN.free(CTRL), "Moves that end of the note in time, on the Editor's grid, and stretches the sound to it, as one undo step: warp markers are made at the note's start and end and at its neighbour's near end (its far end when they touch), so nothing outside them moves. A label says where.")
        .when("Starts after 3 points sideways; past the neighbour's marker it is refused")
        .cursor("ResizeHorizontal"),
    on(&[PITCH_NOTE_END], Drag, Keys::held(CMD).free(CTRL), "As the plain drag, not snapped.")
        .when("⌘ is read every frame")
        .cursor("ResizeHorizontal"),
    on(&[PITCH_GROUND], Click, Keys::ANY, "Lets go of the notes selected and places the playhead at the pointer, on the Editor's grid, on release; ⌘: exactly at the pointer.")
        .when("Inside the notes' part, off every note; a press let go within 3 points"),
    on(&[PITCH_GROUND], Drag, Keys::PLAIN.free(ALT | CTRL), "A band: selects the notes its rectangle touches, in place of those selected.")
        .when("Starts after 3 points"),
    on(&[PITCH_GROUND], Drag, Keys::held(SHIFT).free(CMD | ALT | CTRL), "A band that adds what it touches to what was selected at the press."),
    on(&[PITCH_GROUND], Drag, Keys::held(CMD).free(ALT | CTRL), "As with ⇧: ⌘ adds."),
    on(&[GAIN_POINT], Click, Keys::held(ALT).free(CTRL), "Removes the gain point, on the press."),
    on(&[GAIN_POINT], Drag, Keys::held(ALT).free(CTRL), "Removes every gain point the pointer passes within 6 points of, as one undo step."),
    on(&[WAVEFORM], Click, Keys::held(CMD | ALT), "Adds a warp marker at the pointer, on a transient when one is within the snap distance, on release, as one undo step, and selects the item alone.")
        .when("⌘⌥ at the press, as on an audio item in the lanes"),
    on(&[WAVEFORM], Drag, Keys::held(CMD | ALT), "Adds a warp marker where pressed and drags it, not snapped, as one undo step. A label says where: Marker · 2.1.1."),
    on(&[WAVE_MARKER], Click, Keys::held(CMD | ALT), "Removes the marker when let go where it was, as one undo step.")
        .when("⌘⌥ at the press, on a marker"),
    on(&[WAVE_MARKER], Drag, Keys::held(CMD | ALT), "Moves the marker and the sound under it, the markers beside it staying, as one undo step; snapped once ⌘ is let go, read every frame. A label says where.")
        .cursor("ResizeHorizontal"),
    on(&[WAVEFORM, WAVE_MARKER], Hover, Keys::held(CMD | ALT), "A badge beside the pointer shows the stretch arrows: a click adds a warp marker, or removes the one there (`kit::pencil`)."),
    // A warp marker taken hold of without the stretch's keys, anywhere down its line: the timeline takes it by its foot.
    nothing(&[WAVE_MARKER], Click, Keys::PLAIN.free(CMD), "a marker is only taken hold of; the item is selected alone"),
    on(&[WAVE_MARKER], Drag, Keys::PLAIN.free(CMD), "Moves the marker and the sound under it, the markers beside it staying, as one undo step: onto an edge of another item or the playhead within the snap distance, else onto the Editor's grid; ⌘, read every frame: not snapped. A label says where: Marker · 2.1.1.")
        .when("Within 4 points of a marker, anywhere down the waveform; a gain point wins over it, and it wins over the gain line")
        .cursor("ResizeHorizontal"),
    on(&[WAVE_MARKER], Hover, Keys::PLAIN.free(CMD), "The pointer shows that the marker moves sideways.")
        .cursor("ResizeHorizontal"),
    on(&[GAIN_LINE, WAVEFORM], Click, Keys::held(ALT).free(CTRL), "Adds a gain point at the pointer, at the level of its height, on the press.")
        .when("⌥ alone at the press, inside the item"),
    on(&[GAIN_LINE, WAVEFORM], Drag, Keys::held(ALT).free(CTRL), "Draws the gain line along the pointer, as one undo step."),
    // Escape while the button is down.
    on(WAVE, Escape, Keys::ANY, "Takes back what the press and its drag did: a gain line moved, drawn or erased is as it was, and a stretch being selected or muted is let go, none selected; the gain points a stretch took stay selected. No undo step."),
    on(GHOSTS, Escape, Keys::ANY, "As on a note: takes back what the drag did; the Editor stays on the item it went over to."),
    on(NOTES, Escape, Keys::ANY, "Takes back what the press and its drag did to the notes (moved, copied, resized, stretched, deleted, painted): no undo step. The selection stays as the press left it, and letting go does nothing more."),
    on(EMPTY, Escape, Keys::ANY, "Lets go of the rubber band: the notes it took so far stay selected, and a press not yet a band places no playhead. A note or hits being drawn with ⌥ are taken back."),
    on(&[VELOCITY_BAR], Escape, Keys::ANY, "Takes the velocities back to what they were before the press."),
    on(CONTROL, Escape, Keys::ANY, "Takes back what the press and its drag did to the events (moved, drawn, deleted): no undo step. The events a band took stay selected."),
    on(&[PITCH_HANDLE, PITCH_FORMANT], Escape, Keys::ANY, "Takes the drag back: the notes' ends or formants are as they were, and there is no undo step."),
    on(&[WAVE_FADE, WAVE_GAIN, WAVE_MARKER], Escape, Keys::ANY, "Takes the drag back: the fade, the gain or the marker is as it was, and there is no undo step."),
    on(ENDS, Escape, Keys::ANY, "Takes the trim back and ends the drag. Before it started it lets go of the press, and letting go places no playhead."),
    on(&[RULER], Escape, Keys::ANY, "Lets go of the playhead, which stays where it got to."),
    on(&[KEY_BUTTON, KEY_ROOT, KEY_SCALE, KEY_FRAME], Escape, Keys::ANY, "Closes the key chooser; a key the press set stays."),
    on(&[REST, PIANO_BUTTON, GRID_BUTTON, MAP_BUTTON, QUANTIZE, STRENGTH, STEP, GRID_CHOICE, KEY_NONE, KEY_BESIDE, PIANO_KEY, DRUM_ROW, VELOCITY_LANE, LANE_NAME, VIEW_BUTTON, GAIN_MENU, PITCH_NOTE, PITCH_GROUND], Escape, Keys::ANY, AS_NO_BUTTON),
    on(&[TRACKPAD_BUTTON, TRACKPAD_MODE, TRACKPAD_CHOICE, TRACKPAD_PAD, TRACKPAD_REST], Escape, Keys::ANY, "As with no button down; while the trackpad plays, Escape gives it back first (Set pads)."),
];
