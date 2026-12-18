//! The pointer in the mixer: a press, its drag and its release, the wheel and the
//! context menu.

use super::*;
use crate::finer::{FINE, Finer};
use crate::gestures::mixer as places;
use crate::gestures::{ALT, SHIFT};
use crate::gestures::{Kind, Place};
use crate::kit::fader::Fader;

impl App {
    pub(super) fn mixer_pointer(&mut self, ui: &mut egui::Ui, zone: Rect) {
        let pointer = self.pointer_in(Part::Lower, zone);
        let Pointer { hover, over, pressed, down, released, secondary, mods, now, .. } = pointer;
        self.mixer.pointed = over.map(|p| (p, down));
        self.mixer.seen = Some(pointer);
        let events = self.turned(&pointer);

        let layout = self.mixer_layout_in(zone);
        // A file dropped on a convolution's, a cab's or an amp's picture is what it plays,
        // and imports nothing.
        if let Some((fx, pad)) = over.and_then(|p| self.pad_at(p))
            && self.files_dropped()
        {
            let dropped = self.take_dropped(Part::Lower);
            self.drop_on_pad(fx, pad, dropped.iter().map(|f| f.path().to_path_buf()).collect());
        }
        if let Some((fx, place)) = over.and_then(|p| self.file_taker_at(p))
            && self.files_dropped()
        {
            let dropped = self.take_dropped(Part::Lower);
            if let Some(path) = dropped.first().map(|f| f.path().to_path_buf()) {
                self.did(place, Kind::Drop);
                self.run_command("fx.set_file", json!({ "fx": fx.to_string(), "path": path.to_string_lossy() }));
            }
        }
        // A press anywhere but in the level being typed sets it.
        if pressed && let Some(edit) = &self.mixer.edit {
            let field = match edit.param {
                Some((_, desc)) => layout
                    .params
                    .as_ref()
                    .and_then(|ps| ps.rows.iter().find(|(n, _)| *n == desc.name))
                    .map(|(_, r)| value_rect(*r)),
                None => layout.strip(edit.track).map(|s| s.level),
            };
            if !hover.is_some_and(|p| field.is_some_and(|f| f.contains(p))) {
                self.finish_level_edit(true);
            }
        }
        // A press anywhere but in the filter leaves it.
        if pressed && self.mixer.filtering {
            let field = layout.params.as_ref().and_then(|ps| ps.filter);
            if !hover.is_some_and(|p| field.is_some_and(|f| f.contains(p))) {
                self.mixer.filtering = false;
            }
        }
        if let Some(p) = over.filter(|_| pressed) {
            self.mixer_press(p, &layout, mods, now);
            self.mixer.finer = Finer::new(p, mods.shift);
        }
        self.follow_zone_grip(pointer);
        if let (true, Some(p)) = (down, hover) {
            self.mixer_drag(p, Some(&layout), mods);
        }
        if released {
            self.mixer_release(hover, now);
        }
        if let Some(p) = over.filter(|_| secondary) {
            self.mixer_context(p, &layout);
        }
        // The wheel scrolls a plug-in's parameters under it, or a strip's fx list that has
        // more than fit; elsewhere the strips go sideways, by a trackpad or by the wheel.
        for event in &events {
            let (egui::Event::MouseWheel { .. }, Some(p)) = (event, over) else { continue };
            let d = crate::scroll::wheel(std::slice::from_ref(event));
            if let Some((fx, band)) = self.eq_handle_at(&layout, p) {
                self.did(places::EQ_POINT, Kind::Wheel);
                self.wheel_q(fx, band, d.y, now);
                continue;
            }
            let params = layout.params.as_ref().filter(|ps| ps.list.contains(p));
            let fx_list = layout.strip_at(p).filter(|s| s.fx_hidden > 0 && s.fx_area.contains(p) && d.y.abs() > d.x.abs());
            let monitor = &layout.monitor;
            let place = self.mixer_place(&layout, p);
            if let Some(params) = params {
                let most = (params.list_h - params.list.height()).max(0.0);
                if most > 0.0 {
                    self.did(place, Kind::Wheel);
                }
                self.mixer.param_scroll = (self.mixer.param_scroll - d.y).clamp(0.0, most);
            } else if monitor.fx_hidden > 0 && monitor.fx_area.contains(p) {
                self.did(place, Kind::Wheel);
                self.mixer.monitor_scroll = (self.mixer.monitor_scroll - d.y).clamp(0.0, monitor.fx_scroll_most());
            } else if let Some(strip) = fx_list {
                self.did(place, Kind::Wheel);
                let most = strip.fx_hidden as f32 * ROW_H;
                let scroll = self.mixer.fx_scroll.entry(strip.track).or_default();
                *scroll = (*scroll - d.y).clamp(0.0, most);
            } else if layout.area.contains(p) {
                if layout.content_w > layout.area.width() {
                    self.did(place, Kind::Wheel);
                }
                self.mixer.scroll_x -= if d.x != 0.0 { d.x } else { d.y };
            }
        }
        let most = (layout.content_w - layout.area.width()).max(0.0);
        self.mixer.scroll_x = self.mixer.scroll_x.clamp(0.0, most);
        if let Some(params) = &layout.params {
            self.mixer.param_scroll = self.mixer.param_scroll.clamp(0.0, (params.list_h - params.list.height()).max(0.0));
        }

        let icon = match &self.mixer.press {
            _ if self.zone.grip.held() => Some(CursorIcon::ResizeVertical),
            // A knob turns up as well as right: the cursor says up.
            MixPress::Fader { .. } | MixPress::Pan { .. } | MixPress::Tap { .. } => Some(CursorIcon::ResizeVertical),
            MixPress::Send { .. } | MixPress::Param { .. } | MixPress::PluginParam { .. } => Some(CursorIcon::ResizeHorizontal),
            MixPress::Fx { moved: true, copy: true, .. } => Some(CursorIcon::Copy),
            MixPress::Fx { moved: true, .. } | MixPress::EqBand { .. } => Some(CursorIcon::Grabbing),
            _ => over.and_then(|p| {
                let strip = layout.strip_at(p);
                if self.eq_handle_at(&layout, p).is_some() {
                    Some(CursorIcon::Grab)
                } else if layout.grip().contains(p)
                    || layout.params.as_ref().and_then(|ps| self.tap_in(ps, p)).is_some_and(|tap| tap.level > 0.0)
                    || strip.is_some_and(|s| s.fader.contains(p) || s.pan.is_some_and(|r| r.contains(p)))
                {
                    Some(CursorIcon::ResizeVertical)
                } else if strip.is_some_and(|s| s.sends.iter().any(|(_, r)| r.contains(p)))
                    || layout.params.as_ref().is_some_and(|ps| ps.rows.iter().any(|(_, r)| r.contains(p)))
                    || layout.params.as_ref().is_some_and(|ps| self.settable_param_at(ps, p).is_some())
                {
                    Some(CursorIcon::ResizeHorizontal)
                } else if layout.params.as_ref().is_some_and(|ps| ps.filter.is_some_and(|r| r.contains(p))) {
                    Some(CursorIcon::Text)
                } else {
                    None
                }
            }),
        };
        if let Some(icon) = icon {
            ui.ctx().set_cursor_icon(icon);
        }
    }

