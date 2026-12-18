//! The text of a one-line field that is edited in place: the palette's search and
//! arguments, a track name, a value typed into a lane. A caret that moves, and one
//! selection: all of the text, or none. A field opened on an existing value starts with
//! it all selected, so typing replaces it and an arrow key keeps it.

use std::cell::Cell;

use eframe::egui::{Align2, Color32, FontId, Key, Modifiers, Painter, Pos2, Stroke, pos2, vec2};

#[derive(Clone, Debug, Default)]
pub(crate) struct TextField {
    text: String,
    /// A byte offset on a character boundary.
    caret: usize,
    /// All of the text is selected; the caret is then at its end.
    selected: bool,
    /// How far the text is drawn left of where it starts, so that text longer than the
    /// box keeps the caret in sight. Kept from frame to frame so that the view moves only
    /// when the caret leaves it.
    scroll: Cell<f32>,
}

/// Room kept right of the caret, so it is not drawn on the box's edge.
const CARET_ROOM: f32 = 3.0;

/// What an event did to a field with the keys (`TextField::feed`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Typed {
    /// Text went in, or the caret or the selection moved.
    Edited,
    Enter,
    Escape,
    /// Not the field's: another key, or not a key.
    Nothing,
}

impl PartialEq for TextField {
    /// Where the view is scrolled is not part of what was typed.
    fn eq(&self, other: &Self) -> bool {
        (&self.text, self.caret, self.selected) == (&other.text, other.caret, other.selected)
    }
}

