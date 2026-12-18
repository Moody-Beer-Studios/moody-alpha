//! What takes an fx's place (the design page's `replace`), typed into a field where it is
//! asked: in the header's fx list the fx's line becomes the field, *Replace EQ with…*, and
//! what it finds hangs under it; under a built-in window's name the same field and results
//! hang from its bar. Effects for an effect and instruments for an instrument, as
//! `fx.replace` takes them, the one in place noted. ↑↓ choose, Enter or a click replaces,
//! Escape or a press beside it lets it go; it has the keys while it is open.

use crate::app::App;
use crate::field::{TextField, Typed};
use crate::gestures::Kind;
use crate::gestures::overlays as places;
use crate::palette::Choice;
use crate::pointer::Part;
use crate::theme::Theme;
use eframe::egui::{self, Align2, FontId, Key, Painter, Pos2, Rect, pos2, vec2};
use moody_model::FxId;
use serde_json::json;

/// The most results shown under the field.
pub(crate) const MOST: usize = 8;
/// How wide the list under a window's name is.
const WIDTH: f32 = 230.0;
const ROW_H: f32 = crate::fxlist::ROW_H;
const PAD: f32 = crate::fxlist::PAD;
/// What the current one's note says.
pub(crate) const IN_PLACE: &str = "in its place now";

/// Where the field is asked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Under {
    /// The fx's line in the header's fx list.
    List,
    /// A built-in window's name.
    Window,
}

/// The field open, and what it chooses from.
pub(crate) struct ReplaceList {
    pub fx: FxId,
    pub under: Under,
    pub query: TextField,
    /// Of what is found, the one Enter takes.
    pub selected: usize,
    choices: Vec<Choice>,
    /// What the fx is called, for the field's hint.
    name: String,
    pub hover: Option<Pos2>,
}

impl ReplaceList {
    /// What the query finds, best first, as places in the choices: the first `MOST`.
    pub(crate) fn found(&self) -> Vec<usize> {
        let mut found = App::chosen(self.query.text(), &self.choices);
        found.truncate(MOST);
        found
    }
}

/// Where the field and its results are.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplaceListLayout {
    pub fx: FxId,
    /// All of it: under a window, the frame; in the fx list, the lines it takes.
    pub rect: Rect,
    pub field: Rect,
    /// A line per result, the first under the field.
    pub results: Vec<Rect>,
}

/// The field at `field` and `n` results under it, a line each.
pub(crate) fn rows(fx: FxId, rect: Rect, field: Rect, n: usize) -> ReplaceListLayout {
    let results = (0..n).map(|k| field.translate(vec2(0.0, (k + 1) as f32 * ROW_H))).collect();
    ReplaceListLayout { fx, rect, field, results }
}

impl App {
    /// Opens the field for `fx`, under its line or its window's name. Nothing for an fx
    /// that is gone.
    pub(crate) fn open_replace_list(&mut self, fx: FxId, under: Under) {
        let Some(choices) = self.choices("fx.replace", "kind", &json!({ "fx": fx.to_string() })) else { return };
        let name = crate::mixer::fx_title(self, fx).unwrap_or_default();
        // The first one that is not the one in place.
        let selected = usize::from(choices.first().is_some_and(|c| c.note == IN_PLACE));
        self.replace_list = Some(ReplaceList { fx, under, query: TextField::default(), selected, choices, name, hover: None });
    }

    /// The field open, under the fx list or a window: what it is on.
    pub fn replace_list_open(&self) -> Option<(FxId, &str)> {
        self.replace_list.as_ref().map(|list| (list.fx, list.query.text()))
    }

    /// The titles of what the field finds, as shown, and the one Enter takes.
    pub fn replace_list_found(&self) -> Option<(Vec<String>, usize)> {
        let list = self.replace_list.as_ref()?;
        Some((list.found().into_iter().map(|n| list.choices[n].title.clone()).collect(), list.selected))
    }

    /// Lets the field go when what it was on is: the fx, its list or its window.
    pub(crate) fn keep_replace_list(&mut self) {
        let Some(list) = &self.replace_list else { return };
        let fx = list.fx;
        let there = self.find_fx(fx).is_some()
            && match list.under {
                Under::List => self.fx_list_layout().is_some_and(|l| l.rows.iter().any(|r| r.fx == fx) || l.replace.is_some()),
                Under::Window => self.fx_window(fx).is_some(),
            };
        if !there {
            self.replace_list = None;
        }
    }

    /// The keys, while the field is open: all typing goes to it.
    pub(crate) fn replace_list_input(&mut self, events: &[egui::Event]) {
        for event in events {
            let Some(list) = self.replace_list.as_mut() else { return };
            let found = list.found().len();
            if let egui::Event::Key { key, pressed: true, .. } = event
                && matches!(key, Key::ArrowDown | Key::ArrowUp)
            {
                if found > 0 {
                    list.selected = match key {
                        Key::ArrowDown => (list.selected + 1).min(found - 1),
                        _ => list.selected.saturating_sub(1),
                    };
                }
                continue;
            }
            match list.query.feed(event) {
                Typed::Edited => list.selected = 0,
                Typed::Enter => {
                    let n = list.selected;
                    self.choose_replacement(n);
                }
                Typed::Escape => self.replace_list = None,
                Typed::Nothing => {}
            }
        }
    }

