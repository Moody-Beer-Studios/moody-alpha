//! The five states of a control (the design page, section `mouse`): at rest, under the
//! pointer, pressed, on, and not applying now. What a control is drawn with in each, so
//! that a header's button and a strip's button are one button.

use crate::theme::Theme;
use eframe::egui::{Color32, Pos2, Rect};

/// How a button stands to the pointer. What is on is the caller's to say.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum State {
    Rest,
    Hover,
    Press,
    /// It does not apply now: drawn at a third, and it does not react.
    NotNow,
}

impl State {
    /// The state of a button in `rect` with the pointer at `pointer` and its button `down`.
    pub(crate) fn at(rect: Rect, pointer: Option<Pos2>, down: bool) -> Self {
        match (pointer.is_some_and(|p| rect.contains(p)), down) {
            (false, _) => State::Rest,
            (true, false) => State::Hover,
            (true, true) => State::Press,
        }
    }

    /// Under the pointer or at rest, for a zone that keeps only where the pointer is.
    pub(crate) fn hovered(rect: Rect, hover: Option<Pos2>) -> Self {
        Self::at(rect, hover, false)
    }
}

/// How much is left of a control that does not apply now.
pub(crate) const NOT_NOW: f32 = 0.35;
/// How much of its colour an icon button that is on stands on, at rest and under the pointer.
const ON_TINT: f32 = 0.16;
const ON_TINT_HOVER: f32 = 0.24;
/// How far a button filled with its colour goes toward the text's colour while pressed:
/// lighter on the dark theme and darker on the light one.
const ON_LIFT_PRESS: f32 = 0.26;

/// How much of the text's colour a group of a header's buttons stands on under the pointer.
const GROUP_LIFT: f32 = 0.09;

/// What a button is drawn with: what it stands on, the colour of its letter or icon, and
/// the line around it, a point wide inside its rect (see-through where it has none).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Look {
    pub fill: Color32,
    pub ink: Color32,
    pub edge: Color32,
}

impl Look {
    /// A look without a line around it.
    pub(crate) const fn new(fill: Color32, ink: Color32) -> Self {
        Look { fill, ink, edge: Color32::TRANSPARENT }
    }

    fn edged(self, edge: Color32) -> Self {
        Look { edge, ..self }
    }
}

impl Theme {
    /// The dark ink of a lit button or white, whichever reads on `fill`.
    fn ink_on(&self, fill: Color32) -> Color32 {
        let [r, g, b, _] = fill.to_array();
        // From 140: the fill of an armed R is read in the dark ink, as the Proposal has it.
        let light = (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000 >= 140;
        if light { self.on_ink } else { Color32::WHITE }
    }

    fn quiet(&self, state: State, rest: Color32, rest_ink: Color32) -> Look {
        match state {
            State::Rest => Look::new(rest, rest_ink),
            State::Hover => Look::new(self.button_hover, self.text),
            State::Press => Look::new(self.button_press, self.text),
            State::NotNow => Look::new(rest.gamma_multiply(NOT_NOW), rest_ink.gamma_multiply(NOT_NOW)),
        }
    }

    /// A button with a letter (M, S, R), as the refined header has it: the letter in the
    /// text's colour on the button's ground with a line around it, which the pointer turns
    /// dim; filled with its own colour, `on` (`mute_fill`, `solo_fill`, `arm_fill`), when it
    /// is on, without the line, and lined in the text's colour under the pointer.
    pub(crate) fn letter_button(&self, state: State, on: Option<Color32>) -> Look {
        let fade = |c: Color32| c.gamma_multiply(NOT_NOW);
        match (on, state) {
            (Some(fill), State::NotNow) => Look::new(fade(fill), self.ink_on(fill)),
            (Some(fill), State::Rest) => Look::new(fill, self.ink_on(fill)),
            (Some(fill), State::Hover) => Look::new(fill, self.ink_on(fill)).edged(self.text),
            (Some(fill), State::Press) => {
                Look::new(fill.lerp_to_gamma(self.text, ON_LIFT_PRESS), self.ink_on(fill)).edged(self.text)
            }
            (None, State::Rest) => Look::new(self.button, self.text).edged(self.button_edge),
            (None, State::Hover) => Look::new(self.button, self.text).edged(self.dim),
            (None, State::Press) => Look::new(self.button_press, self.text).edged(self.dim),
            (None, State::NotNow) => Look::new(fade(self.button), fade(self.text)).edged(fade(self.button_edge)),
        }
    }

    /// A button with an icon: no ground at rest, and when it is on its colour, `on`, over
    /// a tint of itself.
    pub(crate) fn icon_button(&self, state: State, on: Option<Color32>) -> Look {
        match on {
            Some(ink) => Self::tinted(state, ink),
            None => self.quiet(state, Color32::TRANSPARENT, self.dim),
        }
    }

    /// A button on a track header's lines 2 and 3: no ground and faint at rest, dim on a
    /// row that is selected or under the pointer (`row_lit`), so that a list of rows at
    /// rest is quiet; `on`, the text's colour on the button's ground. Under the pointer it
    /// stands on the button's ground with a dim line around it.
    pub(crate) fn head_button(&self, state: State, on: bool, row_lit: bool) -> Look {
        let fade = |c: Color32| c.gamma_multiply(NOT_NOW);
        match (on, state) {
            (_, State::Hover) => Look::new(self.button, self.text).edged(self.dim),
            (_, State::Press) => Look::new(self.button_press, self.text).edged(self.dim),
            (true, State::Rest) => Look::new(self.button, self.text),
            (true, State::NotNow) => Look::new(fade(self.button), fade(self.text)),
            (false, State::Rest) => Look::new(Color32::TRANSPARENT, if row_lit { self.dim } else { self.faint }),
            (false, State::NotNow) => Look::new(Color32::TRANSPARENT, fade(if row_lit { self.dim } else { self.faint })),
        }
    }

    /// What a group of a header's buttons rests on (the fx with its chain's dot, the io, the
    /// automation with its mode): a ground that is barely there and dim ink, so that the
    /// group reads as one; `lifted`, while the pointer is on the part that has no ground of
    /// its own (the dot, the mode), a dim line around the whole and the text's colour.
    pub(crate) fn head_group(&self, lifted: bool) -> Look {
        match lifted {
            true => Look::new(self.text.gamma_multiply(GROUP_LIFT), self.text).edged(self.dim),
            false => Look::new(self.button_faint, self.dim),
        }
    }

    /// A header's button that is on in a colour of its own, over a tint of it: the monitor
    /// of an armed track, in the accent.
    pub(crate) fn head_lit(&self, state: State, ink: Color32) -> Look {
        Self::tinted(state, ink)
    }

    /// A button that is on: `ink` over a tint of itself, a stronger one under the pointer.
    fn tinted(state: State, ink: Color32) -> Look {
        match state {
            State::NotNow => Look::new(Color32::TRANSPARENT, ink.gamma_multiply(NOT_NOW)),
            State::Hover | State::Press => Look::new(ink.gamma_multiply(ON_TINT_HOVER), ink),
            State::Rest => Look::new(ink.gamma_multiply(ON_TINT), ink),
        }
    }
}

impl Theme {
    /// A word on a panel's line (the mock's `.sbt`): the button's ground at rest, a step up
    /// under the pointer, and when it is on its colour, `on` (mostly the accent), over a
    /// tint of itself, as an icon button that is on.
    pub(crate) fn text_button(&self, state: State, on: Option<Color32>) -> Look {
        match on {
            Some(ink) => Self::tinted(state, ink),
            None => self.quiet(state, self.button, self.dim),
        }
    }

