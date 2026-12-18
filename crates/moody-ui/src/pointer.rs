//! The pointer: read from the window once a frame, here, and handed to one part of the
//! window at a time. No other file asks egui where the pointer is, which button went down,
//! what the wheel did or which files were dropped (a test below holds that), so two parts
//! cannot answer one press:
//!
//! - What lies over the window (the palette, the settings window, a context menu, the
//!   input menu) has the pointer whole while it is open: `App::above`.
//! - A press, a right press and a drop of files are each given out once, to the first part
//!   that asks and has the pointer in its rect: `App::pointer_in`.
//! - The part a press went to holds the pointer until the button is let go: only it sees
//!   the button down and the release, and no other part has the pointer over it meanwhile.
//!
//! What a part then does with its press is said in `gestures`: every gesture a part
//! answers is a line of the table there.

use crate::app::App;
use crate::gestures::{Kind, Place};
use eframe::egui::{self, Modifiers, Pos2, Rect, Vec2};

/// A part of the window that takes the pointer. Those that lie over the window come first,
/// topmost first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Part {
    Palette,
    Settings,
    About,
    Feedback,
    /// What's changed (`updates.rs`), which lies over the window as the About window does.
    News,
    Menu,
    /// The menu of a track's inputs. It is drawn and pressed in the timeline, so it lies
    /// over every part but that.
    InputMenu,
    /// A conversation open at its pin (`comments.rs`): it covers a part of the window.
    Conversation,
    /// The first start's card about updates, or the new version's card (`updates.rs`): each
    /// covers a part of the window over the status line.
    Updates,
    /// The list of comments while it is drawn inside the main window (`commentlist.rs`); in
    /// a window of its own it is that window's.
    Comments,
    /// The list of a track's fx that its header's chip opens: it covers a part of the window.
    FxList,
    /// The list its io button opens (`iolist.rs`), which lies over the window the same way.
    IoList,
    /// A track's colour picker, opened from the inspector's swatch or a header's menu.
    ColourPicker,
    /// The Properties window while it is drawn inside the main one: it covers a part of it.
    Properties,
    /// The field that asks what replaces an fx, hanging from a built-in window's name
    /// (`replacelist.rs`): it lies over the windows.
    ReplaceList,
    /// The built-ins' windows, drawn inside the main one.
    FxWindows,
    /// A task's window (Render, Media files, the Arrangement) drawn inside the main one, by
    /// its slot (`panelwindow.rs`); in a window of its own it is that window's.
    Task(usize),
    Bar,
    /// The title bar the window draws under the system's lights (macOS).
    Title,
    Status,
    /// The left zone, while it is open: the inspector or the track list.
    Left,
    Lower,
    Timeline,
}

/// The pointer as the window gave it this frame, and who has taken what of it.
#[derive(Default)]
pub(crate) struct Hand {
    pos: Option<Pos2>,
    mods: Modifiers,
    /// The keys down when the button went down: what a press's gesture is looked up with.
    at_press: Modifiers,
    now: f64,
    /// Seconds since the pointer last moved, was pressed or turned the wheel.
    still: f64,
    /// The control whose tooltip is up, until the pointer leaves it or drags (`tip_up`).
    tipped: Option<Rect>,
    pressed: bool,
    down: bool,
    released: bool,
    secondary: bool,
    middle: bool,
    delta: Vec2,
    /// The wheel and the pinch, as the window sent them.
    turned: Vec<egui::Event>,
    hovered: Vec<std::path::PathBuf>,
    dropped: Vec<egui::DroppedFileHandle>,
    /// The part the press of this frame went to, the right press, and the files dropped.
    press: Option<Part>,
    right: Option<Part>,
    drop: Option<Part>,
    /// The part over the window that the pointer is over this frame, which has the wheel
    /// whole: what it covers does not scroll under it, light up under it or set the
    /// pointer's shape for it.
    wheel: Option<Part>,
    /// The part the button went down in, until it is let go.
    held: Option<Part>,
    /// The gestures answered (`gestures`): of this press its click, drag and double click,
    /// of this frame the rest.
    claimed: Vec<(Kind, Place)>,
    /// The place the press went down on, as its handler said.
    on: Option<Place>,
    /// What the line last answered says it does, for the tests.
    said: Option<&'static str>,
    /// The press's keys are REAPER's, turned into Moody's this way (`gestures::reaper`),
    /// until the next press.
    turn: Option<crate::gestures::reaper::Turn>,
    /// A press the trackpad's drums took, until its release (`trackpad_busy`).
    swallowing: bool,
    /// A gesture that is not in the table panics: the tests'. The app says it instead.
    pub(crate) strict: bool,
}

