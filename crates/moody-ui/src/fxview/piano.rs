//! The Piano's face (design page `#piano`): its 88 keys, each lit while its strings sound and
//! fading as they do, the dampers over them, the three pedals as far as each is down, and
//! its presets. Drawn from the Piano's readout; nothing here changes any state.

use crate::theme::Theme;
use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use moody_dsp::fx::{Readout, piano};

/// The lowest key, A0, and how many there are.
const LOW: u8 = 21;
const WHITE_KEYS: f32 = 52.0;
/// The band over the keys where the dampers are, and under them for the Cs' names.
const DAMPERS_H: f32 = 7.0;
const NAMES_H: f32 = 11.0;
/// A black key's length and width, of a white key's.
const BLACK_LONG: f32 = 0.62;
const BLACK_WIDE: f32 = 0.64;
/// A key's velocity from the top of where it can be pressed to its front.
const SOFTEST: f32 = 30.0;
/// A glissando's notes, whatever the height they are passed at.
/// A pedal let go within this long of its press stays down until pressed again: a click.
pub(crate) const PEDAL_LATCH_SECS: f64 = 0.3;

pub(crate) const GLISSANDO: u8 = 80;
/// The keys' own colours: ivory and ebony in either theme.
const IVORY: Color32 = Color32::from_rgb(233, 231, 226);
const EBONY: Color32 = Color32::from_rgb(38, 39, 43);

/// The presets, by name: each only the rows it sets apart from how a Piano starts. The rows
/// are the Piano's (`piano::PARAMS`); when they change, change these.
pub(crate) const PRESETS: &[(&str, &[(u32, f64)])] = &[
    ("Grand", &[]),
    ("Bright", &[(piano::HARDNESS, 150.0), (piano::ROOM, 70.0)]),
    ("Mellow", &[(piano::HARDNESS, 55.0), (piano::NOISE, 70.0), (piano::ROOM, 90.0)]),
    ("Close", &[(piano::ROOM, 25.0), (piano::NOISE, 160.0), (piano::SYMPATHETIC, 12.0)]),
    ("Dry", &[(piano::ROOM, 0.0), (piano::SYMPATHETIC, 10.0)]),
];

/// The value preset `n` gives row `id`.
pub(crate) fn preset_value(n: usize, id: u32) -> f64 {
    let own = PRESETS.get(n).and_then(|(_, rows)| rows.iter().find(|(r, _)| *r == id).map(|(_, v)| *v));
    own.unwrap_or_else(|| piano::PARAMS.iter().find(|d| d.id == id).map_or(0.0, |d| d.default))
}

/// The three pedals, left to right as under a piano: their name and controller.
pub(crate) const PEDALS: [(&str, u8); 3] = [("Soft", 67), ("Sostenuto", 66), ("Sustain", 64)];

/// Where the keys themselves are in the face's `view`: between the dampers and the names.
fn keys_rect(view: Rect) -> Rect {
    Rect::from_min_max(pos2(view.left(), view.top() + DAMPERS_H), pos2(view.right(), view.bottom() - NAMES_H))
}

fn is_white(key: u8) -> bool {
    matches!(key % 12, 0 | 2 | 4 | 5 | 7 | 9 | 11)
}

/// The rect of `key` (a MIDI note, A0 to C8) in the keys' rect.
fn key_rect(keys: Rect, key: u8) -> Rect {
    let w = keys.width() / WHITE_KEYS;
    let whites_before = (LOW..key).filter(|k| is_white(*k)).count() as f32;
    match is_white(key) {
        true => Rect::from_min_size(pos2(keys.left() + whites_before * w, keys.top()), vec2(w, keys.height())),
        false => {
            let x = keys.left() + whites_before * w - w * BLACK_WIDE * 0.5;
            Rect::from_min_size(pos2(x, keys.top()), vec2(w * BLACK_WIDE, keys.height() * BLACK_LONG))
        }
    }
}

/// The key under `p` in the face's `view` and the velocity a press there plays: softest at the
/// top of the key, 127 at its front. A black key is over the white ones.
pub(crate) fn key_at(view: Rect, p: Pos2) -> Option<(u8, u8)> {
    let keys = keys_rect(view);
    if !view.contains(p) || p.x < keys.left() || p.x >= keys.right() {
        return None;
    }
    let p = pos2(p.x, p.y.clamp(keys.top(), keys.bottom() - 0.5));
    let black = (LOW..LOW + piano::KEYS as u8).filter(|k| !is_white(*k)).find(|k| key_rect(keys, *k).contains(p));
    let key =
        black.or_else(|| (LOW..LOW + piano::KEYS as u8).filter(|k| is_white(*k)).find(|k| key_rect(keys, *k).contains(p)))?;
    let r = key_rect(keys, key);
    let depth = ((p.y - r.top()) / r.height()).clamp(0.0, 1.0);
    Some((key, (SOFTEST + (127.0 - SOFTEST) * depth).round() as u8))
}