    fn mixer_press(&mut self, p: Pos2, layout: &MixerLayout, mods: egui::Modifiers, now: f64) {
        self.mixer.press = MixPress::None;
        if self.mixer.wheel_q.take().is_some() {
            self.session.commit_preview();
        }
        if self.press_zone_grip(layout.grip(), p, now) {
            // Nor is a press on another control after it a double click there.
            self.mixer.clicked.forget();
            return;
        }
        if self.press_panel_close(Lower::Mixer, layout.close, p) {
            return;
        }
        self.press_on(self.mixer_place(layout, p));
        if let Some(n) = layout.shows.iter().position(|r| r.contains(p)) {
            let shows = [Shows::Shown, Shows::Path][n];
            self.does(Kind::Click);
            if shows != self.mixer.shows {
                self.mixer_shows(shows.name());
            }
            return;
        }
        if let Some(params) = layout.params.as_ref().filter(|ps| ps.rect.contains(p)) {
            return self.press_param(p, params, now);
        }
        let monitor = &layout.monitor;
        if monitor.rect.contains(p) {
            const TOGGLES: [&str; 4] =
                ["monitor.toggle_dim", "monitor.toggle_mono", "monitor.toggle_swap", "monitor.toggle_mute"];
            if let Some(n) = monitor.buttons.iter().position(|b| b.contains(p)) {
                self.does(Kind::Click);
                self.audio_command(TOGGLES[n], &Value::Null);
            } else if let Some((fx, row)) = monitor.fx.iter().find(|(_, r)| r.contains(p)) {
                self.does(Kind::Click);
                if bypass_switch(*row).contains(p) {
                    self.act("fx.toggle_bypass", json!({ "fx": fx.to_string() }));
                } else {
                    self.open_params(if self.mixer.open_fx == Some(*fx) { None } else { Some(*fx) });
                }
            } else if monitor.fx_add.contains(p) {
                self.mixer.press = MixPress::Plus { action: "monitor.add_fx", given: Value::Null, rect: monitor.fx_add };
            } else if monitor.fader.contains(p) {
                if self.double(Clicked::Monitor, now) {
                    self.does(Kind::Double);
                    self.set_monitor(|m| m.level_db = 0.0, true);
                } else {
                    let (foot, top) = monitor.travel();
                    let orig = self.monitor_section().level_db;
                    self.mixer.press = MixPress::Monitor { at: p.y, orig, span: foot - top };
                }
            }
            return;
        }
        let Some(strip) = layout.strip_at(p).cloned() else { return };
        let track = strip.track;
        if strip.eq.contains(p) {
            // The second press of a double click: the EQ's window, and the column as it was.
            let eq = chain_of(self, track).iter().find(|s| builtin_name(s) == Some("eq")).map(|s| s.id);
            if let (Some(fx), true) = (eq, self.double(Clicked::Thumbnail(track), now)) {
                self.does(Kind::Double);
                self.open_params(self.mixer.was_open);
                return self.open_fx_window(fx);
            }
            self.does(Kind::Click);
            self.mixer.was_open = self.mixer.open_fx;
            return self.press_thumbnail(track);
        }
        if let Some((fx, row)) = strip.fx.iter().find(|(_, r)| r.contains(p)) {
            let plugin = chain_of(self, track).iter().any(|s| s.id == *fx && is_plugin(s));
            if bypass_switch(*row).contains(p) {
                self.does(Kind::Click);
                self.act("fx.toggle_bypass", json!({ "fx": fx.to_string() }));
            } else if self.double(Clicked::Fx(*fx), now) {
                self.does(Kind::Double);
                let fx = *fx;
                if plugin {
                    // A double click on a plug-in's name opens its own editor; its panel stays.
                    self.open_params(Some(fx));
                    self.open_editor_of(fx);
                } else {
                    // On a built-in's it opens its window, and the column is as it was
                    // before the first click.
                    self.open_params(self.mixer.was_open);
                    self.open_fx_window(fx);
                }
            } else {
                self.mixer.press = MixPress::Fx { fx: *fx, at: p, now: p, moved: false, copy: false, drop: None, refused: false };
            }
        } else if strip.fx_add.contains(p) {
            self.mixer.press =
                MixPress::Plus { action: "fx.add", given: json!({ "track": chain_arg(track) }), rect: strip.fx_add };
        } else if let (Some(format), Some(id)) = (strip.format, track)
            && format.contains(p)
        {
            self.does(Kind::Click);
            // As the buttons: on all the selected tracks when its track is one.
            if !self.session.view().selection.tracks.contains(&id) {
                self.select_only(id);
            }
            let mono = self.session.project().track(id).is_some_and(|t| t.props.format == ChannelFormat::Mono);
            self.act("track.set_format", json!({ "format": if mono { "stereo" } else { "mono" } }));
        } else if strip.output.contains(p) {
            // A track in a folder plays through it: there is nothing to choose.
            let slot = track.and_then(|id| self.session.project().slot_of(id));
            let in_folder = slot.is_some_and(|s| matches!(s.parent, moody_model::Parent::Track(_)));
            let to_port = track.and_then(|id| self.session.project().track(id)).is_some_and(|t| t.props.midi_out.is_some());
            if let (false, true, Some(id)) = (in_folder, to_port, track) {
                // Its MIDI goes to a port (I-5): the row chooses that port and channel.
                self.select_only(id);
                self.mixer.press = MixPress::Plus { action: "track.set_midi_output", given: json!({}), rect: strip.output };
            } else if !in_folder {
                let given = json!({ "track": chain_arg(track) });
                self.mixer.press = MixPress::Plus { action: "track.set_output", given, rect: strip.output };
            }
        } else if let Some((send, row)) = strip.sends.iter().find(|(_, r)| r.contains(p)) {
            let send = *send;
            if self.double(Clicked::Send(send), now) {
                self.does(Kind::Double);
                self.act("send.set_level", json!({ "send": send.to_string(), "db": 0.0 }));
            } else if let Some(found) = self.find_send(send) {
                let owner = self.send_owner(send);
                let orig = self.automated_value(owner, &AutoTarget::Send { send }).unwrap_or(found.gain_db);
                self.mixer.press = MixPress::Send { send, at: p.x, orig, span: row.width() };
            }
        } else if let (Some(add), Some(id)) = (strip.send_add, track)
            && add.contains(p)
        {
            self.select_only(id);
            self.mixer.press = MixPress::Plus { action: "send.add", given: Value::Null, rect: add };
        } else if let (Some(pan), Some(id)) = (strip.pan, track)
            && pan.contains(p)
        {
            if self.double(Clicked::Pan(id), now) {
                self.does(Kind::Double);
                self.select_only(id);
                if !self.automate_once(AutoOwner::Track(id), &AutoTarget::Pan, 0.0) {
                    self.act("track.set_pan", json!({ "pan": 0.0 }));
                }
            } else {
                let orig = self.shown_value(AutoOwner::Track(id), &AutoTarget::Pan).unwrap_or(0.0);
                self.mixer.press = MixPress::Pan { track: id, at: p, orig };
            }
        } else if let (Some(buttons), Some(id)) = (strip.buttons, track)
            && let Some(n) = buttons.iter().position(|b| b.contains(p))
            // A click track has no arm button, as on its header; nor a track with no input.
            && !(n == 3 && self.session.project().track(id).is_some_and(|t| !crate::app::can_arm(t)))
        {
            self.does(Kind::Click);
            // ⌘ on S solos its track alone.
            if n == 2 && mods.command {
                return self.act("track.solo_alone", json!({ "track": id.to_string() }));
            }
            // M, S and R as on a header: at the press, and a swipe carries the state on.
            if n > 0 {
                let action = crate::timeline::header::SWITCHES[n - 1];
                let swipe = self.switch_pressed(id, action, p);
                self.preview_swipe(&swipe);
                self.mixer.press = MixPress::Switch { n, swipe };
                return;
            }
            // A button works on all the selected tracks when its track is one.
            if !self.session.view().selection.tracks.contains(&id) {
                self.select_only(id);
            }
            self.act("track.toggle_phase", Value::Null);
        } else if strip.fader.contains(p) {
            if self.double(Clicked::Fader(track), now) {
                self.does(Kind::Double);
                self.set_level(track, 0.0, false);
            } else {
                let (foot, top) = strip.travel();
                self.mixer.press = MixPress::Fader { track, at: p.y, orig: self.level_of(track), span: foot - top };
            }
        } else if strip.level.contains(p) {
            self.does(Kind::Click);
            self.mixer.edit = Some(LevelEdit {
                track,
                text: TextField::selected(db_text(self.level_of(track)).replace('−', "-")),
                param: None,
            });
        } else if let Some(id) =
            track.filter(|id| strip.name.contains(p) && !mods.command && self.double(Clicked::Name(*id), now))
        {
            // Started at the release, so that this press does not end it at once.
            self.does(Kind::Double);
            self.mixer.press = MixPress::Rename(id);
        } else if let Some(id) = track {
            // The name, or anywhere else on the strip: the track is selected as by its header.
            self.does(Kind::Click);
            if mods.command {
                let tracks = &mut self.session.view_mut().selection.tracks;
                if !tracks.remove(&id) {
                    tracks.insert(id);
                }
                self.track_anchor = Some(id);
            } else {
                self.select_only(id);
            }
        }
    }