/// The pointer as one part of the window has it in a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pointer {
    /// Where it is, in the part or not, unless something lies over the part.
    pub hover: Option<Pos2>,
    /// Where it is, when that is in the part and no other part holds it.
    pub over: Option<Pos2>,
    /// The button went down this frame, here or in another part under what lies over the
    /// window: what a field being typed in ends on. `press` is the press that is the part's.
    pub pressed: bool,
    /// The press of this frame is the part's.
    took: bool,
    /// The button is down since a press that was the part's.
    pub down: bool,
    /// Such a press was let go.
    pub released: bool,
    /// The right button went down in the part.
    pub secondary: bool,
    pub middle: bool,
    pub delta: Vec2,
    pub mods: Modifiers,
    pub now: f64,
    /// Seconds the pointer has rested: since it last moved, was pressed or turned the wheel.
    pub still: f64,
    /// The control whose tooltip is up and that the pointer has not left since: its tip
    /// stays through a press, and says at once what the press made of it.
    pub tipped: Option<Rect>,
    /// The wheel and a pinch are the part's: it is over it, and no part over it took them.
    wheel: bool,
}

impl Pointer {
    /// Where it was pressed this frame, when the press is the part's.
    pub fn press(&self) -> Option<Pos2> {
        self.over.filter(|_| self.took)
    }
}

/// How far from its press the pointer is dragging: a tooltip is no longer held up.
const DRAG_FROM: f32 = 6.0;

fn tip_id() -> egui::Id {
    egui::Id::unique("the control whose tip is up")
}

fn tip_up(ctx: &egui::Context) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Option<Rect>>(tip_id())).flatten()
}

/// The tooltip of the control in `rect` is shown this frame (`kit::tooltip`).
pub(crate) fn set_tip_up(ctx: &egui::Context, rect: Option<Rect>) {
    ctx.data_mut(|d| d.insert_temp(tip_id(), rect));
}

/// Where the button went down this frame in a window of its own, which the main window's
/// pointer does not see.
pub(crate) fn press_in(ui: &egui::Ui) -> Option<Pos2> {
    ui.input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten())
}

impl Hand {
    /// Reads the frame's pointer. A press not yet let go keeps its holder.
    pub(crate) fn read(&mut self, ctx: &egui::Context) {
        let held = self.held.take();
        let (mut claimed, strict, on) = (std::mem::take(&mut self.claimed), self.strict, self.on);
        let (at_press, said, turn, swallowing) = (self.at_press, self.said, self.turn, self.swallowing);
        *self = ctx.input(|i| Hand {
            pos: i.pointer.hover_pos(),
            mods: i.modifiers,
            now: i.time,
            still: i.pointer.time_since_last_movement().min(i.pointer.time_since_last_click()).min(i.time_since_last_scroll())
                as f64,
            pressed: i.pointer.primary_pressed(),
            down: i.pointer.primary_down(),
            released: i.pointer.primary_released(),
            secondary: i.pointer.button_pressed(egui::PointerButton::Secondary),
            middle: i.pointer.middle_down(),
            delta: i.pointer.delta(),
            turned: i
                .events
                .iter()
                .filter(|e| matches!(e, egui::Event::MouseWheel { .. } | egui::Event::Zoom(_)))
                .cloned()
                .collect(),
            hovered: i.raw.hovered_files.iter().filter_map(|h| h.path.clone()).collect(),
            dropped: i.raw.dropped_files.clone(),
            ..Hand::default()
        });
        // Let go last frame, or never seen to be: a press the window lost has no holder.
        self.held = held.filter(|_| self.down || self.released);
        claimed.retain(|(kind, _)| matches!(kind, Kind::Click | Kind::Double | Kind::Drag) && !self.pressed);
        (self.claimed, self.strict) = (claimed, strict);
        self.on = on.filter(|_| !self.pressed);
        self.at_press = if self.pressed { self.mods } else { at_press };
        self.said = said;
        self.turn = turn.filter(|_| !self.pressed);
        self.swallowing = swallowing;
        // A tip that is up stays while the pointer is on its control: a press there neither
        // hides it nor starts its rest again. A drag, the wheel and leaving take it down.
        let dragged = ctx.input(|i| {
            let far = |from: Pos2| i.pointer.hover_pos().is_none_or(|p| p.distance(from) > DRAG_FROM);
            i.pointer.primary_down() && i.pointer.press_origin().is_some_and(far)
        });
        self.tipped = tip_up(ctx).filter(|r| self.pos.is_some_and(|p| r.contains(p)) && !dragged && self.turned.is_empty());
        set_tip_up(ctx, self.tipped);
    }