/// The keys, lit by how loud each one's strings sound (`readout`), pressed down where held,
/// the dampers over them, the Cs named under them.
pub(crate) fn draw_keys(painter: &Painter, t: &Theme, view: Rect, readout: Option<&Readout>, held: Option<u8>) {
    let keys = keys_rect(view);
    let level = |n: usize| readout.map_or(0.0, |r| r.get(piano::LEVELS + n).clamp(0.0, 1.0));
    let state = |n: usize| readout.map_or(0.0, |r| r.get(piano::STATES + n));
    let down = |n: usize| state(n) % 2.0 >= 1.0 || held == Some(LOW + n as u8);
    for white in [true, false] {
        for n in 0..piano::KEYS {
            let key = LOW + n as u8;
            if is_white(key) != white {
                continue;
            }
            let r = key_rect(keys, key).shrink2(vec2(0.4, 0.0));
            let r = if down(n) { Rect::from_min_max(r.min + vec2(0.0, 1.0), r.max) } else { r };
            painter.rect_filled(r, 1.0, if white { IVORY } else { EBONY });
            let lit = level(n);
            if lit > 0.01 {
                painter.rect_filled(r, 1.0, t.accent.gamma_multiply(0.25 + 0.65 * lit));
            }
            if white {
                painter.rect_stroke(r, 1.0, Stroke::new(0.6, t.line), StrokeKind::Inside);
            }
            if down(n) {
                let foot = Rect::from_min_max(pos2(r.left(), r.bottom() - 3.0), r.max);
                painter.rect_filled(foot, 0.0, Color32::from_black_alpha(46));
            }
        }
    }
    // A damper's dash lifts off its key while it is up; part way with a part-way sustain.
    let sustain = readout.map_or(0.0, |r| r.get(piano::SUSTAIN).clamp(0.0, 1.0));
    for n in (0..piano::KEYS).filter(|n| piano::has_damper(LOW + *n as u8)) {
        let r = key_rect(keys, LOW + n as u8);
        let up = state(n) >= piano::DAMPER_UP || sustain >= 0.5;
        let lift = if up { 1.0 } else { sustain * 0.6 };
        let y = keys.top() - 3.0 - 3.0 * lift;
        let ink = if up { t.accent } else { t.faint.gamma_multiply(0.6 + 0.4 * sustain) };
        painter.rect_filled(Rect::from_center_size(pos2(r.center().x, y), vec2(3.0, 2.2)), 0.0, ink);
    }
    let font = FontId::monospace(8.0);
    for octave in 1..=8u8 {
        let key = 12 * (octave + 1);
        let r = key_rect(keys, key);
        painter.text(pos2(r.center().x, keys.bottom() + 2.0), Align2::CENTER_TOP, format!("C{octave}"), font.clone(), t.faint);
    }
}

/// How far each pedal is down, from the readout: the sustain's depth, the others on or off.
pub(crate) fn pedal_depth(readout: Option<&Readout>, cc: u8) -> f32 {
    let at = match cc {
        64 => piano::SUSTAIN,
        66 => piano::SOSTENUTO,
        _ => piano::SOFT,
    };
    readout.map_or(0.0, |r| r.get(at).clamp(0.0, 1.0))
}

/// A pedal in `rect`: its plate, filled from the top as far as it is down, its name and
/// controller under it where there is room, or beside the plate in a short one.
pub(crate) fn draw_pedal(painter: &Painter, t: &Theme, rect: Rect, name: &str, cc: u8, depth: f32, hover: bool) {
    let tall = rect.height() >= 48.0;
    let plate = match tall {
        true => Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - 22.0)),
        false => rect,
    };
    let plate = match tall {
        true => Rect::from_center_size(plate.center(), vec2(plate.width().min(36.0), plate.height())),
        false => plate,
    };
    let round = if tall { 6.0 } else { 4.0 };
    painter.rect_filled(plate, round, if hover { t.button_hover } else { t.button });
    if depth > 0.0 {
        let fill = Rect::from_min_max(plate.min, pos2(plate.right(), plate.top() + plate.height() * depth));
        painter.rect_filled(fill, round, t.accent.gamma_multiply(0.55));
    }
    painter.rect_stroke(plate, round, Stroke::new(1.0, t.line), StrokeKind::Inside);
    match tall {
        true => {
            let at = pos2(rect.center().x, plate.bottom() + 3.0);
            painter.text(at, Align2::CENTER_TOP, name, FontId::proportional(10.0), t.text);
            let cc_at = pos2(rect.center().x, plate.bottom() + 15.0);
            painter.text(cc_at, Align2::CENTER_TOP, format!("CC {cc}"), FontId::monospace(8.0), t.faint);
        }
        false => {
            painter.text(plate.center(), Align2::CENTER_CENTER, name, FontId::proportional(10.0), t.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_finds_the_key_under_it_black_over_white_and_louder_at_its_front() {
        let view = Rect::from_min_size(pos2(0.0, 0.0), vec2(520.0, 96.0));
        let keys = keys_rect(view);
        let c4 = key_rect(keys, 60);
        assert_eq!(key_at(view, pos2(c4.center().x, keys.bottom() - 2.0)).map(|k| k.0), Some(60));
        // Over the line between C4 and D4, high up: C♯4.
        assert_eq!(key_at(view, pos2(c4.right(), keys.top() + 10.0)).map(|k| k.0), Some(61));
        let (_, soft) = key_at(view, pos2(c4.center().x, keys.top() + 1.0)).unwrap();
        let (_, loud) = key_at(view, pos2(c4.center().x, keys.bottom() - 1.0)).unwrap();
        assert!(soft < 40 && loud > 120, "{soft} {loud}");
        assert_eq!(key_at(view, pos2(1.0, keys.bottom() - 2.0)).map(|k| k.0), Some(21), "A0 first");
        assert_eq!(key_at(view, pos2(519.0, keys.bottom() - 2.0)).map(|k| k.0), Some(108), "C8 last");
    }

    #[test]
    fn a_preset_is_the_defaults_with_its_own_rows() {
        let start = |id: u32| piano::PARAMS.iter().find(|d| d.id == id).unwrap().default;
        assert_eq!(preset_value(0, piano::ROOM), start(piano::ROOM));
        assert_eq!(preset_value(4, piano::ROOM), 0.0);
        assert_eq!(preset_value(4, piano::HARDNESS), start(piano::HARDNESS));
    }
}
