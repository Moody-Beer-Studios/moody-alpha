//! The detail column: the parameters of the fx open beside the strips, a built-in's picture
//! of itself or a plug-in's list, laid out, pressed and drawn.

use super::*;
use crate::gestures::mixer as places;
use crate::gestures::{Kind, Place};
use moody_dsp::fx::drive::Kind as DriveKind;
use moody_dsp::fx::{drums, tuner};
use moody_model::PadSound;

/// A pitch heard less clearly than this is not shown; a note is held this long after the
/// last heard, full for the first part of it and dimmed for the rest, seconds.
const TUNER_CLEAR: f32 = 0.8;
const TUNER_FRESH: f64 = 0.25;
const TUNER_HOLD: f64 = 1.25;
/// How tall a Piano's keys are in its window, the dampers over them and the names under them.
const PIANO_KEYS_H: f32 = 114.0;

/// What an open tuner or gate last showed.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Watch {
    /// The tuner's pitch, smoothed, and when it was last heard.
    hz: f64,
    heard_at: f64,
    /// How much the gate's history had been written.
    written: u64,
}

impl App {
    /// How wide the panel of `fx` is: a built-in with a picture of frequencies wants room.
    pub(super) fn panel_w(&self, fx: FxId) -> f32 {
        match self.find_fx(fx).and_then(|(_, slot)| builtin_name(&slot)) {
            Some(name) => fxview::panel_width(name),
            None => PARAMS_W,
        }
    }

    pub(super) fn params_layout(&self, fx: FxId, rect: Rect) -> ParamsLayout {
        self.params_layout_at(fx, rect, self.mixer.param_scroll, false)
    }

    /// The panel of `fx` in `rect`, its rows scrolled by `scroll`: a window's own, not the
    /// column's. A pedal board's window has its graph above the rows, of the node selected.
    pub(super) fn params_layout_at(&self, fx: FxId, rect: Rect, scroll: f32, windowed: bool) -> ParamsLayout {
        let slot = self.find_fx(fx).map(|(_, slot)| slot);
        let mut layout = ParamsLayout {
            fx,
            rect,
            view: None,
            rows: Vec::new(),
            plugin_rows: Vec::new(),
            headings: Vec::new(),
            list: Rect::NOTHING,
            list_h: 0.0,
            editor: None,
            filter: None,
            to_window: None,
            close: None,
            board: None,
            node: moody_model::board::IN,
            open_board: None,
            pad_tools: Vec::new(),
            pad_picture: None,
            pedals: Vec::new(),
            presets: Vec::new(),
        };
        if windowed && let Some(slot) = slot.as_ref().filter(|s| moody_core::board::is_board(s)) {
            layout.board = Some(self.board_layout(slot, rect));
            layout.node = self.board_node(fx);
        } else if slot.as_ref().is_some_and(moody_core::board::is_board) {
            layout.open_board =
                Some(Rect::from_min_size(pos2(rect.left() + 8.0, rect.top() + PARAMS_HEAD + 2.0), vec2(104.0, 18.0)));
        }
        if slot.as_ref().is_some_and(is_plugin) && self.plugins.is_running(fx) {
            self.plugin_layout(&mut layout, scroll);
        } else if let Some(slot) = &slot {
            self.builtin_layout(&mut layout, slot, scroll, windowed);
        }
        layout
    }

    /// A built-in's picture under the head, and its rows below it, with a heading where
    /// a group of them starts; the rows scroll under the wheel when they do not all fit.
    fn builtin_layout(&self, layout: &mut ParamsLayout, slot: &FxSlot, scroll: f32, windowed: bool) {
        let Some((descs, _, kind)) = panel_params(slot, layout) else { return };
        let rect = layout.rect;
        let mut top = match (&layout.board, layout.open_board) {
            (Some(b), _) => b.head.bottom() + 4.0,
            // A line under Open the board says how a value comes here, while none has.
            (None, Some(_)) if slot.board().exposed.is_empty() => rect.top() + PARAMS_HEAD + TOOLS_H + HINT_H,
            (None, Some(_)) => rect.top() + PARAMS_HEAD + TOOLS_H,
            (None, None) => rect.top() + PARAMS_HEAD,
        };
        let view_h = match layout.board.is_some() || layout.open_board.is_some() {
            true => 0.0,
            false => builtin_name(slot).map_or(0.0, |name| fxview::view_height(name, rect.bottom() - top)),
        };
        let drums = kind == drums::NAME && layout.board.is_none();
        let piano = kind == moody_core::drums::PIANO && layout.board.is_none();
        if piano {
            top = self.piano_face_layout(layout, top, windowed);
        }
        // In its window, a Drum machine's pads are beside the selected pad's values.
        let beside = drums && windowed;
        let mut left = rect.left() + 1.0;
        if beside {
            let w = fxview::panel_width(drums::NAME) - 16.0;
            let view = Rect::from_min_size(pos2(rect.left() + 8.0, top + 4.0), vec2(w, w * 0.78));
            layout.view = Some(view);
            left = view.right() + 8.0;
        } else if view_h > 0.0 {
            let view = Rect::from_min_max(pos2(rect.left() + 8.0, top + 2.0), pos2(rect.right() - 8.0, top + 2.0 + view_h));
            layout.view = Some(view);
            top = view.bottom() + 4.0;
        }
        if drums {
            // The pad's buttons, a row of them across what is left.
            let row = Rect::from_min_max(pos2(left + 7.0, top + 4.0), pos2(rect.right() - 8.0, top + 24.0));
            let w = (row.width() - 4.0 * (PadTool::ALL.len() - 1) as f32) / PadTool::ALL.len() as f32;
            for (n, tool) in PadTool::ALL.into_iter().enumerate() {
                let at = Rect::from_min_size(pos2(row.left() + n as f32 * (w + 4.0), row.top()), vec2(w, row.height()));
                layout.pad_tools.push((tool, at));
            }
            // The selected pad's sound, under its buttons.
            let picture =
                Rect::from_min_max(pos2(row.left(), row.bottom() + 6.0), pos2(row.right(), row.bottom() + 6.0 + PAD_PICTURE_H));
            layout.pad_picture = Some(picture);
            top = picture.bottom() + 2.0;
        }
        let mut list = Rect::from_min_max(pos2(left, top), pos2(rect.right() - 1.0, rect.bottom() - 4.0));
        // Under a pedal board, the selected node's picture is at the left of its rows.
        if layout.board.is_some() && kind != moody_model::board::BOARD {
            let h = fxview::view_height(kind, list.height() - 8.0).min(list.height() - 8.0);
            if h > 0.0 {
                let view =
                    Rect::from_min_size(pos2(list.left() + 7.0, list.top() + 4.0), vec2(fxview::panel_width(kind) - 16.0, h));
                layout.view = Some(view);
                list.min.x = view.right() + 16.0;
            }
        }
        let mut lines: Vec<(Option<&'static str>, &'static str, f32)> = Vec::new();
        let mut group = "";
        // A Drum machine shows the selected pad's rows, then the kit's.
        let pad = (kind == drums::NAME).then(|| self.selected_pad(layout.fx));
        let shown = |d: &&ParamDesc| match pad {
            Some(pad) => d.id >= drums::VELOCITY || (d.id / drums::PER_PAD) as usize == pad && drum_row_shown(slot, pad, d.id),
            None => true,
        };
        // A value set in the picture (a multi-tap's steps) is not a row.
        for desc in descs.iter().filter(|d| !d.in_picture).filter(shown) {
            let heading = match (pad, desc.group) {
                (Some(_), "") => "Kit",
                (_, group) => group,
            };
            if heading != group {
                lines.push((None, heading, HEADING_H));
                group = heading;
            }
            lines.push((Some(desc.name), "", PARAM_H));
        }
        if layout.board.is_some() {
            return board_rows(layout, list, &lines);
        }
        // In its window, a Piano's rows stand in a column a group, beside its pedals.
        if piano && windowed {
            return piano_rows(layout, list, &lines);
        }
        let spans = crate::scroll::Spans::stacked(lines.iter().map(|l| l.2), 2.0, 0.0);
        layout.list_h = spans.total;
        for ((name, heading, h), at) in lines.iter().zip(spans.place(list.height(), scroll)) {
            let Some(at) = at else { continue };
            let row = Rect::from_min_max(pos2(list.left() + 7.0, list.top() + at), pos2(rect.right() - 8.0, list.top() + at + h));
            match name {
                Some(name) => layout.rows.push((name, row)),
                None => layout.headings.push((heading.to_string(), row)),
            }
        }
        layout.list = list;
        // A pad's heading is its name and key.
        if let Some(pad) = pad.and_then(|n| moody_core::drums::pads_of(slot).into_iter().nth(n)) {
            for (heading, _) in layout.headings.iter_mut().filter(|(h, _)| h.starts_with("Pad ")) {
                *heading = format!("{} · {}", pad.name, moody_model::pads::note_name(pad.key));
            }
        }
    }

