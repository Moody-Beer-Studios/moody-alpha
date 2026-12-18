//! What lies over or around the window's parts: the top bar, the status line, the palette, context menus, the settings window, the About window, the feedback window, the projects list, and the window itself.
//!
//! What lies over the window (the palette, the settings window, the About window, a context menu) has the
//! pointer whole while it is open: a press beside its frame is its too, and closes it.
//! The projects have no place of their own: the recent ones are a list of choices of the
//! palette, and *Open…* is the system's chooser.

use super::Kind::{Click, Double, Drag, Escape, Hover, Right, Wheel};
use super::{CTRL, Gesture, Keys, Place, Zone, nothing, on};

// The top bar and the status line.
pub(crate) const INSPECTOR_BUTTON: Place = Place(Zone::TopBar, "Inspector button");
pub(crate) const TRACK_LIST_BUTTON: Place = Place(Zone::TopBar, "Track list button");
pub(crate) const SECTION_BUTTON: Place = Place(Zone::TopBar, "Previous and next section buttons");
pub(crate) const STOP: Place = Place(Zone::TopBar, "Stop button");
pub(crate) const PLAY: Place = Place(Zone::TopBar, "Play button");
pub(crate) const RECORD: Place = Place(Zone::TopBar, "Record button");
pub(crate) const LOOP: Place = Place(Zone::TopBar, "Loop button");
pub(crate) const PRE_ROLL: Place = Place(Zone::TopBar, "Pre-roll button");
pub(crate) const POSITION: Place = Place(Zone::TopBar, "Position: the bar or the time");
pub(crate) const POSITION_FIELD: Place = Place(Zone::TopBar, "The position's value being typed");
pub(crate) const TEMPO: Place = Place(Zone::TopBar, "Tempo");
pub(crate) const SIGNATURE: Place = Place(Zone::TopBar, "Signature");
pub(crate) const SIGNATURE_FIELD: Place = Place(Zone::TopBar, "Signature being typed");
pub(crate) const CLICK: Place = Place(Zone::TopBar, "Click button");
pub(crate) const ARRANGEMENT: Place = Place(Zone::TopBar, "Arrangement's chip");
pub(crate) const SNAP: Place = Place(Zone::TopBar, "Snap and its grid");
pub(crate) const PALETTE_BUTTON: Place = Place(Zone::TopBar, "Palette button");
pub(crate) const COMMENTS_BUTTON_TOP: Place = Place(Zone::TopBar, "Comments button");
pub(crate) const BAR_REST: Place = Place(Zone::TopBar, "Top bar elsewhere");
pub(crate) const STATUS_AUDIO: Place = Place(Zone::StatusLine, "Input and Output");
pub(crate) const STATUS_LOAD: Place = Place(Zone::StatusLine, "DSP load");
pub(crate) const STATUS_CAPTURE: Place = Place(Zone::StatusLine, "Capture");
pub(crate) const STATUS_DROPOUTS: Place = Place(Zone::StatusLine, "Dropouts");
pub(crate) const STATUS_COMMENTS: Place = Place(Zone::StatusLine, "New comments");
pub(crate) const STATUS_TASK: Place = Place(Zone::StatusLine, "Rendering and offline files");
pub(crate) const STATUS_FOUND: Place = Place(Zone::StatusLine, "Missing files found");
pub(crate) const STATUS_LAYOUT: Place = Place(Zone::StatusLine, "Layout chip");
pub(crate) const STATUS_PANEL: Place = Place(Zone::StatusLine, "Mixer and Editor buttons");
pub(crate) const STATUS_UNDO: Place = Place(Zone::StatusLine, "Last undo step");
pub(crate) const STATUS_LOADING: Place = Place(Zone::StatusLine, "Plug-ins loading");
pub(crate) const STATUS_PIECE: Place = Place(Zone::StatusLine, "Audio files loading");
pub(crate) const STATUS_MESSAGE: Place = Place(Zone::StatusLine, "The message");
pub(crate) const STATUS_REST: Place = Place(Zone::StatusLine, "The line elsewhere");
pub(crate) const STATUS_UPDATE: Place = Place(Zone::StatusLine, "New version's icon");

// The palette.
const P: Zone = Zone::Palette;
pub(crate) const PALETTE_ACTION: Place = Place(P, "Line of the list of actions");
pub(crate) const PALETTE_CHOICE: Place = Place(P, "Line of a list of choices");
pub(crate) const PALETTE_TICK: Place = Place(P, "Line of a list to tick");
pub(crate) const PALETTE_ARGUMENT: Place = Place(P, "Row of an argument");
pub(crate) const PALETTE_REST: Place = Place(P, "Palette elsewhere");
pub(crate) const PALETTE_BESIDE: Place = Place(P, "Beside the palette");
pub(crate) const PALETTE_OPEN: Place = Place(P, "Anywhere while the palette shows a list");

// Context menus: what a right click in the timeline finds, and the open menu.
const X: Zone = Zone::ContextMenus;
pub(crate) const ON_ITEM: Place = Place(X, "Item");
pub(crate) const ON_CROSSFADE: Place = Place(X, "Crossfade");
pub(crate) const ON_TAKE_ITEM: Place = Place(X, "Item in a take's row");
pub(crate) const ON_TAKE_LANE: Place = Place(X, "Header of a take's row");
pub(crate) const ON_HEADER: Place = Place(X, "Track header");
pub(crate) const ON_RULER: Place = Place(X, "Ruler");
pub(crate) const ON_SECTION: Place = Place(X, "Section");
pub(crate) const ON_MARKER: Place = Place(X, "Marker");
pub(crate) const ON_TEMPO: Place = Place(X, "Tempo point");
pub(crate) const ON_SIGNATURE: Place = Place(X, "Signature");
pub(crate) const ON_KEY: Place = Place(X, "Key change");
pub(crate) const ON_SECTIONS_LANE: Place = Place(X, "Sections lane where it is empty");
pub(crate) const ON_COMMENTS_LANE: Place = Place(X, "Comments lane where it is empty");
pub(crate) const ON_SIGNATURE_LANE: Place = Place(X, "Signature lane where it is empty");
pub(crate) const ON_KEY_LANE: Place = Place(X, "Key lane where it is empty");
pub(crate) const ON_TEMPO_LANE: Place = Place(X, "Tempo lane where it is empty");
pub(crate) const ON_EMPTY_LANE: Place = Place(X, "Empty lane");
pub(crate) const ON_AUTOMATION: Place = Place(X, "Automation row");
pub(crate) const ON_FOOT: Place = Place(X, "Foot of the track list");
pub(crate) const ON_LANE_HEADS: Place = Place(X, "Labels of the global lanes and the corner above the headers");
pub(crate) const ON_NOTHING: Place = Place(X, "Timeline where nothing has a menu");
pub(crate) const MENU_LINE: Place = Place(X, "Line of the open menu");
pub(crate) const MENU_SUB: Place = Place(X, "Line of the open menu that opens a submenu");
pub(crate) const CTRL_PRESS: Place = Place(X, "A ⌃-press in the timeline, outside items, takes and empty lane");
pub(crate) const MENU_REST: Place = Place(X, "Greyed line, separator or rim of the open menu");
pub(crate) const MENU_BESIDE: Place = Place(X, "Beside the open menu");

