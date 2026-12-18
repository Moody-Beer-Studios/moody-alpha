//! Every gesture the window answers, in one table: a line per place, gesture and keys,
//! saying what it does. The table is what the code goes by, not a list beside it:
//!
//! - A handler that is about to answer a gesture says so first (`App::did`): the place it
//!   is on and the kind of gesture. The line for the keys down is looked up here, and a gesture with no line, or with one that says nothing happens there, is
//!   refused in the tests (`Hand::strict`, which the rig sets) and said in the status line
//!   of the app. So a new meaning cannot be given to a gesture without a line for it.
//! - No two lines may answer the same place, gesture and keys: the test below
//!   fails, and names both, before the code that would run them is written.
//! - One press is one gesture of a kind: a second place that claims the click, the drag or
//!   the double click of the press another place has claimed is refused as well.
//!
//! - Every press that a part of the window takes lands on a place of the table, be it one
//!   where nothing happens (`App::press_is_placed`).
//!
//! The keys of a press are those down when the button went down: a click, a double click
//! and a drag are looked up with them, whatever is pressed or let go afterwards. A handler
//! that reads a key later (`⌘` against snapping in every frame of a drag, `⌥` at the release
//! of a click) names it (`App::does_live`), and that key counts as it is when said.
//!
//! What it does not hold: what a line says it does is written by hand.
//!
//! Which part of the window a press goes to at all is `pointer.rs`. The lines are in a file
//! per zone; `docs/design/pointer-gestures.html` is written from them (`tools/gestures.sh`).

use crate::app::App;
use eframe::egui::Modifiers;

pub(crate) mod automation;
pub(crate) mod editor;
pub(crate) mod headers;
pub(crate) mod inspector;
pub(crate) mod iolist;
pub(crate) mod lanes;
pub(crate) mod mixer;
pub(crate) mod navigation;
pub(crate) mod overlays;
pub(crate) mod panels;
pub(crate) mod reaper;
pub(crate) mod ruler;
pub(crate) mod takes;
pub(crate) mod tracklist;

/// The zones of the window, as the list of gestures orders them.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Zone {
    Lanes,
    TakeLanes,
    Automation,
    Headers,
    Ruler,
    Overview,
    Navigation,
    TopBar,
    Inspector,
    TrackList,
    StatusLine,
    ValueFields,
    Mixer,
    MixerDetail,
    PluginPanels,
    PluginPicker,
    Editor,
    LowerFrame,
    ArrangementPanel,
    MediaPanel,
    ClickBars,
    RenderPanel,
    HistoryWindow,
    Palette,
    ContextMenus,
    Settings,
    About,
    Feedback,
    /// New versions of Moody: the cards over the status line and What's changed.
    Updates,
    Properties,
    FxList,
    IoList,
    ReplaceList,
    ColourPicker,
    Conversation,
    CommentsWindow,
    Projects,
    Window,
}

impl Zone {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Zone::Lanes => "Lanes",
            Zone::TakeLanes => "Take lanes",
            Zone::Automation => "Automation",
            Zone::Headers => "Track headers",
            Zone::Ruler => "Ruler",
            Zone::Overview => "Overview",
            Zone::Navigation => "Navigation",
            Zone::TopBar => "Top bar",
            Zone::Inspector => "Inspector",
            Zone::TrackList => "Track list",
            Zone::StatusLine => "Status line",
            Zone::ValueFields => "Value fields",
            Zone::Mixer => "Mixer",
            Zone::MixerDetail => "Mixer detail",
            Zone::PluginPanels => "Plug-in panels",
            Zone::PluginPicker => "Plug-in picker",
            Zone::Editor => "Editor",
            Zone::LowerFrame => "Lower zone frame",
            Zone::ArrangementPanel => "Arrangement panel",
            Zone::MediaPanel => "Media panel",
            Zone::ClickBars => "The click's bars, in the Editor",
            Zone::RenderPanel => "Render panel",
            Zone::HistoryWindow => "Undo history",
            Zone::Palette => "Palette",
            Zone::ContextMenus => "Context menus",
            Zone::Settings => "Settings",
            Zone::About => "About window",
            Zone::Feedback => "Feedback window",
            Zone::Updates => "New versions and What's changed",
            Zone::Properties => "Properties window",
            Zone::FxList => "Header's fx list",
            Zone::IoList => "Header's io list",
            Zone::ReplaceList => "Replace list, under a window's name",
            Zone::ColourPicker => "Track colour picker",
            Zone::Conversation => "Conversation",
            Zone::CommentsWindow => "Comments window",
            Zone::Projects => "Projects",
            Zone::Window => "Window",
        }
    }
}

