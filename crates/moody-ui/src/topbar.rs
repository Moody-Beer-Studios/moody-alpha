//! The top bar (the design page's `top`): the left zone's two buttons at the left, the transport in the centre, snap and the palette at the right. It is laid out by
//! hand, so the rig can press each part through `App::layout().bar`. The centre is the
//! window's centre and is never clipped; as the window narrows the rest gives way, in the
//! design's order (`GaveWay`).

use crate::app::App;
use crate::context::Target;
use crate::field::{TextField, Typed};
use crate::gestures::Kind;
use crate::gestures::overlays as places;
use crate::kit::button::ICON_BUTTON;
use crate::kit::{self, Icon, Look, State};
use crate::pointer::Part;
use eframe::egui::{self, Align2, Color32, FontId, Rect, pos2, vec2};
use serde_json::{Value, json};

/// The bar's height, and the least size of the window, at which the centre still fits whole.
pub(crate) const HEIGHT: f32 = 46.0;
pub(crate) const LEAST_WINDOW: [f32; 2] = [960.0, 600.0];
pub(crate) const PRE_ROLL: &str = "transport.toggle_pre_roll";

const PAD: f32 = 10.0;
/// Between the buttons of a group, and between groups until they close up.
const GAP: f32 = 2.0;
const GROUP_GAP: f32 = 12.0;
const CLOSED_GAP: f32 = 4.0;
/// The position never changes width: bar 9999 and a time past an hour fit either way round.
const POSITION_W: f32 = 250.0;
const FIELD_H: f32 = 36.0;
use kit::value::{LABEL_FONT as LABEL, VALUE_FONT as VALUE};
const BIG: f32 = 18.0;
const SMALL: f32 = 11.0;
const CHIP_FONT: f32 = 10.5;
const SNAP_FONT: f32 = 11.0;
/// The bars the pre-roll goes back to when it had none to go back to: the setting's default.
const PRE_ROLL_BARS: f64 = 2.0;

/// What has given way to keep the centre whole, each step on top of those before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum GaveWay {
    #[default]
    Nothing,
    /// The gaps between the groups close.
    Gaps,
    /// Snap keeps its icon and loses the grid's text.
    SnapGrid,
    /// The arrangement's chip says only which entry plays, or nothing but its icon.
    ArrangementName,
    /// The palette's and the comments' buttons go; ⌘K and the list's Pins stay.
    Palette,
}

const GIVE_WAY: [GaveWay; 5] = [GaveWay::Nothing, GaveWay::Gaps, GaveWay::SnapGrid, GaveWay::ArrangementName, GaveWay::Palette];

/// How wide the bar's texts are drawn: the layout has no fonts to ask.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Widths {
    pub tempo: f32,
    pub signature: f32,
    pub snap: f32,
    /// The arrangement's chip's text in full and short (0: its icon alone), when one is chosen.
    pub arrangement: Option<(f32, f32)>,
}

/// Where the parts of the top bar are.
#[derive(Clone, Debug, PartialEq)]
pub struct BarLayout {
    pub rect: Rect,
    pub inspector: Rect,
    pub track_list: Rect,
    pub previous: Rect,
    pub next: Rect,
    pub stop: Rect,
    pub play: Rect,
    pub record: Rect,
    pub looping: Rect,
    pub pre_roll: Rect,
    /// The position, and its two halves: the bar and the time.
    pub position: Rect,
    pub bars: Rect,
    pub time: Rect,
    pub tempo: Rect,
    pub signature: Rect,
    pub click: Rect,
    pub arrangement: Option<Rect>,
    pub snap: Rect,
    /// Show or hide comments: lit while they are shown.
    pub comments: Option<Rect>,
    pub palette: Option<Rect>,
    /// The centre: from the first transport button to the end of the arrangement's chip.
    pub centre: Rect,
    pub gave_way: GaveWay,
}

impl Default for BarLayout {
    fn default() -> Self {
        let none = Rect::NOTHING;
        BarLayout {
            rect: none,
            inspector: none,
            track_list: none,
            previous: none,
            next: none,
            stop: none,
            play: none,
            record: none,
            looping: none,
            pre_roll: none,
            position: none,
            bars: none,
            time: none,
            tempo: none,
            signature: none,
            click: none,
            arrangement: None,
            snap: none,
            comments: None,
            palette: None,
            centre: none,
            gave_way: GaveWay::Nothing,
        }
    }
}