    /// One of a row of counts that picks one, the click's splits of a beat (the mock's
    /// `.spl`): the button's ground, and the one picked in the lit colour.
    pub(crate) fn count_button(&self, on: bool) -> Look {
        if on { Look::new(self.lit, self.text) } else { Look::new(self.button, self.dim) }
    }

    /// What a control that is not lit stands on in a row: the line's colour, or the
    /// background on a selected row, whose own colour is near the line's.
    pub(crate) fn quiet_on(&self, selected: bool) -> Color32 {
        if selected { self.bg } else { self.line }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_that_is_on_is_read_on_its_colour_and_one_that_does_not_apply_is_at_a_third() {
        for name in ["dark", "light"] {
            let theme = crate::theme::builtin(name).unwrap();
            // M, S and R at rest: the text's colour on the button's ground, lined; the
            // pointer only turns the line dim.
            let rest = theme.letter_button(State::Rest, None);
            assert_eq!((rest.fill, rest.ink, rest.edge), (theme.button, theme.text, theme.button_edge));
            assert_eq!(theme.letter_button(State::Hover, None), Look { edge: theme.dim, ..rest });
            // On: its own fill, one dark ink on all three, no line until the pointer is on it.
            for fill in [theme.mute_fill, theme.solo_fill, theme.arm_fill] {
                let on = theme.letter_button(State::Rest, Some(fill));
                assert_eq!(on, Look::new(fill, theme.on_ink));
                assert_eq!(theme.letter_button(State::Hover, Some(fill)), Look { edge: theme.text, ..on });
            }
            // A dark fill is still read in white.
            assert_eq!(theme.letter_button(State::Rest, Some(Color32::from_rgb(0x20, 0x30, 0x90))).ink, Color32::WHITE);
            assert_eq!(theme.icon_button(State::Rest, None), Look::new(Color32::TRANSPARENT, theme.dim));
            assert_eq!(theme.icon_button(State::Rest, Some(theme.accent)).ink, theme.accent);
            assert_eq!(theme.icon_button(State::NotNow, None).ink, theme.dim.gamma_multiply(NOT_NOW));
            // A word that is on is its colour over a tint, as the design page's mock has it.
            let word = theme.text_button(State::Rest, Some(theme.accent));
            assert_eq!((word.fill, word.ink), (theme.accent.gamma_multiply(ON_TINT), theme.accent));
            assert_eq!(theme.text_button(State::Rest, None), Look::new(theme.button, theme.dim));
        }
    }

    #[test]
    fn a_header_s_button_is_quiet_at_rest_and_lined_under_the_pointer_and_a_group_rests_on_a_faint_ground() {
        let theme = crate::theme::builtin("dark").unwrap();
        assert_eq!(theme.head_button(State::Rest, false, false), Look::new(Color32::TRANSPARENT, theme.faint));
        assert_eq!(theme.head_button(State::Rest, false, true).ink, theme.dim);
        assert_eq!(theme.head_button(State::Rest, true, false), Look::new(theme.button, theme.text));
        assert_eq!(theme.head_button(State::Hover, false, false), Look { fill: theme.button, ink: theme.text, edge: theme.dim });
        assert_eq!(theme.head_group(false), Look::new(theme.button_faint, theme.dim));
        let lifted = theme.head_group(true);
        assert_eq!((lifted.ink, lifted.edge), (theme.text, theme.dim));
        assert_eq!(lifted.fill, theme.text.gamma_multiply(GROUP_LIFT));
    }
}
