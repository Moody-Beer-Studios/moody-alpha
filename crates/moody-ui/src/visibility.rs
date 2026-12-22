//! Which tracks are shown, as the window offers it (T-8, T-10): a palette line and a View
//! menu line per visibility set, with its key (`⌃1…9`, the set's place); the hidden tracks
//! and the sets to choose from where an action asks for one. The state and the actions are
//! moody-core's (`visibility.rs`); the foot of the track list is `timeline/foot.rs`.

use crate::app::App;
use crate::commands::Entry;
use crate::palette::Choice;
use crate::plugins::keep;
use serde_json::json;

/// The id of the palette line that shows a set: this, then the set's id.
pub(crate) const SET_LINE: &str = "set:";

/// The master's and the monitor's rows under the tracks, as the actions that hide and show
/// them name them, and as they are written.
pub(crate) const ENDS: [(&str, &str); 2] = [("master", "Master"), ("monitor", "Monitor")];

impl App {
    /// Whether the row of `ENDS` with this id is hidden.
    pub(crate) fn end_hidden(&self, id: &str) -> bool {
        let view = self.session.view();
        if id == "monitor" { view.monitor_hidden } else { view.master_hidden }
    }

    /// A line per set of the project, in their order: "Show set “Vocals”".
    pub(crate) fn set_entries(&self) -> Vec<Entry> {
        let project = self.session.project();
        let sets = project.props.sets.iter();
        sets.map(|set| Entry {
            id: keep(format!("{SET_LINE}{}", set.id)),
            title: keep(format!("Show set “{}”", set.name)),
            also: "visibility set, screenset, track view",
            params: &[],
            enabled: true,
            via: None,
        })
        .collect()
    }

    /// Runs a line of `set_entries`; false when `id` is not one.
    pub(crate) fn recall_set_line(&mut self, id: &str) -> bool {
        let Some(set) = id.strip_prefix(SET_LINE) else { return false };
        self.act("set.recall", json!({ "set": set }));
        true
    }

    /// The key of a line of `set_entries`: the one bound to recalling the set by its place.
    pub(crate) fn set_key(&self, id: &str) -> Option<String> {
        let set = id.strip_prefix(SET_LINE)?;
        let project = self.session.project();
        let place = project.props.sets.iter().position(|s| s.id.to_string() == set)? + 1;
        let chord = self.keymap.key_with("set.recall", &json!({ "set": place.to_string() }), moody_core::Context::Timeline)?;
        Some(chord.to_string())
    }

    /// What the palette offers for the set an action names, and the hidden track to show.
    pub(crate) fn visibility_choices(&self, id: &str, param: &str) -> Option<Vec<Choice>> {
        let view = self.session.view();
        let project = self.session.project();
        match (id, param) {
            ("set.recall" | "set.update" | "set.delete" | "set.rename", "set") => {
                let sets = project.props.sets.iter().enumerate();
                let line = |(n, set): (usize, &moody_model::VisibilitySet)| {
                    let shows = format!("{} track{}", set.shown.len(), if set.shown.len() == 1 { "" } else { "s" });
                    let key =
                        self.keymap.key_with("set.recall", &json!({ "set": (n + 1).to_string() }), moody_core::Context::Timeline);
                    let note = key.map_or(shows.clone(), |key| format!("{shows} · {key}"));
                    Choice::new(set.name.clone(), set.id.to_string()).noted(&note)
                };
                Some(sets.map(line).collect())
            }
            ("track.show", "track") => {
                let hidden = view.hidden_tracks(project);
                // A track inside a hidden folder says which: it comes back with the folder.
                let parent_of = |id| project.tracks_flat().into_iter().find(|(t, _)| t.children.iter().any(|c| c.id == id));
                let line = |t: &&moody_model::Track| {
                    let note = parent_of(t.id).map_or(String::new(), |(p, _)| format!("in {}", p.props.name));
                    Choice::new(t.props.name.clone(), t.id.to_string()).noted(&note)
                };
                let ends = ENDS.into_iter().filter(|(id, _)| self.end_hidden(id));
                Some(
                    hidden.iter().map(line).chain(ends.map(|(id, name)| Choice::new(name.to_string(), id.to_string()))).collect(),
                )
            }
            ("track.toggle_hidden", "track") => {
                let out: Vec<_> = view.hidden_tracks(project).iter().map(|t| t.id).collect();
                let flat = project.tracks_flat();
                let line = |(t, _): &(&moody_model::Track, usize)| {
                    let note = if out.contains(&t.id) { "hidden" } else { "" };
                    Choice::new(t.props.name.clone(), t.id.to_string()).noted(note)
                };
                let ends = ENDS.into_iter().map(|(id, name)| {
                    Choice::new(name.to_string(), id.to_string()).noted(if self.end_hidden(id) { "hidden" } else { "" })
                });
                Some(flat.iter().map(line).chain(ends).collect())
            }
            _ => None,
        }
    }
}