/// The bar laid out in `rect`: the first step of `GIVE_WAY` at which the left and right
/// parts keep clear of the centre, or the last.
pub(crate) fn layout(rect: Rect, w: &Widths) -> BarLayout {
    let mut last = BarLayout::default();
    for gave in GIVE_WAY {
        let (layout, fits) = layout_with(rect, w, gave);
        if fits {
            return layout;
        }
        last = layout;
    }
    last
}

/// The width of a button with an icon and `text` wide.
fn with_text(text: f32) -> f32 {
    kit::button::icon_label_width(text)
}

fn layout_with(rect: Rect, w: &Widths, gave: GaveWay) -> (BarLayout, bool) {
    let gap = if gave >= GaveWay::Gaps { CLOSED_GAP } else { GROUP_GAP };
    let cy = rect.center().y;
    let button = |x: f32| Rect::from_min_size(pos2(x, cy - ICON_BUTTON * 0.5), vec2(ICON_BUTTON, ICON_BUTTON));
    let wide = |x: f32, w: f32, h: f32| Rect::from_min_size(pos2(x, cy - h * 0.5), vec2(w, h));
    let mut l = BarLayout { rect, gave_way: gave, ..Default::default() };
    // The left: the left zone's two buttons.
    let x = rect.left() + PAD;
    l.inspector = button(x);
    l.track_list = button(x + ICON_BUTTON + GAP);
    let left_end = l.track_list.right() + gap;
    // The centre: the transport, loop and pre-roll, the position, tempo and signature, the
    // click, and the arrangement's chip when one is chosen.
    let transport = 5.0 * ICON_BUTTON + 4.0 * GAP;
    let toggles = 2.0 * ICON_BUTTON + GAP;
    let fields = w.tempo + GAP + w.signature;
    let chip = w.arrangement.map(|(full, short)| with_text(if gave >= GaveWay::ArrangementName { short } else { full }));
    let parts = [Some(transport), Some(toggles), Some(POSITION_W), Some(fields), Some(ICON_BUTTON), chip];
    let parts: Vec<f32> = parts.into_iter().flatten().collect();
    let centre_w = parts.iter().sum::<f32>() + gap * (parts.len() - 1) as f32;
    let mut x = (rect.center().x - centre_w * 0.5).round();
    l.centre = wide(x, centre_w, FIELD_H);
    for (n, at) in [&mut l.previous, &mut l.next, &mut l.stop, &mut l.play, &mut l.record].into_iter().enumerate() {
        *at = button(x + n as f32 * (ICON_BUTTON + GAP));
    }
    x += transport + gap;
    (l.looping, l.pre_roll) = (button(x), button(x + ICON_BUTTON + GAP));
    x += toggles + gap;
    l.position = wide(x, POSITION_W, FIELD_H);
    (l.bars, l.time) = (l.position, l.position);
    l.bars.max.x = l.position.center().x;
    l.time.min.x = l.position.center().x;
    x += POSITION_W + gap;
    l.tempo = wide(x, w.tempo, FIELD_H);
    l.signature = wide(x + w.tempo + GAP, w.signature, FIELD_H);
    x += fields + gap;
    l.click = button(x);
    x += ICON_BUTTON + gap;
    l.arrangement = chip.map(|chip| wide(x, chip, ICON_BUTTON));
    // The right, from the edge in: the palette, the comments' switch, then snap.
    let mut x = rect.right() - PAD;
    if gave < GaveWay::Palette {
        l.palette = Some(button(x - ICON_BUTTON));
        l.comments = Some(button(x - 2.0 * ICON_BUTTON - GAP));
        x -= 2.0 * ICON_BUTTON + GAP + gap;
    }
    let snap = with_text(if gave >= GaveWay::SnapGrid { 0.0 } else { w.snap });
    l.snap = wide(x - snap, snap, ICON_BUTTON);
    let fits = left_end + gap <= l.centre.left() && l.snap.left() - gap >= l.centre.right();
    (l, fits)
}

/// The position typed in place of the bar or the time.
pub(crate) struct PositionEdit {
    pub bars: bool,
    pub text: TextField,
}

