//! Recording: arming, the input menu, the takes as they come in and as they are kept.

use super::*;

impl App {
    /// The stretch of the timeline the recording on `track` has taken so far, if one is
    /// running: from the punch-in point, growing with the playhead up to the punch-out.
    pub fn recording_span(&self, track: TrackId) -> Option<(f64, f64)> {
        let r = self.recording.as_ref().filter(|r| r.tracks.contains(&track) || r.midi.contains(&track))?;
        // Round a loop: the pass that is being played.
        let from = r.looped.filter(|_| r.wrapped).map_or(r.punch.from, |(start, _)| start);
        Some((from, r.tail.map_or_else(|| r.punch.end_at(self.cursor()), |(_, until)| until)))
    }

    /// The notes a recording from a MIDI keyboard on `track` has heard so far: (on, off,
    /// the note), seconds on the timeline. Empty when it is not being recorded.
    pub fn live_notes(&self, track: TrackId) -> Vec<(f64, f64, moody_model::Note)> {
        self.live_midi.iter().filter(|m| m.track == track).flat_map(|m| m.notes.iter().copied()).collect()
    }

    /// Each frame of a recording: what the armed tracks that take MIDI have heard so far,
    /// from the punch-in (or the pass of the loop being played) to the playhead.
    pub(crate) fn read_live_midi(&mut self) {
        let Some(recording) = self.recording.as_ref().filter(|r| !r.midi.is_empty()) else { return };
        let Some(track) = recording.midi.first() else { return };
        let Some((from, until)) = self.recording_span(*track) else { return };
        self.live_midi = self.engine.live_midi(from, until);
    }

    /// Fetches the bins the recording has written since the last frame.
    pub(super) fn read_live(&mut self) {
        let Some(recording) = &self.recording else { return };
        // Until the engine places the take (and when it cannot, its clocks disagreeing), the
        // waveform is where the take will go then: where the transport started.
        let fallback = recording.punch.start;
        let have = self.live.iter().map(LiveWave::bins).min().unwrap_or(0);
        let takes = self.engine.live_takes(have);
        if takes.len() != recording.tracks.len() {
            return;
        }
        let fresh = takes.first().is_some_and(|t| self.live.first().is_none_or(|w| w.recording != t.recording));
        if fresh || self.live.len() != takes.len() {
            self.live.clear();
            if fresh && have > 0 {
                // Bins from the middle of a recording that is not ours: ask again from the start.
                return;
            }
            for (track, take) in recording.tracks.iter().zip(&takes) {
                self.live.push(LiveWave {
                    track: *track,
                    recording: take.recording,
                    start: take.start.or(Some(fallback)),
                    channels: vec![Vec::new(); take.channels.len()],
                    ended: None,
                });
            }
        }
        for (wave, take) in self.live.iter_mut().zip(takes) {
            // Round a loop the bins are placed as the pass being played has them.
            let pass = take.passes.last().map(|(frame, pos)| pos - *frame as f64 / take.rate.max(1) as f64);
            wave.start = pass.or(take.start).or(Some(fallback));
            wave.channels.resize(take.channels.len(), Vec::new());
            for (mine, new) in wave.channels.iter_mut().zip(take.channels) {
                // Only whole runs of bins are added; if the engine's do not follow ours, start over.
                if take.first <= mine.len() {
                    mine.truncate(take.first);
                    mine.extend(new);
                } else {
                    mine.clear();
                }
            }
        }
    }

    pub fn recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Whether the transport is running in towards the punch-in point of a recording.
    pub fn pre_rolling(&self) -> bool {
        self.recording.as_ref().is_some_and(|r| r.tail.is_none() && r.punch.phase(self.cursor()) == Phase::PreRoll)
    }

    /// What `R` would do now: where the transport would start and where the take is.
    pub fn record_plan(&self) -> Punch {
        let view = self.session.view();
        let bars = self.settings.num("pre_roll_bars");
        Punch::plan(&self.tempo(), view.cursor, view.range, bars, self.playing)
    }