// The settings window.
const S: Zone = Zone::Settings;
pub(crate) const SET_PLACE: Place = Place(S, "Place in the left column");
pub(crate) const SET_RESET: Place = Place(S, "Row's reset button");
pub(crate) const SET_REMOVE: Place = Place(S, "Remove button of an action's key");
pub(crate) const SET_CHOICES: Place = Place(S, "Buttons of a setting of a few values");
pub(crate) const SET_TYPED: Place = Place(S, "Value of a setting that is typed");
pub(crate) const SET_KEY: Place = Place(S, "Key of an action");
pub(crate) const SET_FIND_KEY: Place = Place(S, "Find by key, on the heading of Keys");
pub(crate) const SET_FIND_CLEAR: Place = Place(S, "Cross after the key found");
pub(crate) const SET_LISTED: Place = Place(S, "Value that opens a list");
pub(crate) const SET_RUN: Place = Place(S, "Button that runs or reveals");
pub(crate) const SET_ROW: Place = Place(S, "Row beside its value and buttons");
pub(crate) const SET_REST: Place = Place(S, "Settings window elsewhere");
pub(crate) const SET_CHOICE: Place = Place(S, "Choice of the open list");
pub(crate) const SET_BESIDE_LIST: Place = Place(S, "In the window, beside the open list");
pub(crate) const SET_BESIDE: Place = Place(S, "Beside the settings window");
pub(crate) const SET_OPEN: Place = Place(S, "Anywhere while the settings window is open");
pub(crate) const SET_LIST_OPEN: Place = Place(S, "Anywhere while a list is open");

// The About window.
const A: Zone = Zone::About;
pub(crate) const ABOUT_ROW: Place = Place(A, "Line of a component");
pub(crate) const ABOUT_NEWS: Place = Place(A, "What's changed, over the components");
pub(crate) const ABOUT_LINK: Place = Place(A, "A link or picture of the notes");
pub(crate) const ABOUT_REST: Place = Place(A, "About window elsewhere");
pub(crate) const ABOUT_BESIDE: Place = Place(A, "Beside the About window");
pub(crate) const ABOUT_OPEN: Place = Place(A, "Anywhere while the About window is open");

// The feedback window: feedback, or what a crash left.
const F: Zone = Zone::Feedback;
pub(crate) const FEEDBACK_KIND: Place = Place(F, "A kind of feedback");
pub(crate) const FEEDBACK_TEXT: Place = Place(F, "The box of what happened");
pub(crate) const FEEDBACK_MAIL: Place = Place(F, "The email field");
pub(crate) const FEEDBACK_CHECK: Place = Place(F, "A check, or its words");
pub(crate) const FEEDBACK_WHAT: Place = Place(F, "What is sent");
pub(crate) const FEEDBACK_BUTTON: Place = Place(F, "Send, Cancel or Don't send");
pub(crate) const FEEDBACK_REST: Place = Place(F, "Feedback window elsewhere");
pub(crate) const FEEDBACK_BESIDE: Place = Place(F, "Beside the feedback window");

// New versions: the first start's card, the update's card over the status line, What's changed.
const U: Zone = Zone::Updates;
pub(crate) const UPDATE_ASK_BUTTON: Place = Place(U, "Not now or Keep Moody up to date, on the first start's card");
pub(crate) const UPDATE_CARD_BUTTON: Place = Place(U, "Skip this version, What's new, Restart now or Download…");
pub(crate) const UPDATE_CARD_REST: Place = Place(U, "A card elsewhere");
pub(crate) const NEWS_LINK: Place = Place(U, "A link or picture of the notes");
pub(crate) const NEWS_BUTTON: Place = Place(U, "Close, Later, Restart and install or Download…");
pub(crate) const NEWS_REST: Place = Place(U, "What's changed elsewhere");
pub(crate) const NEWS_BESIDE: Place = Place(U, "Beside What's changed");
pub(crate) const NEWS_OPEN: Place = Place(U, "Anywhere while What's changed is open");

// The Properties window.
pub(crate) const PROPS_USED: Place = Place(Zone::Properties, "The line Used by of a file");
pub(crate) const PROPS_FIND: Place = Place(Zone::Properties, "Find… of an offline file");
pub(crate) const PROPS_REVEAL: Place = Place(Zone::Properties, "The button at the end of a file's folder");
pub(crate) const PROPS_REST: Place = Place(Zone::Properties, "Properties window elsewhere");

// The list of a track's fx that its header's chip opens.
pub(crate) const FXLIST_DOT: Place = Place(Zone::FxList, "Dot before an fx");
pub(crate) const FXLIST_NAME: Place = Place(Zone::FxList, "Line of an fx or of the instrument");
pub(crate) const FXLIST_REMOVE: Place = Place(Zone::FxList, "Cross at the end of an fx's line");
pub(crate) const FXLIST_REPLACE: Place = Place(Zone::FxList, "The word replace before the cross of an fx's line");
pub(crate) const FXLIST_FIELD: Place = Place(Zone::FxList, "Field in an fx's line, asking what replaces it");
pub(crate) const FXLIST_RESULT: Place = Place(Zone::FxList, "A result under the field that asks what replaces an fx");
pub(crate) const REPLACE_FIELD: Place = Place(Zone::ReplaceList, "Field under a window's name, asking what replaces its fx");
pub(crate) const REPLACE_RESULT: Place = Place(Zone::ReplaceList, "A result under the field");
pub(crate) const REPLACE_REST: Place = Place(Zone::ReplaceList, "Replace list elsewhere");
pub(crate) const FXLIST_ADD: Place = Place(Zone::FxList, "The line Add fx");
pub(crate) const FXLIST_CHAIN: Place = Place(Zone::FxList, "Chain switch at the top of the list");
pub(crate) const FXLIST_REST: Place = Place(Zone::FxList, "Fx list elsewhere");