/// The bar's own state.
#[derive(Default)]
pub(crate) struct TopBar {
    /// Where it was laid out last frame.
    pub layout: BarLayout,
    /// The time is in front of the bar: large, on the left.
    pub time_first: bool,
    pub edit: Option<PositionEdit>,
    /// The signature typed in place, from the playhead's bar on.
    pub signature: Option<TextField>,
    /// When the signature was last pressed, to tell a double click.
    signature_last: Option<f64>,
    /// The last press on the position: whether on its left half, and when, to tell a double click.
    last: Option<(bool, f64)>,
    /// The bars of pre-roll that the pre-roll button set to 0, to go back to.
    pre_roll: Option<f64>,
}

/// A position as the bar shows it: bar, beat and tick (960 a beat), each in its places,
/// and the time, to 9:59:59.999. Every part keeps its places, so the dots never move.
pub(crate) fn position_texts(tempo: &moody_model::TempoMap, t: f64) -> (String, String) {
    let (bar, within) = tempo.bar_at(tempo.beat_at(t));
    let signature = tempo.signature_at_bar(bar);
    let beats = within * signature.beat_unit as f64 / 4.0 + 1e-9;
    let tick = (beats.fract() * 960.0) as u64;
    let bars = format!("{:>4}. {}. {:03}", bar + 1, beats as u64 + 1, tick);
    let t = t.max(0.0);
    let (h, m, s) = ((t / 3600.0) as u64, (t / 60.0) as u64 % 60, t % 60.0);
    let time = if h > 0 { format!("{h}:{m:02}:{s:06.3}") } else { format!("{m}:{s:06.3}") };
    (bars, format!("{time:>11}"))
}

/// A typed position in seconds: bars as "19", "19 2" or "19.2.480" (bar, beat, tick), a time
/// as "34.5", "0:34" or "1:02:34.016". None when it is neither.
pub(crate) fn parse_position(tempo: &moody_model::TempoMap, text: &str, bars: bool) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if bars {
        let n: Vec<f64> = text
            .split(|c: char| c.is_whitespace() || c == '.' || c == ':')
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().ok())
            .collect::<Option<_>>()?;
        let (bar, beat, tick) = (n[0], n.get(1).copied().unwrap_or(1.0), n.get(2).copied().unwrap_or(0.0));
        if n.len() > 3 || bar < 1.0 || bar.fract() != 0.0 || beat < 1.0 || tick < 0.0 {
            return None;
        }
        let bar = (bar - 1.0).min(1e6) as u32;
        let unit = 4.0 / tempo.signature_at_bar(bar).beat_unit as f64;
        return Some(tempo.secs_at(tempo.beat_of_bar(bar) + ((beat - 1.0) + tick / 960.0) * unit));
    }
    let parts: Vec<f64> = text.split(':').map(|s| s.trim().parse().ok()).collect::<Option<_>>()?;
    if parts.len() > 3 || parts.iter().any(|p| *p < 0.0 || !p.is_finite()) {
        return None;
    }
    Some(parts.iter().fold(0.0, |secs, part| secs * 60.0 + part))
}

impl App {
    /// The click is on: the click track is there and not muted.
    fn click_on(&self) -> bool {
        let project = self.session.project();
        project.tracks_flat().into_iter().any(|(track, _)| track.is_click() && !track.props.mute)
    }

    /// The pre-roll button: 0 bars, or back to what it had.
    pub(crate) fn toggle_pre_roll(&mut self) {
        let bars = self.settings.num("pre_roll_bars");
        let to = if bars > 0.0 { 0.0 } else { self.top.pre_roll.unwrap_or(PRE_ROLL_BARS) };
        self.change_setting("pre_roll_bars", &json!(to));
        if self.settings.num("pre_roll_bars") == to && bars > 0.0 {
            self.top.pre_roll = Some(bars);
        }
    }

    /// The arrangement's chip: what it says in full and short, and whether it is what plays.
    fn arrangement_chip(&self) -> Option<(String, String, bool)> {
        let a = self.arrangement()?;
        let Some(status) = self.arrangement_status() else { return Some((a.name.clone(), String::new(), false)) };
        let short = status.strip_prefix(&a.name).and_then(|s| s.strip_prefix(" · ")).unwrap_or_default().to_string();
        Some((status, short, true))
    }