/// A thing that can be pointed at: its zone and its name in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place(pub Zone, pub &'static str);

/// What the hand does there.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Kind {
    /// A press let go where it was; for a press that acts at once, the press itself.
    Click,
    /// The second click of two.
    Double,
    Drag,
    /// A right click, and a `⌃`-click let go where it was.
    Right,
    Wheel,
    Pinch,
    /// Files let go over the window.
    Drop,
    /// Escape while the button is down.
    Escape,
    /// Resting there: what lights up, and the pointer's shape. Nothing claims it.
    Hover,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::Click => "click",
            Kind::Double => "double click",
            Kind::Drag => "drag",
            Kind::Right => "right click",
            Kind::Wheel => "wheel",
            Kind::Pinch => "pinch",
            Kind::Drop => "drop",
            Kind::Escape => "Escape during a drag",
            Kind::Hover => "hover",
        }
    }

    /// Whether a press has one of it at most: the others come once a frame.
    fn of_a_press(self) -> bool {
        matches!(self, Kind::Click | Kind::Double | Kind::Drag)
    }
}

/// The keys a line holds for: those that must be down, and those that make no difference.
/// Any other key down and the line does not hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Keys {
    held: u8,
    free: u8,
}

pub(crate) const CMD: u8 = 1;
pub(crate) const SHIFT: u8 = 2;
pub(crate) const ALT: u8 = 4;
pub(crate) const CTRL: u8 = 8;

impl Keys {
    /// No key down.
    pub(crate) const PLAIN: Keys = Keys { held: 0, free: 0 };
    /// Whatever is down: the keys are not read.
    pub(crate) const ANY: Keys = Keys { held: 0, free: 15 };

    /// These keys down and no other.
    pub(crate) const fn held(keys: u8) -> Keys {
        Keys { held: keys, free: 0 }
    }

    /// And these make no difference.
    pub(crate) const fn free(self, keys: u8) -> Keys {
        Keys { held: self.held & !keys, free: self.free | keys }
    }

    fn holds(self, down: u8) -> bool {
        down & !self.free == self.held
    }

    /// How many keys it says something of: of two lines that hold, the one that says more wins.
    fn says(self) -> u32 {
        4 - self.free.count_ones()
    }

    pub(crate) fn name(self) -> String {
        let key = |bits: u8| {
            [(CTRL, '⌃'), (ALT, '⌥'), (SHIFT, '⇧'), (CMD, '⌘')].iter().filter(|(b, _)| bits & b != 0).map(|(_, c)| *c).collect()
        };
        let held: String = key(self.held);
        match (self.held, self.free) {
            (0, 0) => "plain".into(),
            (0, 15) => "any keys".into(),
            (0, free) => format!("plain (or {})", key(free)),
            (_, 0) => held,
            (_, free) => format!("{held} (or with {})", key(free)),
        }
    }
}

/// The keys down, as the lines count them: `⌃` is the control key alone, as the window
/// reads it, since with `⌘` it is not a right click.
pub(crate) fn keys_down(mods: Modifiers) -> u8 {
    let ctrl = mods.ctrl && !mods.mac_cmd;
    let cmd = mods.mac_cmd || (mods.command && !mods.ctrl);
    (if cmd { CMD } else { 0 })
        | (if mods.shift { SHIFT } else { 0 })
        | (if mods.alt { ALT } else { 0 })
        | (if ctrl { CTRL } else { 0 })
}

/// A line of the table.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gesture {
    pub on: &'static [Place],
    pub kind: Kind,
    pub keys: Keys,
    /// What it does. Empty: it was looked at and does nothing, so it is free.
    pub does: &'static str,
    /// When it holds, where that is not said by the place.
    pub when: &'static str,
    /// The pointer's shape there.
    pub cursor: &'static str,
}

impl Gesture {
    pub(crate) const fn when(self, when: &'static str) -> Gesture {
        Gesture { when, ..self }
    }

    pub(crate) const fn cursor(self, cursor: &'static str) -> Gesture {
        Gesture { cursor, ..self }
    }

    pub(crate) fn free(&self) -> bool {
        self.does.is_empty()
    }
}

/// A line: `kind` on any of `on` with `keys` does `does`.
pub(crate) const fn on(on: &'static [Place], kind: Kind, keys: Keys, does: &'static str) -> Gesture {
    Gesture { on, kind, keys, does, when: "", cursor: "" }
}

/// A line for a gesture that was looked at and does nothing: `why` it is free.
pub(crate) const fn nothing(places: &'static [Place], kind: Kind, keys: Keys, why: &'static str) -> Gesture {
    Gesture { on: places, kind, keys, does: "", when: why, cursor: "" }
}

