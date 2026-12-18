//! Crash reports waiting for the person's yes or no (`moody_report`). When Moody starts and
//! finds reports from a run that crashed, the setting `crash_reports` says what happens: the
//! feedback window opens on them (ask), they go at once (send), or they are thrown away
//! (never). While one waits, Help has two lines that send them or throw them away. Nothing is
//! sent otherwise.

use crate::app::App;
use moody_report::Report;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

pub(crate) const SEND: &str = "reports.send";
pub(crate) const DISCARD: &str = "reports.discard";

/// Where the reports are kept and how one is sent: `moody_report::send` in the app, a stand-in
/// in the tests, which must not reach Sentry.
#[derive(Clone)]
pub struct Reports {
    pub dir: PathBuf,
    pub send: fn(&Report) -> Result<(), String>,
}

impl Reports {
    /// Where the app keeps them: beside the logs.
    pub fn standard() -> Self {
        Self { dir: moody_log::default_dir().join("Reports"), send: moody_report::send }
    }
}

/// The reports found at start-up and not yet sent or thrown away, and the sending under way.
#[derive(Default)]
pub(crate) struct Waiting {
    pub reports: Vec<Report>,
    /// What the sending thread says when it is done: how many went, or why one did not.
    sending: Option<Receiver<Result<usize, String>>>,
}

impl Waiting {
    pub fn any(&self) -> bool {
        !self.reports.is_empty() && self.sending.is_none()
    }
}

impl App {
    /// Looks for reports a crash left, once the project is open.
    pub(crate) fn look_for_reports(&mut self) {
        let Some(reports) = &self.reports else { return };
        self.waiting.reports = moody_report::pending(&reports.dir);
        let n = self.waiting.reports.len();
        if n == 0 {
            return;
        }
        for report in &self.waiting.reports {
            log::info!("a crash report waits: {}", report.what);
        }
        match self.settings.text("crash_reports") {
            "never" => {
                for report in self.waiting.reports.drain(..) {
                    moody_report::discard(&report);
                }
            }
            "send" => self.send_reports(),
            _ => self.show_feedback(self.waiting.reports.clone()),
        }
    }

    /// `reports.send`: sends the waiting reports on a thread of their own.
    pub(crate) fn send_reports(&mut self) {
        let Some(reports) = &self.reports else { return };
        if !self.waiting.any() {
            self.message = "no crash report waits".into();
            return;
        }
        let (send, list) = (reports.send, self.waiting.reports.clone());
        let (tx, rx) = channel();
        let started = std::thread::Builder::new().name("moody-reports".into()).spawn(move || {
            let sent = list.iter().try_fold(0, |n, report| send(report).map(|()| n + 1));
            let _ = tx.send(sent);
        });
        match started {
            Ok(_) => {
                self.waiting.sending = Some(rx);
                self.message = "sending the crash report…".into();
            }
            Err(e) => self.message = format!("the report cannot be sent: {e}"),
        }
    }

    /// `reports.discard`: throws the waiting reports away.
    pub(crate) fn discard_reports(&mut self) {
        if !self.waiting.any() {
            self.message = "no crash report waits".into();
            return;
        }
        for report in self.waiting.reports.drain(..) {
            moody_report::discard(&report);
        }
        self.message = "the crash report was thrown away".into();
    }

    /// What the sending said, once it is done; until then the window looks again.
    pub(crate) fn poll_reports(&mut self, ctx: &eframe::egui::Context) {
        let Some(rx) = &self.waiting.sending else { return };
        let Ok(result) = rx.try_recv() else {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        };
        self.waiting.sending = None;
        let dir = self.reports.as_ref().map(|r| r.dir.clone());
        self.message = match result {
            Ok(_) => "the crash report was sent: thank you".into(),
            // What did not go waits for another try.
            Err(why) => format!("the crash report was not sent: {why}"),
        };
        self.waiting.reports = dir.map(|dir| moody_report::pending(&dir)).unwrap_or_default();
    }
}