    pub(crate) fn top_bar(&mut self, ui: &mut egui::Ui) {
        let rect = ui.max_rect();
        let pointer = self.pointer_in(Part::Bar, rect);
        let painter = ui.painter().clone();
        let t = self.theme.clone();
        let tempo = self.tempo();
        let at = self.cursor();
        let beat = tempo.beat_at(at);
        let signature = tempo.signature_at_bar(tempo.bar_at(beat).0);
        let bpm = format!("{:.0}", tempo.bpm_at(beat));
        let sig = format!("{}/{}", signature.beats_per_bar, signature.beat_unit);
        let grid = self.snap_grid();
        let snap = if grid < signature.bar_beats() {
            format!("1/{:.0}", 4.0 / grid)
        } else {
            format!("{:.0} bar", grid / signature.bar_beats())
        };
        let chip = self.arrangement_chip();
        // The texts' widths, measured with the fonts they are drawn in.
        let width = |text: &str, font: FontId| painter.layout_no_wrap(text.to_string(), font, Color32::WHITE).size().x;
        let field = |value: &str, label: &str| {
            width(value, FontId::monospace(VALUE)).max(width(label, FontId::proportional(LABEL))) + 2.0 * kit::value::LABELLED_PAD
        };
        let widths = Widths {
            tempo: field(&bpm, "BPM"),
            signature: field(&sig, "SIG"),
            snap: width(&snap, FontId::monospace(SNAP_FONT)),
            arrangement: chip.as_ref().map(|(full, short, _)| {
                let short = if short.is_empty() { 0.0 } else { width(short, FontId::proportional(CHIP_FONT)) };
                (width(full, FontId::proportional(CHIP_FONT)), short)
            }),
        };
        let mut l = layout(rect, &widths);
        // The halves of the position by what they show.
        if self.top.time_first {
            std::mem::swap(&mut l.bars, &mut l.time);
        }
        self.top.layout = l.clone();
        let state = |r: Rect| State::at(r, pointer.over, pointer.down);
        let tip = |app: &App, r: Rect, name: &str, action: &str| {
            let key = if action.is_empty() { None } else { app.key_label(action) };
            kit::tooltip(ui, &t, &pointer, r, (name, key.as_deref(), action));
        };
        let press = pointer.press();
        let hit = |r: Rect| press.is_some_and(|p| r.contains(p));
        let right = pointer.over.filter(|_| pointer.secondary);

        // The left zone's buttons, at the edge above the zone they switch: the one whose
        // content is shown is lit.
        use crate::inspector::Left;
        for (r, what, icon, name, action) in [
            (l.inspector, Left::Inspector, Icon::Inspector, "Inspector", crate::inspector::COMMAND),
            (l.track_list, Left::Tracks, Icon::Tracks, "Track list", crate::tracklist::COMMAND),
        ] {
            let lit = (self.inspector.shows == Some(what)).then_some(t.accent);
            kit::button::icon(&painter, r, icon, t.icon_button(state(r), lit));
            tip(self, r, name, action);
            if hit(r) {
                self.did(if what == Left::Inspector { places::INSPECTOR_BUTTON } else { places::TRACK_LIST_BUTTON }, Kind::Click);
                self.toggle_left(what);
            }
        }
        // The transport. Play is lit in the accent while playing; record is red while it
        // records and outlined red while a range is selected, which R would punch into.
        let recording = self.recording() && !self.pre_rolling();
        for (r, icon, name, action) in [
            (l.previous, Icon::Prev, "Previous section", "cursor.previous_section"),
            (l.next, Icon::Next, "Next section", "cursor.next_section"),
            (l.stop, Icon::Stop, "Stop — again to go to the start", "transport.stop_and_return"),
            (l.play, Icon::Play, if self.playing { "Stop" } else { "Play" }, "transport.toggle_play"),
        ] {
            let lit = (icon == Icon::Play && self.playing).then_some(t.accent);
            kit::button::icon(&painter, r, icon, t.icon_button(state(r), lit));
            tip(self, r, name, action);
        }
        let r = l.record;
        let mut look = t.icon_button(state(r), None);
        if recording {
            look = Look::new(t.armed, Color32::WHITE);
        } else {
            look.ink = t.armed;
        }
        kit::button::icon(&painter, r, Icon::Record, look);
        if !recording && self.session.view().range.is_some() {
            kit::button::edge(&painter, r, kit::button::ICON_BUTTON_R, t.armed);
        }
        tip(self, r, "Record — outlined while a range is selected", "transport.toggle_record");
        // Loop, and pre-roll: lit while there are bars of it, red while it runs.
        let lit = self.looping.then_some(t.accent);
        kit::button::icon(&painter, l.looping, Icon::Loop, t.icon_button(state(l.looping), lit));
        tip(self, l.looping, "Loop", "transport.toggle_loop");
        let bars = self.settings.num("pre_roll_bars");
        let lit = if self.pre_rolling() { Some(t.armed) } else { (bars > 0.0).then_some(t.accent) };
        kit::button::icon(&painter, l.pre_roll, Icon::PreRoll, t.icon_button(state(l.pre_roll), lit));
        let said = if bars > 0.0 {
            format!("Pre-roll: {bars:.0} bars before a recording that starts from a standstill")
        } else {
            "Pre-roll: off".into()
        };
        tip(self, l.pre_roll, &said, PRE_ROLL);
        let transport = [
            (l.previous, places::SECTION_BUTTON, "cursor.previous_section"),
            (l.next, places::SECTION_BUTTON, "cursor.next_section"),
            (l.play, places::PLAY, "transport.toggle_play"),
            (l.record, places::RECORD, "transport.toggle_record"),
            (l.looping, places::LOOP, "transport.toggle_loop"),
            (l.pre_roll, places::PRE_ROLL, PRE_ROLL),
        ];
        for (r, place, action) in transport {
            if hit(r) {
                self.did(place, Kind::Click);
                self.run_command(action, Value::Null);
            }
        }
        if hit(l.stop) {
            self.did(places::STOP, Kind::Click);
            if self.playing || self.recording() {
                self.run_command("transport.stop_and_return", Value::Null);
            } else {
                self.act("cursor.set", json!({ "seconds": 0.0 }));
            }
        }

        self.position(&painter, &l, &pointer);
        tip(self, l.bars, "Bar, beat and tick (960 a beat) — click to put the other first, double click to type", "");
        tip(self, l.time, "Time — click to put the other first, double click to type", "");

        // Tempo and signature at the playhead: a press on the tempo is a tap.
        self.window_time = pointer.now;
        for (r, label, value) in [(l.tempo, "BPM", &bpm), (l.signature, "SIG", &sig)] {
            // Lifted while the pointer is on it, whether or not its button is down.
            let state = if pointer.over.is_some_and(|p| r.contains(p)) { State::Hover } else { State::Rest };
            let typed = r == l.signature && self.top.signature.is_some();
            kit::value::labelled(&painter, &t, r, label, if typed { "" } else { value }, state);
        }
        if let Some(field) = &self.top.signature {
            let font = FontId::monospace(kit::value::VALUE_FONT);
            let w = painter.layout_no_wrap(field.text().to_string(), font.clone(), t.text).size().x.max(24.0);
            let x = l.signature.left() + kit::value::LABELLED_PAD;
            let r =
                Rect::from_min_max(pos2(x - 3.0, l.signature.center().y - 1.0), pos2(x + w + 3.0, l.signature.bottom() - 1.0));
            kit::value::typing(&painter, &t, r, field, pos2(x, r.center().y), font);
        }
        tip(self, l.tempo, "Tempo — press to tap; typed in the Tempo lane", "tempo.tap");
        tip(self, l.signature, "Signature at the playhead — double click to type it from this bar on", "");
        if pointer.over.is_some_and(|p| l.tempo.contains(p)) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if hit(l.tempo) {
            self.did(places::TEMPO, Kind::Click);
            self.tap_tempo(self.window_time);
        }
        // A press elsewhere ends the typing as Return does.
        if pointer.pressed && self.top.signature.is_some() && !hit(l.signature) {
            self.finish_signature(true);
        }
        if hit(l.signature) && self.top.signature.is_some() {
            self.press_on(places::SIGNATURE_FIELD);
        } else if hit(l.signature) {
            self.press_on(places::SIGNATURE);
            let double = self.top.signature_last.is_some_and(|at| pointer.now - at < crate::panel::DOUBLE_CLICK);
            if double {
                self.does(Kind::Double);
                self.top.signature_last = None;
                self.top.signature = Some(TextField::selected(sig.trim()));
            } else {
                self.does(Kind::Click);
                self.top.signature_last = Some(pointer.now);
            }
        }
        for (r, place) in [(l.tempo, places::TEMPO), (l.signature, places::SIGNATURE)] {
            if right.is_some_and(|p| r.contains(p)) {
                self.did(place, Kind::Right);
                self.open_context_on(pos2(r.left(), r.bottom() + 4.0), Target::GlobalLanes);
            }
        }

        // The click.
        let r = l.click;
        kit::button::icon(&painter, r, Icon::Click, t.icon_button(state(r), self.click_on().then_some(t.accent)));
        tip(self, r, "Click — right click for its bars", "click.toggle");
        if hit(r) {
            self.did(places::CLICK, Kind::Click);
            self.act("click.toggle", Value::Null);
        }
        if right.is_some_and(|p| r.contains(p)) {
            self.did(places::CLICK, Kind::Right);
            self.open_context_on(pos2(r.left(), r.bottom() + 4.0), Target::Click);
        }

        // The arrangement's chip: lit while it is what plays.
        if let (Some(r), Some((full, short, plays))) = (l.arrangement, &chip) {
            let look = t.icon_button(state(r), plays.then_some(t.accent));
            let text = if l.gave_way >= GaveWay::ArrangementName { short } else { full };
            kit::button::icon_label(&painter, r, Icon::Arrangement, text, FontId::proportional(CHIP_FONT), look);
            let a = self.arrangement().map(|a| a.name.clone()).unwrap_or_default();
            tip(self, r, &format!("Plays the arrangement “{a}” — click for its window"), "arrangement.panel");
            if hit(r) {
                self.did(places::ARRANGEMENT, Kind::Click);
                self.run_command("arrangement.panel", Value::Null);
            }
        }

        // Snap: lit while on, with the grid it snaps to, which follows the zoom. Off, the grid
        // stays: it is what ⌘ snaps to.
        let r = l.snap;
        let on = self.settings.text("snap") != "off";
        let look = t.icon_button(state(r), on.then_some(t.accent));
        let grid = if l.gave_way < GaveWay::SnapGrid { snap.as_str() } else { "" };
        kit::button::icon_label(&painter, r, Icon::Snap, grid, FontId::monospace(SNAP_FONT), look);
        let said = match on {
            true => format!("Snap to {snap}, on: the grid follows the zoom; ⌘ suspends it while dragging"),
            false => format!("Snap, off: ⌘ snaps to {snap} while dragging"),
        };
        tip(self, r, &said, "snap.toggle");
        if hit(r) {
            self.did(places::SNAP, Kind::Click);
            self.run_command("snap.toggle", Value::Null);
        }
        // Show or hide comments: lit while they are shown, a red dot while somebody else
        // wrote since it was last open, shown or not.
        if let Some(r) = l.comments {
            let shown = self.comments_shown();
            kit::button::icon(&painter, r, Icon::Comment, t.icon_button(state(r), shown.then_some(t.accent)));
            let new = self.new_comments_anyway();
            if new > 0 {
                painter.circle(pos2(r.right() - 5.5, r.top() + 5.5), 2.5, t.armed, egui::Stroke::new(1.0, t.panel));
            }
            let said = match (shown, new) {
                (true, 0) => "Hide comments — every pin and the Comments lane".to_string(),
                (false, 0) => "Show comments — every pin and the Comments lane".to_string(),
                (true, n) => format!("Hide comments — every pin and the Comments lane; {n} new"),
                (false, n) => format!("Show comments — every pin and the Comments lane; {n} new"),
            };
            tip(self, r, &said, crate::commentlist::TOGGLE);
            if hit(r) {
                self.did(places::COMMENTS_BUTTON_TOP, Kind::Click);
                self.toggle_comments_shown();
            }
        }
        if let Some(r) = l.palette {
            kit::button::icon(&painter, r, Icon::Search, t.icon_button(state(r), None));
            tip(self, r, "Palette — search every action", "palette.open");
            if hit(r) {
                self.did(places::PALETTE_BUTTON, Kind::Click);
                self.open_palette();
            }
        }
        if press.is_some() && self.hand.on().is_none() {
            self.press_on(places::BAR_REST);
        }
    }