    /// Replaces the fx with the `n`th of what is found, and lets the field go.
    pub(crate) fn choose_replacement(&mut self, n: usize) {
        let Some(list) = self.replace_list.take() else { return };
        let Some(&k) = list.found().get(n) else { return };
        let kind = list.choices[k].value.clone();
        self.act("fx.replace", json!({ "fx": list.fx.to_string(), "kind": kind }));
    }

    /// Where the list under a window's name is, while it is open.
    pub fn replace_window_layout(&self) -> Option<ReplaceListLayout> {
        let list = self.replace_list.as_ref().filter(|list| list.under == Under::Window)?;
        let name = self.fx_window(list.fx)?.name;
        let n = list.found().len();
        let rect = Rect::from_min_size(name.left_bottom() + vec2(0.0, 2.0), vec2(WIDTH, 2.0 * PAD + (n + 1) as f32 * ROW_H));
        let field = Rect::from_min_size(rect.min + vec2(0.0, PAD), vec2(WIDTH, ROW_H));
        Some(rows(list.fx, rect, field, n))
    }

    /// Takes the pointer over the list under a window's name, before the windows.
    pub(crate) fn replace_window_pointer(&mut self) {
        self.keep_replace_list();
        let Some(layout) = self.replace_window_layout() else { return };
        let pointer = self.pointer_in(Part::ReplaceList, layout.rect);
        if let Some(list) = self.replace_list.as_mut() {
            list.hover = pointer.over;
        }
        if pointer.over.is_some() && pointer.secondary {
            return self.did(places::REPLACE_REST, Kind::Right);
        }
        let Some(p) = pointer.press() else {
            // A press beside it lets it go, and goes on to what it lands on; one on the
            // window's name leaves that to say.
            let on_name = pointer.hover.is_some_and(|p| self.fx_window(layout.fx).is_some_and(|w| w.name.contains(p)));
            if pointer.pressed && !on_name {
                self.replace_list = None;
            }
            return;
        };
        self.press_replace_rows(&layout, p, (places::REPLACE_RESULT, places::REPLACE_FIELD, places::REPLACE_REST));
    }

    /// A press on the field's rows, in the fx list or under a window: a result replaces.
    pub(crate) fn press_replace_rows(
        &mut self,
        layout: &ReplaceListLayout,
        p: Pos2,
        (result, field, rest): (crate::gestures::Place, crate::gestures::Place, crate::gestures::Place),
    ) {
        if let Some(n) = layout.results.iter().position(|r| r.contains(p)) {
            self.did(result, Kind::Click);
            self.choose_replacement(n);
        } else if layout.field.contains(p) {
            self.press_on(field);
        } else {
            self.press_on(rest);
        }
    }

    /// Draws the list under a window's name, over the windows.
    pub(crate) fn replace_window_ui(&self, ctx: &egui::Context) {
        let Some(layout) = self.replace_window_layout() else { return };
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("replace-list")));
        crate::kit::menu::raised(&painter, &self.theme, layout.rect);
        self.draw_replace_rows(&painter, &layout, layout.rect.left() + 10.0);
    }

    /// The field and its results, their text from `left`.
    pub(crate) fn draw_replace_rows(&self, painter: &Painter, layout: &ReplaceListLayout, left: f32) {
        let Some(list) = &self.replace_list else { return };
        let t = &self.theme;
        let font = FontId::proportional(12.0);
        let field = layout.field.shrink2(vec2(PAD, 1.0));
        let at = pos2(left, field.center().y);
        crate::kit::value::filter(painter, t, field, 3.0, (&list.query, true), "", (at, font.clone()));
        if list.query.is_empty() {
            let hint = format!("Replace {} with…", list.name);
            painter.text(at + vec2(4.0, 0.0), Align2::LEFT_CENTER, hint, font.clone(), t.faint);
        }
        let found = list.found();
        for (k, (row, n)) in layout.results.iter().zip(found).enumerate() {
            let c = &list.choices[n];
            let lit = k == list.selected || list.hover.is_some_and(|p| row.contains(p));
            if lit {
                crate::kit::menu::raised_lit(painter, t, *row);
            }
            let ink = if c.note == IN_PLACE { t.dim } else { t.text };
            let note = painter.text(
                pos2(row.right() - 10.0, row.center().y),
                Align2::RIGHT_CENTER,
                &c.note,
                FontId::proportional(10.0),
                t.faint,
            );
            let room = (note.left() - 8.0 - (left + 8.0)).max(20.0);
            let title = crate::scroll::fitted(painter, c.title.clone(), font.clone(), ink, room);
            painter.galley(pos2(left + 8.0, row.center().y - title.size().y * 0.5), title, ink);
        }
        draw_rule(painter, t, layout, left);
    }
}

/// A rule down the results' left, so they read as under the field.
fn draw_rule(painter: &Painter, t: &Theme, layout: &ReplaceListLayout, left: f32) {
    if let (Some(first), Some(last)) = (layout.results.first(), layout.results.last()) {
        let x = left + 2.0;
        painter.vline(x, first.top() + 3.0..=last.bottom() - 3.0, egui::Stroke::new(1.0, t.line));
    }
}
