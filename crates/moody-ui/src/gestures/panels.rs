//! The lower zone's frame and its other panels: Arrangement, Media, Click and Render, and
//! the Undo history.

use super::Kind::{Click, Double, Drag, Drop, Escape, Hover, Right, Wheel};
use super::{ALT, CMD, CTRL, Gesture, Keys, Place, SHIFT, Zone, nothing, on};

// The frame.
pub(crate) const GRIP: Place = Place(Zone::LowerFrame, "Top edge of the lower zone");
pub(crate) const CLOSE: Place = Place(Zone::LowerFrame, "Cross at the end of the mixer's and the Editor's line");
pub(crate) const TO_WINDOW: Place = Place(Zone::LowerFrame, "Window button at the end of the mixer's and the Editor's line");
// A task's window, where the system gives none and it is drawn inside the main one.
pub(crate) const TASK_CLOSE: Place = Place(Zone::LowerFrame, "Cross of a task's window inside the main one");
pub(crate) const TASK_TITLE: Place = Place(Zone::LowerFrame, "Title line of a task's window inside the main one");

// The Arrangement panel.
const A: Zone = Zone::ArrangementPanel;
pub(crate) const ARR_TAB: Place = Place(A, "Tab of the timeline or of an arrangement");
pub(crate) const ARR_PLAY: Place = Place(A, "The ▶ before a tab");
pub(crate) const ARR_BUTTON: Place = Place(A, "Button New, Duplicate, Rename, Delete or Apply");
pub(crate) const ARR_ENTRY: Place = Place(A, "Entry of what plays");
pub(crate) const ARR_LESS: Place = Place(A, "Entry's − button");
pub(crate) const ARR_MORE: Place = Place(A, "Entry's + button");
pub(crate) const ARR_REMOVE: Place = Place(A, "Entry's cross");
pub(crate) const ARR_SECTION: Place = Place(A, "Section of the list of sections");
pub(crate) const ARR_ENTRIES: Place = Place(A, "Anywhere over the list of what plays");
pub(crate) const ARR_SECTIONS: Place = Place(A, "Anywhere over the list of sections");
pub(crate) const ARR_REST: Place = Place(A, "Arrangement panel elsewhere");

// The Media panel.
const M: Zone = Zone::MediaPanel;
pub(crate) const MEDIA_RELINK: Place = Place(M, "Relink… button");
pub(crate) const MEDIA_COLLECT: Place = Place(M, "Collect into project button");
pub(crate) const MEDIA_CANCEL: Place = Place(M, "Cross of the job's bar");
pub(crate) const MEDIA_FIND: Place = Place(M, "Find missing files button");
pub(crate) const MEDIA_FOUND: Place = Place(M, "Relink button of a file found");
pub(crate) const MEDIA_RELINK_ALL: Place = Place(M, "Relink all button");
pub(crate) const MEDIA_LOOK_FOLDER: Place = Place(M, "A folder… button of a find");
pub(crate) const MEDIA_LOOK_EVERYWHERE: Place = Place(M, "Everywhere button of a find");
pub(crate) const MEDIA_OFFLINE: Place = Place(M, "Line of an offline file");
pub(crate) const MEDIA_FILE: Place = Place(M, "Line of a file that is there");
pub(crate) const MEDIA_USED: Place = Place(M, "Used by in the File block at the foot");
pub(crate) const MEDIA_FIND_ONE: Place = Place(M, "Find… in the File block at the foot");
pub(crate) const MEDIA_REVEAL: Place = Place(M, "The folder's button in the File block at the foot");
pub(crate) const MEDIA_LIST: Place = Place(M, "Anywhere over the list of files");
pub(crate) const MEDIA_PANEL: Place = Place(M, "Anywhere over the Media panel");
pub(crate) const MEDIA_REST: Place = Place(M, "Media panel elsewhere");

// The click's bars, a view of the Editor.
const C: Zone = Zone::ClickBars;
pub(crate) const CLICK_SOUND: Place = Place(C, "Sound button in the first line");
pub(crate) const CLICK_SPLIT: Place = Place(C, "Split button of the region in the first line");
pub(crate) const CLICK_BAR_NUMBER: Place = Place(C, "Bar's number");
pub(crate) const CLICK_BAR_SPLIT: Place = Place(C, "Split button of a bar");
pub(crate) const CLICK_CELL: Place = Place(C, "Click of a bar");
pub(crate) const CLICK_PITCH: Place = Place(C, "Pitch of a click");
pub(crate) const CLICK_BAR: Place = Place(C, "Anywhere on a bar");
pub(crate) const CLICK_PANEL: Place = Place(C, "Anywhere over the click's bars");
pub(crate) const CLICK_REST: Place = Place(C, "The click's bars elsewhere");