    /// While the trackpad plays drums (`trackpad/`) a finger is down or just lifted: a
    /// tap's click and a scroll are the drums', not the pointer's. A press it swallowed is
    /// swallowed to its release. A mouse's still go through when no finger is on it.
    pub(crate) fn trackpad_busy(&mut self, busy: bool) {
        if busy && self.pressed && self.held.is_none() {
            self.swallowing = true;
        }
        if self.swallowing {
            let released = self.released;
            (self.pressed, self.down, self.released, self.secondary) = (false, false, false, false);
            self.swallowing = !released;
        }
        if busy {
            self.secondary = false;
            self.turned.clear();
        }
    }

    /// The keys down now, as Moody's.
    pub(crate) fn mods(&self) -> Modifiers {
        self.turned_keys(self.mods)
    }

    fn turned_keys(&self, mods: Modifiers) -> Modifiers {
        self.turn.map_or(mods, |turn| crate::gestures::reaper::to_moody(turn, mods))
    }

    /// From now until the next press, the keys are REAPER's, turned into Moody's.
    pub(crate) fn turn_keys(&mut self, turn: crate::gestures::reaper::Turn) {
        self.turn = Some(turn);
    }

    /// The button went down this frame, wherever in this window.
    pub(crate) fn went_down(&self) -> bool {
        self.pressed
    }

    /// The button went down in another window of the app: what ends on a press elsewhere
    /// ends here too, and no part of this window takes it.
    pub(crate) fn pressed_elsewhere(&mut self) {
        (self.pressed, self.pos) = (true, None);
    }

    pub(crate) fn mods_at_press(&self) -> Modifiers {
        self.turned_keys(self.at_press)
    }

    pub(crate) fn said(&self) -> Option<&'static str> {
        self.said
    }

    pub(crate) fn say(&mut self, does: &'static str) {
        self.said = Some(does);
    }

    pub(crate) fn claimed(&self) -> &[(Kind, Place)] {
        &self.claimed
    }

    /// The press is the system's now (the window is being moved), which keeps the button's
    /// release: no part holds the pointer, so the next press is not lost to this one.
    pub(crate) fn hand_over(&mut self) {
        self.held = None;
    }

    /// A part holds the pointer: the button is down since a press that was its.
    pub(crate) fn holding(&self) -> bool {
        self.down && self.held.is_some()
    }

    /// The part that took this frame's press, when no place was named for it.
    pub(crate) fn unplaced(&self) -> Option<Part> {
        self.press.filter(|_| self.on.is_none())
    }

    pub(crate) fn on(&self) -> Option<Place> {
        self.on
    }

    pub(crate) fn set_on(&mut self, place: Place) {
        self.on = Some(place);
    }

    pub(crate) fn claim(&mut self, kind: Kind, place: Place) {
        if !self.claimed.contains(&(kind, place)) {
            self.claimed.push((kind, place));
        }
    }

    /// The button was let go this frame, whichever part held it or none: for what ends
    /// with any release.
    pub(crate) fn let_go(&self) -> bool {
        self.released
    }

    /// The files held over the window.
    pub(crate) fn files_over(&self) -> &[std::path::PathBuf] {
        &self.hovered
    }
}

