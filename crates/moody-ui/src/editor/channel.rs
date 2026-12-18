//! One MIDI channel at a time (the design page's `channels`): the channel button in the
//! Editor's line chooses which channel of the item is drawn and edited; the notes of the
//! others are ghosts, grey and faint behind, and nothing takes them but `⌥`-click, which
//! goes to their channel. New notes and events are written on the channel chosen, and the
//! lanes under the notes show its notes' velocities and its events. With All channels
//! everything is edited as one, as before. The channel chosen is kept per item with the view.

use super::Placed;
use crate::app::App;
use crate::context::Target;
use crate::menu::MenuItem;
use crate::palette::Choice;
use moody_model::{Item, ItemId};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The actions: a channel by number or "all", the next and the previous of those the item
/// uses, and whether the other channels are drawn faintly.
pub(crate) const CHANNEL: &str = "editor.channel";
pub(crate) const NEXT: &str = "editor.next_channel";
pub(crate) const PREVIOUS: &str = "editor.previous_channel";
pub(crate) const FAINT: &str = "editor.toggle_channel_ghosts";

/// What each channel of `item` holds, by channel counted from 0: notes and controller events.
pub(crate) fn channels_of(item: &Item) -> BTreeMap<u8, (usize, usize)> {
    let mut out: BTreeMap<u8, (usize, usize)> = BTreeMap::new();
    let Some(midi) = item.midi() else { return out };
    for n in &midi.clip.notes {
        out.entry(n.ch).or_default().0 += 1;
    }
    for c in &midi.clip.controls {
        out.entry(c.ch).or_default().1 += 1;
    }
    out
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// What a channel holds, as its line in the menu says it: "12 notes · 4 events".
fn holds(notes: usize, events: usize) -> String {
    match (notes, events) {
        (n, 0) => plural(n, "note"),
        (0, e) => plural(e, "event"),
        (n, e) => format!("{} · {}", plural(n, "note"), plural(e, "event")),
    }
}

impl App {
    /// The channel the Editor shows of `item`, counted from 0; None for all of them.
    pub(crate) fn editor_channel(&self, item: ItemId) -> Option<u8> {
        self.editor.channels.get(&item).copied()
    }

    /// Whether note `p` is on the channel shown: one that can be taken and edited.
    pub(crate) fn editable(&self, item: ItemId, p: &Placed) -> bool {
        p.heard && self.editor_channel(item).is_none_or(|ch| p.note.ch == ch)
    }

    /// The channel argument of a note or an event written now, counted from 1.
    pub(crate) fn writing_channel(&self, item: ItemId) -> u8 {
        self.editor_channel(item).unwrap_or(0) + 1
    }

    /// What the channel button says.
    pub(crate) fn channel_text(&self, item: ItemId) -> String {
        match self.editor_channel(item) {
            Some(ch) => format!("Channel {}", ch + 1),
            None => "All channels".into(),
        }
    }

    /// The notes of `item` a select-all or a Quantize of all takes: every heard one on the
    /// channel shown. None while all are shown, for "all".
    pub(crate) fn channel_notes(&self, item: &Item) -> Option<Vec<usize>> {
        self.editor_channel(item.id)?;
        Some(self.placed_notes(item).iter().filter(|p| self.editable(item.id, p)).map(|p| p.index).collect())
    }

    /// Opens the channel button's menu under `button`.
    pub(crate) fn open_channel_menu(&mut self, button: eframe::egui::Rect) {
        self.open_context_on(eframe::egui::pos2(button.left(), button.bottom() + 2.0), Target::EditorChannel);
    }

    /// The channel button's menu: All channels, the channels the item uses with what each
    /// holds, Other channel…; then moving the selected notes, and the ghosts on or off.
    pub(crate) fn channel_lines(&self) -> Vec<(MenuItem, Value)> {
        let Some(item) = self.editor_item().and_then(|id| self.session.project().item(id)).map(|p| p.item.clone()) else {
            return Vec::new();
        };
        let chosen = self.editor_channel(item.id);
        let tick = |on: bool, title: String| if on { format!("✓ {title}") } else { title };
        let line = |id: &'static str, title: String, shortcut: Option<String>, enabled: bool, args: Value| {
            (MenuItem::Action { id, title, shortcut, enabled }, args)
        };
        let mut lines =
            vec![line(CHANNEL, tick(chosen.is_none(), "All channels".into()), None, true, json!({ "channel": "all" }))];
        let used = channels_of(&item);
        for (ch, (notes, events)) in &used {
            let title = tick(chosen == Some(*ch), format!("Channel {}", ch + 1));
            lines.push(line(CHANNEL, title, Some(holds(*notes, *events)), true, json!({ "channel": (ch + 1).to_string() })));
        }
        if let Some(ch) = chosen.filter(|ch| !used.contains_key(ch)) {
            lines.push(line(CHANNEL, tick(true, format!("Channel {}", ch + 1)), Some("empty".into()), true, Value::Null));
        }
        lines.push(line(CHANNEL, "Other channel…".into(), None, true, Value::Null));
        lines.push((MenuItem::Separator, Value::Null));
        let selected = self.session.view().selection.notes.iter().any(|(i, _)| *i == item.id);
        let args = json!({ "item": item.id.to_string() });
        lines.push(line("note.set_channel", "Set channel of the selection…".into(), None, selected, args));
        let faint = tick(self.editor.channel_ghosts, "Show the other channels faintly".into());
        lines.push(line(FAINT, faint, None, chosen.is_some(), Value::Null));
        lines
    }

    /// The channel's actions, on the Editor's item.
    pub(crate) fn channel_command(&mut self, id: &str, args: &Value) {
        if id == FAINT {
            self.editor.channel_ghosts = !self.editor.channel_ghosts;
            self.message = match self.editor.channel_ghosts {
                true => "The other channels' notes are shown faintly".into(),
                false => "Only the channel shown has its notes drawn".into(),
            };
            return;
        }
        let Some(item) = self.editor_item().and_then(|id| self.session.project().item(id)).map(|p| p.item.clone()) else {
            self.message = "the Editor has no MIDI item to choose a channel of".into();
            return;
        };
        let to = match id {
            CHANNEL => {
                let text = match args.get("channel") {
                    Some(Value::String(s)) => s.trim().to_lowercase(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ => String::new(),
                };
                match text.as_str() {
                    "all" | "" | "0" => None,
                    n => match n.parse::<u8>() {
                        Ok(n) if (1..=16).contains(&n) => Some(n - 1),
                        _ => {
                            self.message = format!("“{text}” is no channel: all, or 1 to 16");
                            return;
                        }
                    },
                }
            }
            // Through the channels the item uses, with All at either end.
            _ => {
                let mut order: Vec<Option<u8>> = vec![None];
                order.extend(channels_of(&item).into_keys().map(Some));
                if let Some(ch) = self.editor_channel(item.id).filter(|ch| !order.contains(&Some(*ch))) {
                    order.push(Some(ch));
                    order.sort();
                }
                let at = order.iter().position(|c| *c == self.editor_channel(item.id)).unwrap_or(0);
                let n = order.len();
                order[if id == NEXT { (at + 1) % n } else { (at + n - 1) % n }]
            }
        };
        self.show_channel(item.id, to);
    }

    /// Shows channel `to` of `item` (None: all). The notes of other channels are let go of:
    /// they cannot be edited from here.
    pub(crate) fn show_channel(&mut self, item: ItemId, to: Option<u8>) {
        match to {
            Some(ch) => _ = self.editor.channels.insert(item, ch),
            None => _ = self.editor.channels.remove(&item),
        }
        if let (Some(ch), Some(clip)) =
            (to, self.session.project().item(item).and_then(|p| p.item.midi()).map(|m| m.clip.clone()))
        {
            let selection = &mut self.session.view_mut().selection;
            selection.notes.retain(|(i, n)| *i != item || clip.notes.get(*n).is_some_and(|note| note.ch == ch));
            selection.controls.retain(|(i, n)| *i != item || clip.controls.get(*n).is_some_and(|c| c.ch == ch));
        }
        self.message = match to {
            Some(ch) => format!("Channel {}: the other channels' notes cannot be edited until All channels", ch + 1),
            None => "All channels".into(),
        };
    }

    /// What the palette offers for `editor.channel`: All, the channels the item uses with
    /// what they hold, then the others.
    pub(crate) fn channel_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        // `note.set_channel` takes a number, which the palette's field asks for.
        if (id, param) != (CHANNEL, "channel") {
            return None;
        }
        let used = self.editor_item().and_then(|id| self.session.project().item(id)).map(|p| channels_of(p.item));
        let used = used.unwrap_or_default();
        let mut out = vec![Choice::new("All channels", "all")];
        let mut chs: Vec<u8> = (0..16).collect();
        chs.sort_by_key(|ch| !used.contains_key(ch));
        for ch in chs {
            let choice = Choice::new(format!("Channel {}", ch + 1), (ch + 1).to_string());
            out.push(match used.get(&ch) {
                Some((n, e)) => choice.noted(&holds(*n, *e)),
                None => choice,
            });
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_channel_says_what_it_holds() {
        assert_eq!(holds(12, 4), "12 notes · 4 events");
        assert_eq!(holds(1, 0), "1 note");
        assert_eq!(holds(0, 3), "3 events");
    }
}