    /// The tracks that record when `R` is pressed, and hear their input.
    pub(super) fn armed(&self) -> Vec<&Track> {
        self.session.project().tracks_flat().into_iter().map(|(t, _)| t).filter(|t| records(t)).collect()
    }

    /// The inputs a track can be given: every channel of the input device on its own,
    /// then the stereo pairs.
    pub(crate) fn input_choices(&self) -> Vec<Input> {
        let channels = if self.audio { self.engine.input_channels().unwrap_or(2) } else { 2 }.max(1);
        let mono = (1..=channels).map(|first| Input { first, count: 1 });
        mono.chain((1..channels).step_by(2).map(|first| Input { first, count: 2 })).collect()
    }

    /// Opens the menu of inputs for `track`, hanging from `at`.
    pub(crate) fn open_input_menu(&mut self, track: TrackId, at: egui::Pos2) {
        let midi = self.session.project().track(track).filter(|t| t.takes_midi());
        // No input is the first line of every choice of inputs.
        let none = std::iter::once(InputChoice::None);
        let choices = match midi {
            Some(t) => {
                let ins = self.midi_choices(track).into_iter().map(InputChoice::Midi);
                none.chain(ins).chain(self.midi_out_choices(t)).collect()
            }
            None => none.chain(self.input_choices().into_iter().map(InputChoice::Audio)).collect(),
        };
        self.input_menu = Some(InputMenu { track, at, choices });
    }

    /// The rows of the open input menu, kept inside `within`.
    pub(crate) fn input_menu_rows(&self, within: egui::Rect) -> Vec<(egui::Rect, InputChoice)> {
        let Some(menu) = &self.input_menu else { return Vec::new() };
        let audio = menu.choices.iter().all(|c| matches!(c, InputChoice::Audio(_) | InputChoice::None));
        let size = egui::vec2(if audio { 120.0 } else { 210.0 }, 20.0);
        let top = menu.at.y.min(within.bottom() - size.y * menu.choices.len() as f32 - 4.0).max(within.top());
        let left = menu.at.x.min(within.right() - size.x - 4.0);
        let row = |n: usize| egui::Rect::from_min_size(egui::pos2(left, top + n as f32 * size.y), size);
        menu.choices.iter().enumerate().map(|(n, input)| (row(n), input.clone())).collect()
    }

    /// A press while the input menu is open: on a row it gives the track that input.
    /// Either way the menu closes and the press goes no further.
    pub(crate) fn press_input_menu(&mut self, p: egui::Pos2, within: egui::Rect) {
        let chosen = self.input_menu_rows(within).into_iter().find(|(row, _)| row.contains(p)).map(|(_, input)| input);
        let Some(menu) = self.input_menu.take() else { return };
        let place = if chosen.is_some() { crate::gestures::headers::INPUT_ROW } else { crate::gestures::headers::INPUT_BESIDE };
        self.did(place, crate::gestures::Kind::Click);
        self.session.view_mut().selection.tracks = [menu.track].into();
        match chosen {
            Some(input @ (InputChoice::None | InputChoice::Audio(_) | InputChoice::Midi(_))) => self.give_input(input),
            Some(InputChoice::Out(None)) => self.act("track.set_midi_output", json!({ "port": "" })),
            // A port: its channel next, in the same place.
            Some(InputChoice::Out(Some(port))) => {
                let choices = self.midi_channel_choices(&port);
                self.input_menu = Some(InputMenu { choices, ..menu });
            }
            Some(InputChoice::Channel(port, c)) => {
                self.act("track.set_midi_output", json!({ "port": port, "channel": c as f64 + 1.0 }))
            }
            Some(InputChoice::Map(id)) => self.act("track.set_device_map", json!({ "map": id.unwrap_or_default() })),
            None => {}
        }
    }