/// A line of the table as the list of gestures shows it: a place of it each.
pub struct Listed {
    /// Its number in the table, which `MOODY_GESTURES_SEEN` writes when a test runs it.
    pub line: usize,
    pub zone: &'static str,
    pub on: &'static str,
    pub gesture: &'static str,
    pub keys: String,
    /// Empty when the gesture is free there; `when` then says why.
    pub does: &'static str,
    pub when: &'static str,
    pub cursor: &'static str,
}

/// The whole table, for the page that lists it.
pub fn listed() -> Vec<Listed> {
    let line = |(n, g): (usize, &'static Gesture)| {
        g.on.iter().map(move |place| Listed {
            line: n,
            zone: place.0.name(),
            on: place.1,
            gesture: g.kind.name(),
            keys: g.keys.name(),
            does: g.does,
            when: g.when,
            cursor: g.cursor,
        })
    };
    all().enumerate().flat_map(line).collect()
}

/// The tables of all zones.
pub(crate) fn all() -> impl Iterator<Item = &'static Gesture> {
    let zones = [
        lanes::LINES,
        takes::LINES,
        automation::LINES,
        headers::LINES,
        ruler::LINES,
        navigation::LINES,
        mixer::LINES,
        editor::LINES,
        panels::LINES,
        inspector::LINES,
        tracklist::LINES,
        overlays::LINES,
        iolist::LINES,
    ];
    zones.into_iter().flatten()
}

/// The lines for `kind` on `place` with the keys `down`: of those that hold, the
/// ones that say most of the keys. More than one is two meanings for one gesture.
pub(crate) fn lines_for(place: Place, kind: Kind, down: u8) -> Vec<&'static Gesture> {
    let hold: Vec<_> = all().filter(|g| g.kind == kind && g.keys.holds(down) && g.on.contains(&place)).collect();
    let most = hold.iter().map(|g| g.keys.says()).max().unwrap_or(0);
    hold.into_iter().filter(|g| g.keys.says() == most).collect()
}

/// Notes that the tests ran the line for this gesture: with `MOODY_GESTURES_SEEN` set to a
/// file, the number of each line run is written there once, which is how the list knows
/// which of its lines a test holds.
fn seen(place: Place, kind: Kind, down: u8) {
    static SEEN: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());
    let Some(path) = std::env::var_os("MOODY_GESTURES_SEEN") else { return };
    let Some(line) = lines_for(place, kind, down).first().copied() else { return };
    let Some(n) = all().position(|g| std::ptr::eq(g, line)) else { return };
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.contains(&n) {
        seen.push(n);
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{n}");
        }
    }
}

/// Why a claim of a gesture is refused.
fn refusal(place: Place, kind: Kind, down: u8, claimed: &[(Kind, Place)]) -> Option<String> {
    let said = || format!("{} / {} / {} / {}", place.0.name(), place.1, kind.name(), Keys::held(down).name());
    match lines_for(place, kind, down).as_slice() {
        [] => return Some(format!("a gesture with no line in the table (crates/moody-ui/src/gestures): {}", said())),
        [line] if line.free() => {
            return Some(format!("the table says nothing happens there ({}), and something did: {}", line.when, said()));
        }
        [_] => {}
        more => return Some(format!("{} lines of the table answer one gesture: {}", more.len(), said())),
    }
    let other = claimed.iter().find(|(k, p)| *k == kind && *p != place)?;
    Some(format!("two places answered one {}: {} and {}", kind.name(), other.1.1, place.1))
}

impl App {
    /// A press went down on `place`: the handler that takes it says so. What the press
    /// then turns out to be is said with `does`.
    pub(crate) fn press_on(&mut self, place: Place) {
        if let Some(other) = self.hand.on().filter(|other| *other != place) {
            self.refuse(format!("two places took one press: {} and {}", other.1, place.1));
        }
        self.hand.set_on(place);
        // From here on the press has Moody's keys, whoever's were pressed.
        if self.settings.text("modifiers") == "reaper"
            && let Some(turn) = reaper::turn(place)
        {
            self.hand.turn_keys(turn);
        }
    }

    /// As `press_on`, keeping the keys as pressed whatever modifier set is chosen: for a
    /// gesture that is Moody's own on a place where REAPER's keys are otherwise turned
    /// (`⌘⌥`, the stretch, on an item).
    pub(crate) fn press_on_as_pressed(&mut self, place: Place) {
        if let Some(other) = self.hand.on().filter(|other| *other != place) {
            self.refuse(format!("two places took one press: {} and {}", other.1, place.1));
        }
        self.hand.set_on(place);
    }