    /// A Piano's presets in a line, its keys under them, and its pedals: under the keys in a
    /// line in the column, at the left of the rows in its window. Where its rows start.
    fn piano_face_layout(&self, layout: &mut ParamsLayout, top: f32, windowed: bool) -> f32 {
        let rect = layout.rect;
        let (left, right) = (rect.left() + 8.0, rect.right() - 8.0);
        let n = fxview::piano::PRESETS.len();
        let bar = Rect::from_min_max(pos2(left, top + 4.0), pos2(right, top + 24.0));
        let w = match windowed {
            true => 62.0,
            false => (bar.width() - 4.0 * (n - 1) as f32) / n as f32,
        };
        for k in 0..n {
            layout
                .presets
                .push((k, Rect::from_min_size(pos2(bar.left() + k as f32 * (w + 4.0), bar.top()), vec2(w, bar.height()))));
        }
        let keys_h = if windowed { PIANO_KEYS_H } else { PIANO_KEYS_H * 0.7 };
        let view = Rect::from_min_max(pos2(left, bar.bottom() + 6.0), pos2(right, bar.bottom() + 6.0 + keys_h));
        layout.view = Some(view);
        let pedals = fxview::piano::PEDALS;
        match windowed {
            true => {
                let (w, h) = (52.0, 82.0);
                for (k, (_, cc)) in pedals.iter().enumerate() {
                    let at = pos2(left + k as f32 * (w + 4.0), view.bottom() + 10.0);
                    layout.pedals.push((*cc, Rect::from_min_size(at, vec2(w, h))));
                }
                view.bottom() + 8.0
            }
            false => {
                let w = (view.width() - 8.0) / 3.0;
                for (k, (_, cc)) in pedals.iter().enumerate() {
                    let at = pos2(left + k as f32 * (w + 4.0), view.bottom() + 6.0);
                    layout.pedals.push((*cc, Rect::from_min_size(at, vec2(w, 20.0))));
                }
                view.bottom() + 30.0
            }
        }
    }

    /// Plays `bytes` on Piano `fx`'s track as a keyboard would: through Moody's own port,
    /// which its track hears while its face is open, so that what is played while Moody
    /// records is recorded on it, armed or not (design page `#piano`).
    pub(crate) fn piano_send(&mut self, fx: FxId, bytes: [u8; 3]) {
        let Some((Some(track), _)) = self.find_fx(fx) else { return };
        self.mixer.piano_face = Some((fx, track));
        self.route_pad();
        if self.recording() {
            self.engine.keep_trackpad();
        }
        if !self.engine.trackpad_in().send(bytes) {
            self.message = "the Piano cannot be played here: Moody's MIDI is not open".into();
        }
    }

    /// Tells the engine which track hears Moody's own port: the trackpad's while it plays,
    /// else the Piano's whose face was played last.
    pub(crate) fn route_pad(&mut self) {
        let want = self.editor.trackpad.playing.or(self.mixer.piano_face.map(|(_, track)| track));
        if want != self.mixer.pad_routed {
            self.mixer.pad_routed = want;
            self.engine.set_trackpad(want);
        }
    }

    /// Sets every row of Piano `fx` to preset `n`'s, one undo step.
    fn set_piano_preset(&mut self, fx: FxId, n: usize) {
        let values = moody_dsp::fx::piano::PARAMS
            .iter()
            .map(|d| format!("{}={}", d.name, fxview::piano::preset_value(n, d.id)))
            .collect::<Vec<_>>()
            .join(" ");
        self.mixer.piano_preset.insert(fx, n);
        self.act("fx.set_params", json!({ "fx": fx.to_string(), "values": values }));
    }

    /// The preset Piano `fx` was last given, or else the one its rows are, and whether a row
    /// has been changed since.
    pub(crate) fn piano_preset(&self, slot: &FxSlot, fx: FxId) -> Option<(usize, bool)> {
        let (descs, values) = slot_params(slot)?;
        let value = value_of(descs, values);
        let differs = |n: usize| {
            moody_dsp::fx::piano::PARAMS.iter().any(|d| (value(d.id) - fxview::piano::preset_value(n, d.id)).abs() > 1e-6)
        };
        match self.mixer.piano_preset.get(&fx) {
            Some(&n) => Some((n, differs(n))),
            None => (0..fxview::piano::PRESETS.len()).find(|n| !differs(*n)).map(|n| (n, false)),
        }
    }

    /// A Piano's presets and pedals, over and beside its keys.
    fn draw_piano_tools(&self, painter: &Painter, params: &ParamsLayout, slot: &FxSlot) {
        if params.presets.is_empty() && params.pedals.is_empty() {
            return;
        }
        let pointer =
            self.mixer.pointed.map(|(p, _)| p).or(self.mixer.windows.over.filter(|(f, _)| *f == params.fx).map(|(_, p)| p));
        let chosen = self.piano_preset(slot, params.fx);
        for (n, at) in &params.presets {
            let name = fxview::piano::PRESETS[*n].0;
            let (lit, changed) = match chosen {
                Some((c, changed)) if c == *n => (true, changed),
                _ => (false, false),
            };
            let label = if changed { format!("{name} ·") } else { name.to_string() };
            crate::kit::button::text(painter, &self.theme, *at, &label, crate::kit::State::hovered(*at, pointer), lit);
        }
        let readout = self.engine.fx_readout(params.fx);
        let held = match self.mixer.press {
            MixPress::PianoPedal { fx, cc, .. } if fx == params.fx => Some(cc),
            _ => None,
        };
        for (cc, at) in &params.pedals {
            let name = fxview::piano::PEDALS.iter().find(|(_, c)| c == cc).map_or("", |(n, _)| n);
            let mut depth = fxview::piano::pedal_depth(readout.as_deref(), *cc);
            if held == Some(*cc) || self.mixer.piano_latched.contains(&(params.fx, *cc)) {
                depth = depth.max(1.0);
            }
            let hover = pointer.is_some_and(|p| at.contains(p));
            fxview::piano::draw_pedal(painter, &self.theme, *at, name, *cc, depth, hover);
        }
    }

    /// Shows the values of pad `pad` of Drum machine `fx`.
    pub(crate) fn select_pad(&mut self, fx: FxId, pad: usize) {
        if self.selected_pad(fx) != pad {
            self.mixer.param_scroll = 0.0;
        }
        self.mixer.pad_sel.insert(fx, pad);
    }

    /// Sounds pad `pad` of Drum machine `fx` through its track, as a note clicked in the
    /// Editor is heard.
    pub(crate) fn play_pad(&mut self, fx: FxId, pad: usize) {
        let Some((Some(track), slot)) = self.find_fx(fx) else { return };
        let Some(key) = moody_core::drums::pads_of(&slot).get(pad).map(|p| p.key) else { return };
        self.engine.try_note(track, 0, key, 100, 0.25);
        if self.mixer.played.len() >= 32 {
            self.mixer.played.remove(0);
        }
        self.mixer.played.push(key);
    }

    /// What a button of the selected pad does: a sound of the kit is chosen in the palette, a
    /// file in the system's chooser; Record… records the inputs until it is clicked again;
    /// the last sends the pad to a track of its own, or back to the kit.
    fn press_pad_tool(&mut self, fx: FxId, tool: PadTool) {
        let pad = self.selected_pad(fx);
        let given = json!({ "fx": fx.to_string(), "pad": pad + 1 });
        match tool {
            PadTool::Kit => {
                if let Some(entry) = self.entry_of("drums.set_pad_sound") {
                    self.run_or_ask(entry, given);
                }
            }
            PadTool::Sample => self.choose_pad_file(fx, pad),
            PadTool::Record => self.toggle_pad_recording(fx, pad),
            PadTool::Out => {
                let out = self.find_fx(fx).and_then(|(_, slot)| slot.pads.get(pad).map(|p| p.out.is_some()));
                let id = if out == Some(true) { "drums.pad_to_kit" } else { "drums.pad_to_track" };
                self.run_command(id, given);
            }
        }
    }

    /// Starts recording the device's first inputs onto pad `pad` of Drum machine `fx`, or
    /// stops the recording going on and puts its file on the pad it was for.
    pub(crate) fn toggle_pad_recording(&mut self, fx: FxId, pad: usize) {
        if let Some((fx, pad, _)) = self.mixer.pad_recording.take() {
            let take = self.engine.finish().into_iter().next();
            return match take {
                Some(Ok(take)) => {
                    let given = json!({ "fx": fx.to_string(), "pad": pad + 1, "sound": take.path.to_string_lossy() });
                    self.run_command("drums.set_pad_sound", given)
                }
                Some(Err(e)) => self.message = format!("the pad's recording failed: {e}"),
                None => self.message = "the pad's recording made no file".into(),
            };
        }
        if self.recording() || self.engine.recording() {
            return self.message = "cannot record a pad while recording: stop it first".into();
        }
        if !self.audio {
            return self.message = "cannot record: audio is off".into();
        }
        let Some(store) = self.ensure_store() else { return };
        let pads = self.find_fx(fx).map(|(_, slot)| moody_core::drums::pads_of(&slot)).unwrap_or_default();
        let name = pads.get(pad).map_or_else(|| format!("Pad {}", pad + 1), |p| p.name.clone());
        let path = match store.recording_path(&name) {
            Ok(path) => path,
            Err(e) => return self.message = format!("cannot record: {e}"),
        };
        let count = self.engine.input_channels().unwrap_or(1).clamp(1, 2);
        let take = moody_engine::TakeSpec { path: path.clone(), first: 0, count };
        if let Err(e) = self.engine.record(vec![take]) {
            return self.message = format!("cannot record: {e}");
        }
        self.mixer.pad_recording = Some((fx, pad, path));
        self.message = "recording the pad: click Stop to keep it".into();
    }