// A track's colour picker (`colourpicker.rs`).
const K: Zone = Zone::ColourPicker;
pub(crate) const COLOURS_SWATCH: Place = Place(K, "A colour");
pub(crate) const COLOURS_AUTOMATIC: Place = Place(K, "The line Automatic");
pub(crate) const COLOURS_REST: Place = Place(K, "Colour picker elsewhere");

// A conversation open at its pin (`comments.rs`).
const C: Zone = Zone::Conversation;
pub(crate) const CONVERSATION_RESOLVE: Place = Place(C, "Resolve, or Reopen on a resolved one");
pub(crate) const CONVERSATION_CLOSE: Place = Place(C, "Close button");
pub(crate) const CONVERSATION_MESSAGE: Place = Place(C, "A message");
pub(crate) const CONVERSATION_MESSAGES: Place = Place(C, "Anywhere over the messages");
pub(crate) const CONVERSATION_NAME: Place = Place(C, "A name in the @ list over the field");
pub(crate) const CONVERSATION_ASK: Place = Place(C, "A button of the assistant's lines: Send, Not now, Stop, Audition, Apply");
pub(crate) const CONVERSATION_REST: Place = Place(C, "Conversation elsewhere: its title, messages and field");

// The Comments window (`commentlist.rs`).
const L: Zone = Zone::CommentsWindow;
pub(crate) const COMMENTS_FILTER: Place = Place(L, "Filter Open, Resolved or All");
pub(crate) const COMMENTS_ROW: Place = Place(L, "Row of a conversation");
pub(crate) const COMMENTS_BUTTON: Place = Place(L, "Add comment, On the song or Pins");
pub(crate) const COMMENTS_LIST: Place = Place(L, "Anywhere over the list");
pub(crate) const COMMENTS_REST: Place = Place(L, "Comments window elsewhere");

// The window.
pub(crate) const MENU_BAR: Place = Place(Zone::Window, "Menu bar of the system");
pub(crate) const TITLE_BAR: Place = Place(Zone::Window, "Title bar");

/// The lanes above the tracks where they hold nothing.
const ON_LANES: &[Place] = &[ON_SECTIONS_LANE, ON_COMMENTS_LANE, ON_SIGNATURE_LANE, ON_KEY_LANE, ON_TEMPO_LANE];
/// What such a lane holds.
const ON_PICKED: &[Place] = &[ON_SECTION, ON_MARKER, ON_TEMPO, ON_SIGNATURE, ON_KEY];
/// Where a press acts at once, closes what it was on or does nothing: nothing is held
/// that Escape could let go.
const ACTED: &[Place] = &[
    TITLE_BAR,
    INSPECTOR_BUTTON,
    TRACK_LIST_BUTTON,
    SECTION_BUTTON,
    STOP,
    PLAY,
    RECORD,
    LOOP,
    PRE_ROLL,
    POSITION,
    POSITION_FIELD,
    SIGNATURE_FIELD,
    TEMPO,
    SIGNATURE,
    CLICK,
    ARRANGEMENT,
    SNAP,
    PALETTE_BUTTON,
    COMMENTS_BUTTON_TOP,
    BAR_REST,
    STATUS_AUDIO,
    STATUS_LOAD,
    STATUS_CAPTURE,
    STATUS_DROPOUTS,
    STATUS_COMMENTS,
    STATUS_TASK,
    STATUS_FOUND,
    STATUS_LAYOUT,
    STATUS_PANEL,
    STATUS_UNDO,
    STATUS_LOADING,
    STATUS_PIECE,
    STATUS_MESSAGE,
    STATUS_REST,
    PALETTE_ACTION,
    PALETTE_CHOICE,
    PALETTE_TICK,
    PALETTE_BESIDE,
    MENU_LINE,
    MENU_SUB,
    MENU_BESIDE,
    SET_BESIDE,
    ABOUT_ROW,
    ABOUT_NEWS,
    ABOUT_LINK,
    ABOUT_REST,
    ABOUT_BESIDE,
    FEEDBACK_KIND,
    FEEDBACK_TEXT,
    FEEDBACK_MAIL,
    FEEDBACK_CHECK,
    FEEDBACK_WHAT,
    FEEDBACK_BUTTON,
    FEEDBACK_REST,
    FEEDBACK_BESIDE,
    STATUS_UPDATE,
    UPDATE_ASK_BUTTON,
    UPDATE_CARD_BUTTON,
    UPDATE_CARD_REST,
    NEWS_LINK,
    NEWS_BUTTON,
    NEWS_REST,
    NEWS_BESIDE,
    PROPS_USED,
    PROPS_FIND,
    PROPS_REVEAL,
    PROPS_REST,
    FXLIST_DOT,
    FXLIST_REMOVE,
    FXLIST_REPLACE,
    FXLIST_FIELD,
    FXLIST_RESULT,
    REPLACE_FIELD,
    REPLACE_RESULT,
    REPLACE_REST,
    FXLIST_ADD,
    FXLIST_CHAIN,
    FXLIST_REST,
    CONVERSATION_RESOLVE,
    CONVERSATION_CLOSE,
    CONVERSATION_NAME,
    CONVERSATION_ASK,
    CONVERSATION_REST,
    COMMENTS_FILTER,
    COMMENTS_ROW,
    COMMENTS_BUTTON,
    COMMENTS_REST,
];
/// The left button only is read there.
const LEFT_ONLY: &[Place] = &[
    TITLE_BAR,
    INSPECTOR_BUTTON,
    TRACK_LIST_BUTTON,
    SECTION_BUTTON,
    STOP,
    PLAY,
    RECORD,
    LOOP,
    PRE_ROLL,
    POSITION,
    POSITION_FIELD,
    SIGNATURE_FIELD,
    ARRANGEMENT,
    SNAP,
    PALETTE_BUTTON,
    COMMENTS_BUTTON_TOP,
    BAR_REST,
    STATUS_AUDIO,
    STATUS_LOAD,
    STATUS_CAPTURE,
    STATUS_DROPOUTS,
    STATUS_COMMENTS,
    STATUS_TASK,
    STATUS_FOUND,
    STATUS_LAYOUT,
    STATUS_PANEL,
    STATUS_UNDO,
    STATUS_LOADING,
    STATUS_PIECE,
    STATUS_MESSAGE,
    STATUS_REST,
    PALETTE_ACTION,
    PALETTE_CHOICE,
    PALETTE_TICK,
    PALETTE_ARGUMENT,
    PALETTE_REST,
    PALETTE_BESIDE,
    SET_PLACE,
    SET_RESET,
    SET_REMOVE,
    SET_CHOICES,
    SET_TYPED,
    SET_KEY,
    SET_FIND_KEY,
    SET_FIND_CLEAR,
    SET_LISTED,
    SET_RUN,
    SET_ROW,
    SET_REST,
    SET_CHOICE,
    SET_BESIDE_LIST,
    SET_BESIDE,
    ABOUT_ROW,
    ABOUT_NEWS,
    ABOUT_LINK,
    ABOUT_REST,
    ABOUT_BESIDE,
    FEEDBACK_KIND,
    FEEDBACK_TEXT,
    FEEDBACK_MAIL,
    FEEDBACK_CHECK,
    FEEDBACK_WHAT,
    FEEDBACK_BUTTON,
    FEEDBACK_REST,
    FEEDBACK_BESIDE,
    STATUS_UPDATE,
    UPDATE_ASK_BUTTON,
    UPDATE_CARD_BUTTON,
    UPDATE_CARD_REST,
    NEWS_LINK,
    NEWS_BUTTON,
    NEWS_REST,
    NEWS_BESIDE,
    PROPS_USED,
    PROPS_FIND,
    PROPS_REVEAL,
    PROPS_REST,
    FXLIST_FIELD,
    FXLIST_RESULT,
    REPLACE_FIELD,
    REPLACE_RESULT,
    REPLACE_REST,
    FXLIST_ADD,
    FXLIST_CHAIN,
    FXLIST_REST,
    CONVERSATION_RESOLVE,
    CONVERSATION_CLOSE,
    CONVERSATION_NAME,
    CONVERSATION_ASK,
    CONVERSATION_REST,
    COMMENTS_FILTER,
    COMMENTS_ROW,
    COMMENTS_BUTTON,
    COMMENTS_REST,
];

