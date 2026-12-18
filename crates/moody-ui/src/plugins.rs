//! The window's side of plug-ins. The host (`moody_plugins::Plugins`) does the work; here it
//! is started, run each frame, has its states written into the document before an action
//! or a save, and offers its effects in the palette, one line each, which run `fx.add`.
//!
//! A plug-in's editor opens in a window of its own (`open_plugin_editor`). While one is
//! open the window keeps ticking for the editors' timers, and Space that an editor does not
//! use plays or stops, as it does here.

use crate::app::App;
use crate::commands::Entry;
use crate::keymap::Chord;
use eframe::egui;
use moody_core::Context;
use moody_model::{FxId, Project, TrackId};
use moody_plugins::{Plugins, ScanConfig};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the id of a palette line that adds an effect starts with; the effect's key follows.
pub(crate) const EFFECT: &str = "effect:";

/// How often the window draws while plug-ins load and wait for their workers: enough for a
/// calm loading mark, little work.
const LOADING_FRAME: Duration = Duration::from_millis(100);

/// The host, with the scan of `dirs` starting in the background and its cache in
/// `cache_dir`, beside the peaks.
pub(crate) fn start(dirs: Vec<PathBuf>, cache_dir: &Path) -> Plugins {
    Plugins::new(ScanConfig::new(dirs, cache_dir))
}

/// "Test Gain — Bass": the plug-in in slot `fx` and the track whose chain holds it.
fn editor_title(project: &Project, fx: FxId) -> Option<String> {
    let master = project.props.master.fx.iter().find(|s| s.id == fx).map(|s| (s, "Master"));
    let tracks = project.tracks_flat();
    let mut on_track = tracks.iter().filter_map(|(t, _)| Some((t.props.fx.iter().find(|s| s.id == fx)?, &*t.props.name)));
    let (slot, owner) = master.or_else(|| on_track.next())?;
    Some(format!("{} — {owner}", slot.kind.name()))
}

/// `text` for as long as the process runs, kept once: the palette's lines are `'static`,
/// and the effects are few and change only with a scan.
pub(crate) fn keep(text: String) -> &'static str {
    static KEPT: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let kept = kept.get_or_insert_with(HashSet::new);
    if let Some(text) = kept.get(text.as_str()) {
        return text;
    }
    let text: &'static str = Box::leak(text.into_boxed_str());
    kept.insert(text);
    text
}

impl App {
    /// The plug-ins: what can be added, the running ones' parameters, whether a slot's is
    /// missing.
    pub fn plugins(&self) -> &Plugins {
        &self.plugins
    }

    pub fn plugins_mut(&mut self) -> &mut Plugins {
        &mut self.plugins
    }

