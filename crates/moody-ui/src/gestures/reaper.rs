//! REAPER's modifiers on drags (the design page's `reaper-mouse`), for whoever chose them with
//! the setting `modifiers`. REAPER's rule is the same nearly everywhere: `⇧` ignores snap, `⌘`
//! copies, `⌥` does the other thing. Moody's: `⌘` against snap, `⌥` copies, `⌃` slips. A press
//! on a place below has its keys turned into Moody's as soon as the place is named
//! (`App::press_on`), so the table and every handler see Moody's keys and there is no second
//! set of lines to keep in step. Everywhere else the keys are as pressed: on empty lanes and
//! the ruler the two programs already agree.

use super::{Place, editor, lanes};
use eframe::egui::Modifiers;

/// Where REAPER's keys are turned into Moody's, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    /// An item: `⇧` → `⌘`, `⌘` → `⌥`, `⌥` → `⌃` (a slip on the body, a stretch on an edge).
    Item,
    /// A note: `⇧` → `⌘`, `⌘` → `⌥`; REAPER's `⌥` edits velocity, which Moody's drag does not.
    Note,
}

/// How the keys of a press on `place` are turned, when they are.
pub(crate) fn turn(place: Place) -> Option<Turn> {
    match place {
        lanes::ITEM_BODY | lanes::ITEM_EDGE => Some(Turn::Item),
        // A ghost is pressed as a note of its item.
        editor::NOTE_BODY | editor::NOTE_END | editor::HIT | editor::ROLL_GHOST | editor::DRUM_GHOST => Some(Turn::Note),
        _ => None,
    }
}

/// REAPER's keys `mods` as Moody's. REAPER's `⌘` is Ctrl off a Mac, where egui says
/// `command` for it; a Mac's `⌃` means nothing on these drags in REAPER and is dropped.
pub(crate) fn to_moody(turn: Turn, mods: Modifiers) -> Modifiers {
    let (shift, cmd, alt) = (mods.shift, mods.command || mods.mac_cmd, mods.alt);
    // The other thing wins and is not snapped, as Moody's slip.
    let other = alt && turn == Turn::Item;
    let unsnapped = shift && !other;
    Modifiers { alt: cmd, ctrl: other, shift: false, mac_cmd: unsnapped, command: unsnapped }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: Modifiers = Modifiers { alt: false, ctrl: false, shift: false, mac_cmd: true, command: true };

    #[test]
    fn reaper_s_keys_become_moody_s_on_an_item_and_a_note() {
        let item = |m| super::super::keys_down(to_moody(Turn::Item, m));
        let note = |m| super::super::keys_down(to_moody(Turn::Note, m));
        use super::super::{ALT, CMD as C, CTRL};
        assert_eq!(item(Modifiers::NONE), 0);
        assert_eq!(item(Modifiers::SHIFT), C, "⇧ is not snapped");
        assert_eq!(item(CMD), ALT, "⌘ copies");
        assert_eq!(item(Modifiers { shift: true, ..CMD }), ALT | C, "⇧⌘ copies, not snapped");
        assert_eq!(item(Modifiers::ALT), CTRL, "⌥ slips");
        assert_eq!(item(Modifiers { alt: true, ..Modifiers::SHIFT }), CTRL, "a slip is never snapped");
        // Ctrl off a Mac is REAPER's ⌘ there.
        assert_eq!(item(Modifiers { ctrl: true, command: true, ..Modifiers::NONE }), ALT);
        assert_eq!(item(Modifiers::CTRL), 0, "a Mac's ⌃ is dropped");
        assert_eq!(note(Modifiers::ALT), 0, "⌥ on a note means nothing to a drag");
        assert_eq!(note(CMD), ALT);
    }

    #[test]
    fn only_items_and_notes_are_turned() {
        assert_eq!(turn(lanes::ITEM_BODY), Some(Turn::Item));
        assert_eq!(turn(editor::NOTE_END), Some(Turn::Note));
        assert_eq!(turn(lanes::EMPTY), None);
        assert_eq!(turn(lanes::FADE), None);
    }
}