// The Render panel.
const R: Zone = Zone::RenderPanel;
pub(crate) const RENDER_CELL: Place = Place(R, "Tick of a source and a range");
pub(crate) const RENDER_ROW: Place = Place(R, "Source's name in the matrix");
pub(crate) const RENDER_COLUMN: Place = Place(R, "Range's head in the matrix");
pub(crate) const RENDER_SETTING: Place = Place(R, "Button of a setting");
pub(crate) const RENDER_FIELD: Place = Place(R, "Pattern or Tail field");
pub(crate) const RENDER_PRESET: Place = Place(R, "Load or Save button of the presets");
pub(crate) const RENDER_START: Place = Place(R, "Render button");
pub(crate) const RENDER_FILE: Place = Place(R, "File of a job");
pub(crate) const RENDER_CANCEL: Place = Place(R, "Cross of a running job");
pub(crate) const RENDER_MATRIX: Place = Place(R, "Anywhere over the matrix");
pub(crate) const RENDER_SETTINGS: Place = Place(R, "Anywhere over the settings");
pub(crate) const RENDER_NAMES: Place = Place(R, "Anywhere over the names to be written");
pub(crate) const RENDER_JOBS: Place = Place(R, "Anywhere over the jobs");
pub(crate) const RENDER_REST: Place = Place(R, "Render panel elsewhere");

// The Undo history.
const H: Zone = Zone::HistoryWindow;
pub(crate) const HISTORY_STEP: Place = Place(H, "Line of a step");
pub(crate) const HISTORY_MARK: Place = Place(H, "Line of the start, or of where the project was saved");
pub(crate) const HISTORY_ALONE: Place = Place(H, "Alone at the end of a step's line");
pub(crate) const HISTORY_BOTH: Place = Place(H, "Undo both, under a step that cannot go alone");
pub(crate) const HISTORY_CANCEL: Place = Place(H, "Cancel, under a step that cannot go alone");
pub(crate) const HISTORY_LIST: Place = Place(H, "Anywhere over the list of steps");
pub(crate) const HISTORY_REST: Place = Place(H, "Undo history elsewhere");

/// Where a press acts at once or not at all, so that nothing is held that Escape could let go.
const ACTED: &[Place] = &[
    CLOSE,
    TO_WINDOW,
    TASK_CLOSE,
    TASK_TITLE,
    ARR_TAB,
    ARR_PLAY,
    ARR_LESS,
    ARR_MORE,
    ARR_REMOVE,
    ARR_REST,
    MEDIA_RELINK,
    MEDIA_COLLECT,
    MEDIA_CANCEL,
    MEDIA_FIND,
    MEDIA_FOUND,
    MEDIA_RELINK_ALL,
    MEDIA_LOOK_FOLDER,
    MEDIA_LOOK_EVERYWHERE,
    MEDIA_OFFLINE,
    MEDIA_FILE,
    MEDIA_USED,
    MEDIA_FIND_ONE,
    MEDIA_REVEAL,
    MEDIA_REST,
    CLICK_SOUND,
    CLICK_SPLIT,
    CLICK_BAR_NUMBER,
    CLICK_BAR_SPLIT,
    CLICK_REST,
    RENDER_CELL,
    RENDER_ROW,
    RENDER_COLUMN,
    RENDER_SETTING,
    RENDER_FIELD,
    RENDER_START,
    RENDER_FILE,
    RENDER_CANCEL,
    RENDER_REST,
    HISTORY_STEP,
    HISTORY_MARK,
    HISTORY_ALONE,
    HISTORY_BOTH,
    HISTORY_CANCEL,
    HISTORY_REST,
];
/// Every place of the four panels that takes a press.
const PRESSED: &[Place] = &[
    CLOSE,
    TO_WINDOW,
    TASK_CLOSE,
    TASK_TITLE,
    ARR_TAB,
    ARR_PLAY,
    ARR_BUTTON,
    ARR_ENTRY,
    ARR_LESS,
    ARR_MORE,
    ARR_REMOVE,
    ARR_SECTION,
    ARR_REST,
    MEDIA_RELINK,
    MEDIA_COLLECT,
    MEDIA_CANCEL,
    MEDIA_FIND,
    MEDIA_FOUND,
    MEDIA_RELINK_ALL,
    MEDIA_LOOK_FOLDER,
    MEDIA_LOOK_EVERYWHERE,
    MEDIA_OFFLINE,
    MEDIA_FILE,
    MEDIA_USED,
    MEDIA_FIND_ONE,
    MEDIA_REVEAL,
    MEDIA_REST,
    CLICK_SOUND,
    CLICK_SPLIT,
    CLICK_REST,
    RENDER_CELL,
    RENDER_ROW,
    RENDER_COLUMN,
    RENDER_SETTING,
    RENDER_FIELD,
    RENDER_PRESET,
    RENDER_START,
    RENDER_FILE,
    RENDER_CANCEL,
    RENDER_REST,
    HISTORY_STEP,
    HISTORY_MARK,
    HISTORY_ALONE,
    HISTORY_BOTH,
    HISTORY_CANCEL,
    HISTORY_REST,
];