    /// Gives the selected tracks the input `choice` names: device inputs, or what a track
    /// that takes MIDI hears. The header's menu and the io list choose with it.
    pub(crate) fn give_input(&mut self, choice: InputChoice) {
        match choice {
            InputChoice::None => self.act("track.set_no_input", serde_json::Value::Null),
            InputChoice::Audio(input) => self.act("track.set_input", json!({ "first": input.first, "count": input.count })),
            InputChoice::Midi(moody_model::MidiIn { track: Some(from), .. }) => {
                self.act("track.set_midi_input", json!({ "port": format!("{}{from}", moody_model::TRACK_PORT_PREFIX) }))
            }
            InputChoice::Midi(input) => {
                let channel = input.channel.map_or(0, |c| c + 1);
                self.act("track.set_midi_input", json!({ "port": input.port.unwrap_or_default(), "channel": channel }))
            }
            InputChoice::Out(_) | InputChoice::Channel(..) | InputChoice::Map(_) => {}
        }
    }

    /// What a line of a choice of inputs says, in the header's menu and the io list.
    pub(crate) fn input_choice_label(&self, choice: &InputChoice) -> String {
        match choice {
            InputChoice::None => NO_INPUT.into(),
            InputChoice::Audio(input) if input.count == 1 => format!("Input {}", input.first),
            InputChoice::Audio(input) => format!("Inputs {}–{} (stereo)", input.first, input.first + input.count - 1),
            InputChoice::Midi(midi) => match midi.track {
                Some(_) => format!("From {}", self.midi_in_label(midi).trim_start_matches("← ")),
                None => midi.label(),
            },
            other => self.midi_menu_text(other),
        }
    }

    /// The input `track` has, as a choice of its menu.
    pub(crate) fn input_now(track: &Track) -> InputChoice {
        match &track.props.midi_in {
            _ if track.props.no_input => InputChoice::None,
            Some(midi) => InputChoice::Midi(midi.clone()),
            None => InputChoice::Audio(track.props.input.unwrap_or(DEFAULT_INPUT)),
        }
    }

    /// `R`: starts recording on the armed tracks from the playhead, or stops. With no
    /// track armed, a new armed track is made, so that `R` always records (B-2).
    pub(super) fn toggle_record(&mut self) {
        if self.measuring.is_some() {
            return;
        }
        if self.recording.is_some() {
            return self.stop_recording();
        }
        if self.other.is_some() {
            return self.message = "cannot record: the project is read-only".into();
        }
        if self.mixer.pad_recording.is_some() {
            return self.message = "cannot record while a pad records: stop it first".into();
        }
        // An arrangement plays sections out of the timeline's order: a take would not land
        // where it was played. Beer: recording is off while one is chosen.
        if let Some(arrangement) = self.arrangement() {
            return self.message = format!("cannot record while “{}” plays: choose Timeline to record", arrangement.name);
        }
        if self.output_missing() {
            return self.message = WAITING.into();
        }
        self.session.commit_preview();
        if self.armed().is_empty() && self.armed_midi().is_empty() {
            let result = self.session.edit("Add armed track", |t| {
                let index = t.project().tracks.len();
                let mut track = Track::new(format!("Audio {}", t.project().tracks_flat().len() + 1));
                track.props.armed = true;
                t.view.selection.tracks = [track.id].into();
                t.apply(Op::InsertTrack { slot: TrackSlot { parent: Parent::Root, index }, track })
            });
            if let Err(e) = result {
                return self.message = e.to_string();
            }
        }
        if !self.audio {
            return self.message = "cannot record: audio is off".into();
        }
        if self.render_borrows() {
            return self.message = LENT.into();
        }
        // Tracks that take MIDI record it, and need no audio input.
        let audio = !self.armed().is_empty();
        if audio && let Err(e) = self.engine.open_input() {
            return self.message = format!("cannot record: {e}");
        }
        self.input_wanted |= audio;
        let Some(store) = self.ensure_store() else { return };
        let mut tracks = Vec::new();
        let mut takes = Vec::new();
        for track in self.armed() {
            let input = track.props.input.unwrap_or(DEFAULT_INPUT);
            match store.recording_path(&track.props.name) {
                Ok(path) => {
                    // Two tracks of the same name, armed together, must not share a file.
                    let path = if takes.iter().any(|t: &TakeSpec| t.path == path) {
                        path.with_file_name(format!(
                            "{} {}.wav",
                            path.file_stem().unwrap_or_default().to_string_lossy(),
                            track.id
                        ))
                    } else {
                        path
                    };
                    tracks.push(track.id);
                    takes.push(TakeSpec { path, first: input.first.saturating_sub(1), count: input.count });
                }
                Err(e) => return self.message = format!("cannot record: {e}"),
            }
        }
        if audio && let Err(e) = self.engine.record(takes) {
            return self.message = format!("cannot record: {e}");
        }
        let midi = self.start_midi_recording();
        self.live.clear();
        let mut punch = self.record_plan();
        // Round a loop there is no punch-out: every pass is a take, until it is stopped. Only
        // a range is recorded round: the whole song's loop would wrap a take that should run
        // on past the song's end.
        let looped = self.session.view().range.filter(|(_, end)| self.looping && punch.from < *end);
        if looped.is_some() {
            punch.to = None;
        }
        self.recording = Some(Recording { punch, tracks, midi, tail: None, looped, wrapped: false, last_pos: punch.start });
        self.message.clear();
        if !self.playing {
            // Capture begins with the transport, bars before the take if there is pre-roll.
            self.play_origin = Some(self.cursor());
            self.seek(punch.start);
            self.engine.play();
            self.playing = true;
            self.follow = true;
        }
    }