    /// Each frame, after the engine's tick: once, though the frame syncs at its start and
    /// again at its end (and egui may run a pass twice), as each tick may run a phase of a
    /// load, and two in one frame would hold it for both.
    pub(crate) fn tick_plugins(&mut self, ctx: &egui::Context) {
        let frame = ctx.cumulative_frame_nr();
        if self.plugins_frame.replace(frame) == Some(frame) {
            return;
        }
        if !self.plugins.has_waker() {
            let ctx = ctx.clone();
            self.plugins.set_waker(Arc::new(move || ctx.request_repaint()));
        }
        // The editors of plug-ins in helper processes float above every app's windows, so the
        // host takes them off the screen while Moody (and every helper) is in the background.
        // The app's own word where there is one: the window is not focused under a dialog.
        // Elsewhere, a window of Moody's has the keys: the main one, or a panel's last frame.
        let active = moody_plugins::app_is_active().unwrap_or_else(|| ctx.input(|i| i.focused) || self.out.focused);
        self.plugins.set_app_active(active);
        self.in_front = self.plugins.ours_active();
        self.plugins.set_render_settle(Duration::from_secs_f64(self.settings.num("plugin_settle")));
        let messages = self.plugins.tick(&mut self.session, &mut self.engine);
        self.reopen_editors();
        if let Some(last) = messages.into_iter().last() {
            self.message = last;
        }
        // What plain Space does here, it does from an editor that did not use it.
        for _ in 0..self.plugins.take_editor_space() {
            let space = Chord::of(egui::Modifiers::NONE, egui::Key::Space);
            if let Some(bind) = self.keymap.lookup(space, Context::Timeline).cloned() {
                self.run_command(&bind.action, bind.args);
            }
        }
        // A press on the bypass switch of an editor's bar does what the switch in the mixer does.
        for fx in self.plugins.take_editor_bypasses() {
            self.act("fx.toggle_bypass", json!({ "fx": fx.to_string() }));
        }
        // What was chosen under an editor bar's name takes the plug-in's place; the new
        // one's editor or window opens where the old one's was (`follow_replaced`).
        for (fx, kind) in self.plugins.take_editor_replaces() {
            self.act("fx.replace", json!({ "fx": fx.to_string(), "kind": kind }));
        }
        for (fx, _) in self.plugins.open_editors() {
            self.tell_editor_bar(fx);
        }
        // A track whose fx has a window open answers at once: the engine plays it live
        // rather than rendering it ahead (ARCHITECTURE §7).
        let open: Vec<moody_model::FxId> =
            self.plugins.open_editors().into_iter().map(|(fx, _)| fx).chain(self.fx_windows()).collect();
        let live = self.session.project().all_tracks().into_iter().filter(|t| t.props.fx.iter().any(|f| open.contains(&f.id)));
        self.engine.set_live_tracks(live.map(|t| t.id).collect());
        // And a key with ⌘ that an editor in a helper did not use does what it does here: a
        // helper has no menu bar or keymap for it to reach.
        for key in self.plugins.take_editor_keys() {
            if let Ok(chord) = Chord::parse(&key)
                && let Some(bind) = self.keymap.lookup(chord, Context::Timeline).cloned()
            {
                self.run_command(&bind.action, bind.args);
            }
        }
        // ⌘` from a window of Moody's or from an editor in a helper.
        #[cfg(target_os = "macos")]
        self.cycle_windows();
        #[cfg(not(target_os = "macos"))]
        self.plugins.take_editor_cycles();
        if let Some(wait) = self.plugins.editor_wake() {
            ctx.request_repaint_after(wait);
        }
        // A load moves on a phase a frame, so the window comes round at once while one has
        // work here; while it waits for its worker (which wakes the window when done), often
        // enough for the loading marks to turn.
        if self.plugins.load_due() {
            ctx.request_repaint();
        } else if self.plugins.loading().is_some() {
            ctx.request_repaint_after(LOADING_FRAME);
        }
        // Renders move on here, once a frame, after the playing plug-ins had their phase.
        self.tick_renders(ctx);
        self.tick_freezes(ctx);
        self.tick_in_place(ctx);
        self.tick_flatten(ctx);
    }

    /// Opens the editor of the plug-in in slot `fx` in a window of its own, titled with the
    /// plug-in and its track, or brings it to the front when it is open. False when the
    /// plug-in has no editor or does not run; one that fails to open says why in the status
    /// line.
    pub fn open_plugin_editor(&mut self, fx: FxId) -> bool {
        self.try_open_editor(fx).unwrap_or_else(|e| {
            self.message = e;
            false
        })
    }

    /// `open_plugin_editor`, with why it failed to open as the error: that it is still
    /// loading, say.
    fn try_open_editor(&mut self, fx: FxId) -> Result<bool, String> {
        if !self.plugins.is_running(fx) && !self.plugins.is_loading(fx) {
            return Ok(false);
        }
        let title = editor_title(self.session.project(), fx).unwrap_or_else(|| "Plug-in".into());
        self.tell_editor_bar(fx);
        self.plugins.open_editor(fx, &title)
    }

    /// What the host bar over the editor of `fx` shows: as a built-in's window's bar, the
    /// switch, the fx's name and the track it is on as a chip with its colour (the system's
    /// light closes it), in the theme's colours.
    fn tell_editor_bar(&mut self, fx: FxId) {
        let Some((chain, slot)) = self.find_fx(fx) else { return };
        let t = &self.theme;
        let rgba = |c: egui::Color32| c.to_srgba_unmultiplied();
        let bar = moody_plugins::EditorBar {
            name: crate::mixer::fx_title(self, fx).unwrap_or_else(|| slot.kind.name().to_string()),
            track: self.fx_place_name(chain, fx),
            colour: self.fx_place_colour(chain).map(rgba),
            chip: rgba(t.button),
            works: !slot.bypass,
            // The main window's title bar's ground, so the two frames match.
            ground: rgba(t.panel),
            text: rgba(t.text),
            dim: rgba(t.dim),
            on: rgba(t.meter),
            replace: self.bar_replacements(fx),
        };
        self.plugins.set_editor_bar(fx, &bar);
    }

    /// What the menu under an editor bar's name offers to take the place of `fx`: what the
    /// field under a built-in window's name offers, the one in place marked.
    fn bar_replacements(&self, fx: FxId) -> Vec<moody_plugins::BarChoice> {
        let choices = self.choices("fx.replace", "kind", &json!({ "fx": fx.to_string() })).unwrap_or_default();
        let choice = |c: crate::palette::Choice| {
            let current = c.note == crate::replacelist::IN_PLACE;
            moody_plugins::BarChoice {
                title: c.title,
                note: if current { String::new() } else { c.note },
                value: c.value,
                current,
            }
        };
        choices.into_iter().map(choice).collect()
    }