pub(crate) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl TextField {
    /// A field holding `text`, with the caret after it.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self { caret: text.len(), text, selected: false, scroll: Cell::new(0.0) }
    }

    /// A field holding `text`, all of it selected.
    pub fn selected(text: impl Into<String>) -> Self {
        Self { selected: true, ..Self::new(text) }
    }

    pub fn is_selected(&self) -> bool {
        self.selected
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Where the caret is, as a byte offset into `text`.
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// The same field with each character a dot, the caret where it was: a key typed in.
    pub fn masked(&self) -> Self {
        let dots = |text: &str| "•".repeat(text.chars().count());
        Self {
            text: dots(&self.text),
            caret: dots(&self.text[..self.caret]).len(),
            selected: self.selected,
            scroll: self.scroll.clone(),
        }
    }

    /// Typed or pasted text goes in at the caret. Control characters are left out.
    pub fn insert(&mut self, text: &str) {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if self.selected && !text.is_empty() {
            self.remove(0, self.text.len());
        }
        self.selected = false;
        self.text.insert_str(self.caret, &text);
        self.caret += text.len();
    }

    /// A line break at the caret, for a box of several lines (`kit::form::text_box`).
    pub fn break_line(&mut self) {
        if self.selected {
            self.remove(0, self.text.len());
        }
        self.selected = false;
        self.text.insert(self.caret, '\n');
        self.caret += 1;
    }

    /// What lies between `from` and the caret becomes `with`, the caret after it.
    pub fn replace_before(&mut self, from: usize, with: &str) {
        self.text.replace_range(from..self.caret, with);
        self.caret = from + with.len();
        self.selected = false;
    }

    fn before(&self) -> usize {
        self.text[..self.caret].char_indices().next_back().map_or(0, |(at, _)| at)
    }

    fn after(&self) -> usize {
        self.text[self.caret..].chars().next().map_or(self.caret, |c| self.caret + c.len_utf8())
    }

    /// The start of the word before the caret: spaces and punctuation are passed first.
    fn word_before(&self) -> usize {
        let head = &self.text[..self.caret];
        let word = head.trim_end_matches(|c| !is_word(c));
        word.trim_end_matches(is_word).len()
    }

    /// The end of the word after the caret.
    fn word_after(&self) -> usize {
        let tail = &self.text[self.caret..];
        let rest = tail.trim_start_matches(|c| !is_word(c));
        let rest = rest.trim_start_matches(is_word);
        self.text.len() - rest.len()
    }

    fn remove(&mut self, from: usize, to: usize) {
        self.text.replace_range(from..to, "");
        self.caret = from;
        self.selected = false;
    }

    /// Edits or moves for a key: arrows, Home and End (⌥ by word, ⌘ to the ends), Backspace
    /// and Delete (⌥ a word, ⌘Backspace to the start). Returns whether the key was one of
    /// these.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        let len = self.text.len();
        if self.selected {
            match key {
                Key::Backspace | Key::Delete => self.remove(0, len),
                Key::ArrowLeft | Key::Home => (self.caret, self.selected) = (0, false),
                Key::ArrowRight | Key::End => self.selected = false,
                Key::A if modifiers.command => {}
                _ => return false,
            }
            return true;
        }
        match key {
            Key::A if modifiers.command => (self.caret, self.selected) = (len, true),
            Key::ArrowLeft if modifiers.command => self.caret = 0,
            Key::ArrowRight if modifiers.command => self.caret = len,
            Key::ArrowLeft if modifiers.alt => self.caret = self.word_before(),
            Key::ArrowRight if modifiers.alt => self.caret = self.word_after(),
            Key::ArrowLeft => self.caret = self.before(),
            Key::ArrowRight => self.caret = self.after(),
            Key::Home => self.caret = 0,
            Key::End => self.caret = len,
            Key::Backspace if modifiers.command => self.remove(0, self.caret),
            Key::Backspace if modifiers.alt => self.remove(self.word_before(), self.caret),
            Key::Backspace => self.remove(self.before(), self.caret),
            Key::Delete if modifiers.command => self.remove(self.caret, len),
            Key::Delete if modifiers.alt => self.remove(self.caret, self.word_after()),
            Key::Delete => self.remove(self.caret, self.after()),
            _ => return false,
        }
        true
    }

    /// Takes a frame's event while the field has the keys: text and the editing keys go
    /// into it, and Enter and Escape are said back for the field's owner to end it.
    pub fn feed(&mut self, event: &eframe::egui::Event) -> Typed {
        use eframe::egui::Event;
        match event {
            Event::Text(text) | Event::Paste(text) => {
                self.insert(text);
                Typed::Edited
            }
            Event::Key { key, physical_key, pressed: true, modifiers, .. } => match physical_key.unwrap_or(*key) {
                Key::Enter => Typed::Enter,
                Key::Escape => Typed::Escape,
                key if self.key(key, *modifiers) => Typed::Edited,
                _ => Typed::Nothing,
            },
            _ => Typed::Nothing,
        }
    }

    /// Draws the text with its left edge middle at `at`, and the caret, or the selection
    /// in `select` behind the text. Text running past the painter's clip is scrolled left
    /// as far as keeps the caret inside it.
    pub fn paint(&self, painter: &Painter, at: Pos2, font: FontId, text: Color32, caret: Color32, select: Color32) {
        let at = at - vec2(self.scrolled(painter, at, &font), 0.0);
        if let Some(rect) = self.selection_rect(painter, at, &font) {
            painter.rect_filled(rect, 2.0, select);
        }
        painter.text(at, Align2::LEFT_CENTER, &self.text, font.clone(), text);
        if self.selected {
            return;
        }
        let x = at.x + self.caret_offset(painter, &font) + 1.0;
        let half = font.size * 0.6;
        painter.line_segment([pos2(x, at.y - half), pos2(x, at.y + half)], Stroke::new(1.0, caret));
    }

    /// How far left the text is drawn for the caret to stay between `at` and the right of
    /// the painter's clip: the view moves only when the caret would leave it, and never
    /// leaves room after the text's end that the text could fill.
    fn scrolled(&self, painter: &Painter, at: Pos2, font: &FontId) -> f32 {
        let room = painter.clip_rect().right() - CARET_ROOM - at.x;
        if room <= 0.0 || self.text.is_empty() {
            self.scroll.set(0.0);
            return 0.0;
        }
        let width = painter.layout_no_wrap(self.text.clone(), font.clone(), Color32::WHITE).size().x;
        let caret = self.caret_offset(painter, font);
        let mut scroll = self.scroll.get().clamp(caret - room, caret);
        scroll = scroll.min(width - room).max(0.0);
        self.scroll.set(scroll);
        scroll
    }

    /// Where the selection is drawn, if there is one: the text and a little around it.
    pub fn selection_rect(&self, painter: &Painter, at: Pos2, font: &FontId) -> Option<eframe::egui::Rect> {
        if !self.selected || self.text.is_empty() {
            return None;
        }
        let width = self.caret_offset(painter, font);
        let half = font.size * 0.75;
        Some(eframe::egui::Rect::from_min_max(pos2(at.x - 1.0, at.y - half), pos2(at.x + width + 1.0, at.y + half)))
    }

    /// How far right of the start of the text the caret is drawn.
    pub fn caret_offset(&self, painter: &Painter, font: &FontId) -> f32 {
        if self.caret == 0 {
            return 0.0;
        }
        painter.layout_no_wrap(self.text[..self.caret].to_string(), font.clone(), eframe::egui::Color32::WHITE).size().x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers::NONE;
    const ALT: Modifiers = Modifiers { alt: true, ..Modifiers::NONE };
    const CMD: Modifiers = Modifiers { command: true, mac_cmd: true, ..Modifiers::NONE };

    fn press(key: Key) -> eframe::egui::Event {
        eframe::egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: NONE }
    }

    #[test]
    fn a_field_fed_events_takes_text_and_editing_keys_and_says_enter_and_escape_back() {
        let mut field = TextField::new("ab");
        assert_eq!(field.feed(&eframe::egui::Event::Text("c".into())), Typed::Edited);
        assert_eq!(field.feed(&eframe::egui::Event::Paste("d".into())), Typed::Edited);
        assert_eq!(field.feed(&press(Key::Backspace)), Typed::Edited);
        assert_eq!(field.text(), "abc");
        assert_eq!(field.feed(&press(Key::Enter)), Typed::Enter);
        assert_eq!(field.feed(&press(Key::Escape)), Typed::Escape);
        assert_eq!(field.feed(&press(Key::F1)), Typed::Nothing);
        let released =
            eframe::egui::Event::Key { key: Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: NONE };
        assert_eq!(field.feed(&released), Typed::Nothing);
        assert_eq!(field.text(), "abc");
    }

    fn at(text: &str, caret: usize) -> TextField {
        TextField { text: text.into(), caret, selected: false, ..TextField::default() }
    }

    #[test]
    fn typing_goes_in_at_the_caret_and_the_caret_follows() {
        let mut f = TextField::new("ac");
        f.key(Key::ArrowLeft, NONE);
        f.insert("b");
        assert_eq!((f.text(), f.caret()), ("abc", 2));
        f.insert("xy\n");
        assert_eq!((f.text(), f.caret()), ("abxyc", 4));
    }

    #[test]
    fn arrows_stop_at_the_ends_and_step_over_whole_characters() {
        let mut f = TextField::new("aé");
        f.key(Key::ArrowLeft, NONE);
        assert_eq!(f.caret(), 1);
        f.key(Key::ArrowLeft, NONE);
        f.key(Key::ArrowLeft, NONE);
        assert_eq!(f.caret(), 0);
        f.key(Key::ArrowRight, NONE);
        f.key(Key::ArrowRight, NONE);
        f.key(Key::ArrowRight, NONE);
        assert_eq!(f.caret(), 3);
    }

    #[test]
    fn alt_moves_by_word_and_command_to_the_ends() {
        let mut f = TextField::new("track.move into");
        f.key(Key::ArrowLeft, ALT);
        assert_eq!(f.caret(), 11);
        f.key(Key::ArrowLeft, ALT);
        assert_eq!(f.caret(), 6, "punctuation is passed over");
        f.key(Key::ArrowRight, ALT);
        assert_eq!(f.caret(), 10);
        f.key(Key::ArrowLeft, CMD);
        assert_eq!(f.caret(), 0);
        f.key(Key::ArrowLeft, ALT);
        assert_eq!(f.caret(), 0);
        f.key(Key::ArrowRight, CMD);
        assert_eq!(f.caret(), 15);
        f.key(Key::ArrowRight, ALT);
        assert_eq!(f.caret(), 15);
        f.key(Key::Home, NONE);
        assert_eq!(f.caret(), 0);
        f.key(Key::End, NONE);
        assert_eq!(f.caret(), 15);
    }

    #[test]
    fn backspace_and_delete_work_at_the_caret() {
        let mut f = at("abcd", 2);
        f.key(Key::Backspace, NONE);
        assert_eq!((f.text(), f.caret()), ("acd", 1));
        f.key(Key::Delete, NONE);
        assert_eq!((f.text(), f.caret()), ("ad", 1));
        f.key(Key::Delete, NONE);
        f.key(Key::Delete, NONE);
        assert_eq!((f.text(), f.caret()), ("a", 1));
        f.key(Key::ArrowLeft, NONE);
        f.key(Key::Backspace, NONE);
        assert_eq!((f.text(), f.caret()), ("a", 0));
    }

    #[test]
    fn alt_backspace_deletes_a_word_and_command_deletes_to_the_start() {
        let mut f = at("one two three", 7);
        f.key(Key::Backspace, ALT);
        assert_eq!((f.text(), f.caret()), ("one  three", 4));
        f.key(Key::Delete, ALT);
        assert_eq!((f.text(), f.caret()), ("one ", 4));
        let mut f = at("one two", 4);
        f.key(Key::Backspace, CMD);
        assert_eq!((f.text(), f.caret()), ("two", 0));
        f.key(Key::Delete, CMD);
        assert_eq!((f.text(), f.caret()), ("", 0));
    }

    #[test]
    fn typing_replaces_a_selection_and_so_does_pasting() {
        let mut f = TextField::selected("old");
        f.insert("new");
        assert_eq!((f.text(), f.caret(), f.is_selected()), ("new", 3, false));
        let mut f = TextField::selected("old");
        f.insert("\n");
        assert_eq!(f.text(), "old", "nothing typed keeps the selection and the text");
    }

    #[test]
    fn backspace_and_delete_remove_a_selection() {
        for key in [Key::Backspace, Key::Delete] {
            let mut f = TextField::selected("old");
            f.key(key, NONE);
            assert_eq!((f.text(), f.caret(), f.is_selected()), ("", 0, false));
        }
    }

    #[test]
    fn arrows_deselect_without_losing_text() {
        for (key, caret) in [(Key::ArrowLeft, 0), (Key::Home, 0), (Key::ArrowRight, 3), (Key::End, 3)] {
            let mut f = TextField::selected("old");
            assert!(f.key(key, NONE));
            assert_eq!((f.text(), f.caret(), f.is_selected()), ("old", caret, false), "{key:?}");
        }
    }

    #[test]
    fn command_a_selects_all() {
        let mut f = at("old", 1);
        assert!(f.key(Key::A, CMD));
        assert!(f.is_selected());
        f.insert("x");
        assert_eq!(f.text(), "x");
        assert!(!TextField::new("old").is_selected());
    }

    #[test]
    fn keys_that_are_not_editing_are_not_taken() {
        let mut f = TextField::new("x");
        assert!(!f.key(Key::ArrowUp, NONE) && !f.key(Key::Enter, NONE) && !f.key(Key::A, NONE));
        assert!(f.key(Key::ArrowLeft, NONE));
    }
}