    /// The position: bar, beat and tick, and the time, the one in front large on the left.
    /// A click puts the other in front; a double click takes that back and types the value.
    fn position(&mut self, painter: &egui::Painter, l: &BarLayout, pointer: &crate::pointer::Pointer) {
        let t = &self.theme;
        let r = l.position;
        painter.rect_filled(r, 6.0, t.groove);
        let (bars, time) = position_texts(&self.tempo(), self.cursor());
        // During pre-roll it counts in the record colour.
        let ink = if self.pre_rolling() { t.armed } else { t.text };
        let (left, right) = (r.shrink2(vec2(12.0, 0.0)).left(), r.shrink2(vec2(12.0, 0.0)).right());
        let first = if self.top.time_first {
            [(false, time.as_str()), (true, bars.as_str())]
        } else {
            [(true, bars.as_str()), (false, time.as_str())]
        };
        let mut fields = Vec::new();
        for (n, (is_bars, text)) in first.into_iter().enumerate() {
            let (x, align, label_align) = if n == 0 {
                (left, Align2::LEFT_BOTTOM, Align2::LEFT_BOTTOM)
            } else {
                (right, Align2::RIGHT_BOTTOM, Align2::RIGHT_BOTTOM)
            };
            let half = if is_bars { l.bars } else { l.time };
            let hover = pointer.over.is_some_and(|p| half.contains(p));
            let (font, colour) = if n == 0 {
                (FontId::monospace(BIG), if hover { t.accent } else { ink })
            } else {
                (FontId::monospace(SMALL), if hover { t.accent } else { t.dim })
            };
            let label = if is_bars { "BAR" } else { "TIME" };
            painter.text(pos2(x, r.top() + 5.0 + LABEL + 1.0), label_align, label, FontId::proportional(LABEL), t.faint);
            let base = pos2(x, r.bottom() - 5.0);
            match self.top.edit.as_ref().filter(|e| e.bars == is_bars) {
                Some(edit) => fields.push((base, n == 0, font, edit.text.clone())),
                None => _ = painter.text(base, align, text, font, colour),
            }
        }
        // The box a value is typed in, as everywhere: from under its label to the foot.
        let label_foot = r.top() + 5.0 + LABEL + 1.0;
        for (base, left_side, font, text) in fields {
            let w = painter.layout_no_wrap(text.text().to_string(), font.clone(), t.text).size().x.max(40.0);
            let x = if left_side { base.x } else { base.x - w };
            let field = Rect::from_min_max(pos2(x - 3.0, label_foot + 1.0), pos2(x + w + 3.0, r.bottom() - 3.0));
            kit::value::typing(painter, t, field, &text, pos2(x, field.center().y), font);
        }
        // A press elsewhere ends the typing as Return does.
        let press = pointer.press();
        if pointer.pressed && self.top.edit.is_some() && !press.is_some_and(|p| r.contains(p)) {
            self.finish_position(true);
        }
        let Some(p) = press.filter(|p| r.contains(*p)) else { return };
        // The half pressed, not what it shows: a double click types what the first click
        // found there, which its second puts back.
        let left = p.x < r.center().x;
        if self.top.edit.as_ref().is_some_and(|e| e.bars == (left != self.top.time_first)) {
            self.press_on(places::POSITION_FIELD);
            return;
        }
        self.finish_position(true);
        let double = self.top.last.is_some_and(|(was, at)| was == left && pointer.now - at < crate::panel::DOUBLE_CLICK);
        self.press_on(places::POSITION);
        self.top.time_first = !self.top.time_first;
        if double {
            self.does(Kind::Double);
            self.top.last = None;
            let bars = left != self.top.time_first;
            let (b, time) = position_texts(&self.tempo(), self.cursor());
            let text = if bars { b } else { time };
            self.top.edit = Some(PositionEdit { bars, text: TextField::selected(text.trim()) });
        } else {
            self.does(Kind::Click);
            self.top.last = Some((left, pointer.now));
        }
    }