    /// Stops recording by hand. The take ends where the transport is, but the input is
    /// kept for the post-roll so that a late stop can be trimmed back out (R-4); a second
    /// stop in that time finishes at once, and so does one during the pre-roll, which has
    /// no take to give a tail to.
    pub(super) fn stop_recording(&mut self) {
        let Some(recording) = &self.recording else { return };
        let until = recording.punch.end_at(self.cursor());
        // Past a punch-out the input went on being kept: that much of the post-roll is had.
        let post = self.settings.num("post_roll") - (self.cursor() - until).max(0.0);
        if recording.tail.is_some() || post <= 0.0 || until <= recording.punch.from {
            return self.finish_recording();
        }
        self.begin_tail(until, post);
        self.engine.stop();
        self.playing = false;
    }

    /// The take has ended at `until`: capture runs on for `post` seconds, then finishes.
    pub(super) fn begin_tail(&mut self, until: f64, post: f64) {
        if let Some(recording) = &mut self.recording {
            recording.tail = Some((Instant::now() + Duration::from_secs_f64(post), until));
        }
    }

    /// When the post-roll is over.
    pub(super) fn follow_recording(&mut self, ctx: &egui::Context) {
        let pos = self.cursor();
        if let Some(recording) = self.recording.as_mut().filter(|r| r.tail.is_none()) {
            recording.wrapped |= recording.looped.is_some() && pos < recording.last_pos - 1e-3;
            recording.last_pos = pos;
        }
        let Some(recording) = &self.recording else { return };
        match recording.tail {
            Some((deadline, _)) if Instant::now() >= deadline => self.finish_recording(),
            Some(_) => ctx.request_repaint_after(Duration::from_millis(20)),
            // Past the punch-out the transport plays on and the input is kept, behind the
            // take's right edge, until it is stopped by hand.
            None => {}
        }
    }

