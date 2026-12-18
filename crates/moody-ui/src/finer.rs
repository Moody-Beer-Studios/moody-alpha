//! A drag that `⇧` makes finer, read every frame. When `⇧` is pressed or let go mid-drag,
//! what was dragged so far is kept and only what follows goes at the new rate, so the value
//! goes on from where it is instead of jumping to what the whole drag would be at that rate.

use eframe::egui::{Pos2, Vec2};

/// How far a fine drag goes against a plain one, where a value has no rate of its own.
pub(crate) const FINE: f32 = 0.1;

/// Follows one drag from its press.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Finer {
    /// Where the pointer was when the rate last changed, and what was dragged before then,
    /// at the rate it went.
    from: Pos2,
    kept: Vec2,
    fine: bool,
}

impl Finer {
    pub(crate) fn new(at: Pos2, fine: bool) -> Self {
        Finer { from: at, kept: Vec2::ZERO, fine }
    }

    /// How far the pointer at `p` has dragged from the press, at the plain rate: the part
    /// dragged while `fine` counts `ratio` as far. A drag that reads it in place of the
    /// pointer's own way from the press is finer while `⇧` is held and never jumps.
    pub(crate) fn moved(&mut self, p: Pos2, fine: bool, ratio: f32) -> Vec2 {
        let rate = |fine: bool| if fine { ratio } else { 1.0 };
        if fine != self.fine {
            self.kept += (p - self.from) * rate(self.fine);
            (self.from, self.fine) = (p, fine);
        }
        self.kept + (p - self.from) * rate(fine)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    #[test]
    fn what_was_dragged_before_shift_changed_stays_and_the_rest_goes_at_the_new_rate() {
        let mut f = Finer::new(pos2(0.0, 100.0), false);
        assert_eq!(f.moved(pos2(0.0, 90.0), false, FINE), vec2(0.0, -10.0));
        // ⇧ pressed where the pointer is: no jump.
        assert_eq!(f.moved(pos2(0.0, 90.0), true, FINE), vec2(0.0, -10.0));
        assert_eq!(f.moved(pos2(20.0, 50.0), true, FINE), vec2(2.0, -14.0));
        // Let go: no jump either, and on at the plain rate.
        assert_eq!(f.moved(pos2(20.0, 50.0), false, FINE), vec2(2.0, -14.0));
        assert_eq!(f.moved(pos2(20.0, 40.0), false, FINE), vec2(2.0, -24.0));
    }

    #[test]
    fn shift_held_from_the_press_makes_the_whole_drag_finer() {
        let mut f = Finer::new(pos2(10.0, 10.0), true);
        assert_eq!(f.moved(pos2(10.0, 60.0), true, 0.2), vec2(0.0, 10.0));
    }
}