    /// The place of the table of gestures under `p`, by the order `mixer_press` goes by: what
    /// a press, a right click and the wheel there are on. The zone's top edge is not asked for.
    fn mixer_place(&self, layout: &MixerLayout, p: Pos2) -> Place {
        if p.y < crate::panel::bar_bottom(layout.line) {
            return if layout.shows.iter().any(|r| r.contains(p)) { places::SHOWS } else { places::LINE };
        }
        if let Some(params) = layout.params.as_ref().filter(|ps| ps.rect.contains(p)) {
            return self.detail_place(params, p);
        }
        let monitor = &layout.monitor;
        if monitor.rect.contains(p) {
            return if monitor.buttons.iter().any(|b| b.contains(p)) {
                places::MONITOR_BUTTON
            } else if let Some((_, row)) = monitor.fx.iter().find(|(_, r)| r.contains(p)) {
                if bypass_switch(*row).contains(p) { places::MONITOR_FX_SWITCH } else { places::MONITOR_FX_NAME }
            } else if monitor.fx_add.contains(p) {
                places::MONITOR_FX_ADD
            } else if monitor.fader.contains(p) {
                places::MONITOR_FADER
            } else {
                places::MONITOR_REST
            };
        }
        let Some(strip) = layout.strip_at(p) else { return places::AROUND };
        let has = |rect: Option<Rect>| rect.is_some_and(|r| r.contains(p));
        let track = strip.track.and_then(|id| self.session.project().track(id));
        if strip.eq.contains(p) {
            places::EQ_THUMB
        } else if let Some((_, row)) = strip.fx.iter().find(|(_, r)| r.contains(p)) {
            if bypass_switch(*row).contains(p) { places::FX_SWITCH } else { places::FX_NAME }
        } else if strip.fx_add.contains(p) {
            places::FX_ADD
        } else if strip.track.is_some() && has(strip.format) {
            places::FORMAT
        } else if strip.output.contains(p) {
            places::OUTPUT
        } else if strip.sends.iter().any(|(_, r)| r.contains(p)) {
            places::SEND
        } else if strip.track.is_some() && has(strip.send_add) {
            places::SEND_ADD
        } else if strip.track.is_some() && has(strip.pan) {
            places::PAN
        } else if let (Some(buttons), Some(_)) = (strip.buttons, strip.track)
            && let Some(n) = buttons.iter().position(|b| b.contains(p))
            && !(n == 3 && track.is_some_and(|t| !crate::app::can_arm(t)))
        {
            [places::PHASE, places::MUTE, places::SOLO, places::ARM][n]
        } else if strip.fader.contains(p) {
            places::FADER
        } else if strip.level.contains(p) {
            places::LEVEL
        } else if strip.track.is_some() {
            places::NAME
        } else {
            places::MASTER_REST
        }
    }