    /// The picture of pad `pad`'s sound in Drum machine `fx` (`slot`), with its values: made
    /// again only when those change, its file read once.
    pub(crate) fn pad_outline(&self, fx: FxId, slot: &FxSlot, pad: usize) -> Option<std::rc::Rc<drums::Outline>> {
        let spec = moody_core::drums::pads_of(slot).get(pad)?.clone();
        spec.sound.as_ref()?;
        let (descs, values) = slot_params(slot)?;
        let value = value_of(descs, values);
        let own: Vec<f64> = (0..drums::PER_PAD).map(|k| value(drums::param(pad, k))).collect();
        let made_of = format!("{:?}|{own:?}", spec.sound);
        if let Some((was, outline)) = self.mixer.pad_outlines.borrow().get(&(fx, pad))
            && *was == made_of
        {
            return Some(outline.clone());
        }
        let sound_key = format!("{:?}", spec.sound);
        let sound = self
            .mixer
            .pad_sounds
            .borrow_mut()
            .entry(sound_key)
            .or_insert_with(|| moody_engine::pad_specs(std::slice::from_ref(&spec)).swap_remove(0).sound)
            .clone();
        let outline = std::rc::Rc::new(drums::outline(sound, &own, 48));
        self.mixer.pad_outlines.borrow_mut().insert((fx, pad), (made_of, outline.clone()));
        Some(outline)
    }

    /// The key of the Sampler's keys under `p`, in the picture of `params` (not a board's node).
    pub(crate) fn sampler_key_in(&self, params: &ParamsLayout, p: Pos2) -> Option<u8> {
        let view = params.view.filter(|v| v.contains(p) && params.board.is_none())?;
        let (_, slot) = self.find_fx(params.fx)?;
        (builtin_name(&slot) == Some("sampler")).then_some(())?;
        let (descs, values) = slot_params(&slot)?;
        let root = value_of(descs, values)(moody_dsp::fx::sampler::ROOT).round().clamp(0.0, 127.0) as u8;
        fxview::sampler_key_at(view, root, p)
    }

    /// Sounds `key` on the Sampler `fx`'s track, as a note clicked in the Editor is heard.
    fn play_sampler_key(&mut self, fx: FxId, key: u8) {
        let Some((Some(track), _)) = self.find_fx(fx) else { return };
        self.engine.try_note(track, 0, key, 100, 0.4);
        if self.mixer.played.len() >= 32 {
            self.mixer.played.remove(0);
        }
        self.mixer.played.push(key);
    }

    /// Where the pointer is over a picture while no button is down: the column's or a window's.
    fn pointer_over_view(&self, fx: FxId, view: Rect) -> Option<Pos2> {
        if !matches!(self.mixer.press, MixPress::None) {
            return None;
        }
        let column = self.mixer.pointed.filter(|(_, down)| !down).map(|(p, _)| p);
        let window = self.mixer.windows.over.filter(|(f, _)| *f == fx).map(|(_, p)| p);
        column.into_iter().chain(window).find(|p| view.contains(*p))
    }

    /// The pad of Drum machine `fx` whose values are shown, from 0.
    pub(crate) fn selected_pad(&self, fx: FxId) -> usize {
        self.mixer.pad_sel.get(&fx).copied().unwrap_or(0).min(drums::PADS - 1)
    }

    /// The tools and the rows of a running plug-in's panel.
    fn plugin_layout(&self, layout: &mut ParamsLayout, scroll: f32) {
        let rect = layout.rect;
        let top = rect.top() + PARAMS_HEAD;
        let editor = Rect::from_min_size(pos2(rect.left() + 8.0, top + 2.0), vec2(74.0, 18.0));
        let list = Rect::from_min_max(pos2(rect.left() + 1.0, top + TOOLS_H), pos2(rect.right() - 1.0, rect.bottom() - 4.0));
        let height = |lines: &[PanelLine]| lines.iter().map(PanelLine::height).sum::<f32>() + 4.0;
        let shown = || self.mixer.plugin_params.iter().filter(|p| !p.hidden);
        let all = panel_lines(shown());
        let filter = self.mixer.filter.text().trim();
        // The filter is there when it is needed, and stays while it is used.
        let filtered = height(&all) > list.height() || !filter.is_empty() || self.mixer.filtering;
        let lines = if filter.is_empty() { all } else { panel_lines(shown().filter(|p| param_matches(p, filter))) };
        let spans = crate::scroll::Spans::stacked(lines.iter().map(PanelLine::height), 2.0, 0.0);
        layout.list_h = spans.total;
        for (line, at) in lines.iter().zip(spans.place(list.height(), scroll)) {
            let Some(at) = at else { continue };
            let y = list.top() + at;
            let row = Rect::from_min_max(pos2(rect.left() + 8.0, y), pos2(rect.right() - 8.0, y + line.height()));
            match line {
                PanelLine::Heading(module) => layout.headings.push((module.to_string(), row)),
                PanelLine::Param(param) => layout.plugin_rows.push((param.id, row)),
            }
        }
        layout.editor = Some(editor);
        layout.filter = filtered
            .then(|| Rect::from_min_max(pos2(editor.right() + 6.0, editor.top()), pos2(rect.right() - 8.0, editor.bottom())));
        layout.list = list;
    }

    /// Opens the parameters of `fx` in the detail column, in place of what was open there,
    /// or closes it: a panel opened anew starts at its top, unfiltered, and its strip is
    /// brought into sight beside the column.
    pub(crate) fn open_params(&mut self, fx: Option<FxId>) {
        if self.mixer.open_fx != fx {
            self.mixer.param_scroll = 0.0;
            self.mixer.filter = TextField::default();
            self.mixer.filtering = false;
            self.mixer.reveal = fx.is_some();
        }
        self.mixer.open_fx = fx;
    }