    /// Stops the transport, finishes the files and puts them on their tracks.
    pub(super) fn finish_recording(&mut self) {
        let Some(recording) = self.recording.as_ref() else { return };
        let until = recording.tail.map_or_else(|| recording.punch.end_at(self.cursor()), |(_, until)| until);
        // What came in since the last frame belongs to the waveform too.
        self.read_live();
        let mut waves = std::mem::take(&mut self.live);
        self.live_midi.clear();
        let Some(recording) = self.recording.take() else { return };
        let done = self.engine.finish();
        let mut notes = Vec::new();
        let (midi, short_midi) =
            self.finish_midi_recording(recording.punch.start, recording.punch.from, until, recording.looped, &mut notes);
        self.engine.stop();
        self.playing = false;
        let Some(store) = self.store.clone() else { return };
        let mut recorded = Vec::new();
        let mut short = CutShort { takes: Vec::new(), midi: short_midi };
        let loop_end = recording.looped.map_or(f64::INFINITY, |(_, end)| end);
        for (track, take) in recording.tracks.iter().zip(done) {
            let take = match take {
                Ok(take) => take,
                Err(e) => {
                    notes.push(e.to_string());
                    continue;
                }
            };
            if take.frames == 0 {
                let _ = std::fs::remove_file(&take.path);
                notes.push("no audio came in".to_string());
                continue;
            }
            let hash = match content_hash(&take.path) {
                Ok(hash) => hash,
                Err(e) => {
                    notes.push(format!("{}: {e}", take.path.display()));
                    continue;
                }
            };
            let file_start = take.start.unwrap_or(recording.punch.start);
            let secs = take.frames as f64 / take.rate as f64;
            // Round a loop the file holds every pass, one after the other (R-6).
            let passes: Vec<Pass> = passes(file_start, take.rate, &take.passes, recording.punch.from, until, loop_end)
                .into_iter()
                .filter(|p| placement(p.file_start, secs, p.from, p.until).is_some())
                .collect();
            // Stopped before the punch-in point: all there is is pre-roll, so it is dropped.
            let Some(heard) = passes.iter().rfind(|p| p.complete).or(passes.last()).copied() else {
                let _ = std::fs::remove_file(&take.path);
                notes.push("stopped before the take began".to_string());
                continue;
            };
            if take.lost > 0 {
                notes.push(format!("{} frames were lost", take.lost));
            }
            let source = Source {
                id: SourceId::new(),
                path: store.source_path(&take.path),
                hash: hash.clone(),
                rate: take.rate,
                channels: take.channels,
                frames: take.frames,
            };
            self.loader.load(source.id, take.path.clone(), hash, self.store.as_ref().map(Store::dir));
            notes.push(take_level(take.peak));
            notes.push(format!("round trip {:.1} ms", take.round_trip * 1e3));
            if let Some(wave) = waves.iter_mut().find(|w| w.track == *track) {
                wave.start = Some(heard.file_start);
                wave.ended = Some((source.id, heard.from, heard.until));
            }
            for pass in passes {
                let take = Recorded {
                    track: *track,
                    source: source.clone(),
                    file_start: pass.file_start,
                    from: pass.from,
                    until: pass.until,
                };
                // The pass that was stopped is kept, under the last one played to the end.
                match pass.complete || !heard.complete {
                    true => recorded.push(take),
                    false => short.takes.push(take),
                }
            }
        }
        // Kept until the item's own peaks are loaded, so that its waveform does not blink.
        waves.retain(|w| w.ended.is_some());
        self.live = waves;
        notes.dedup();
        self.message = notes.join(" · ");
        if (!recorded.is_empty() || !midi.is_empty())
            && let Err(e) = add_loop_recordings(&mut self.session, recorded, midi, short)
        {
            self.message = e.to_string();
        }
    }

