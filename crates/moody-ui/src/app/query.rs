//! What tests and the outside read of the window.

use super::*;

impl App {
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// The session itself, for what reaches it from outside the window: finished
    /// recordings, and tests standing in for them.
    pub fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }

    /// What a built-in shows of itself, as its face reads it: tests check a lit key with it.
    pub fn fx_readout(&self, fx: moody_model::FxId) -> Option<std::sync::Arc<moody_dsp::fx::Readout>> {
        self.engine.fx_readout(fx)
    }

    /// The project's folder, once it has been saved for the first time.
    pub fn store(&self) -> Option<&Store> {
        self.store.as_ref()
    }

    /// Whether this window has the project's lock: it alone changes the project.
    pub(crate) fn holds_lock(&self) -> bool {
        self.lock.is_some()
    }

    /// Why nothing is saved, while another Moody has the project open.
    pub fn read_only(&self) -> Option<String> {
        let held = self.other.as_ref()?;
        let host = if held.host == moody_core::host_name() { String::new() } else { format!(" on {}", held.host) };
        Some(format!("Read-only: open in another Moody (pid {}{host}). File > Open a copy keeps your changes", held.pid))
    }

    /// How many audio files are still being loaded.
    pub fn loading(&self) -> usize {
        self.loader.waiting + self.converting()
    }

    /// How many loaded files are still having their transients and levels found, or the
    /// pitch the Pitch view asked for.
    pub fn analysing(&self) -> usize {
        self.analyser.waiting
    }

    pub fn layout(&self) -> Layout {
        Layout {
            lanes: self.lanes,
            split: self.split_shown,
            ruler: self.ruler_rect(self.lanes),
            inspector_button: self.top.layout.inspector,
            track_list_button: self.top.layout.track_list,
            bar: self.top.layout.clone(),
            sections: self.sections_rect(self.lanes),
            comments: self.comments_rect(self.lanes),
            signatures: self.signatures_rect(self.lanes),
            keys: self.keys_rect(self.lanes),
            tempo: self.tempo_rect(self.lanes),
            lane_eyes: self.lane_eyes(self.lanes),
            hidden_lanes: self.hidden_lanes_rect(self.lanes),
            pps: self.pps,
            scroll_t: self.scroll_t,
            scroll_y: self.scroll_y,
            track_h: self.track_h,
            rows: self.track_rows().iter().map(|r| (r.top, r.h)).collect(),
            sub_h: self.sub_h(),
            rows_height: self.rows_height(),
            range_markers: self.range_markers(self.lanes),
            headers: self.track_rows().iter().map(|r| self.header_layout(self.lanes, r)).collect(),
            routed: self.routing(),
            automation: self.auto_rows(self.lanes),
            automation_adds: self.auto_adds(self.lanes),
            take_rows: self.take_rows(self.lanes),
            foot: self.foot_rect(),
            pinned: self.pinned_layout(),
            editor: self.editor_layout(),
            status: self.status,
            status_mixer: self.status_panels[0],
            status_editor: self.status_panels[1],
            status_output: self.status_audio[0],
            status_input: self.status_audio[1],
            status_load: self.status_audio[2],
            status_capture: self.status_capture,
            status_dropouts: self.status_dropouts,
            status_pieces: self.status_pieces.clone(),
        }
    }

    /// Where the rows of the open input menu are, top to bottom: each channel of the
    /// input device, then the stereo pairs.
    pub fn input_menu(&self) -> Vec<egui::Rect> {
        self.input_menu_rows(self.window).into_iter().map(|(row, _)| row).collect()
    }

    /// The name being edited in a track header, if any.
    pub fn renaming(&self) -> Option<&str> {
        self.rename.as_ref().map(|r| r.text.text())
    }

    /// What in the keymap file could not be used.
    pub fn keymap_problems(&self) -> &[String] {
        &self.keymap.problems
    }

    /// What in the settings file could not be used.
    pub fn settings_problems(&self) -> &[String] {
        &self.settings.problems
    }

    /// What in the layouts file could not be used.
    pub fn layout_problems(&self) -> &[String] {
        &self.layouts.problems
    }

    /// What in the active theme could not be used.
    pub fn theme_problems(&self) -> &[String] {
        &self.theme_problems
    }

    /// The name of the active theme.
    pub fn theme_name(&self) -> &str {
        &self.theme.name
    }

    /// A colour of the active theme as written in a theme file, `#rrggbb`.
    pub fn theme_token(&self, token: &str) -> Option<String> {
        self.theme.token(token)
    }

    /// A setting's value as shown in the palette.
    pub fn setting(&self, key: &str) -> Option<String> {
        self.settings.get(key).map(|value| value.show())
    }

    /// The key that runs a command or action, as shown to the user.
    pub fn shortcut(&self, id: &str) -> Option<String> {
        self.key_label(id)
    }

    /// The last thing the window had to tell the user.
    pub fn message(&self) -> &str {
        &self.message
    }
}