    /// The track whose send `send` is.
    fn send_owner(&self, send: SendId) -> AutoOwner {
        let tracks = self.session.project().tracks_flat();
        let track = tracks.into_iter().find(|(t, _)| t.props.sends.iter().any(|s| s.id == send));
        AutoOwner::Track(track.map_or(TrackId::new(), |(t, _)| t.id))
    }

    fn find_send(&self, send: SendId) -> Option<moody_model::Send> {
        let project = self.session.project();
        project.tracks_flat().into_iter().find_map(|(t, _)| t.props.sends.iter().find(|s| s.id == send).cloned())
    }

    /// A swipe from a strip's M, S or R over the same button of other strips.
    fn mixer_swipe(&mut self, p: Pos2, layout: Option<&MixerLayout>, n: usize) {
        let Some(layout) = layout else { return };
        let MixPress::Switch { swipe, .. } = &mut self.mixer.press else { return };
        let on = |p: Pos2| {
            let strip = layout.strip_at(p)?;
            let track = strip.track.filter(|_| strip.buttons.is_some_and(|b| b[n].contains(p)))?;
            let no_arm = self.session.project().track(track).is_some_and(|t| !crate::app::can_arm(t));
            (!(n == 3 && no_arm)).then_some(track)
        };
        // Every point of the way since the last frame: a quick swipe skips no strip.
        let passed: Vec<TrackId> = swipe.path_to(p).into_iter().filter_map(on).collect();
        let MixPress::Switch { swipe, .. } = &mut self.mixer.press else { return };
        if passed.into_iter().fold(false, |new, track| swipe.passes(track) | new) {
            let swipe = swipe.clone();
            self.does(Kind::Drag);
            self.preview_swipe(&swipe);
        }
    }

