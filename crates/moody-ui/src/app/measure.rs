//! Measuring the round trip of the devices in use.

use super::*;

impl App {
    /// The output and input devices that are open, as the settings name the pair.
    pub(super) fn device_pair(&self) -> Option<String> {
        let (input, in_rate, _) = self.engine.input()?;
        Some(pair(self.engine.device()?, self.engine.rate()?, input, in_rate))
    }

    /// The measured round trip of the devices in use, and whether one is being measured.
    pub(crate) fn round_trip_now(&self) -> (Option<f64>, bool) {
        (self.latency_pair.as_ref().and_then(|pair| self.machine.round_trip(pair)), self.measuring.is_some())
    }

    /// `⇧⌘L`: plays bursts of noise, records them, and from how late they come back
    /// works out the round trip of this pair of devices. Recordings are placed with it
    /// from then on (B-7). Needs the input to hear the output: a cable, or a microphone
    /// near the speakers.
    pub(super) fn measure_latency(&mut self) {
        if self.measuring.is_some() || self.recording.is_some() || self.playing {
            return self.message = "stop the transport before measuring latency".into();
        }
        if !self.audio {
            return self.message = "cannot measure latency: audio is off".into();
        }
        if self.render_borrows() {
            return self.message = LENT.into();
        }
        if let Err(e) = self.engine.open_input() {
            // Not to be waited for unless a track is armed.
            if !self.input_wanted {
                self.engine.close_input();
            }
            return self.message = format!("cannot measure latency: {e}");
        }
        let (Some(pair), Some((_, rate, _))) = (self.device_pair(), self.engine.input()) else {
            return self.message = "cannot measure latency: no audio output".into();
        };
        // The input of the selected track, or of the first armed one, or the first.
        let selected = self.session.view().selection.tracks.first().and_then(|id| self.session.project().track(*id));
        let input = selected.or_else(|| self.armed().first().copied()).and_then(|t| t.props.input).unwrap_or(DEFAULT_INPUT);
        let probe = moody_engine::probe(rate);
        let path = std::env::temp_dir().join(format!("moody-latency-{}.wav", std::process::id()));
        self.engine.set_project(&probe.project, &probe.media);
        // Recorded with no compensation, so that all of the lag is there to be found.
        self.engine.set_round_trip(Some(0.0));
        self.engine.seek(0.0);
        if let Err(e) = self.engine.record(vec![TakeSpec { path: path.clone(), first: input.first.saturating_sub(1), count: 1 }])
        {
            self.restore_after_measuring();
            return self.message = format!("cannot measure latency: {e}");
        }
        self.engine.play();
        self.message = format!("measuring latency on input {}…", input.first);
        let until = Instant::now() + Duration::from_secs_f64(probe.secs + 0.3);
        self.measuring = Some(Measuring { until, path, reference: probe.reference, rate, pair });
    }

    /// Gives the engine the real project and the stored round trip back.
    pub(super) fn restore_after_measuring(&mut self) {
        self.engine.stop();
        self.engine.seek(self.cursor());
        self.synced = None;
        self.latency_pair = None;
        // The input was opened for the measurement alone unless a track is armed.
        if !self.input_wanted {
            self.engine.close_input();
        }
    }

    pub(super) fn finish_measuring(&mut self) {
        let Some(measuring) = self.measuring.take() else { return };
        let done = self.engine.finish();
        self.restore_after_measuring();
        let heard = done.into_iter().next().unwrap_or_else(|| Err(moody_engine::Error("nothing was recorded".into())));
        let found = heard.and_then(|take| {
            let audio = Audio::load_wav(&take.path)?;
            let start = take.start.ok_or_else(|| moody_engine::Error("the transport did not run".into()))?;
            Ok(audio
                .channels
                .first()
                .and_then(|recorded| moody_engine::round_trip(&measuring.reference, recorded, measuring.rate, start)))
        });
        let _ = std::fs::remove_file(&measuring.path);
        self.message = match found {
            Ok(Some((secs, clear))) if clear >= 3.0 => {
                let saved = self.machine.set_round_trip(&measuring.pair, secs).err().map(|e| format!(" (not saved: {e})"));
                format!(
                    "round trip {:.2} ms ({:.1} samples at {} Hz); recordings are placed with it{}",
                    secs * 1e3,
                    secs * measuring.rate as f64,
                    measuring.rate,
                    saved.unwrap_or_default()
                )
            }
            Ok(_) => "latency not measured: the input did not hear the output. Connect an output to the input, or bring \
                      the microphone near the speakers, and check microphone access"
                .into(),
            Err(e) => format!("latency not measured: {e}"),
        };
    }
}