    /// Takes in what the open built-in measures: the spectrum of an EQ or an analyser, so
    /// that its averaging and peaks run in the window's time; and redraws often while the
    /// sound runs, so that meters move. Ends a Q set by the wheel once the wheel rests.
    pub(super) fn read_open_fx(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.mixer.wheel_q.is_some_and(|(.., at)| now - at > WHEEL_REST) {
            self.mixer.wheel_q = None;
            self.session.commit_preview();
        }
        if self.mixer.wheel_q.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(WHEEL_REST));
        }
        // Of the fx in the column and of those in windows.
        let open: Vec<FxId> = self.mixer.open_fx.into_iter().chain(self.fx_windows()).collect();
        // A Piano's track hears Moody's own port only while its face is open somewhere.
        if self.mixer.piano_face.is_some_and(|(fx, _)| !open.contains(&fx)) {
            self.mixer.piano_face = None;
            self.route_pad();
        }
        self.mixer.spectra.retain(|id, _| open.contains(id));
        self.mixer.watched.retain(|id, _| open.contains(id));
        for fx in open {
            self.read_fx(ctx, fx, now);
        }
    }

    fn read_fx(&mut self, ctx: &egui::Context, fx: FxId, now: f64) {
        let Some(slot) = self.find_fx(fx).map(|(_, slot)| slot) else { return };
        let Some(readout) = self.engine.fx_readout(fx) else { return };
        let average = match (builtin_name(&slot), slot_params(&slot)) {
            (Some("eq"), _) => Some(analyser::average_secs(2.0)),
            (Some("analyser"), Some((descs, values))) => {
                Some(analyser::average_secs(value_of(descs, values)(analyser::AVERAGING)))
            }
            _ => None,
        };
        if let Some(average) = average {
            self.mixer.spectra.entry(fx).or_default().update(&readout, average, now);
        }
        // A tuner and a gate show what comes in while the transport stands too (an input
        // monitored): they are drawn again while what they measure moves.
        let watch = self.mixer.watched.entry(fx).or_default();
        let moving = match builtin_name(&slot) {
            Some("tuner") => {
                let hz = readout.get(tuner::HZ) as f64;
                if hz > 0.0 && readout.get(tuner::CLARITY) >= TUNER_CLEAR {
                    // Smoothed while it stays on a note, at once when it moves to another.
                    let near = watch.hz > 0.0 && (1200.0 * (hz / watch.hz).log2()).abs() < 50.0;
                    watch.hz = if near { watch.hz * (hz / watch.hz).powf(0.35) } else { hz };
                    watch.heard_at = now;
                }
                now - watch.heard_at < TUNER_HOLD + 0.1
            }
            Some("gate") => {
                let written = readout.written();
                std::mem::replace(&mut watch.written, written) != written
            }
            // A Piano's keys fade as long as one sounds or is held.
            Some(moody_core::drums::PIANO) => (0..moody_dsp::fx::piano::KEYS).any(|n| {
                readout.get(moody_dsp::fx::piano::LEVELS + n) > 0.005
                    || readout.get(moody_dsp::fx::piano::STATES + n) % 2.0 >= 1.0
            }),
            _ => false,
        };
        if moving {
            self.repaint_moving_after(ctx, std::time::Duration::from_millis(33));
        }
        if self.engine.playing() {
            self.repaint_moving_after(ctx, std::time::Duration::from_millis(33));
        }
    }

    /// What the open tuner `fx` shows: the note it heard, held dimmed for a while after.
    pub(crate) fn tuner_heard(&self, fx: FxId, now: f64) -> Option<fxview::Heard> {
        let watch = self.mixer.watched.get(&fx).filter(|w| w.hz > 0.0)?;
        let since = now - watch.heard_at;
        (since < TUNER_HOLD).then_some(fxview::Heard { hz: watch.hz, fresh: since < TUNER_FRESH })
    }

    /// Where the handle of band `band` (from 0) of the open EQ is drawn.
    pub fn eq_handle(&self, band: usize) -> Option<Pos2> {
        let params = self.mixer_layout()?.params?;
        let bands = self.find_fx(params.fx).and_then(|(_, slot)| eq_bands(&slot))?;
        fxview::eq_handles(&fxview::eq_plot(params.view?), &bands).get(band).copied()
    }

    /// The cell of step `n` (from 0) of the open multi-tap's pattern, and the bar of its tap
    /// (empty where there is none).
    pub fn tap_cell(&self, n: usize) -> Option<(Rect, Rect)> {
        let params = self.mixer_layout()?.params?;
        let (_, slot) = self.find_fx(params.fx)?;
        let (descs, values) = slot_params(&slot)?;
        let value = value_of(descs, values);
        let grid = fxview::tap_grid(params.view?, multi_tap::step_count(value(multi_tap::STEPS)));
        let cell = *grid.cells.get(n)?;
        let level = value(multi_tap::LEVEL_1 + n as u32) / 100.0;
        let bar =
            if level > 0.0 { fxview::tap_bar(&grid, cell, level, value(multi_tap::SIDE_1 + n as u32)) } else { Rect::NOTHING };
        Some((cell, bar))
    }

    /// The loudest level in the spectrum the open built-in shows, dB, and how many times
    /// it has taken in new sound: what a test can tell of a picture that moves.
    pub fn open_spectrum(&self) -> Option<(f32, u64)> {
        let spectrum = self.mixer.spectra.get(&self.mixer.open_fx?)?;
        Some((spectrum.db.iter().copied().fold(f32::MIN, f32::max), spectrum.takes()))
    }

    /// The spectrum of the open built-in, if it shows one.
    pub(crate) fn spectrum_of(&self, fx: FxId) -> Option<&Spectrum> {
        self.mixer.spectra.get(&fx)
    }

    /// Forgets the peaks the open analyser holds.
    fn clear_peaks(&mut self, fx: FxId) {
        if let Some(spectrum) = self.mixer.spectra.get_mut(&fx) {
            spectrum.clear_peaks();
        }
    }

    /// While the filter of a plug-in's parameters is being typed into, all typing goes to
    /// it; Enter or Escape leaves it, keeping what was typed.
    pub(crate) fn filter_input(&mut self, events: &[egui::Event]) {
        for event in events {
            match self.mixer.filter.feed(event) {
                Typed::Edited => self.mixer.param_scroll = 0.0,
                Typed::Enter | Typed::Escape => self.mixer.filtering = false,
                Typed::Nothing => {}
            }
        }
    }

    /// What the parameters of the open plug-in are filtered by, while its filter is shown.
    pub fn param_filter(&self) -> Option<&str> {
        self.mixer.filtering.then(|| self.mixer.filter.text())
    }

    /// The place of the table of gestures under `p` in the detail column, by the order
    /// `press_param` goes by.
    pub(super) fn detail_place(&self, params: &ParamsLayout, p: Pos2) -> Place {
        if params.to_window.is_some_and(|r| r.contains(p)) {
            return places::COLUMN_WINDOW;
        }
        if params.close.is_some_and(|r| r.contains(p)) {
            return places::COLUMN_CLOSE;
        }
        if params.open_board.is_some_and(|r| r.contains(p)) {
            return places::BOARD_OPEN;
        }
        if params.pad_tools.iter().any(|(_, r)| r.contains(p)) {
            return places::PAD_TOOL;
        }
        if params.presets.iter().any(|(_, r)| r.contains(p)) {
            return places::PIANO_PRESET;
        }
        if params.pedals.iter().any(|(_, r)| r.contains(p)) {
            return places::PIANO_PEDAL;
        }
        let Some((_, slot)) = self.find_fx(params.fx) else { return places::PANEL_HEAD };
        let in_list = params.list.contains(p);
        if is_plugin(&slot) {
            return if params.editor.is_some_and(|r| r.contains(p)) {
                places::EDITOR_BUTTON
            } else if params.filter.is_some_and(|r| r.contains(p)) {
                places::FILTER
            } else if self.settable_param_at(params, p).is_some() {
                places::PLUGIN_ROW
            } else if in_list {
                places::LIST_REST
            } else {
                places::PANEL_HEAD
            };
        }
        if let Some(board) = &params.board
            && let Some(place) = self.board_place(board, p)
        {
            return place;
        }
        let Some((descs, _, _)) = panel_params(&slot, params) else { return places::PANEL_HEAD };
        if let Some(view) = params.view.filter(|v| v.contains(p)) {
            if self.sampler_key_in(params, p).is_some() {
                return places::SAMPLER_KEY;
            }
            if let Some((_, _, place)) = self.file_taker_in(params, p) {
                return place;
            }
            if params.board.is_some() {
                return places::PICTURE;
            }
            return match builtin_name(&slot) {
                Some("eq") => match eq_bands(&slot).and_then(|bands| fxview::eq_band_at(&fxview::eq_plot(view), &bands, p)) {
                    Some(_) => places::EQ_POINT,
                    None => places::PICTURE,
                },
                Some("loudness") if fxview::loudness_reset(view).contains(p) => places::LOUDNESS_RESET,
                Some("analyser") => places::ANALYSER,
                Some("convolution") => places::CONVOLUTION,
                Some("cab") => places::CAB,
                Some("amp") => places::AMP,
                Some(drums::NAME) if fxview::pad_at(view, p).is_some() => places::PAD,
                Some(moody_core::drums::PIANO) if fxview::piano::key_at(view, p).is_some() => places::PIANO_KEY,
                Some("multi_tap") => match self.tap_in(params, p) {
                    Some(tap) if tap.level > 0.0 => places::TAP,
                    Some(_) => places::STEP,
                    None => places::PICTURE,
                },
                _ => places::PICTURE,
            };
        }
        if !in_list {
            return places::PANEL_HEAD;
        }
        let row = params.rows.iter().find(|(_, r)| r.contains(p));
        match row.and_then(|(name, row)| descs.iter().find(|d| d.name == *name).map(|d| (d.unit, *row))) {
            Some((Unit::Toggle, _)) => places::TOGGLE_ROW,
            Some((Unit::Choice(_), _)) => places::CHOICE_ROW,
            Some((_, row)) if value_rect(row).contains(p) => places::PARAM_VALUE,
            Some(_) => places::PARAM_ROW,
            None => places::LIST_REST,
        }
    }

    pub(super) fn press_param(&mut self, p: Pos2, params: &ParamsLayout, now: f64) {
        if params.to_window.is_some_and(|r| r.contains(p)) {
            self.does(Kind::Click);
            self.open_params(None);
            return self.open_fx_window(params.fx);
        }
        if params.close.is_some_and(|r| r.contains(p)) {
            self.does(Kind::Click);
            return self.open_params(None);
        }
        if params.open_board.is_some_and(|r| r.contains(p)) {
            self.does(Kind::Click);
            return self.open_fx_window(params.fx);
        }
        if let Some((tool, _)) = params.pad_tools.iter().find(|(_, r)| r.contains(p)) {
            self.does(Kind::Click);
            return self.press_pad_tool(params.fx, *tool);
        }
        if let Some((n, _)) = params.presets.iter().find(|(_, r)| r.contains(p)) {
            self.does(Kind::Click);
            return self.set_piano_preset(params.fx, *n);
        }
        if let Some((cc, _)) = params.pedals.iter().find(|(_, r)| r.contains(p)) {
            self.does(Kind::Click);
            // A pedal a click left down comes up at the next press.
            if self.mixer.piano_latched.remove(&(params.fx, *cc)) {
                self.piano_send(params.fx, [0xb0, *cc, 0]);
                return;
            }
            self.piano_send(params.fx, [0xb0, *cc, 127]);
            self.mixer.press = MixPress::PianoPedal { fx: params.fx, cc: *cc, since: now };
            return;
        }
        let Some((_, slot)) = self.find_fx(params.fx) else { return };
        if is_plugin(&slot) {
            return self.press_plugin_param(p, params, now);
        }
        if let Some(board) = &params.board
            && self.board_place(board, p).is_some()
        {
            self.press_board(params.fx, board, p, now);
            return;
        }
        let Some((descs, values, _)) = panel_params(&slot, params) else { return };
        if let Some(view) = params.view.filter(|v| v.contains(p)) {
            if let Some(key) = self.sampler_key_in(params, p) {
                self.does(Kind::Click);
                return self.play_sampler_key(params.fx, key);
            }
            // A click on a convolution's, a cab's or an amp's picture chooses its file.
            if let Some((fx, node, place)) = self.file_taker_in(params, p) {
                self.does(Kind::Click);
                return self.choose_fx_file(fx, node, place);
            }
            if params.board.is_some() {
                return;
            }
            return self.press_view(p, view, params.fx, &slot, now);
        }
        if !params.list.contains(p) {
            return;
        }
        let Some((name, row)) = params.rows.iter().find(|(_, r)| r.contains(p)) else { return };
        let Some(desc) = descs.iter().find(|d| d.name == *name).copied() else { return };
        let automated = self.fx_auto_value(params.fx, desc.name);
        let value = automated.unwrap_or_else(|| values.get(desc.name).copied().unwrap_or(desc.default));
        let set = |app: &mut App, value: f64| {
            let (owner, target) = (app.fx_owner(params.fx), AutoTarget::Param { fx: params.fx, param: desc.name.into() });
            if app.automate_once(owner, &target, value) {
                return;
            }
            app.act("fx.set_param", json!({ "fx": params.fx.to_string(), "param": desc.name, "value": value }))
        };
        match desc.unit {
            Unit::Toggle => {
                self.does(Kind::Click);
                set(self, if value >= 0.5 { 0.0 } else { 1.0 })
            }
            // A choice steps on to the next with each click, round to the first.
            Unit::Choice(names) => {
                self.does(Kind::Click);
                set(self, ((value.round() as usize + 1) % names.len()) as f64)
            }
            _ if self.double(Clicked::Param(params.fx, desc.name), now) => {
                self.does(Kind::Double);
                self.finish_level_edit(false);
                set(self, desc.default);
            }
            _ => {
                let on_value = value_rect(*row).contains(p);
                self.mixer.press = MixPress::Param { fx: params.fx, desc, at: p.x, orig: value, span: row.width(), on_value };
            }
        }
    }

    /// A press on a built-in's picture: an EQ band's handle to drag (twice resets the
    /// band), a loudness meter's Reset, an analyser's held peaks let go.
    fn press_view(&mut self, p: Pos2, view: Rect, fx: FxId, slot: &FxSlot, now: f64) {
        match builtin_name(slot) {
            Some("eq") => {
                let Some(bands) = eq_bands(slot) else { return };
                let plot = fxview::eq_plot(view);
                let Some(band) = fxview::eq_band_at(&plot, &bands, p) else { return };
                if self.double(Clicked::EqBand(fx, band), now) {
                    self.does(Kind::Double);
                    let defaults = eq::PARAMS[band * eq::PER_BAND as usize..(band + 1) * eq::PER_BAND as usize]
                        .iter()
                        .map(|d| format!("{}={}", d.name, d.default))
                        .collect::<Vec<_>>()
                        .join(" ");
                    self.act("fx.set_params", json!({ "fx": fx.to_string(), "values": defaults }));
                    return;
                }
                let b = bands[band];
                self.does(Kind::Click);
                self.mixer.press = MixPress::EqBand { fx, band, at: p, orig: (b.freq, b.gain, b.q), plot };
                self.scroll_to_group(fx, band);
            }
            Some("loudness") if fxview::loudness_reset(view).contains(p) => {
                self.does(Kind::Click);
                if let Some(readout) = self.engine.fx_readout(fx) {
                    readout.request_reset();
                }
            }
            Some("analyser") => {
                self.does(Kind::Click);
                self.clear_peaks(fx)
            }
            Some(moody_core::drums::PIANO) => {
                let Some((key, velocity)) = fxview::piano::key_at(view, p) else { return };
                self.does(Kind::Click);
                self.piano_send(fx, [0x90, key, velocity]);
                self.mixer.press = MixPress::PianoKey { fx, key, view };
            }
            Some(drums::NAME) => {
                let Some(pad) = fxview::pad_at(view, p) else { return };
                self.does(Kind::Click);
                self.select_pad(fx, pad);
                self.play_pad(fx, pad);
            }
            Some("multi_tap") => {
                let Some(tap) = self.tap_at_view(view, slot, p) else { return };
                let n = tap.n + 1;
                if tap.level <= 0.0 {
                    self.does(Kind::Click);
                    let values = format!("step_{n}={} side_{n}={}", multi_tap::NEW_LEVEL, multi_tap::MIDDLE);
                    return self.act("fx.set_params", json!({ "fx": fx.to_string(), "values": values }));
                }
                if self.hand.mods_at_press().shift {
                    // ⇧: to the next side, round from the right to the middle.
                    self.does(Kind::Click);
                    let side = (tap.side.round() + 1.0).rem_euclid(3.0);
                    let param = format!("side_{n}");
                    return self.act("fx.set_param", json!({ "fx": fx.to_string(), "param": param, "value": side }));
                }
                let down = tap.side.round() == multi_tap::RIGHT;
                self.mixer.press = MixPress::Tap { fx, n: tap.n, at: p, orig: tap.level, down, reach: tap.reach };
            }
            _ => {}
        }
    }

    /// The multi-tap's step under `p` in a panel's picture.
    pub(super) fn tap_in(&self, params: &ParamsLayout, p: Pos2) -> Option<TapHit> {
        let view = params.view.filter(|v| v.contains(p))?;
        let (_, slot) = self.find_fx(params.fx)?;
        self.tap_at_view(view, &slot, p)
    }

    fn tap_at_view(&self, view: Rect, slot: &FxSlot, p: Pos2) -> Option<TapHit> {
        if builtin_name(slot) != Some("multi_tap") {
            return None;
        }
        let (descs, values) = slot_params(slot)?;
        let value = value_of(descs, values);
        let grid = fxview::tap_grid(view, multi_tap::step_count(value(multi_tap::STEPS)));
        let levels: Vec<f64> = (0..grid.cells.len()).map(|n| value(multi_tap::LEVEL_1 + n as u32)).collect();
        let (n, _) = fxview::tap_at(&grid, &levels, p)?;
        Some(TapHit { n, level: levels[n], side: value(multi_tap::SIDE_1 + n as u32), reach: grid.reach })
    }

    /// The EQ band whose handle is under `p` in the open panel.
    pub(super) fn eq_handle_at(&self, layout: &MixerLayout, p: Pos2) -> Option<(FxId, usize)> {
        self.eq_handle_in(layout.params.as_ref()?, p)
    }

    /// The EQ band whose handle is under `p` in a panel.
    pub(super) fn eq_handle_in(&self, params: &ParamsLayout, p: Pos2) -> Option<(FxId, usize)> {
        let view = params.view.filter(|v| v.contains(p))?;
        let bands = self.find_fx(params.fx).and_then(|(_, slot)| eq_bands(&slot))?;
        fxview::eq_band_at(&fxview::eq_plot(view), &bands, p).map(|band| (params.fx, band))
    }

    /// Scrolls the open panel's rows to the group of band `band`, as its handle is taken.
    fn scroll_to_group(&mut self, fx: FxId, band: usize) {
        let Some(slot) = self.find_fx(fx).map(|(_, slot)| slot) else { return };
        let Some((descs, _)) = slot_params(&slot) else { return };
        let mut y = 0.0;
        let mut group = "";
        for desc in descs {
            if desc.group != group {
                if desc.id / eq::PER_BAND == band as u32 {
                    self.mixer.param_scroll = y;
                    return;
                }
                group = desc.group;
                y += HEADING_H;
            }
            y += PARAM_H;
        }
    }

    /// A click on the EQ thumbnail of a strip opens its first EQ, or adds one at the head
    /// of its chain and opens that.
    pub(super) fn press_thumbnail(&mut self, track: Option<TrackId>) {
        if let Some(slot) = chain_of(self, track).iter().find(|s| builtin_name(s) == Some("eq")) {
            let fx = slot.id;
            self.open_params(if self.mixer.open_fx == Some(fx) { None } else { Some(fx) });
            return;
        }
        if let Some(id) = track {
            self.select_only(id);
        }
        self.act("fx.add", json!({ "kind": "eq", "track": chain_arg(track), "index": 0 }));
        if let Some(slot) = chain_of(self, track).iter().find(|s| builtin_name(s) == Some("eq")) {
            let fx = slot.id;
            self.open_params(Some(fx));
        }
    }

    /// Sets the Q of the EQ band under `p` by the wheel, as one step once it rests.
    pub(super) fn wheel_q(&mut self, fx: FxId, band: usize, dy: f32, now: f64) {
        let Some(slot) = self.find_fx(fx).map(|(_, slot)| slot) else { return };
        let Some(bands) = eq_bands(&slot) else { return };
        let orig = match self.mixer.wheel_q {
            Some((f, b, orig, _)) if f == fx && b == band => orig,
            _ => {
                if self.mixer.wheel_q.take().is_some() {
                    self.session.commit_preview();
                }
                bands[band].q
            }
        };
        let desc = eq::PARAMS[band * eq::PER_BAND as usize + eq::Q as usize];
        let q = desc.value_at(desc.position(bands[band].q) + (dy / 600.0) as f64);
        self.mixer.wheel_q = Some((fx, band, orig, now));
        self.preview("fx.set_param", json!({ "fx": fx.to_string(), "param": desc.name, "value": q }));
    }

    /// The parameter of the open plug-in under `p` that can be set: not one it only reports.
    pub(super) fn settable_param_at(&self, params: &ParamsLayout, p: Pos2) -> Option<(u32, Rect)> {
        if !params.list.contains(p) {
            return None;
        }
        let (id, row) = params.plugin_rows.iter().find(|(_, r)| r.contains(p))?;
        let info = self.mixer.plugin_params.iter().find(|i| i.id == *id)?;
        (!info.read_only).then_some((*id, *row))
    }

    fn press_plugin_param(&mut self, p: Pos2, params: &ParamsLayout, now: f64) {
        let fx = params.fx;
        if params.editor.is_some_and(|r| r.contains(p)) {
            self.does(Kind::Click);
            return self.open_editor_of(fx);
        }
        if params.filter.is_some_and(|r| r.contains(p)) {
            self.does(Kind::Click);
            self.mixer.filtering = true;
            return;
        }
        let Some((id, row)) = self.settable_param_at(params, p) else { return };
        let Some(info) = self.mixer.plugin_params.iter().find(|i| i.id == id).cloned() else { return };
        if self.double(Clicked::PluginParam(fx, id), now) {
            self.does(Kind::Double);
            self.plugins.set_param(fx, id, info.default);
            return;
        }
        let automated = self.fx_auto_value(fx, &id.to_string());
        let value = automated.or_else(|| self.plugins.param_value(fx, id)).unwrap_or(info.default);
        let (range, stepped, span) = ((info.min, info.max), info.stepped, row.width());
        self.mixer.press = MixPress::PluginParam { fx, id, at: p.x, orig: value, value, range, stepped, span };
    }

    pub(super) fn draw_params(&self, painter: &Painter, params: &ParamsLayout) {
        let t = &self.theme;
        painter.rect_filled(params.rect, 4.0, t.panel);
        // The column's is lit: it is the one the strips' clicks fill.
        let window = self.fx_window(params.fx).is_some_and(|w| w.params.rect == params.rect);
        painter.rect_stroke(params.rect, 4.0, Stroke::new(1.0, if window { t.line } else { t.accent }), StrokeKind::Inside);
        let Some((chain, slot)) = self.find_fx(params.fx) else { return };
        let head = pos2(params.rect.left() + 10.0, params.rect.top() + PARAMS_HEAD * 0.5 + 2.0);
        // The column is not beside the strip, so the head says whose fx it is.
        let owner = match chain {
            Some(id) => self.session.project().track(id).map_or(String::new(), |t| t.props.name.clone()),
            None if self.monitor_slot(params.fx).is_some() => "Monitor".into(),
            None => "Master".into(),
        };
        // The column's two buttons at the end of its head, as a panel's line has.
        let pointer = self.mixer.pointed.map(|(p, _)| p);
        if let (Some(to_window), Some(close)) = (params.to_window, params.close) {
            let state = |r: Rect| crate::kit::State::hovered(r, pointer);
            crate::kit::button::window(painter, t, to_window, false, state(to_window));
            crate::kit::button::close(painter, t, close, state(close));
        }
        // The fx's name first; "bypassed" and whose it is after it, in what room is left.
        let right = params.to_window.map_or(params.rect.right(), |r| r.left() - 4.0) - 10.0;
        let small = FontId::proportional(10.0);
        let mut words = Vec::new();
        if slot.bypass {
            words.push(("bypassed".to_string(), small.clone(), t.faint));
        }
        words.push((owner, small.clone(), t.dim));
        // A window of its own says both in its bar: its head is not drawn.
        let mut x = head.x;
        if self.own_window_panel(params) {
            words.clear();
        } else {
            let title =
                crate::scroll::fitted(painter, slot_title(&slot), FontId::proportional(12.0), t.text, right - head.x - 60.0);
            x += title.size().x + 8.0;
            painter.galley(pos2(head.x, head.y - title.size().y * 0.5), title, t.text);
        }
        for (text, font, ink) in words {
            if right - x < 24.0 || text.is_empty() {
                break;
            }
            let galley = crate::scroll::fitted(painter, text, font, ink, right - x);
            let w = galley.size().x;
            painter.galley(pos2(x, head.y - galley.size().y * 0.5), galley, ink);
            x += w + 8.0;
        }
        if is_plugin(&slot) {
            return self.draw_plugin_params(painter, params, &slot);
        }
        let Some((descs, values, name)) = panel_params(&slot, params) else {
            let at = pos2(head.x, head.y + PARAMS_HEAD);
            let text = match params.board {
                Some(_) => "a plug-in: a double click on its node opens its own editor",
                None => "no parameters Moody can show",
            };
            if let Some(board) = &params.board {
                self.draw_board(painter, params.fx, &slot, board);
                let at = pos2(board.head.left() + 2.0, board.head.bottom() + 14.0);
                painter.text(at, Align2::LEFT_CENTER, text, FontId::proportional(10.0), t.faint);
            } else {
                painter.text(at, Align2::LEFT_CENTER, text, FontId::proportional(10.0), t.faint);
            }
            return;
        };
        if let Some(board) = &params.board {
            self.draw_board(painter, params.fx, &slot, board);
        }
        if let Some(open) = params.open_board {
            let state = crate::kit::State::hovered(open, self.mixer.pointed.map(|(p, _)| p));
            crate::kit::button::text(painter, t, open, "Open the board", state, false);
            if slot.board().exposed.is_empty() {
                let hint = "right-click a row to keep it here";
                let room = params.rect.right() - 8.0 - open.left();
                let galley = crate::scroll::fitted(painter, hint, FontId::proportional(10.0), t.faint, room);
                painter.galley(pos2(open.left() + 1.0, open.bottom() + 5.0), galley, t.faint);
            }
        }
        if let Some(view) = params.view {
            match params.board.as_ref().and_then(|_| slot.board().node(params.node).map(|n| slot.node_slot(n))) {
                // A node's picture: its own values and file, and what the board measured of it.
                Some(own) => {
                    let readout = self.engine.fx_node_readout(params.fx, params.node);
                    self.draw_view_of(painter, view, own.id, &own, name, readout);
                }
                None => self.draw_view(painter, view, params.fx, &slot, name),
            }
        }
        self.draw_pad_tools(painter, params, &slot);
        self.draw_piano_tools(painter, params, &slot);
        let dragged = match &self.mixer.press {
            MixPress::Param { desc, .. } => Some(desc.name),
            _ => None,
        };
        let list = crate::scroll::view(painter, params.list, crate::scroll::Axis::Down);
        let small = FontId::proportional(10.0);
        // An EQ's band is headed by a dot like its handle on the curve, and its rule is in
        // the band's colour: rows and handle are seen to belong, besides the number.
        let bands = (name == "eq").then(|| eq_bands(&slot)).flatten();
        for (heading, row) in &params.headings {
            let y = row.bottom() - 6.0;
            let band = descs.iter().find(|d| d.group == heading.as_str()).map(|d| (d.id / eq::PER_BAND) as usize);
            let (x, rule) = match (band, &bands) {
                (Some(b), Some(bands)) if b < bands.len() => {
                    fxview::band_dot(&list, t, pos2(row.left() + BAND_DOT, y - 5.0), b, bands[b].on, BAND_DOT);
                    (row.left() + 2.0 * BAND_DOT + 5.0, fxview::band_colour(t, b).gamma_multiply(BAND_RULE))
                }
                _ => (row.left(), t.line),
            };
            let words = list.text(pos2(x, y), Align2::LEFT_BOTTOM, heading, small.clone(), t.faint);
            list.line_segment([pos2(words.right() + 6.0, y - 5.0), pos2(row.right(), y - 5.0)], Stroke::new(1.0, rule));
        }
        let editing = self.mixer.edit.as_ref().and_then(|e| e.param.filter(|(fx, _)| *fx == params.fx).map(|(_, d)| (d.name, e)));
        let pointer = self.pointer_over_params(params);
        for (name_of_row, row) in &params.rows {
            let Some(desc) = descs.iter().find(|d| d.name == *name_of_row) else { continue };
            let automated = self.fx_auto_value(params.fx, desc.name);
            let value = automated.unwrap_or_else(|| values.get(desc.name).copied().unwrap_or(desc.default));
            let text = fxview::param_text(board::key_builtin(&slot, desc.name).unwrap_or(name), desc, value);
            let state = match dragged == Some(desc.name) {
                true => State::Press,
                false => State::hovered(*row, pointer),
            };
            // A value played by MIDI says by what, after its name.
            if (params.board.is_some() || params.open_board.is_some())
                && let Some(tag) = self.tie_text(params.fx, desc.name)
            {
                let name_w = list.layout_no_wrap(desc.title.to_string(), FontId::proportional(11.0), t.dim).size().x;
                let at = pos2(row.left() + name_w + 6.0, row.top() + 10.0);
                list.text(at, Align2::LEFT_CENTER, tag, FontId::proportional(9.0), t.accent);
            }
            if desc.unit.stepped() {
                let on = desc.unit == Unit::Toggle && value >= 0.5;
                let w = if desc.unit == Unit::Toggle { 40.0 } else { 96.0 };
                let choice = crate::kit::param::Choice { name: drum_row_title(&slot, desc), text: &text, on, w };
                crate::kit::param::choice(&list, t, *row, &choice, state);
                continue;
            }
            let typed = editing.filter(|(n, _)| n == name_of_row).map(|(_, edit)| edit);
            let param = crate::kit::param::Param {
                name: drum_row_title(&slot, desc),
                value: typed.is_none().then_some(text.as_str()),
                at: desc.position(value) as f32,
                home: desc.position(desc.default) as f32,
                steps: None,
            };
            crate::kit::param::row(&list, t, *row, &param, state);
            if let Some(edit) = typed {
                let field = value_rect(*row).shrink2(vec2(0.0, 1.0));
                let at = pos2(field.left() + 4.0, field.center().y);
                crate::kit::value::typing(&list, t, field, &edit.text, at, FontId::monospace(11.0));
            }
        }
        self.draw_params_bar(painter, params);
    }

    /// Where the pointer is over a panel's rows while no press is held: the column's from
    /// the mixer's pointer, a window's from the windows'.
    fn pointer_over_params(&self, params: &ParamsLayout) -> Option<Pos2> {
        if !matches!(self.mixer.press, MixPress::None) {
            return None;
        }
        let window = self.fx_window(params.fx).is_some_and(|w| w.params.rect == params.rect);
        let p = match window {
            true => self.mixer.windows.over.filter(|(fx, _)| *fx == params.fx).map(|(_, p)| p),
            false => self.mixer.pointed.filter(|(_, down)| !down).map(|(p, _)| p),
        };
        p.filter(|p| params.list.contains(*p))
    }

    /// How far down the rows of a panel are, when they do not all fit.
    /// The selected pad's buttons: what it plays, and where; and the picture of its sound.
    fn draw_pad_tools(&self, painter: &Painter, params: &ParamsLayout, slot: &FxSlot) {
        if let Some(rect) = params.pad_picture {
            let pad = self.selected_pad(params.fx);
            let sampled = moody_core::drums::pads_of(slot).get(pad).is_some_and(is_sampled);
            fxview::draw_pad_picture(painter, &self.theme, rect, self.pad_outline(params.fx, slot, pad).as_deref(), sampled);
        }
        let pad = self.selected_pad(params.fx);
        let out = slot.pads.get(pad).is_some_and(|p| p.out.is_some());
        let recording = self.mixer.pad_recording.as_ref().is_some_and(|(fx, n, _)| *fx == params.fx && *n == pad);
        let pointer =
            self.mixer.pointed.map(|(p, _)| p).or(self.mixer.windows.over.filter(|(f, _)| *f == params.fx).map(|(_, p)| p));
        for (tool, at) in &params.pad_tools {
            let label = match tool {
                PadTool::Kit => "Sound…",
                PadTool::Sample => "Sample…",
                PadTool::Record if recording => "Stop",
                PadTool::Record => "Record…",
                PadTool::Out if out => "Back to kit",
                PadTool::Out => "Own track",
            };
            let lit = recording && *tool == PadTool::Record || out && *tool == PadTool::Out;
            crate::kit::button::text(painter, &self.theme, *at, label, crate::kit::State::hovered(*at, pointer), lit);
        }
    }

    fn draw_params_bar(&self, painter: &Painter, params: &ParamsLayout) {
        let (rect, list) = (params.rect, params.list);
        let track = Rect::from_min_max(pos2(rect.right() - 4.0, list.top() + 2.0), pos2(rect.right() - 2.5, list.bottom() - 2.0));
        crate::scroll::draw_bar(painter, &self.theme, track, list.height(), params.list_h, self.mixer.param_scroll);
    }

    /// A built-in's picture of itself, from its parameters and what it measures.
    fn draw_view(&self, painter: &Painter, view: Rect, fx: FxId, slot: &FxSlot, name: &str) {
        self.draw_view_of(painter, view, fx, slot, name, self.engine.fx_readout(fx));
    }

    fn draw_view_of(
        &self,
        painter: &Painter,
        view: Rect,
        fx: FxId,
        slot: &FxSlot,
        name: &str,
        readout: Option<std::sync::Arc<moody_dsp::fx::Readout>>,
    ) {
        let t = &self.theme;
        let Some((descs, values)) = slot_params(slot) else { return };
        let value = value_of(descs, values);
        let rate = |at: usize| readout.as_ref().map_or(48_000.0, |r| r.get(at) as f64).max(8000.0);
        match name {
            "eq" => {
                let Some(bands) = eq_bands(slot) else { return };
                let held = match self.mixer.press {
                    MixPress::EqBand { fx: f, band, .. } if f == fx => Some(band),
                    _ => self.mixer.wheel_q.filter(|(f, ..)| *f == fx).map(|(_, band, ..)| band),
                };
                fxview::draw_eq(painter, t, view, &bands, rate(eq::RATE), self.spectrum_of(fx), held, slot.bypass);
            }
            "compressor" => fxview::draw_compressor(painter, t, view, &value, readout.as_deref()),
            "limiter" => fxview::draw_limiter(painter, t, view, readout.as_deref()),
            "reverb" => fxview::draw_reverb(painter, t, view, &value),
            "shimmer" => fxview::draw_shimmer(painter, t, view, &value),
            "plate" => fxview::draw_plate(painter, t, view, &value),
            "spring" => fxview::draw_spring(painter, t, view, &value),
            "gated" => fxview::draw_gated(painter, t, view, &value, readout.as_deref()),
            "reverse" => fxview::draw_reverse(painter, t, view, &value, readout.as_deref()),
            "convolution" => fxview::draw_convolution(painter, t, view, &value, readout.as_deref(), slot.file.as_deref()),
            "cloud" => fxview::draw_cloud(painter, t, view, &value, readout.as_deref()),
            "analyser" => fxview::draw_analyser(painter, t, view, self.spectrum_of(fx), rate(analyser::RATE), &value),
            "loudness" => fxview::draw_loudness(painter, t, view, readout.as_deref()),
            "gate" => fxview::draw_gate(painter, t, view, &value, readout.as_deref()),
            "delay" => fxview::draw_delay(painter, t, view, &value, readout.as_deref()),
            "tape" => fxview::draw_tape(painter, t, view, &value, readout.as_deref()),
            "pitch_delay" => fxview::draw_pitch_delay(painter, t, view, &value, readout.as_deref()),
            "reverse_delay" => fxview::draw_reverse_delay(painter, t, view, &value, readout.as_deref()),
            "stutter" => fxview::draw_stutter(painter, t, view, &value, readout.as_deref()),
            "overdrive" => fxview::draw_drive(painter, t, view, DriveKind::Overdrive, &value, readout.as_deref()),
            "distortion" => fxview::draw_drive(painter, t, view, DriveKind::Distortion, &value, readout.as_deref()),
            "fuzz" => fxview::draw_drive(painter, t, view, DriveKind::Fuzz, &value, readout.as_deref()),
            "amp" => fxview::draw_amp(painter, t, view, &value, readout.as_deref(), slot.file.as_deref()),
            "cab" => fxview::draw_cab(painter, t, view, &value, readout.as_deref(), slot.file.as_deref()),
            "wah" => fxview::draw_wah(painter, t, view, &value, readout.as_deref()),
            "octaver" => fxview::draw_octaver(painter, t, view, &value),
            "synth" => fxview::draw_synth(painter, t, view, &value, readout.as_deref()),
            drums::NAME => {
                let pads = moody_core::drums::pads_of(slot);
                let faces: Vec<fxview::PadFace> = pads
                    .iter()
                    .enumerate()
                    .map(|(n, p)| fxview::PadFace {
                        name: &p.name,
                        key: p.key,
                        choke: p.choke,
                        empty: p.sound.is_none(),
                        outline: self.pad_outline(fx, slot, n),
                        sampled: is_sampled(p),
                    })
                    .collect();
                let pointer = self.pointer_over_view(fx, view);
                fxview::draw_drums(painter, t, view, &faces, self.selected_pad(fx), readout.as_deref(), pointer);
            }
            moody_core::drums::PIANO => {
                let held = match self.mixer.press {
                    MixPress::PianoKey { fx: f, key, .. } if f == fx => Some(key),
                    _ => None,
                };
                fxview::piano::draw_keys(painter, t, view, readout.as_deref(), held)
            }
            "sampler" => {
                let pointer = self.pointer_over_view(fx, view);
                fxview::draw_sampler(painter, t, view, &value, readout.as_deref(), slot.file.as_deref(), pointer)
            }
            "chorus" => fxview::draw_chorus(painter, t, view, &value),
            "flanger" => fxview::draw_flanger(painter, t, view, &value),
            "phaser" => fxview::draw_phaser(painter, t, view, &value),
            "vibrato" => fxview::draw_vibrato(painter, t, view, &value),
            "tremolo" => fxview::draw_tremolo(painter, t, view, &value),
            "granular_delay" => fxview::draw_granular_delay(painter, t, view, &value, readout.as_deref()),
            "multi_tap" => {
                let held = match self.mixer.press {
                    MixPress::Tap { fx: f, n, .. } if f == fx => Some(n),
                    _ => None,
                };
                fxview::draw_multi_tap(painter, t, view, &value, held)
            }
            "saturator" => fxview::draw_saturator(painter, t, view, &value, readout.as_deref()),
            "tuner" => {
                let now = painter.ctx().input(|i| i.time);
                fxview::draw_tuner(painter, t, view, value(tuner::REFERENCE), self.tuner_heard(fx, now));
            }
            _ => {}
        }
    }

    /// A plug-in's panel below its head: why it does not run, or its tools and its
    /// parameters, each with the plug-in's own text for its value.
    fn draw_plugin_params(&self, painter: &Painter, params: &ParamsLayout, slot: &FxSlot) {
        let t = &self.theme;
        let fx = params.fx;
        let rect = params.rect;
        let small = FontId::proportional(10.0);
        // A few lines of text across the panel, from `y`; returns where they end.
        let say = |y: f32, text: &str, colour: Color32| {
            let mut job = egui::text::LayoutJob::single_section(
                text.to_string(),
                egui::TextFormat::simple(FontId::proportional(11.0), colour),
            );
            job.wrap.max_width = rect.width() - 20.0;
            let galley = painter.layout_job(job);
            let bottom = y + galley.size().y;
            painter.galley(pos2(rect.left() + 10.0, y), galley, colour);
            bottom
        };
        let below = rect.top() + PARAMS_HEAD + 4.0;
        if let Some(why) = self.why_missing(slot) {
            let end = say(below, &why, t.text);
            say(end + 8.0, "Its slot can still be bypassed, moved or removed.", t.faint);
            return;
        }
        if self.plugins.is_loading(fx) {
            let end = say(below, &format!("Loading {}…", slot.kind.name()), t.dim);
            say(end + 8.0, "Its slot passes the sound through until then.", t.faint);
            return;
        }
        let frozen = self
            .find_fx(fx)
            .is_some_and(|(chain, _)| chain.is_some_and(|t| self.freeze_state(t) == crate::freeze::FreezeState::Frozen));
        if frozen && !self.plugins.is_running(fx) {
            let end = say(below, "Unloaded: its track is frozen and plays what it rendered.", t.frozen);
            say(end + 8.0, "Unfreeze the track to load it again, with these settings.", t.faint);
            return;
        }
        if !self.plugins.is_running(fx) {
            let why = match self.engine.device() {
                None => "Not running: no audio device is open, so the plug-in has not been started. Its settings are kept.",
                Some(_) => "Not running yet: it starts when the project plays.",
            };
            say(below, why, t.dim);
            return;
        }
        if let Some(editor) = params.editor {
            crate::kit::button::text(painter, t, editor, "Open editor", crate::kit::State::Rest, false);
        }
        if let Some(field) = params.filter {
            let typing = self.mixer.filtering;
            let at = pos2(field.left() + 5.0, field.center().y);
            let (filter, text) = ((&self.mixer.filter, typing), (at, small.clone()));
            crate::kit::value::filter(painter, t, field, crate::kit::value::TYPING_R, filter, "Filter", text);
        }
        let list = crate::scroll::view(painter, params.list, crate::scroll::Axis::Down);
        for (module, row) in &params.headings {
            let y = row.bottom() - 6.0;
            let title = module.replace('/', " / ");
            let words = list.text(pos2(row.left(), y), Align2::LEFT_BOTTOM, title, small.clone(), t.faint);
            let x = if module.is_empty() { row.left() } else { words.right() + 6.0 };
            list.line_segment([pos2(x, y - 5.0), pos2(row.right(), y - 5.0)], Stroke::new(1.0, t.line));
        }
        let dragged = match self.mixer.press {
            MixPress::PluginParam { fx: held, id, value, .. } if held == fx => Some((id, value)),
            _ => None,
        };
        let pointer = self.pointer_over_params(params);
        for (id, row) in &params.plugin_rows {
            let Some(info) = self.mixer.plugin_params.iter().find(|p| p.id == *id) else { continue };
            let held = dragged.filter(|(d, _)| d == id).map(|(_, v)| v);
            let automated = self.fx_auto_value(fx, &id.to_string());
            let value = held.or(automated).or_else(|| self.plugins.param_value(fx, *id)).unwrap_or(info.default);
            let text = self.plugins.param_text(fx, *id, value).unwrap_or_else(|| format!("{value:.2}"));
            let span = info.max - info.min;
            let part = |v: f64| if span > 0.0 { ((v - info.min) / span).clamp(0.0, 1.0) as f32 } else { 0.0 };
            // What the plug-in only reports is dimmed and does not react.
            let state = match (info.read_only, held.is_some()) {
                (true, _) => State::NotNow,
                (false, true) => State::Press,
                (false, false) => State::hovered(*row, pointer),
            };
            let steps = (info.stepped && span >= 1.0).then_some(span.min(u32::MAX as f64) as u32);
            let param = crate::kit::param::Param {
                name: &info.name,
                value: Some(&text),
                at: part(value),
                home: part(info.default),
                steps,
            };
            crate::kit::param::row(&list, t, *row, &param, state);
        }
        if params.plugin_rows.is_empty() {
            let none = if self.mixer.filter.text().trim().is_empty() { "No parameters to show" } else { "Nothing matches" };
            list.text(pos2(rect.left() + 10.0, params.list.top() + 12.0), Align2::LEFT_CENTER, none, small.clone(), t.faint);
        }
        self.draw_params_bar(painter, params);
    }
}