    /// `layout` is the mixer's, where the press is one of its; a window's press has none.
    pub(super) fn mixer_drag(&mut self, p: Pos2, layout: Option<&MixerLayout>, mods: egui::Modifiers) {
        // ⇧ makes a drag finer, as it does everywhere a value is dragged: read every frame,
        // and what was dragged before it changed stays. `d` is the way dragged from the press.
        let d = self.mixer.finer.moved(p, mods.shift, FINE);
        // A press that has become a drag is not the first of a double click.
        let far = match self.mixer.press {
            MixPress::Fader { at, .. } | MixPress::Monitor { at, .. } => (p.y - at).abs() > 2.0,
            MixPress::Pan { at, .. } => (p - at).length() > 2.0,
            MixPress::Send { at, .. } | MixPress::Param { at, .. } => (p.x - at).abs() > 2.0,
            MixPress::PluginParam { at, .. } => (p.x - at).abs() > 2.0,
            MixPress::Fx { moved, .. } => moved,
            MixPress::EqBand { at, .. } | MixPress::Tap { at, .. } => (p - at).length() > 2.0,
            MixPress::BoardNode { at, .. } => (p - at).length() > 2.0,
            MixPress::BoardWire { .. } | MixPress::BoardLead { .. } => true,
            MixPress::BoardAmount { at, .. } => (p.y - at.y).abs() > 2.0,
            MixPress::BoardPan { at, .. } => (p - at).length() > 2.0,
            _ => false,
        };
        if far {
            self.mixer.clicked.forget();
        }
        match self.mixer.press {
            MixPress::None | MixPress::Plus { .. } | MixPress::Rename(_) | MixPress::PianoPedal { .. } => {}
            MixPress::BoardNode { .. }
            | MixPress::BoardWire { .. }
            | MixPress::BoardPan { .. }
            | MixPress::BoardLead { .. }
            | MixPress::BoardAmount { .. } => self.drag_board(p),
            MixPress::Switch { n, .. } => self.mixer_swipe(p, layout, n),
            // Where the pointer is back where it was pressed, the value is what it was:
            // a click is not an edit, and the law's round trip does not creep.
            MixPress::Monitor { orig, span, .. } => {
                if d.y != 0.0 {
                    self.does_live(Kind::Drag, SHIFT);
                }
                let db = Fader::dragged(orig, -d.y, span);
                self.set_monitor(|m| m.level_db = db, false);
            }
            MixPress::Fader { track, orig, span, .. } => {
                let db = Fader::dragged(orig, -d.y, span);
                if d.y != 0.0 || self.session.previewing() {
                    self.does_live(Kind::Drag, SHIFT);
                    self.set_level(track, db, true);
                }
            }
            MixPress::Pan { track, orig, .. } => {
                if d == egui::Vec2::ZERO && !self.session.previewing() {
                    return;
                }
                self.does_live(Kind::Drag, SHIFT);
                // Up or right turns it right, as a knob does in Logic and Cubase.
                let pan = crate::kit::knob::dragged(orig, d);
                self.select_only(track);
                if !self.automate(AutoOwner::Track(track), &AutoTarget::Pan, pan) {
                    self.preview("track.set_pan", json!({ "pan": pan }));
                }
            }
            MixPress::Send { send, orig, span, .. } => {
                if d.x == 0.0 && !self.session.previewing() {
                    return;
                }
                self.does_live(Kind::Drag, SHIFT);
                let db = if d.x == 0.0 { orig } else { fader_db(fader_pos(orig) + (d.x / span) as f64) };
                if !self.automate(self.send_owner(send), &AutoTarget::Send { send }, db) {
                    self.preview("send.set_level", json!({ "send": send.to_string(), "db": db }));
                }
            }
            MixPress::Param { fx, desc, orig, span, .. } => {
                if d.x == 0.0 && !self.session.previewing() {
                    return;
                }
                self.does_live(Kind::Drag, SHIFT);
                // Along the unit's law: a frequency moves by octaves, a time by doublings.
                let value = if d.x == 0.0 { orig } else { desc.value_at(desc.position(orig) + (d.x / span) as f64) };
                let target = AutoTarget::Param { fx, param: desc.name.to_string() };
                if !self.automate(self.fx_owner(fx), &target, value) {
                    self.preview("fx.set_param", json!({ "fx": fx.to_string(), "param": desc.name, "value": value }));
                }
            }
            MixPress::EqBand { fx, band, orig: (freq, gain, q), plot, .. } => {
                if d == egui::Vec2::ZERO && !self.session.previewing() {
                    return;
                }
                self.does_live(Kind::Drag, SHIFT | ALT);
                let n = band + 1;
                let values = if mods.alt {
                    // ⌥: up and down is the Q, narrower upwards.
                    let desc = eq::PARAMS[band * eq::PER_BAND as usize + eq::Q as usize];
                    let q = desc.value_at(desc.position(q) + (-d.y / 150.0) as f64);
                    format!("q_{n}={q}")
                } else {
                    let x = plot.x(freq) + d.x;
                    let y = plot.y(gain) + d.y;
                    let freq = plot.freq(x).clamp(20.0, 20_000.0);
                    let Some(bands) = self.find_fx(fx).and_then(|(_, slot)| eq_bands(&slot)) else { return };
                    let kind = bands[band].kind;
                    // A type with no gain moves sideways only.
                    let gain = if eq::has_gain(kind) { plot.db(y).clamp(-24.0, 24.0) } else { gain };
                    format!("freq_{n}={freq} gain_{n}={gain}")
                };
                self.preview("fx.set_params", json!({ "fx": fx.to_string(), "values": values }));
            }
            MixPress::PianoKey { fx, key, view } => {
                // A glissando: each key passed is played, the one before let go.
                let Some((next, _)) = fxview::piano::key_at(view, pos2(p.x, view.center().y)) else { return };
                if next != key {
                    self.does(Kind::Drag);
                    self.piano_send(fx, [0x80, key, 64]);
                    self.piano_send(fx, [0x90, next, fxview::piano::GLISSANDO]);
                    self.mixer.press = MixPress::PianoKey { fx, key: next, view };
                }
            }
            MixPress::Tap { fx, n, orig, down, reach, .. } => {
                if d.y == 0.0 && !self.session.previewing() {
                    return;
                }
                self.does_live(Kind::Drag, SHIFT);
                // The bar's end follows the pointer; a drag never takes the tap away.
                let toward = if down { d.y } else { -d.y };
                let level = (orig + 100.0 * (toward / reach.max(1.0)) as f64).clamp(1.0, 100.0);
                let param = format!("step_{}", n + 1);
                let target = AutoTarget::Param { fx, param: param.clone() };
                if !self.automate(self.fx_owner(fx), &target, level) {
                    self.preview("fx.set_param", json!({ "fx": fx.to_string(), "param": param, "value": level }));
                }
            }
            MixPress::PluginParam { fx, id, orig, value, range: (min, max), stepped, span, .. } => {
                let mut next = (orig + (d.x / span) as f64 * (max - min)).clamp(min, max);
                if stepped {
                    next = next.round();
                }
                if d.x == 0.0 {
                    next = orig;
                }
                if next != value {
                    self.does_live(Kind::Drag, SHIFT);
                    let target = AutoTarget::Param { fx, param: id.to_string() };
                    if !self.automate(self.fx_owner(fx), &target, next) {
                        self.plugins.set_param(fx, id, next);
                    }
                    if let MixPress::PluginParam { value, .. } = &mut self.mixer.press {
                        *value = next;
                    }
                }
            }
            MixPress::Fx { fx, at, moved, .. } => {
                if !moved && (p - at).length() < 4.0 {
                    return;
                }
                let Some(layout) = layout else { return };
                // Carried, it is not the first press of a double click.
                self.mixer.clicked.forget();
                self.does_live(Kind::Drag, ALT);
                // ⌥ is read as it is held now: what counts is how the fx is let go.
                let copy = mods.alt;
                let drop = self.fx_drop(fx, p, layout, copy);
                let refused = layout.monitor.rect.contains(p);
                self.mixer.press = MixPress::Fx { fx, at, now: p, moved: true, copy, drop, refused };
            }
        }
    }