    /// The press is answered as a click, a double click or a drag of the place it went down
    /// on, with the keys down at the press. Each frame of a drag may say
    /// it again.
    pub(crate) fn does(&mut self, kind: Kind) {
        self.does_live(kind, 0);
    }

    /// As `does`, by a handler that reads `live` of the keys as they are now, not as they
    /// were at the press: those may be pressed and let go while the gesture goes on.
    pub(crate) fn does_live(&mut self, kind: Kind, live: u8) {
        // Escape with a button down that no part's press is behind: nothing to say.
        let Some(place) = self.hand.on() else { return };
        self.claim(place, kind, live);
    }

    /// The handler that is about to answer `kind` on `place` says so: for what is not of a
    /// press (a right click, the wheel, a drop), and for a press that acts at once.
    pub(crate) fn did(&mut self, place: Place, kind: Kind) {
        self.claim(place, kind, 0);
    }

    fn claim(&mut self, place: Place, kind: Kind, live: u8) {
        // A place already named keeps its keys as it took them (`press_on_as_pressed`).
        if kind.of_a_press() && self.hand.on() != Some(place) {
            self.press_on(place);
        }
        // What is not of a press has no keys but those down now.
        let live = if kind.of_a_press() || kind == Kind::Escape { live } else { 15 };
        let down = keys_down(self.hand.mods_at_press()) & !live | keys_down(self.hand.mods()) & live;
        match refusal(place, kind, down, self.hand.claimed()) {
            Some(why) => self.refuse(why),
            None => {
                self.hand.say(lines_for(place, kind, down)[0].does);
                if self.hand.strict {
                    seen(place, kind, down);
                }
            }
        }
        self.hand.claim(kind, place);
    }

    /// What the line of the gesture last answered says it does: for the tests.
    pub fn gesture_said(&self) -> Option<&'static str> {
        self.hand.said()
    }

    /// At the end of a frame: a press that a part of the window took has landed on a place
    /// of the table, be it one where nothing happens.
    pub(crate) fn press_is_placed(&mut self) {
        if let Some(part) = self.hand.unplaced() {
            self.refuse(format!("a press in {part:?} that no place of the table took (press_on)"));
        }
    }

    fn refuse(&mut self, why: String) {
        if self.hand.strict {
            panic!("{why}");
        }
        self.message = why;
    }

    /// Gestures that are not in the table fail from here on: the tests'.
    pub fn strict_gestures(&mut self) {
        self.hand.strict = true;
        self.out.strict();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_two_lines_answer_the_same_gesture() {
        let lines: Vec<_> = all().collect();
        let mut places: Vec<Place> = lines.iter().flat_map(|g| g.on.iter().copied()).collect();
        places.sort_by_key(|p| (p.0, p.1));
        places.dedup();
        let kinds =
            [Kind::Click, Kind::Double, Kind::Drag, Kind::Right, Kind::Wheel, Kind::Pinch, Kind::Drop, Kind::Escape, Kind::Hover];
        let mut twice = Vec::new();
        for place in places {
            for kind in kinds {
                for down in 0..16 {
                    let found = lines_for(place, kind, down);
                    if found.len() > 1 {
                        let does: Vec<_> = found.iter().map(|g| if g.free() { g.when } else { g.does }).collect();
                        twice.push(format!(
                            "{} / {} / {} / {}:\n    {}",
                            place.0.name(),
                            place.1,
                            kind.name(),
                            Keys::held(down).name(),
                            does.join("\n    ")
                        ));
                    }
                }
            }
        }
        assert!(twice.is_empty(), "{} gestures have two meanings:\n{}", twice.len(), twice.join("\n"));
    }

    #[test]
    fn every_line_says_where_and_with_what() {
        for line in all() {
            assert!(!line.on.is_empty(), "{line:?}");
            assert!(!line.does.is_empty() || !line.when.is_empty(), "a free gesture says why: {line:?}");
            assert_eq!(line.keys.held & line.keys.free, 0, "{line:?}");
        }
    }

    #[test]
    fn of_two_lines_that_hold_the_one_that_says_more_of_the_keys_wins() {
        assert!(Keys::PLAIN.holds(0) && !Keys::PLAIN.holds(CMD));
        assert!(Keys::ANY.holds(CMD | ALT));
        let cmd = Keys::held(CMD).free(SHIFT);
        assert!(cmd.holds(CMD) && cmd.holds(CMD | SHIFT) && !cmd.holds(CMD | ALT) && !cmd.holds(SHIFT));
        assert!(Keys::held(CMD).says() > cmd.says() && cmd.says() > Keys::ANY.says());
        assert_eq!(cmd.name(), "⌘ (or with ⇧)");
    }
}