/// A step of a multi-tap's pattern under the pointer: from 0, its level (percent, 0 for no
/// tap) and side, and how far a full level reaches in the picture.
pub(super) struct TapHit {
    n: usize,
    pub(super) level: f64,
    side: f64,
    reach: f32,
}

/// The rows a panel shows, with what they are set to, and the built-in they are of: a
/// built-in's own, or in a pedal board's window the selected node's.
pub(super) fn panel_params<'a>(slot: &'a FxSlot, layout: &ParamsLayout) -> Option<board::PanelParams<'a>> {
    match (&layout.board, layout.open_board) {
        (Some(_), _) => board::node_params(slot, layout.node),
        (None, Some(_)) if !slot.board().exposed.is_empty() => board::face_params(slot),
        _ => {
            let (descs, values) = slot_params(slot)?;
            Some((descs, std::borrow::Cow::Borrowed(values), builtin_name(slot)?))
        }
    }
}

/// A pedal board's rows, in columns across its window's width, each as tall as the room
/// under the graph; `list_h` the tallest column.
/// A Piano window's rows, a column per group right of its pedals, each headed by its group;
/// `list_h` the tallest, or the pedals' height where they are taller.
fn piano_rows(layout: &mut ParamsLayout, list: Rect, lines: &[(Option<&'static str>, &'static str, f32)]) {
    let pedals = layout.pedals.iter().fold(Rect::NOTHING, |all, (_, r)| all.union(*r));
    let list = Rect::from_min_max(pos2(pedals.right() + 12.0, list.top()), list.max);
    let groups = lines.iter().filter(|l| l.0.is_none()).count().max(1);
    let gap = 12.0;
    let w = (list.width() - 15.0 - gap * (groups - 1) as f32) / groups as f32;
    let (mut column, mut y, mut tallest) = (-1i32, 0.0f32, pedals.bottom() + 4.0 - list.top());
    for (name, heading, h) in lines {
        if name.is_none() {
            column += 1;
            y = 0.0;
        }
        let x = list.left() + 7.0 + column.max(0) as f32 * (w + gap);
        let row = Rect::from_min_size(pos2(x, list.top() + y), vec2(w, *h));
        match name {
            Some(name) => layout.rows.push((name, row)),
            None => layout.headings.push((heading.to_string(), row)),
        }
        y += h + 2.0;
        tallest = tallest.max(y);
    }
    layout.list = list;
    layout.list_h = tallest;
}