/// `⌘` on a click of a bar takes the snap of its level away.
const SNAPPED: Keys = Keys::PLAIN.free(SHIFT | ALT | CTRL);
const EXACT: Keys = Keys::held(CMD).free(SHIFT | ALT | CTRL);

pub(crate) const LINES: &[Gesture] = &[
    // The frame: the edge every panel of the lower zone is resized by.
    on(&[GRIP], Drag, Keys::ANY, "Resizes the lower zone by the way the pointer goes up or down: never shorter than the shortest mixer strip needs, nor so tall that the timeline has less than 300 points.")
        .when("The 5 points at the top of the zone, whichever panel it shows")
        .cursor("ResizeVertical"),
    on(&[GRIP], Double, Keys::ANY, "Gives the zone back its height of 384 points.")
        .when("Second press on the edge within 0.5 s; a press elsewhere in the panel in between breaks it"),
    nothing(&[GRIP], Click, Keys::ANY, "a press on the edge let go where it was leaves the height: it is the first of a double click"),
    on(&[GRIP], Escape, Keys::ANY, "Puts the zone back to the height it had before the drag and lets go of the edge.")
        .when("After a double click with the button still down nothing is held, and Escape does what it does with no button down"),
    on(&[GRIP], Hover, Keys::ANY, "The pointer says the edge can be dragged. The edge itself lights only while it is held.")
        .cursor("ResizeVertical"),
    on(&[CLOSE, TO_WINDOW], Hover, Keys::ANY, "The button lifts. After a rest a tooltip gives its name, its key and its action."),
    on(&[CLOSE], Click, Keys::ANY, "Hides the panel, as its key does: a panel in a window of its own stays there, and its key opens that window again. On the press.")
        .when("The mixer and the Editor: the other four panels have no line of this kind. Not in a window of its own on macOS, whose close light on the left does it; the window button takes the cross's place"),
    on(&[TO_WINDOW], Click, Keys::ANY, "Puts the panel in a window of its own, and the lower zone shows the other of the two. In that window: puts it back into the main window, in place of the other. On the press.")
        .when("Where the system gives a window; else it says that there is none"),
    on(&[TASK_CLOSE], Click, Keys::ANY, "Closes the window, as its key and the system's close button do. On the press.")
        .when("Render, Media files or the Arrangement, drawn inside the main window where the system gives no second one")
        .cursor("PointingHand"),
    nothing(&[TASK_TITLE], Click, Keys::ANY, "the title only names the window; the press stays the window's, so nothing under it reacts"),
    // The Arrangement panel.
    on(&[ARR_TAB], Click, Keys::ANY, "Shows that arrangement's entries (or the timeline) to change, whatever plays. On the press.")
        .cursor("PointingHand"),
    on(&[ARR_PLAY], Click, Keys::ANY, "Makes that arrangement, or the timeline as it lies, what plays: its ▶ lights. What is shown stays. On the press.")
        .cursor("PointingHand"),
    on(&[ARR_BUTTON], Click, Keys::ANY, "Runs the button's action on the arrangement shown, when let go over the same button; a name is asked for in the palette.")
        .when("Let go beside the button it does nothing. All but New need an arrangement to be shown")
        .cursor("PointingHand"),
    nothing(&[ARR_BUTTON], Drag, Keys::ANY, "the button waits for its release and follows nothing"),
    on(&[ARR_BUTTON], Escape, Keys::ANY, "Lets go of the button: its release does nothing."),
    on(&[ARR_ENTRY], Click, Keys::ANY, "Puts the playhead at the start of the entry's section, on release; while the arrangement shown plays, queues the entry, outlined, to play from the next bar line.")
        .when("Let go within 4 points of the press"),
    on(&[ARR_ENTRY], Drag, Keys::ANY, "Moves the entry to the place the line shows when it is let go over the list. Let go on its own place or beside the list it stays.")
        .when("Starts after 4 points")
        .cursor("Grabbing"),
    on(&[ARR_LESS], Click, Keys::ANY, "The entry plays one time fewer, on the press. Holding does not repeat.")
        .when("It plays more than once")
        .cursor("PointingHand"),
    on(&[ARR_MORE], Click, Keys::ANY, "The entry plays one time more, on the press. Holding does not repeat.")
        .when("Up to the most an entry repeats")
        .cursor("PointingHand"),
    on(&[ARR_REMOVE], Click, Keys::ANY, "Takes the entry out of the arrangement, on the press.").cursor("PointingHand"),
    on(&[ARR_SECTION], Double, Keys::ANY, "Adds the section after the last entry.")
        .when("Second press on the same section within 0.5 s; an arrangement is shown"),
    on(&[ARR_SECTION], Drag, Keys::ANY, "Carries the section to the list of what plays: let go there it is added at the place the line shows, anywhere else nothing is added.")
        .when("Starts after 4 points")
        .cursor("Grabbing"),
    nothing(&[ARR_SECTION], Click, Keys::ANY, "a press on a section let go where it was adds nothing: it is the first of a double click"),
    on(&[ARR_ENTRY, ARR_SECTION], Escape, Keys::ANY, "Lets go of what is dragged: nothing is moved or added when the button is let go."),
    on(&[ARR_ENTRY, ARR_SECTION], Hover, Keys::ANY, "While one is dragged it goes with the pointer, and a line in the list of what plays shows where it would go.")
        .cursor("Grabbing"),
    on(&[ARR_ENTRIES], Wheel, Keys::ANY, "Scrolls the entries, no further than the last."),
    on(&[ARR_SECTIONS], Wheel, Keys::ANY, "Scrolls the sections, no further than the last."),
    nothing(&[ARR_REST], Click, Keys::ANY, "the name, the heads of the lists, the hints and the room around them take no press"),
    // The Undo history.
    on(&[HISTORY_STEP], Click, Keys::ANY, "Goes to the state after that step: the steps between are undone or redone at once, each still a step of undo or redo. Going there is not a step itself. On the press.")
        .cursor("PointingHand"),
    on(&[HISTORY_MARK], Click, Keys::ANY, "Goes to the project as it was opened (the first line), or as it was saved. On the press.")
        .cursor("PointingHand"),
    on(&[HISTORY_ALONE], Click, Keys::ANY, "Takes back that step only, as a new step, and keeps every later one: only what it changed is set back. When a later step changed the same thing, a line under it asks instead. On the press.")
        .when("Over a done line that was not taken back alone already, nor is outside the project")
        .cursor("PointingHand"),
    on(&[HISTORY_BOTH], Click, Keys::ANY, "Takes back the step and the later steps that changed the same things, as one new step. On the press.")
        .cursor("PointingHand"),
    on(&[HISTORY_CANCEL], Click, Keys::ANY, "Leaves the step as it is, and the question goes. On the press.")
        .cursor("PointingHand"),
    on(&[HISTORY_LIST], Wheel, Keys::ANY, "Scrolls the steps, no further than the last."),
    nothing(&[HISTORY_REST], Click, Keys::ANY, "the room under the steps and the foot take no press"),
    // The Media panel.
    on(&[MEDIA_RELINK], Click, Keys::ANY, "Asks for a file or folder to relink the missing files from, in the system's chooser. On the press.")
        .when("The command says so when nothing is offline or a job runs; the button is then faint")
        .cursor("PointingHand"),
    on(&[MEDIA_COLLECT], Click, Keys::ANY, "Copies the files that lie outside the project into its audio folder. On the press.")
        .when("The command says so when there are none or a job runs")
        .cursor("PointingHand"),
    on(&[MEDIA_CANCEL], Click, Keys::ANY, "Cancels the relink or collect that runs. On the press.")
        .when("While a job runs")
        .cursor("PointingHand"),
    on(&[MEDIA_FIND], Click, Keys::ANY, "Looks for the missing files near the project: its folder, the folders its other files are in, and where each would be had the folders above the project moved with it. What it finds is offered under each missing line; nothing is relinked. On the press.")
        .when("While files are offline; it is not drawn otherwise")
        .cursor("PointingHand"),
    on(&[MEDIA_FOUND], Click, Keys::ANY, "Relinks the missing file above to this file found for it, in one undo step. On the press.")
        .cursor("PointingHand"),
    on(&[MEDIA_RELINK_ALL], Click, Keys::ANY, "Relinks every missing file to what was found for it, in one undo step; one for which two different files were found waits for a choice. On the press.")
        .when("While a find has offered files")
        .cursor("PointingHand"),
    on(&[MEDIA_LOOK_FOLDER], Click, Keys::ANY, "Asks for a folder, in the system's chooser, and looks through it for the missing files; what it finds is offered. On the press.")
        .when("After a find, while files are still offline")
        .cursor("PointingHand"),
    on(&[MEDIA_LOOK_EVERYWHERE], Click, Keys::ANY, "Looks for files of the missing files' names in the system's index (Spotlight), or under the home folder where it has none; what it finds is offered. A renamed file is not found so. On the press.")
        .when("After a find, while files are still offline")
        .cursor("PointingHand"),
    on(&[MEDIA_OFFLINE], Click, Keys::ANY, "Chooses the line: a file chosen or dropped next is for this one, and its File block shows at the foot. A click on the chosen line lets go of it. On the press."),
    on(&[MEDIA_FILE], Click, Keys::ANY, "Shows the file's File block at the foot of the list, as Properties has it; a second click hides it. Lets go of an offline line that was chosen. On the press."),
    on(&[MEDIA_USED], Click, Keys::ANY, "Selects the items that play the file and puts the playhead on the first (media.select_items). On the press."),
    on(&[MEDIA_FIND_ONE], Click, Keys::ANY, "Looks for that missing file near the project; what is found is offered under its line (media.find_file). On the press.")
        .when("The file is offline")
        .cursor("PointingHand"),
    on(&[MEDIA_REVEAL], Click, Keys::ANY, "Shows the file in the Finder (media.reveal). On the press.")
        .when("The file is there")
        .cursor("PointingHand"),
    on(&[MEDIA_LIST], Wheel, Keys::ANY, "Scrolls the list of files."),
    on(&[MEDIA_PANEL], Drop, Keys::ANY, "Relinks the missing files from the file or folder dropped, or the chosen line from it when one is chosen. It is not imported as a track.")
        .when("The pointer is over the panel; of several things dropped only the first counts"),
    on(&[MEDIA_PANEL], Hover, Keys::ANY, "While files are held over the window and some are offline, the list is framed in the accent colour, wherever the pointer is."),
    nothing(&[MEDIA_REST], Click, Keys::ANY, "the name, the summary, the job's bar, a file found away from its button and the room around the lines take no press"),
    // The click's bars, a view of the Editor.
    on(&[CLICK_SOUND], Click, Keys::ANY, "Sets the sound of the click region. On the press."),
    on(&[CLICK_SPLIT], Click, Keys::ANY, "Sets how the region's beats are split. Its accents are cleared when the split changes. On the press."),
    on(&[CLICK_BAR_NUMBER], Click, Keys::ANY, "Puts the playhead at the bar's start. On the press."),
    on(&[CLICK_BAR_NUMBER], Double, Keys::ANY, "Gives the bar back the region's pattern. The first click has put the playhead there.")
        .when("Second press on the same bar's number within 0.5 s"),
    on(&[CLICK_BAR_SPLIT], Click, Keys::ANY, "Splits the beats of that bar alone. On the press."),
    on(&[CLICK_CELL], Click, SNAPPED, "Sets that click's level from the height of the press, to the nearest of accent, beat, between and silent. On the press.")
        .cursor("PointingHand"),
    on(&[CLICK_CELL], Click, EXACT, "Sets that click to the level under the pointer, in steps of a twentieth."),
    on(&[CLICK_CELL], Drag, SNAPPED, "Sets the level of each click of the bar that the pointer passes, by its height, as one undo step with the press.")
        .when("The bar pressed in only; ⌘ is read every frame")
        .cursor("PointingHand"),
    on(&[CLICK_CELL], Drag, EXACT, "As the plain drag, to any level in steps of a twentieth."),
    on(&[CLICK_CELL], Escape, Keys::ANY, "Takes the levels back as they were before the press, and ends the drag."),
    on(&[CLICK_PITCH], Click, Keys::ANY, "Sets that click's pitch from the height of the press, by the semitone, an octave up or down of the sound's own, and sounds it. A silent click takes none. On the press.")
        .cursor("PointingHand"),
    on(&[CLICK_PITCH], Double, Keys::ANY, "Gives the click its own pitch again: an accent a fifth up, any other as the sound is.")
        .when("Second press on the same click within 0.5 s"),
    on(&[CLICK_PITCH], Drag, Keys::ANY, "Sets the pitch of each click of the bar that the pointer passes, by its height, and sounds each new pitch, as one undo step with the press.")
        .when("The bar pressed in only")
        .cursor("PointingHand"),
    on(&[CLICK_PITCH], Escape, Keys::ANY, "Takes the pitches back as they were before the press, and ends the drag."),
    on(&[CLICK_BAR], Right, Keys::ANY, "Opens the bar's menu: Every bar like this one, clearing its pitches, giving it back the region's click."),
    on(&[CLICK_PANEL], Wheel, Keys::ANY, "Scrolls the bars sideways: the wheel's greater axis counts, down as across.")
        .when("Anywhere in the Editor, not only over the bars"),
    nothing(&[CLICK_REST], Click, Keys::ANY, "what the first line says and the room around the bars take no press"),
    // The Render panel.
    on(&[RENDER_CELL], Click, Keys::ANY, "Ticks that source for that range, or unticks it. On the press.")
        .when("Within 4 points of the cell"),
    on(&[RENDER_ROW], Click, Keys::ANY, "Ticks the source for every range, or for none when all were ticked: those scrolled out of sight too. On the press."),
    on(&[RENDER_COLUMN], Click, Keys::ANY, "Ticks every source for that range, or none when all were ticked. On the press."),
    on(&[RENDER_SETTING], Click, Keys::ANY, "Sets that value of the format, the bits, the rate, the dither, the tail, the master, the channels, the MIDI or the plug-ins. On the press."),
    on(&[RENDER_FIELD], Click, Keys::ANY, "Opens the field for typing, its text selected. Enter keeps what is typed, Escape drops it.")
        .when("A press in the field being typed in does nothing; a press anywhere else in the window ends the typing and keeps the text")
        .cursor("Text"),
    on(&[RENDER_PRESET], Click, Keys::ANY, "Asks in the palette for the preset to load, or the name to save under, when let go over the same button.")
        .when("Let go beside the button it does nothing"),
    nothing(&[RENDER_PRESET], Drag, Keys::ANY, "the button waits for its release and follows nothing"),
    on(&[RENDER_PRESET], Escape, Keys::ANY, "Does not let go of the button: it still runs when let go over it. Escape does what it does with no button down."),
    on(&[RENDER_START], Click, Keys::ANY, "Starts rendering what is ticked. On the press."),
    on(&[RENDER_FILE], Click, Keys::ANY, "Shows the written file in the Finder. On the press.").cursor("PointingHand"),
    on(&[RENDER_CANCEL], Click, Keys::ANY, "Cancels that render. On the press.").cursor("PointingHand"),
    on(&[RENDER_MATRIX], Wheel, Keys::ANY, "Scrolls the matrix down and across."),
    on(&[RENDER_SETTINGS], Wheel, Keys::ANY, "Scrolls the settings."),
    on(&[RENDER_NAMES], Wheel, Keys::ANY, "Scrolls the names to be written."),
    on(&[RENDER_JOBS], Wheel, Keys::ANY, "Scrolls the jobs."),
    nothing(&[RENDER_REST], Click, Keys::ANY, "the labels, the names to be written, a job's bar and the room around them take no press"),
    // What holds for all four.
    on(ACTED, Escape, Keys::ANY, "Takes nothing back, as the press has acted or does nothing: Escape does what it does with no button down (deselects all, or clears the time range when nothing is selected)."),
    nothing(PRESSED, Right, Keys::ANY, "these panels read the left button only"),
];