    /// Ends the typing of the position: with `apply` the playhead goes to what was typed,
    /// or the status line says why not.
    pub(crate) fn finish_position(&mut self, apply: bool) {
        let Some(edit) = self.top.edit.take() else { return };
        if !apply {
            return;
        }
        let typed = edit.text.text().trim().to_string();
        match parse_position(&self.tempo(), &typed, edit.bars) {
            Some(secs) => {
                self.act("cursor.set", json!({ "seconds": secs.max(0.0) }));
                self.message = if edit.bars { format!("Playhead to bar {typed}") } else { format!("Playhead to {typed}") };
            }
            None => self.message = format!("“{typed}” is not {}", if edit.bars { "a bar and beat" } else { "a time" }),
        }
    }

    /// Ends the typing of the signature: with `apply` what was typed holds from the
    /// playhead's bar on (a change starting there is changed, else one is added there),
    /// unless it is what is in force there already.
    pub(crate) fn finish_signature(&mut self, apply: bool) {
        let Some(field) = self.top.signature.take() else { return };
        let typed = field.text().trim().to_string();
        if !apply || typed.is_empty() {
            return;
        }
        let tempo = self.tempo();
        let bar = tempo.bar_at(tempo.beat_at(self.cursor())).0;
        let number = |t: &str| t.trim().parse::<u32>().ok().filter(|n| *n > 0);
        // Written 6/8 or 6 8.
        let parts = typed.split_once('/').or_else(|| typed.split_once(char::is_whitespace));
        match parts.and_then(|(upper, lower)| Some((number(upper)?, number(lower)?))) {
            Some((upper, lower))
                if tempo.signature_at_bar(bar).beats_per_bar == upper && tempo.signature_at_bar(bar).beat_unit == lower => {}
            Some((upper, lower)) => {
                self.act("tempo.set_signature", json!({ "beats_per_bar": upper, "beat_unit": lower, "at_bar": bar + 1 }));
                self.message = format!("{upper}/{lower} from bar {}", bar + 1);
            }
            None => self.message = format!("“{typed}” is not a signature: write it as 6/8"),
        }
    }