    /// Before an action runs or the project is saved: what the plug-ins hold now goes into
    /// the document, so that a duplicate, a copy or the file has it.
    pub(crate) fn store_plugin_states(&mut self) {
        self.plugins.store_states(&mut self.session);
    }

    /// A palette line for every effect there is to add: "Add Test Gain (Moody, VST3)", or
    /// "Add Utility (Moody)" for one of Moody's own.
    pub(crate) fn effect_entries(&self) -> Vec<Entry> {
        let enabled = !self.session.view().selection.tracks.is_empty();
        self.plugins
            .effects()
            .into_iter()
            .map(|e| Entry {
                id: keep(format!("{EFFECT}{}", e.key)),
                title: keep(match e.format {
                    Some(format) => format!("Add {} ({}, {})", e.name, e.vendor, format.title()),
                    None => format!("Add {} ({})", e.name, e.vendor),
                }),
                also: keep(format!("fx, effect, plug-in, insert, {}", e.vendor)),
                params: &[],
                enabled,
                via: None,
            })
            .collect()
    }

    /// The slot of the instrument the track plays, a plug-in or a Modular: the first of its
    /// chain.
    pub(crate) fn instrument_of(&self, track: TrackId) -> Option<FxId> {
        let installed = self.session.installed();
        let slots = &self.session.project().track(track)?.props.fx;
        let plays = |slot: &&moody_model::FxSlot| match &slot.kind {
            moody_model::FxKind::Plugin { format, id, .. } => {
                installed.iter().any(|p| p.format == *format && p.id == *id && p.instrument)
            }
            moody_model::FxKind::Builtin { .. } => is_own_instrument(slot),
        };
        slots.iter().find(plays).map(|slot| slot.id)
    }

    /// `track.open_instrument`: the window of the instrument of the track named, or of the
    /// first selected track that has one.
    pub(crate) fn open_instrument(&mut self, args: &Value) {
        let named = args.get("track").and_then(Value::as_str).filter(|t| !t.is_empty()).and_then(|t| t.parse().ok());
        let fx = match named {
            Some(track) => self.instrument_of(track),
            None => {
                let selected = &self.session.view().selection.tracks;
                let project = self.session.project();
                let flat = project.tracks_flat();
                flat.iter().filter(|(t, _)| selected.contains(&t.id)).find_map(|(t, _)| self.instrument_of(t.id))
            }
        };
        match fx {
            Some(fx) => self.open_fx_window(fx),
            None => self.message = "select a track with an instrument plug-in".into(),
        }
    }

    /// Whether the window of `track`'s instrument is open: its header's button is lit.
    pub(crate) fn instrument_open(&self, track: TrackId) -> bool {
        self.instrument_of(track).is_some_and(|fx| {
            self.plugins.with_handle(fx, |h| h.editor_is_open()) == Some(true) || self.fx_windows().contains(&fx)
        })
    }

    /// Opens the plug-in's editor, or says why it did not open.
    pub(crate) fn open_editor_of(&mut self, fx: FxId) {
        match self.try_open_editor(fx) {
            Ok(true) => {}
            Ok(false) => {
                let name = crate::mixer::fx_title(self, fx).unwrap_or_else(|| "the plug-in".into());
                self.message = format!("“{name}” has no editor window to open");
            }
            Err(e) => self.message = e,
        }
    }

    /// Runs a palette line of `effect_entries`; false when `id` is not one.
    pub(crate) fn add_effect(&mut self, id: &str) -> bool {
        let Some(kind) = id.strip_prefix(EFFECT) else { return false };
        self.act("fx.add", json!({ "kind": kind }));
        true
    }
}

/// Whether a slot is one of Moody's own instruments: a Modular, a Drum machine, a Sampler.
pub(crate) fn is_own_instrument(slot: &moody_model::FxSlot) -> bool {
    is_modular(slot) || moody_core::drums::is_drums(slot) || moody_core::drums::is_sampler(slot) || is_piano(slot)
}

/// Whether a slot is the built-in Piano.
pub(crate) fn is_piano(slot: &moody_model::FxSlot) -> bool {
    matches!(&slot.kind, moody_model::FxKind::Builtin { name, .. } if name == "piano")
}

/// Whether a slot is a Modular: a pedal board that takes notes.
pub(crate) fn is_modular(slot: &moody_model::FxSlot) -> bool {
    moody_core::board::is_board(slot) && slot.board.as_ref().is_some_and(|b| b.takes_notes())
}