pub(crate) const LINES: &[Gesture] = &[
    // The top bar.
    on(&[INSPECTOR_BUTTON], Click, Keys::ANY, "Shows the inspector in the left zone, in place of the track list when that is shown, or closes the zone when the inspector is the one shown, as I does. On the press.")
        .when("Lit while the inspector is shown"),
    on(&[TRACK_LIST_BUTTON], Click, Keys::ANY, "Shows the track list in the left zone, in place of the inspector when that is shown, or closes the zone when the track list is the one shown, as ⌃T does. On the press.")
        .when("Lit while the track list is shown"),
    on(&[INSPECTOR_BUTTON, TRACK_LIST_BUTTON], Hover, Keys::ANY, "The button lifts at once; after a rest a tooltip gives its name, its key and its action."),
    on(&[SECTION_BUTTON], Click, Keys::ANY, "Puts the playhead at the start of the previous or the next section, as ⌥[ and ⌥] do. On the press."),
    on(&[STOP], Click, Keys::ANY, "Stops as Enter does; when nothing plays, puts the playhead at the start. On the press."),
    on(&[PLAY], Click, Keys::ANY, "Plays, or stops while playing or recording, as Space does. On the press.")
        .when("Lit in the accent while playing"),
    on(&[RECORD], Click, Keys::ANY, "Starts a recording, or stops one, as R does. On the press.")
        .when("Filled red while it records; outlined red while a range is selected, which R would punch into"),
    on(&[LOOP], Click, Keys::ANY, "Loops the range, else the whole song, or stops looping, as L does. On the press.")
        .when("Lit while looping; with no range the song loops from its start to where its last item ends, and a recording is not looped"),
    on(&[PRE_ROLL], Click, Keys::ANY, "Sets the pre-roll to 0 bars, or back to the bars it had before (2 when it had none), written to the settings file. On the press.")
        .when("Lit while the pre-roll is more than 0 bars; red while it runs before a take"),
    on(&[POSITION], Click, Keys::ANY, "Puts the other of the bar and the time in front: large on the left. On the press."),
    on(&[POSITION], Double, Keys::ANY, "Takes the first click's change back and turns the value pressed into a field holding it, selected: typed bars (19, 19 2, 19.2.480) or a time (34.5, 1:02, 1:02:34.016); Return moves the playhead there, Escape leaves it as it was.")
        .when("A press elsewhere ends it as Return does"),
    nothing(&[POSITION_FIELD], Click, Keys::ANY, "a press in the value being typed leaves the caret where it is"),
    on(&[TEMPO], Click, Keys::ANY, "A tap, on the press: from the second tap of a run on, the tempo point picked in the Tempo lane, or else the one that holds at the playhead, is set to the taps' pace in whole beats a minute. A run is one undo step.")
        .when("A run ends after 2 s without a tap; the last 8 taps count")
        .cursor("PointingHand"),
    on(&[TEMPO, SIGNATURE], Right, Keys::ANY, "Lists the four global lanes, a tick by each that is shown, and ⌃G: a line shows or hides its lane."),
    on(&[SIGNATURE], Click, Keys::ANY, "Nothing on its own: a second click soon after types it."),
    on(&[SIGNATURE], Double, Keys::ANY, "Types the signature in place, as 7/8 or 7 8; Return sets it from the playhead's bar on (a change starting at that bar changes, else one is added there), Escape or the same value leaves it."),
    nothing(&[SIGNATURE_FIELD], Click, Keys::ANY, "a press in the signature being typed keeps the typing; a press anywhere else sets it, as Return"),
    on(&[CLICK], Click, Keys::ANY, "Turns the click on or off, as C does: the click track is made the first time. On the press.")
        .when("Lit while the click track is there and not muted"),
    on(&[CLICK], Right, Keys::ANY, "Opens the click's menu: Edit the click per bar."),
    on(&[ARRANGEMENT], Click, Keys::ANY, "Shows the Arrangement panel in the lower zone, or hides it, as ⌘4 does. On the press.")
        .when("Drawn while an arrangement is chosen: its name, and while it plays which of its entries; lit while it is what plays"),
    on(&[SNAP], Click, Keys::ANY, "Turns snap on or off, as N does. On the press. While it is off, ⌘ held in a drag snaps, to the grid and to whatever snap catches; while it is on, ⌘ suspends it.")
        .when("Lit while on, with the grid it snaps to, which follows the zoom; kept as the setting snap, the same in every project"),
    on(&[PALETTE_BUTTON], Click, Keys::ANY, "Opens the palette, as ⌘K does. On the press."),
    on(&[COMMENTS_BUTTON_TOP], Click, Keys::ANY, "Shows or hides every pin of a comment and the Comments lane, as Pins in the Comments window does; the conversation open closes. It does not open the list: ⌘5 does. On the press.")
        .when("Lit while they are shown; a red dot while somebody else wrote in an open one since it was last open, shown or not"),
    on(&[SECTION_BUTTON, STOP, PLAY, RECORD, LOOP, PRE_ROLL, CLICK, ARRANGEMENT, SNAP, COMMENTS_BUTTON_TOP, PALETTE_BUTTON], Hover, Keys::ANY, "The button lifts at once; after a rest a tooltip gives its name, its key and its action."),
    on(&[POSITION, TEMPO, SIGNATURE], Hover, Keys::ANY, "The value lights; after a rest a tooltip says what a press does.").cursor("PointingHand on the tempo"),
    nothing(&[BAR_REST], Click, Keys::ANY, "the room between the groups takes no press"),
    // The status line.
    on(&[STATUS_PANEL], Click, Keys::ANY, "Shows that panel in the lower zone, in place of the other when that is shown, or hides it when it is the one shown. A panel in a window of its own: shows that window and brings it forward, or hides it. On the press.")
        .when("The button of a panel shown is lit, and has a dot while the panel lives in a window"),
    on(&[STATUS_PANEL], Hover, Keys::ANY, "A tooltip names the panel and its key."),
    on(&[STATUS_AUDIO], Click, Keys::ANY, "Opens the settings window on Audio, which says what runs now and what it costs. On the press.")
        .when("The Input piece (its device and level) and the Output piece (its device and rate, or \"no audio output\")")
        .cursor("PointingHand"),
    on(&[STATUS_LOAD], Click, Keys::ANY, "Lists what each track costs the audio thread, as a share of real time like the load, the costliest first, then the master; its last line opens the settings window on Audio. On the press.")
        .when("Drawn while a device plays: a bar and the percentage")
        .cursor("PointingHand"),
    on(&[STATUS_CAPTURE], Click, Keys::ANY, "Keeps what the capture holds as a take on the armed tracks, as ⇧R does. On the press.")
        .when("Drawn while the capture holds anything: how much, in minutes and seconds")
        .cursor("PointingHand"),
    on(&[STATUS_DROPOUTS], Click, Keys::ANY, "Sets the count back to none; the settings window's Audio still counts them all. On the press.")
        .when("Drawn, in the record colour, only while there are dropouts")
        .cursor("PointingHand"),
    on(&[STATUS_COMMENTS], Click, Keys::ANY, "Opens the Comments window and brings it forward, as ⌘5 does. On the press.")
        .when("Somebody else wrote in an open conversation since it was last open, and the comments are shown")
        .cursor("PointingHand"),
    on(&[STATUS_TASK], Click, Keys::ANY, "Opens the Render window, or Media files, and brings it forward: a render running says which file it is at, and offline files how many there are. On the press.")
        .when("Drawn while a render runs and its window is closed, or while files are offline and Media files is closed")
        .cursor("PointingHand"),
    on(&[STATUS_LAYOUT], Click, Keys::ANY, "Lists the layouts, the one in use ticked, then Update, Save layout as… and Delete: choosing one puts everything where it says at once. On the press.")
        .cursor("PointingHand"),
    on(&[STATUS_FOUND], Click, Keys::ANY, "Relinks the missing files that the look on opening found, in one undo step: until then the project is as it was opened. On the press.")
        .when("After a project opened with files offline and some were found near it"),
    on(&[STATUS_UNDO], Click, Keys::ANY, "Lists the steps undo can take back, the next one first: choosing one takes it back with every step after it, as as many presses of ⌘Z (redo brings them back one by one). On the press.")
        .cursor("PointingHand"),
    on(&[STATUS_LOADING], Click, Keys::ANY, "Lists the plug-ins of the load under way, each said loaded or still loading; a slot still loading plays dry. On the press.")
        .when("Drawn while plug-ins load")
        .cursor("PointingHand"),
    on(&[STATUS_MESSAGE], Click, Keys::ANY, "Lists the last twenty messages, the newest first, each cut to the menu's width; while tracks' MIDI is silent, first a line for each to give it an instrument and one to hide that word until another goes silent. On the press."),
    on(&[STATUS_UPDATE], Click, Keys::ANY, "Opens the new version's card over it, or folds it: Skip this version, What's new and Restart now (or Download… for a copy that can't replace itself). On the press.")
        .when("A new version is downloaded and waits, or is out"),
    on(&[STATUS_AUDIO, STATUS_LOAD, STATUS_CAPTURE, STATUS_DROPOUTS, STATUS_COMMENTS, STATUS_TASK, STATUS_FOUND, STATUS_LAYOUT, STATUS_UNDO, STATUS_LOADING, STATUS_UPDATE], Hover, Keys::ANY, "The piece lifts at once; after a rest a tooltip names it, with its key and action.")
        .cursor("PointingHand"),
    on(&[STATUS_PIECE], Hover, Keys::ANY, "After a rest a tooltip names it."),
    nothing(&[STATUS_PIECE], Click, Keys::ANY, "the files load by themselves and there is nothing to choose"),
    on(&[STATUS_MESSAGE], Hover, Keys::ANY, "A message cut with an ellipsis is shown whole in a tip, wrapped at 560 points."),
    nothing(&[STATUS_REST], Click, Keys::ANY, "the room between the pieces takes no press"),
    // The palette.
    on(&[PALETTE_ACTION], Click, Keys::ANY, "Runs the action, or goes on to its arguments, as Enter does on that line. On the press."),
    on(&[PALETTE_CHOICE], Click, Keys::ANY, "Runs the action with that choice as its argument. On the press."),
    on(&[PALETTE_TICK], Click, Keys::ANY, "Ticks or unticks the line, as Space does; a line with lines under it (a folder) and all of them. On the press."),
    on(&[PALETTE_ACTION, PALETTE_CHOICE, PALETTE_TICK], Hover, Keys::ANY, "A move onto a line wholly in sight highlights it, as the arrows do; where the pointer rests as the palette opens highlights nothing."),
    on(&[PALETTE_ARGUMENT], Click, Keys::ANY, "Puts the caret in that argument's field. Nothing runs."),
    nothing(&[PALETTE_REST], Click, Keys::ANY, "the field typed in, the hint at the foot and the rim take no press, and the palette stays open"),
    on(&[PALETTE_BESIDE], Click, Keys::ANY, "Closes the palette. The press goes no further: nothing under it reacts."),
    on(&[PALETTE_OPEN], Wheel, Keys::ANY, "Scrolls the list by points, wherever the pointer is; the highlight stays among the lines wholly in sight.")
        .when("The list of actions or of choices"),
    // What a right click in the timeline finds. A `⌃`-click let go where it was is one too.
    on(&[ON_ITEM, ON_TAKE_ITEM], Right, Keys::ANY, "Opens the item's menu. An item that was not selected is selected alone first; one of several selected keeps the selection.")
        .when("A ⌃-click opens it when let go within 3 points of the press"),
    on(&[ON_CROSSFADE], Right, Keys::ANY, "Opens the crossfade's menu. Its two items are selected first, unless one of them was."),
    on(&[ON_TAKE_LANE], Right, Keys::ANY, "Opens the menu of that take's row. The selection stays."),
    on(&[ON_HEADER], Right, Keys::ANY, "Opens the track's menu. A track that was not selected is selected alone first.")
        .when("Left of the lanes, on a track's own row"),
    on(&[ON_RULER], Right, Keys::ANY, "Puts the playhead there, snapped, and opens the ruler's menu. ⌘: not snapped."),
    on(ON_PICKED, Right, Keys::ANY, "Picks it, as a click does, and opens its menu."),
    on(ON_LANES, Right, Keys::ANY, "Lets go of what was picked, puts the playhead there, snapped, and opens the lane's menu. ⌘: not snapped."),
    on(&[ON_EMPTY_LANE], Right, Keys::ANY, "Deselects all, puts the playhead there, snapped, and opens the menu of the empty lane. ⌘: not snapped."),
    on(&[ON_AUTOMATION], Right, Keys::ANY, "Selects the row's track alone and opens the menu of that automation.")
        .when("The row's header or its lane"),
    on(&[ON_FOOT], Right, Keys::ANY, "Opens the menu of the foot of the track list. Nothing is selected by it."),
    on(&[ON_LANE_HEADS], Right, Keys::ANY, "Lists the four global lanes, a tick by each that is shown, and ⌃G: a line shows or hides its lane.")
        .when("Left of the ruler and of the global lanes, in the headers' column"),
    nothing(&[ON_NOTHING], Right, Keys::ANY, "the headers' column under the last track and what else is neither a lane nor a header have no menu"),
    // The open menu.
    on(&[MENU_LINE], Click, Keys::ANY, "Runs the line's action on what the menu was opened on and closes the menu. On the press."),
    on(&[MENU_LINE], Right, Keys::ANY, "As a click: runs the line and closes the menu."),
    on(&[MENU_LINE], Hover, Keys::ANY, "The line under the pointer lights when the pointer moves.")
        .when("In the menu and in an open submenu"),
    on(&[MENU_SUB], Click, Keys::ANY, "Opens its submenu beside it, at its top: on the left where the window ends. The menu stays open."),
    on(&[MENU_SUB], Right, Keys::ANY, "As a click: opens its submenu."),
    on(&[MENU_SUB], Hover, Keys::ANY, "Resting on it for 150 ms opens its submenu; resting on another line of the menu as long closes it. → and Return open it, ← and Escape close it."),
    nothing(&[CTRL_PRESS], Click, Keys::held(CTRL), "⌃ alone is a right click: the menu of what is under the pointer opens on release, and until then no button runs, no grip takes hold and nothing acts. Only an item, a take and empty lane space take a ⌃-press themselves, since a ⌃-drag slips or draws a band there"),
    nothing(&[MENU_REST], Click, Keys::ANY, "a line that cannot be used now does nothing, and the menu stays open"),
    nothing(&[MENU_REST], Right, Keys::ANY, "as with the left button"),
    on(&[MENU_BESIDE], Click, Keys::ANY, "Closes the menu. The press goes no further: nothing under it reacts."),
    on(&[MENU_BESIDE], Right, Keys::ANY, "Closes the menu and opens no other."),
    // The settings window.
    on(&[SET_PLACE], Click, Keys::ANY, "Shows that place under its heading."),
    on(&[SET_RESET], Click, Keys::ANY, "Puts the default back: a setting's value, an action's keys, or what a line of Audio or Project is when nothing is chosen.")
        .when("Drawn only on a line that is not at its default"),
    on(&[SET_REMOVE], Click, Keys::ANY, "Takes the action's key away."),
    on(&[SET_CHOICES], Click, Keys::ANY, "Sets the value of the button pressed, written to the settings file and applied at once."),
    on(&[SET_TYPED], Click, Keys::ANY, "Opens the value for typing, its text selected.")
        .when("A press in the value being typed does nothing"),
    on(&[SET_KEY], Click, Keys::ANY, "Waits for a key: the next one pressed is the action's, and one in use is only taken when pressed again.")
        .when("An action that needs arguments says it is bound in the keymap file"),
    on(&[SET_FIND_KEY], Click, Keys::ANY, "Waits for a key: Keys then lists only what that key does, in the timeline and in the editor, and the foot says it. Pressed while waiting, stops waiting.")
        .when("Escape lets go of the key found before it closes the window"),
    on(&[SET_FIND_CLEAR], Click, Keys::ANY, "Lists every key again."),
    on(&[SET_LISTED], Click, Keys::ANY, "Opens the list of choices under the value: the devices, a rate, an output, as the palette lists them."),
    on(&[SET_RUN], Click, Keys::ANY, "Runs the line's command, or shows the project's folder in the Finder."),
    on(&[SET_ROW], Click, Keys::ANY, "Puts the highlight on that row."),
    on(&[SET_REST], Click, Keys::ANY, "Keeps what was being typed in a value, and stops waiting for a key. So does every press in the window but one in the value being typed.")
        .when("The head, the search, the foot and the room between the rows"),
    on(&[SET_CHOICE], Click, Keys::ANY, "Takes that choice and closes the list."),
    on(&[SET_BESIDE_LIST], Click, Keys::ANY, "Closes the list and chooses nothing. The press goes no further: what it is on does not react."),
    on(&[SET_BESIDE], Click, Keys::ANY, "Closes the settings window, also with a list open in it. The press goes no further: nothing under it reacts."),
    on(&[SET_OPEN], Wheel, Keys::ANY, "Scrolls the lines by points, wherever the pointer is.")
        .when("No list of choices is open"),
    on(&[SET_LIST_OPEN], Wheel, Keys::ANY, "Scrolls the open list in place of the lines, wherever the pointer is."),
    // The About window.
    on(&[ABOUT_ROW], Click, Keys::ANY, "Shows that component: what it is published under and the texts of its licence, from their top. On the press."),
    on(&[ABOUT_NEWS], Click, Keys::ANY, "Shows every version's notes up to this one in place of a licence, newest first, as What's changed draws them. On the press."),
    on(&[ABOUT_LINK], Click, Keys::ANY, "Opens the link in the browser; a relative one, or a picture, is the website's. On the press.")
        .when("What's changed is shown"),
    nothing(&[ABOUT_REST], Click, Keys::ANY, "the head, the filter, the count and the texts only say; the press stays the window's, so nothing under it reacts. Typing goes to the filter wherever the pointer is"),
    on(&[ABOUT_BESIDE], Click, Keys::ANY, "Closes the About window. The press goes no further: nothing under it reacts."),
    on(&[ABOUT_OPEN], Wheel, Keys::ANY, "Scrolls the column of components or the licence's text, whichever the pointer is over, by points."),
    // The feedback window.
    on(&[FEEDBACK_KIND], Click, Keys::ANY, "Chooses that kind: something went wrong, an idea, something else. On the press."),
    on(&[FEEDBACK_TEXT], Click, Keys::ANY, "Puts the caret in the box, at the end of what is typed. Typing goes there."),
    on(&[FEEDBACK_MAIL], Click, Keys::ANY, "Puts the caret in the email field, at its end. Typing goes there."),
    on(&[FEEDBACK_CHECK], Click, Keys::ANY, "Turns the check on or off: the log, the picture of the window, or sending crash reports from now on."),
    on(&[FEEDBACK_WHAT], Click, Keys::ANY, "Unfolds or folds the list of what is sent."),
    on(&[FEEDBACK_BUTTON], Click, Keys::ANY, "Sends, or closes the window unsent: Cancel keeps nothing, Don't send throws the crash report away.")
        .when("Send does nothing while feedback has no words"),
    nothing(&[FEEDBACK_REST], Click, Keys::ANY, "the head, the lines under the checks and the foot only say; the press stays the window's, so nothing under it reacts"),
    nothing(&[FEEDBACK_BESIDE], Click, Keys::ANY, "a slip beside the window must not lose what was typed: Cancel and Esc close it. The press goes no further"),
    // New versions.
    on(&[UPDATE_ASK_BUTTON], Click, Keys::ANY, "Answers the first start's question: Keep Moody up to date looks for a new version once a day, Not now never; the card goes. On the press.")
        .when("The first start, until it is answered; the window works around the card"),
    on(&[UPDATE_CARD_BUTTON], Click, Keys::ANY, "Skip this version forgets the download and offers the next one; What's new opens What's changed on the new version's notes; Restart now hands over to the helper and quits, saving, to start the new version (refused while recording); Download… opens the release's page. On the press.")
        .when("The new version's card is open"),
    nothing(&[UPDATE_CARD_REST], Click, Keys::ANY, "the words only say; the press stays the card's, so nothing under it reacts. A press beside the update's card folds it and goes on, as does Escape"),
    on(&[NEWS_LINK], Click, Keys::ANY, "Opens the link in the browser; a relative one, or a picture, is the website's. On the press."),
    on(&[NEWS_BUTTON], Click, Keys::ANY, "Close and Later close What's changed; Restart and install hands over to the helper and quits, as Restart now; Download… opens the release's page. On the press."),
    nothing(&[NEWS_REST], Click, Keys::ANY, "the notes and the foot only say; the press stays the window's, so nothing under it reacts"),
    on(&[NEWS_BESIDE], Click, Keys::ANY, "Closes What's changed. The press goes no further: nothing under it reacts."),
    on(&[NEWS_OPEN], Wheel, Keys::ANY, "Scrolls the notes by points, wherever the pointer is."),
    // The header's fx list.
    on(&[FXLIST_DOT], Click, Keys::ANY, "Bypasses that fx, or has it work again. On the press; the list stays open.")
        .when("Full while the fx works, a ring while it is bypassed. The instrument's dot is the same"),
    on(&[FXLIST_NAME], Click, Keys::ANY, "Opens that fx's window, a built-in's inside the main window and a plug-in's own editor, and closes the list. On release, when it was not dragged."),
    on(&[FXLIST_NAME], Drag, Keys::ANY, "Moves the fx up or down the chain to the gap it is let go in, marked by a line in the accent, as one undo step; the list stays open. The instrument stays first.")
        .when("Past 4 points from the press"),
    on(&[FXLIST_NAME], Double, Keys::ANY, "Opens that fx's window, as a click does: the first click opened it and closed the list.")
        .when("The second press comes in the frame the first was let go in, as when frames come slowly; otherwise it lands on what was under the list"),
    on(&[FXLIST_NAME], Escape, Keys::ANY, "Closes the list: a drag of the fx that was going on ends and nothing moves."),
    on(&[FXLIST_REMOVE], Click, Keys::ANY, "Removes that fx from the chain, its window and its automation with it, as one undo step. On the press; the list stays open.")
        .when("Drawn while the pointer is on the line"),
    on(&[FXLIST_REPLACE], Click, Keys::ANY, "Turns the line into a field, *Replace EQ with…*, with what it finds under it: effects for an effect, instruments for an instrument, the one in place noted. Typing finds, ↑↓ choose, Enter replaces, Escape puts the line back. The new fx keeps the place and the bypass, and the values and automation a built-in shares with it by name; one undo step. On the press; the list stays open.")
        .when("Drawn in place of the tag while the pointer is on the line"),
    nothing(&[FXLIST_FIELD], Click, Keys::ANY, "the field has the keys while it is open; the press keeps it"),
    on(&[FXLIST_RESULT], Click, Keys::ANY, "Puts that fx in the place of the one whose line is the field, as one undo step; the line comes back with it. On the press; the list stays open."),
    nothing(&[REPLACE_FIELD], Click, Keys::ANY, "the field has the keys while it is open; the press keeps it"),
    on(&[REPLACE_RESULT], Click, Keys::ANY, "Puts that fx in the place of the window's, as one undo step; the window shows the new one and the list goes. On the press."),
    nothing(&[REPLACE_REST], Click, Keys::ANY, "the margins only say; the press stays the list's. A press beside it lets it go and goes on to what it lands on"),
    on(&[FXLIST_DOT, FXLIST_NAME, FXLIST_REMOVE, FXLIST_REPLACE], Right, Keys::ANY, "Opens the menu of that fx, as on a mixer strip: the Fx menu, or the Plug-in menu for a plug-in. The list closes; the track is not selected."),
    on(&[FXLIST_ADD], Click, Keys::ANY, "Asks for an fx in the palette, which is added at the end of the track's chain, and closes the list. On the press.")
        .when("Not on a frozen track, nor on a track inside a frozen folder, whose list says at its top that it is frozen, and with which folder"),
    on(&[FXLIST_CHAIN], Click, Keys::ANY, "Bypasses the track's whole chain, or switches it back on, as one undo step, as the dot beside the header's fx button: each fx keeps its own switch. On the press; the list stays open. On a frozen track, and on a track inside a frozen folder, the press does nothing: its chain plays as rendered audio.")
        .when("At the end of the heading, while the chain has an fx: 'chain on' with a green dot, 'all bypassed' in amber with a ring. The chain's lines are dim while it is bypassed, the track is frozen or it is inside a frozen folder"),
    nothing(&[FXLIST_REST], Click, Keys::ANY, "the headings and the margins only say; the press stays the list's. A press beside the list closes it and goes to what it lands on"),
    // A track's colour picker.
    on(&[COLOURS_SWATCH], Click, Keys::ANY, "Gives the selected tracks that colour, as one undo step, and closes the picker. On the press.")
        .when("The theme's track colours first, then twelve hues in three shades; the one in force is ringed"),
    on(&[COLOURS_AUTOMATIC], Click, Keys::ANY, "Gives the selected tracks back the theme's colour for their place, as one undo step, and closes the picker. On the press."),
    nothing(&[COLOURS_REST], Click, Keys::ANY, "the heading and the margins only say; the press stays the picker's. A press beside it closes it and goes to what it lands on"),
    nothing(&[COLOURS_SWATCH, COLOURS_AUTOMATIC, COLOURS_REST], Right, Keys::ANY, "the right button is not read there; it goes no further"),
    // A conversation open at its pin.
    on(&[CONVERSATION_RESOLVE], Click, Keys::ANY, "Resolve: the conversation is dealt with, it closes and its pin goes; it stays in the list. On a resolved one, Reopen opens it again. On the press."),
    on(&[CONVERSATION_CLOSE], Click, Keys::ANY, "Closes the conversation, as Escape does; what was typed and not sent is kept for it until the project closes. On the press."),
    on(&[CONVERSATION_MESSAGE], Right, Keys::ANY, "Opens the message's menu: Edit message and Delete message on one's own, Delete conversation for whoever started it. Edit message puts its words in the field: Enter keeps the change, which the message then says, and Escape leaves it as it was.")
        .when("A message of somebody else's, in a conversation somebody else started, has no menu"),
    on(&[CONVERSATION_NAME], Click, Keys::ANY, "Puts @ and the name in the field in place of what was typed after the @, as Enter or Tab does with the line chosen; the one named sees the conversation as new. On the press."),
    on(&[CONVERSATION_ASK], Click, Keys::ANY, "Send agrees to the hosted connection for good and asks it; Not now asks nothing; Stop lets go of the answer on its way, and nothing is written. Under a proposal: Audition applies it and plays from the conversation's place, taken back when playback stops (Stop ends it); Apply applies it as one undo step and says who did. On the press."),
    on(&[CONVERSATION_MESSAGES], Wheel, Keys::ANY, "Scrolls the messages back to the older ones a long conversation puts out of sight above, and forward no further than the newest. Sending one goes back to the newest."),
    nothing(&[CONVERSATION_REST], Click, Keys::ANY, "the field has the keys while the conversation is open, Enter sends and Escape closes; a press beside it closes it and goes on to what it lands on"),
    // The Comments window.
    on(&[COMMENTS_FILTER], Click, Keys::ANY, "Shows those conversations in the list: the open ones, the resolved ones or all. The timeline then pins the resolved ones too, pale, unless it is Open. On the press.")
        .cursor("PointingHand"),
    on(&[COMMENTS_ROW], Click, Keys::ANY, "Goes there: the playhead to it, what it is on selected and brought into view, the comments and its lane shown, and the conversation opens at its pin. One on something deleted only opens. On the press.")
        .cursor("PointingHand"),
    on(&[COMMENTS_BUTTON], Click, Keys::ANY, "Add comment opens one on what is selected, as ⌥C does; On the song one on the song; Pins shows or hides every pin and the Comments lane. On the press.")
        .cursor("PointingHand"),
    on(&[COMMENTS_LIST], Wheel, Keys::ANY, "Scrolls the rows, no further than the last."),
    nothing(&[COMMENTS_REST], Click, Keys::ANY, "the hint and the room round the rows take no press; in a window of its own, its title moves it and its cross closes it as any window's do"),
    // The Properties window.
    on(&[PROPS_USED], Click, Keys::ANY, "Selects the items that play the file and puts the playhead on the first. On the press."),
    on(&[PROPS_REVEAL], Click, Keys::ANY, "Shows the file in the Finder (media.reveal). On the press.")
        .when("The file is there")
        .cursor("PointingHand"),
    on(&[PROPS_FIND], Click, Keys::ANY, "Looks for that missing file near the project and opens Media files, where what is found is offered under its line; nothing is relinked. On the press.")
        .when("The file is offline")
        .cursor("PointingHand"),
    nothing(&[PROPS_REST], Click, Keys::ANY, "the lines only say; the press stays the window's, so nothing under it reacts, and its title moves it and its cross closes it as any window's do"),
    // The window.
    on(&[MENU_BAR], Click, Keys::ANY, "Runs the entry's action in the next frame. No key held changes an entry: the keys beside the entries are the keymap's.")
        .when("The system's own menus; no code of the window sees the pointer there"),
    on(&[TITLE_BAR], Drag, Keys::ANY, "Moves the window, as the system's title bar does: taken at the press, the system moves it from there.")
        .when("macOS, outside full screen: the window draws the bar in its own colours, the system's lights over it; so does a window of its own (a panel's, Comments, Properties)"),
    on(&[TITLE_BAR], Double, Keys::ANY, "Zooms the window to fill the screen, or back to its size, as a double click on the system's title bar does."),
    // What holds for all of them.
    on(ACTED, Escape, Keys::ANY, "Takes nothing back, as the press has acted, closed what it was on or does nothing: Escape goes to what is open now, or does what it does with no button down."),
    nothing(LEFT_ONLY, Right, Keys::ANY, "the right button is not read there"),
];