impl App {
    /// The part that lies over `part` and has the pointer in its stead.
    pub(crate) fn above(&self, part: Part) -> Option<Part> {
        let open = [
            (Part::Palette, self.palette.is_some()),
            (Part::Settings, self.settings_window.is_some()),
            (Part::About, self.about.is_some()),
            (Part::Feedback, self.feedback.is_some()),
            (Part::News, self.update_news_open()),
            (Part::Menu, self.context.is_some()),
            (Part::InputMenu, self.input_menu.is_some() && part != Part::Timeline),
        ];
        open.into_iter().find(|(over, open)| *open && *over < part).map(|(over, _)| over)
    }

    /// The pointer as `part`, drawn in `rect`, has it this frame. A press in `rect` that no
    /// part took before is `part`'s from here on.
    pub(crate) fn pointer_in(&mut self, part: Part, rect: Rect) -> Pointer {
        let free = self.above(part).is_none();
        let hand = &mut self.hand;
        // Under a part that lies over it (the fx list, a built-in's window, a conversation)
        // a part has no pointer, so its shape and its lit buttons are not the one on top's.
        let covered = hand.wheel.is_some_and(|w| w < part) && hand.held != Some(part);
        let hover = hand.pos.filter(|_| free && !covered);
        let over = hover.filter(|p| rect.contains(*p) && hand.held.is_none_or(|held| held == part));
        let took = hand.pressed && over.is_some() && hand.press.is_none();
        if took {
            hand.press = Some(part);
            hand.held = Some(part);
        }
        let secondary = hand.secondary && over.is_some() && hand.right.is_none();
        if secondary {
            hand.right = Some(part);
        }
        let mine = hand.held == Some(part);
        let wheel = over.is_some() && hand.wheel.is_none_or(|w| w == part);
        // A part lying over others (asked for first) keeps the wheel from what it covers.
        if wheel && part < Part::Bar {
            hand.wheel = Some(part);
        }
        Pointer {
            hover,
            over,
            pressed: hand.pressed && free && hand.press.is_none_or(|p| p >= Part::Bar),
            took,
            down: hand.down && mine,
            released: hand.released && mine,
            secondary,
            middle: hand.middle,
            delta: hand.delta,
            mods: hand.mods(),
            now: hand.now,
            still: hand.still,
            tipped: hand.tipped,
            wheel,
        }
    }

    /// What the wheel and a pinch did this frame, for the part the pointer is over.
    pub(crate) fn turned(&self, pointer: &Pointer) -> Vec<egui::Event> {
        if pointer.wheel { self.hand.turned.clone() } else { Vec::new() }
    }

    /// The files dropped on the window this frame, for the first part that takes them.
    pub(crate) fn take_dropped(&mut self, part: Part) -> Vec<egui::DroppedFileHandle> {
        if self.hand.drop.is_some() || self.hand.dropped.is_empty() {
            return Vec::new();
        }
        self.hand.drop = Some(part);
        self.hand.dropped.clone()
    }

    /// Whether files were dropped that no part has taken yet.
    pub(crate) fn files_dropped(&self) -> bool {
        self.hand.drop.is_none() && !self.hand.dropped.is_empty()
    }
}

#[cfg(test)]
mod tests {
    /// What only this file may write: each is a way to ask the window about the pointer.
    const ASKS: [&str; 10] = [
        "i.pointer",
        ".pointer.",
        "i.events.clone()",
        "dropped_files",
        "hovered_files",
        ".clicked()",
        ".dragged()",
        ".secondary_clicked()",
        "interact(",
        "on_hover_",
    ];

    fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn no_other_file_asks_the_window_for_the_pointer() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&src, &mut files);
        let mut found = Vec::new();
        for file in files.iter().filter(|f| !f.ends_with("pointer.rs")) {
            let text = std::fs::read_to_string(file).unwrap();
            for (n, line) in text.lines().enumerate() {
                let code = line.split("//").next().unwrap_or_default();
                if ASKS.iter().any(|ask| code.contains(ask)) && !code.contains("pointer: allowed") {
                    found.push(format!("{}:{}: {}", file.strip_prefix(&src).unwrap().display(), n + 1, line.trim()));
                }
            }
        }
        assert!(found.is_empty(), "the pointer is read outside pointer.rs:\n{}", found.join("\n"));
    }
}