fn board_rows(layout: &mut ParamsLayout, list: Rect, lines: &[(Option<&'static str>, &'static str, f32)]) {
    const COLUMNS: usize = 3;
    const GAP: f32 = 24.0;
    let room = list.height().max(PARAM_H * 6.0);
    // Room before each row for its mark.
    const MARK: f32 = 16.0;
    let w = (list.width() - 16.0 - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32 - MARK;
    let (mut column, mut y, mut most) = (0usize, 0.0f32, 0.0f32);
    for (n, (name, heading, h)) in lines.iter().enumerate() {
        // A heading does not end a column: it goes over with its first row.
        let next = if name.is_none() { lines.get(n + 1).map_or(0.0, |l| l.2 + 2.0) } else { 0.0 };
        if y > 0.0 && y + h + next > room && column + 1 < COLUMNS {
            (column, y) = (column + 1, 0.0);
        }
        let left = list.left() + 7.0 + MARK + column as f32 * (w + MARK + GAP);
        let row = Rect::from_min_size(pos2(left, list.top() + y), vec2(w, *h));
        match name {
            Some(name) => {
                let mark = Rect::from_center_size(pos2(left - MARK * 0.5 - 1.0, row.top() + 9.0), vec2(14.0, 14.0));
                if let Some(board) = &mut layout.board {
                    board.marks.push((name, mark));
                }
                layout.rows.push((name, row))
            }
            None => layout.headings.push((heading.to_string(), row)),
        }
        y += h + 2.0;
        most = most.max(y);
    }
    layout.list = list;
    layout.list_h = most;
}

/// Whether a pad's value `id` is a row: a sampled pad has no Character, which only the
/// Moody kit's voices have.
fn drum_row_shown(slot: &FxSlot, pad: usize, id: u32) -> bool {
    let sampled = moody_core::drums::pads_of(slot)
        .get(pad)
        .is_some_and(|p| matches!(p.sound, Some(PadSound::File(_) | PadSound::Slice { .. })));
    !(sampled && id % drums::PER_PAD == drums::CHARACTER)
}

/// A row's name: a Drum machine's Tone and Character are named by the pad's voice (a kick's
/// Click and Drive, a hat's Tone and Metal).
fn drum_row_title(slot: &FxSlot, desc: &ParamDesc) -> &'static str {
    if builtin_name(slot) != Some(drums::NAME) || desc.id >= drums::VELOCITY {
        return desc.title;
    }
    let pad = (desc.id / drums::PER_PAD) as usize;
    let voice = match moody_core::drums::pads_of(slot).get(pad).and_then(|p| p.sound.clone()) {
        Some(PadSound::Voice(name)) => drums::Voice::of(&name),
        _ => None,
    };
    match (voice, desc.id % drums::PER_PAD) {
        (Some(v), drums::TONE) => v.knobs().0,
        (Some(v), drums::CHARACTER) => v.knobs().1,
        _ => desc.title,
    }
}

/// Whether a pad plays a sound file (or a stretch of one), not a sound Moody makes.
fn is_sampled(pad: &moody_model::Pad) -> bool {
    matches!(pad.sound, Some(PadSound::File(_) | PadSound::Slice { .. }))
}