    /// `⇧R`: puts what the armed tracks played in the last minutes on them as takes, whether
    /// or not anything was recording (R-7): a stretch played with the transport running
    /// where it was heard, one played while it stood still at the playhead, oldest first,
    /// as one undo step. What was handed out once is not handed out again.
    pub(super) fn capture(&mut self) {
        if self.measuring.is_some() || self.recording.is_some() {
            return self.message = "cannot capture while recording".into();
        }
        if self.other.is_some() {
            return self.message = "cannot capture: the project is read-only".into();
        }
        if !self.audio {
            return self.message = "cannot capture: audio is off".into();
        }
        let names: HashMap<TrackId, String> = self.armed().iter().map(|t| (t.id, t.props.name.clone())).collect();
        if names.is_empty() && self.armed_midi().is_empty() {
            return self.message = "nothing to capture: arm a track and play".into();
        }
        let Some(store) = self.ensure_store() else { return };
        let name = |track| names.get(&track).map_or("Take", String::as_str);
        let taken = self.engine.capture(|track| store.recording_path(name(track)).unwrap_or_default());
        let mut recorded = Vec::new();
        let mut notes = Vec::new();
        let mut secs = 0.0;
        for captured in taken {
            let captured = match captured {
                Ok(captured) => captured,
                Err(e) => {
                    notes.push(e.to_string());
                    continue;
                }
            };
            let hash = match content_hash(&captured.path) {
                Ok(hash) => hash,
                Err(e) => {
                    notes.push(format!("{}: {e}", captured.path.display()));
                    continue;
                }
            };
            let source = Source {
                id: SourceId::new(),
                path: store.source_path(&captured.path),
                hash: hash.clone(),
                rate: captured.rate,
                channels: captured.channels,
                frames: captured.frames,
            };
            self.loader.load(source.id, captured.path.clone(), hash, self.store.as_ref().map(Store::dir));
            let len = captured.frames as f64 / captured.rate as f64;
            secs += len;
            let (track, start) = (captured.track, captured.start);
            recorded.push(Recorded { track, source, file_start: start, from: start, until: start + len });
        }
        let midi = self.capture_midi();
        secs += midi.iter().map(|m| m.until - m.from).sum::<f64>();
        if recorded.is_empty() && midi.is_empty() {
            notes.insert(0, "nothing to capture: nothing was played since the last capture".into());
        } else {
            let n = recorded.len() + midi.len();
            let total = secs.round() as u64;
            notes.insert(0, format!("captured {n} take{} ({}:{:02})", if n == 1 { "" } else { "s" }, total / 60, total % 60));
            if let Err(e) = add_captures_with_midi(&mut self.session, recorded, midi) {
                notes = vec![e.to_string()];
            }
        }
        self.message = notes.join(" · ");
    }

    /// Whether `track` is armed only because it is selected (`arm_the_selected`), not by
    /// its R or an action.
    pub(crate) fn armed_by_selection(&self, track: TrackId) -> bool {
        self.arm_selected.contains(&track)
    }

    /// Disarms `track` when it is armed only by being selected.
    pub(crate) fn disarm_selected(&mut self, track: TrackId) {
        if self.arm_selected.remove(&track) {
            self.session.set_armed(&[(track, false)]);
        }
    }

    /// The selected tracks are armed (setting `arm_selected`), with the tracks of a folder
    /// edited as one, and the ones this armed are disarmed once they are selected no
    /// longer. A track armed or disarmed by hand stays as it was put. Not while a take is
    /// being made, nor on a frozen track, which arming would have to thaw.
    pub(super) fn arm_the_selected(&mut self) {
        if self.settings.text("arm_selected") == "off" {
            (self.arm_seen, self.arm_selected) = (None, Default::default());
            return;
        }
        if self.recording.is_some() || self.other.is_some() || self.session.previewing() {
            return;
        }
        let project = self.session.project();
        let armed = |id: &TrackId| project.track(*id).is_some_and(|t| t.props.armed);
        self.arm_selected.retain(|id| armed(id));
        let selected = self.session.view().selection.tracks.clone();
        if self.arm_seen.as_ref() == Some(&selected) {
            return;
        }
        // Nor a track inside a frozen folder, which is in the folder's files.
        let live = |t: &moody_model::Track| t.props.freeze.is_none() && project.frozen_above(t.id).is_none();
        // Nor one that was given no input.
        let takes = |id: &TrackId| project.track(*id).is_some_and(|t| t.children.is_empty() && super::can_arm(t) && live(t));
        let want: Vec<TrackId> = self.session.armed_with(selected.iter().copied().collect()).into_iter().filter(takes).collect();
        let mut changes: Vec<(TrackId, bool)> =
            self.arm_selected.iter().filter(|id| !want.contains(id)).map(|id| (*id, false)).collect();
        changes.extend(want.iter().filter(|id| !armed(id)).map(|id| (*id, true)));
        self.arm_selected.retain(|id| want.contains(id));
        self.arm_selected.extend(changes.iter().filter(|c| c.1).map(|c| c.0));
        self.session.set_armed(&changes);
        if selected.len() == 1 {
            self.track_anchor = selected.first().copied();
        }
        self.arm_seen = Some(selected);
    }
}