    /// While the signature is typed, all typing goes to it: Return sets it, Escape leaves it.
    pub(crate) fn signature_input(&mut self, events: &[egui::Event]) {
        for event in events {
            let Some(field) = self.top.signature.as_mut() else { return };
            match field.feed(event) {
                Typed::Enter => self.finish_signature(true),
                Typed::Escape => self.finish_signature(false),
                Typed::Edited | Typed::Nothing => {}
            }
        }
    }

    /// While the position is typed, all typing goes to it and no key binding runs: Return
    /// moves the playhead, Escape leaves it.
    pub(crate) fn position_input(&mut self, events: &[egui::Event]) {
        for event in events {
            let Some(edit) = self.top.edit.as_mut() else { return };
            match edit.text.feed(event) {
                Typed::Enter => self.finish_position(true),
                Typed::Escape => self.finish_position(false),
                Typed::Edited | Typed::Nothing => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Pos2;

    fn widths(arrangement: Option<(f32, f32)>) -> Widths {
        Widths { tempo: 40.0, signature: 30.0, snap: 24.0, arrangement }
    }

    #[test]
    fn the_centre_is_the_windows_and_the_rest_gives_way_in_order_as_it_narrows() {
        let bar = |w: f32| layout(Rect::from_min_size(Pos2::ZERO, vec2(w, HEIGHT)), &widths(Some((90.0, 30.0))));
        let wide = bar(1440.0);
        assert_eq!(wide.gave_way, GaveWay::Nothing);
        assert!((wide.centre.center().x - 720.0).abs() < 1.0, "{:?}", wide.centre);
        let mut last = GaveWay::Nothing;
        for w in (LEAST_WINDOW[0] as i32..=1440).rev().step_by(10) {
            let l = bar(w as f32);
            assert!(l.gave_way >= last, "at {w} less gives way than wider");
            last = l.gave_way;
            assert!((l.centre.center().x - w as f32 * 0.5).abs() < 1.0);
            assert!(l.track_list.right() < l.centre.left() && l.snap.left() > l.centre.right(), "at {w} the centre is covered");
            assert!(l.position.width() == POSITION_W);
        }
        let narrow = bar(LEAST_WINDOW[0]);
        assert!(narrow.gave_way > GaveWay::Nothing, "{:?}", narrow.gave_way);
    }

    #[test]
    fn a_position_is_shown_in_fixed_places_and_read_back_as_typed() {
        let tempo = moody_model::TempoMap::default();
        assert_eq!(position_texts(&tempo, 0.0), ("   1. 1. 000".to_string(), "   0:00.000".to_string()));
        // At 120 bpm in 4/4 a bar is 2 s: 37.25 s is bar 19, beat 3, a half beat on.
        assert_eq!(position_texts(&tempo, 37.25), ("  19. 3. 480".to_string(), "   0:37.250".to_string()));
        assert_eq!(position_texts(&tempo, 3723.5).1, "1:02:03.500");
        assert_eq!(parse_position(&tempo, "19", true), Some(36.0));
        assert_eq!(parse_position(&tempo, "19 3", true), Some(37.0));
        assert_eq!(parse_position(&tempo, "19.3.480", true), Some(37.25));
        assert_eq!(parse_position(&tempo, "1:02:03.5", false), Some(3723.5));
        assert_eq!(parse_position(&tempo, "34.5", false), Some(34.5));
        for (text, bars) in [("0", true), ("x", true), ("", false), ("1:x", false), ("-3", false)] {
            assert_eq!(parse_position(&tempo, text, bars), None, "{text}");
        }
    }
}