    /// Where a dragged fx would go if let go at `p`: into the fx list of the strip under it.
    /// None where it would stay as it is; a copy can go anywhere, beside its source too.
    fn fx_drop(&self, fx: FxId, p: Pos2, layout: &MixerLayout, copy: bool) -> Option<FxDrop> {
        let strip = layout.strip_at(p)?;
        let chain = chain_of(self, strip.track);
        let place = match strip.fx_area.expand2(vec2(0.0, 6.0)).contains(p) {
            true => (((p.y - strip.fx_area.top()) / ROW_H).round().max(0.0) as usize).min(strip.fx.len()) + strip.fx_first,
            // Anywhere else on the strip: after its last fx.
            false => chain.len(),
        };
        let from = chain.iter().position(|s| s.id == fx);
        if !copy && from.is_some_and(|from| place == from || place == from + 1) {
            return None;
        }
        Some(FxDrop { chain: strip.track, place })
    }

    /// The control held is let go, by the button or by Escape: a lane it wrote in touch
    /// goes back to its curve.
    pub(crate) fn mixer_let_go(&mut self) {
        let held = match &self.mixer.press {
            MixPress::Fader { track, .. } => Some((crate::automation::owner(*track), AutoTarget::Gain)),
            MixPress::Pan { track, .. } => Some((AutoOwner::Track(*track), AutoTarget::Pan)),
            MixPress::Send { send, .. } => Some((self.send_owner(*send), AutoTarget::Send { send: *send })),
            MixPress::Param { fx, desc, .. } => {
                Some((self.fx_owner(*fx), AutoTarget::Param { fx: *fx, param: desc.name.into() }))
            }
            MixPress::PluginParam { fx, id, .. } => {
                Some((self.fx_owner(*fx), AutoTarget::Param { fx: *fx, param: id.to_string() }))
            }
            _ => None,
        };
        if let Some((owner, target)) = held {
            self.let_go(owner, &target);
        }
    }

    pub(super) fn mixer_release(&mut self, at: Option<Pos2>, now: f64) {
        self.mixer_let_go();
        match std::mem::replace(&mut self.mixer.press, MixPress::None) {
            MixPress::Plus { action, given, rect } => {
                if at.is_some_and(|p| rect.contains(p)) {
                    self.does(Kind::Click);
                    self.run_menu_with(action, given);
                }
            }
            MixPress::Rename(track) => {
                let text = self.session.project().track(track).map(|t| t.props.name.clone());
                self.rename = text.map(|text| crate::app::Rename {
                    track,
                    text: TextField::selected(text),
                    lane: None,
                    control: None,
                    drum: None,
                });
            }
            MixPress::Fx { fx, moved: false, .. } => {
                // A click on the name opens its parameters, or closes them.
                self.does(Kind::Click);
                self.mixer.was_open = self.mixer.open_fx;
                self.open_params(if self.mixer.open_fx == Some(fx) { None } else { Some(fx) });
            }
            // The monitor's chain is this machine's, with no undo: nothing is dragged into it.
            MixPress::Fx { moved: true, refused: true, copy, .. } => {
                let what = if copy { "copied" } else { "moved" };
                self.message =
                    format!("the monitor's fx are this machine's, not the project's: none is {what} there, its + adds one");
            }
            MixPress::Fx { fx, drop: Some(drop), copy: true, .. } => {
                // The place is counted in the chain as it is: nothing leaves it.
                self.act("fx.copy", json!({ "fx": fx.to_string(), "index": drop.place, "track": chain_arg(drop.chain) }));
            }
            MixPress::Fx { fx, drop: Some(drop), .. } => {
                let same = chain_of(self, drop.chain).iter().position(|s| s.id == fx);
                // Counted in the chain without the fx, as `fx.move` places it.
                let index = match same {
                    Some(from) if drop.place > from => drop.place - 1,
                    _ => drop.place,
                };
                let mut args = json!({ "fx": fx.to_string(), "index": index });
                if same.is_none() {
                    args["track"] = json!(chain_arg(drop.chain));
                }
                self.act("fx.move", args);
            }
            // A click on a value, not a drag: it is typed in place.
            MixPress::Param { fx, desc, on_value: true, .. } if !self.session.previewing() => {
                let value = self.find_fx(fx).and_then(|(_, slot)| match moody_core::board::is_board(&slot) {
                    // A node's value is shown as its own built-in shows it.
                    true => {
                        let (_, v) = moody_core::board::value(&slot, desc.name)?;
                        let name = match moody_model::board::Board::parse_key(desc.name) {
                            moody_model::board::ValueKey::Node(id, _) => match &slot.board().node(id)?.kind {
                                FxKind::Builtin { name, .. } => moody_dsp::fx::builtin_or_node(name)?.name,
                                FxKind::Plugin { .. } => return None,
                            },
                            moody_model::board::ValueKey::Own(_) => builtin_name(&slot)?,
                        };
                        Some((name, v))
                    }
                    false => {
                        let name = builtin_name(&slot)?;
                        slot_params(&slot).map(|(descs, values)| (name, value_of(descs, values)(desc.id)))
                    }
                });
                if let Some((name, value)) = value {
                    self.does(Kind::Click);
                    let text = fxview::param_text(name, &desc, value).replace('−', "-");
                    let track = self.find_fx(fx).and_then(|(track, _)| track);
                    self.mixer.edit = Some(LevelEdit { track, text: TextField::selected(text), param: Some((fx, desc)) });
                }
            }
            MixPress::PianoKey { fx, key, .. } => self.piano_send(fx, [0x80, key, 64]),
            // A click leaves the pedal down, as a press held as long as a pedal is would not:
            // one pointer cannot hold a pedal and play a key.
            MixPress::PianoPedal { fx, cc, since } if now - since < fxview::piano::PEDAL_LATCH_SECS => {
                self.mixer.piano_latched.insert((fx, cc));
            }
            MixPress::PianoPedal { fx, cc, .. } => self.piano_send(fx, [0xb0, cc, 0]),
            // A click on a tap, not a drag: it is taken away.
            MixPress::Tap { fx, n, .. } if !self.session.previewing() => {
                self.does(Kind::Click);
                let param = format!("step_{}", n + 1);
                self.act("fx.set_param", json!({ "fx": fx.to_string(), "param": param, "value": 0.0 }));
            }
            press @ (MixPress::BoardNode { .. }
            | MixPress::BoardWire { .. }
            | MixPress::BoardPan { .. }
            | MixPress::BoardLead { .. }
            | MixPress::BoardAmount { .. }) => self.release_board(press, at),
            // Kept once let go, not at every step of the drag.
            MixPress::Monitor { .. } => self.set_monitor(|_| {}, true),
            MixPress::None | MixPress::Fx { .. } | MixPress::PluginParam { .. } => {}
            _ => self.session.commit_preview(),
        }
    }

    fn mixer_context(&mut self, p: Pos2, layout: &MixerLayout) {
        self.mixer.press = MixPress::None;
        self.zone.grip.release();
        self.finish_level_edit(true);
        if let Some(params) = layout.params.as_ref().filter(|params| params.rect.contains(p)) {
            return self.right_on_board(&params.clone(), p);
        }
        let Some(strip) = layout.strip_at(p).cloned() else { return };
        self.did(self.mixer_place(layout, p), Kind::Right);
        let target = if let Some((fx, _)) = strip.fx.iter().find(|(_, r)| r.contains(p)) {
            fx_target(self, *fx)
        } else if let Some((send, _)) = strip.sends.iter().find(|(_, r)| r.contains(p)) {
            Target::Send(*send)
        } else if let Some(id) = strip.track {
            if !self.session.view().selection.tracks.contains(&id) {
                self.select_only(id);
            }
            Target::Strip
        } else {
            Target::Master
        };
        self.open_context_on(p, target);
    }
}
