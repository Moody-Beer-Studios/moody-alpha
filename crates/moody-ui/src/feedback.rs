//! The feedback window (the design page, section `feedback`): what a tester tells Moody's makers,
//! or what they add to the report a crash left, with a list of what will be sent before it goes.
//! It lies over the window as the About window does, in its frame. Nothing is sent but by Send;
//! what cannot be sent waits as a report (`moody_report`) and goes with the next Send.

use crate::app::App;
use crate::field::TextField;
use crate::gestures::Kind as Gest;
use crate::gestures::overlays as places;
use crate::kit::{State, form};
use crate::pointer::Part;
use crate::timeline::Press;
use eframe::egui::{self, Align2, FontId, Key, Modifiers, Rect, Stroke, pos2, vec2};
use moody_report::{Feedback, Report};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, SystemTime};

pub(crate) const OPEN: &str = "feedback.open";

const WIDTH: f32 = 560.0;
const HEAD_H: f32 = 46.0;
const PAD: f32 = 18.0;
const GAP: f32 = 10.0;
const KIND_H: f32 = 24.0;
const KIND_GAP: f32 = 6.0;
const TEXT_H: f32 = 132.0;
const FIELD_H: f32 = 26.0;
/// A check's line and the line under it.
const CHECK_H: f32 = 32.0;
const WHAT_H: f32 = 18.0;
const WHAT_LINE: f32 = 15.0;
const FOOT_H: f32 = 46.0;
const BUTTON_H: f32 = 24.0;
/// How much of the log goes, as the window says.
const LOG_LINES: usize = 400;

/// The kinds of feedback, as the window names them and the report is tagged.
pub(crate) const KINDS: [&str; 3] = ["Something went wrong", "An idea", "Something else"];

/// Which field has the keys.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Field {
    Text,
    Mail,
}

/// The picture of the window: asked for when the window opens, before it is drawn.
enum Picture {
    Ask,
    Waiting(Receiver<std::sync::Arc<egui::ColorImage>>),
    Taken(std::sync::Arc<egui::ColorImage>),
    None,
}

pub(crate) struct FeedbackWindow {
    /// The reports a crash left, when the window is about them.
    crash: Vec<Report>,
    kind: usize,
    text: TextField,
    mail: TextField,
    field: Field,
    log: bool,
    /// The picture for feedback; sending crash reports from now on, after a crash.
    second: bool,
    what: bool,
    error: Option<String>,
    sending: Option<Receiver<Result<(), String>>>,
    picture: Picture,
    layout: FeedbackLayout,
}

/// Where the feedback window was drawn last frame.
#[derive(Clone, Debug)]
pub struct FeedbackLayout {
    pub frame: Rect,
    pub kinds: Vec<Rect>,
    pub text: Rect,
    pub mail: Rect,
    /// The log's check, then the second (the picture, or sending from now on): the box and its words.
    pub checks: Vec<Rect>,
    pub what: Rect,
    pub cancel: Rect,
    pub send: Rect,
    /// What the list of what is sent says, a line each, whether it is unfolded or not.
    pub sent: Vec<String>,
}

impl Default for FeedbackLayout {
    fn default() -> Self {
        let none = Rect::NOTHING;
        FeedbackLayout {
            frame: none,
            kinds: Vec::new(),
            text: none,
            mail: none,
            checks: Vec::new(),
            what: none,
            cancel: none,
            send: none,
            sent: Vec::new(),
        }
    }
}

impl FeedbackWindow {
    fn new(crash: Vec<Report>) -> Self {
        let feedback = crash.is_empty();
        FeedbackWindow {
            crash,
            kind: 0,
            text: TextField::default(),
            mail: TextField::default(),
            field: Field::Text,
            log: true,
            second: false,
            what: false,
            error: None,
            sending: None,
            picture: if feedback { Picture::Ask } else { Picture::None },
            layout: FeedbackLayout::default(),
        }
    }

    fn can_send(&self) -> bool {
        self.sending.is_none() && (!self.crash.is_empty() || !self.text.text().trim().is_empty())
    }

    fn field_mut(&mut self) -> &mut TextField {
        match self.field {
            Field::Text => &mut self.text,
            Field::Mail => &mut self.mail,
        }
    }

    /// What goes, a line each, ending with what does not.
    fn sent(&self) -> Vec<String> {
        let crash = !self.crash.is_empty();
        let mut out = vec![format!("Moody {} · {}", env!("CARGO_PKG_VERSION"), moody_log::system())];
        if crash {
            let n = self.crash.len();
            out.push(if n == 1 { "Kind: a crash".into() } else { format!("Kind: {n} crashes, each a report") });
            out.push(format!("What went wrong: {}", self.crash[0].what));
            out.push("Its backtrace: the functions it went through, no values".into());
        } else {
            out.push(format!("Kind: {}", KINDS[self.kind].to_lowercase()));
        }
        let words = self.text.text().trim().chars().count();
        if words > 0 {
            out.push(format!("Your words: {words} characters"));
        }
        if !self.mail.text().trim().is_empty() {
            out.push(format!("Your email: {}", self.mail.text().trim()));
        }
        if self.log {
            let run = if crash { "that" } else { "this" };
            out.push(format!("The log of {run} run: the last {LOG_LINES} lines, the home folder written ~"));
        }
        if !crash && self.second {
            out.push("A picture of the window, as it was when this window opened".into());
        }
        out.push("Not sent: the project, its audio, the computer's name, your name".into());
        out
    }
}

/// Whether `mail` reads as an address: something, an @, something with a dot in it.
fn is_address(mail: &str) -> bool {
    let Some((name, host)) = mail.split_once('@') else { return false };
    !name.is_empty() && !mail.contains(char::is_whitespace) && host.split('.').filter(|p| !p.is_empty()).count() >= 2
}

/// When a report was kept, as a person would say it.
fn ago(when: SystemTime) -> String {
    let secs = when.elapsed().unwrap_or_default().as_secs();
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} minutes ago", secs / 60),
        3600..86_400 => format!("{} hours ago", secs / 3600),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// A screenshot as a PNG.
fn png(image: &egui::ColorImage) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.size[0] as u32, image.size[1] as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(image.as_raw()).ok()?;
    }
    Some(out)
}

impl App {
    /// `feedback.open`: the window for feedback.
    pub(crate) fn open_feedback(&mut self) {
        if self.feedback.is_none() {
            self.show_feedback(Vec::new());
        }
    }

    /// Opens the window about `crash`, the reports a crash left, or for feedback when there are none.
    pub(crate) fn show_feedback(&mut self, crash: Vec<Report>) {
        self.session.commit_preview();
        self.press = Press::None;
        self.input_menu = None;
        self.close_fx_list();
        self.close_io_list();
        self.close_colour_picker();
        self.context = None;
        self.palette = None;
        self.settings_window = None;
        self.about = None;
        self.feedback = Some(FeedbackWindow::new(crash));
    }

    /// While the feedback window is open, all typing goes to the field that has the caret.
    pub(crate) fn feedback_input(&mut self, events: &[egui::Event]) {
        let Some(mut window) = self.feedback.take() else { return };
        for event in events {
            match event {
                egui::Event::Text(text) | egui::Event::Paste(text) => {
                    let mail = window.field == Field::Mail;
                    let field = window.field_mut();
                    for (n, line) in text.split('\n').enumerate() {
                        if n > 0 && !mail {
                            field.break_line();
                        }
                        field.insert(line.trim_end_matches('\r'));
                    }
                    window.error = None;
                }
                egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
                    match self.feedback_key(&mut window, physical_key.unwrap_or(*key), *modifiers) {
                        Some(()) => {}
                        None => return,
                    }
                }
                _ => {}
            }
        }
        self.feedback = Some(window);
    }

    /// A key in the window; None when it closed.
    fn feedback_key(&mut self, window: &mut FeedbackWindow, key: Key, modifiers: Modifiers) -> Option<()> {
        match key {
            Key::Escape => {
                self.close_feedback(window, false);
                return None;
            }
            Key::Enter if modifiers.command => self.send_feedback(window),
            Key::Enter if window.field == Field::Text => window.text.break_line(),
            Key::Tab => window.field = if window.field == Field::Text { Field::Mail } else { Field::Text },
            _ => {
                window.field_mut().key(key, modifiers);
            }
        }
        Some(())
    }

    /// Closes the window unsent: after a crash its reports are thrown away.
    fn close_feedback(&mut self, window: &FeedbackWindow, _sent: bool) {
        if !window.crash.is_empty() {
            for report in &window.crash {
                moody_report::discard(report);
            }
            self.waiting.reports.clear();
            self.message = "the crash report was thrown away".into();
        }
    }

    /// Keeps what the window says as a report, then sends it on a thread of its own.
    fn send_feedback(&mut self, window: &mut FeedbackWindow) {
        if !window.can_send() {
            return;
        }
        let mail = window.mail.text().trim().to_owned();
        if !mail.is_empty() && !is_address(&mail) {
            window.error = Some("that is not an email address".into());
            return;
        }
        let Some(reports) = self.reports.clone() else {
            window.error = Some("no reports are kept in this run".into());
            return;
        };
        let list = if window.crash.is_empty() {
            let picture = match (&window.picture, window.second) {
                (Picture::Taken(image), true) => png(image),
                _ => None,
            };
            let feedback = Feedback {
                kind: KINDS[window.kind].to_lowercase(),
                text: window.text.text().to_owned(),
                mail,
                log: window.log,
                picture,
            };
            match moody_report::keep_feedback(&reports.dir, &feedback) {
                Ok(report) => vec![report],
                Err(e) => {
                    window.error = Some(format!("it cannot be kept: {e}"));
                    return;
                }
            }
        } else {
            for report in &window.crash {
                if let Err(e) = moody_report::amend(report, window.text.text(), &mail, window.log) {
                    window.error = Some(format!("the report cannot be changed: {e}"));
                    return;
                }
            }
            if window.second {
                self.change_setting("crash_reports", &serde_json::Value::from("send"));
            }
            window.crash.clone()
        };
        let (tx, rx) = channel();
        let send = reports.send;
        let started = std::thread::Builder::new().name("moody-feedback".into()).spawn(move || {
            let _ = tx.send(list.iter().try_for_each(send));
        });
        match started {
            Ok(_) => window.sending = Some(rx),
            Err(e) => window.error = Some(format!("it cannot be sent: {e}")),
        }
    }

    /// Draws the feedback window over the window and takes the clicks on it.
    pub(crate) fn feedback_ui(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.feedback.take() else { return };
        // The picture is of the window as it was: asked for before this one is drawn.
        if matches!(window.picture, Picture::Ask) {
            let (tx, rx) = channel();
            ctx.request_screenshot(move |image| {
                let _ = tx.send(image);
            });
            window.picture = Picture::Waiting(rx);
            ctx.request_repaint();
            self.feedback = Some(window);
            return;
        }
        if let Picture::Waiting(rx) = &window.picture
            && let Ok(image) = rx.try_recv()
        {
            window.picture = Picture::Taken(image);
        }
        if let Some(rx) = &window.sending {
            match rx.try_recv() {
                Ok(Ok(())) => {
                    let crash = !window.crash.is_empty();
                    self.waiting.reports.clear();
                    self.message =
                        if crash { "the crash report was sent: thank you" } else { "your feedback was sent: thank you" }.into();
                    return;
                }
                Ok(Err(why)) => {
                    window.sending = None;
                    window.error = Some(format!("not sent, kept for the next Send: {why}"));
                    if let Some(reports) = &self.reports {
                        // Feedback that did not go waits with the crash reports.
                        self.waiting.reports = moody_report::pending(&reports.dir);
                    }
                }
                Err(_) => ctx.request_repaint_after(Duration::from_millis(100)),
            }
        }

        let pointer = self.pointer_in(Part::Feedback, ctx.content_rect());
        let layout = window.layout.clone();
        if let Some(p) = pointer.press() {
            let hit = |rects: &[Rect]| rects.iter().position(|r| r.contains(p));
            if !layout.frame.is_positive() {
                self.press_on(places::FEEDBACK_REST);
            } else if !layout.frame.contains(p) {
                self.press_on(places::FEEDBACK_BESIDE);
            } else if let Some(n) = hit(&layout.kinds) {
                self.did(places::FEEDBACK_KIND, Gest::Click);
                window.kind = n;
            } else if layout.text.contains(p) {
                self.did(places::FEEDBACK_TEXT, Gest::Click);
                window.field = Field::Text;
                window.text.key(Key::End, Modifiers::COMMAND);
            } else if layout.mail.contains(p) {
                self.did(places::FEEDBACK_MAIL, Gest::Click);
                window.field = Field::Mail;
                window.mail.key(Key::End, Modifiers::COMMAND);
            } else if let Some(n) = hit(&layout.checks) {
                self.did(places::FEEDBACK_CHECK, Gest::Click);
                if n == 0 {
                    window.log = !window.log;
                } else {
                    window.second = !window.second;
                }
            } else if layout.what.contains(p) {
                self.did(places::FEEDBACK_WHAT, Gest::Click);
                window.what = !window.what;
            } else if layout.cancel.contains(p) {
                self.did(places::FEEDBACK_BUTTON, Gest::Click);
                self.close_feedback(&window, false);
                return;
            } else if layout.send.contains(p) && window.can_send() {
                self.did(places::FEEDBACK_BUTTON, Gest::Click);
                self.send_feedback(&mut window);
            } else {
                self.press_on(places::FEEDBACK_REST);
            }
        }
        let over = |rect: Rect| pointer.over.is_some_and(|p| rect.contains(p));
        let state = |rect: Rect| if over(rect) { State::Hover } else { State::Rest };

        let t = self.theme.clone();
        let screen = ctx.content_rect();
        let crash = !window.crash.is_empty();
        let sent = window.sent();
        let what_h = if window.what { WHAT_H + 6.0 + sent.len() as f32 * WHAT_LINE + 12.0 } else { WHAT_H };
        let top_h = if crash { 52.0 } else { KIND_H };
        let body_h = GAP + top_h + GAP + TEXT_H + GAP + FIELD_H + GAP + 2.0 * CHECK_H + GAP + what_h + 14.0;
        let height = (HEAD_H + body_h + FOOT_H).min(screen.height() - 32.0);
        let frame = Rect::from_center_size(screen.center(), vec2(WIDTH.min(screen.width() - 32.0), height));
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("feedback-window")));
        painter.rect_filled(screen, 0.0, t.scrim);
        painter.rect_filled(frame, 8.0, t.panel);
        painter.rect_stroke(frame, 8.0, Stroke::new(1.0, t.line), egui::StrokeKind::Outside);
        let painter = painter.with_clip_rect(frame);
        let (body, small, mono) = (FontId::proportional(13.0), FontId::proportional(11.0), FontId::monospace(10.0));
        let line = Stroke::new(1.0, t.line);
        let (left, right) = (frame.left() + PAD, frame.right() - PAD);

        // The head: what the window is for, and Moody's version.
        let head_y = frame.top() + HEAD_H * 0.5;
        let title = if crash { "Moody quit unexpectedly" } else { "Send feedback" };
        let name = painter.text(pos2(left, head_y), Align2::LEFT_CENTER, title, body.clone(), t.text);
        painter.text(
            pos2(name.right() + 8.0, head_y + 0.5),
            Align2::LEFT_CENTER,
            env!("CARGO_PKG_VERSION"),
            mono.clone(),
            t.faint,
        );
        painter.line_segment([pos2(frame.left(), frame.top() + HEAD_H), pos2(frame.right(), frame.top() + HEAD_H)], line);

        let mut y = frame.top() + HEAD_H + GAP;
        let mut kinds = Vec::new();
        if crash {
            // What went wrong, on the groove's ground, and when.
            let what = Rect::from_min_size(pos2(left, y), vec2(right - left, 30.0));
            painter.rect_filled(what, form::BOX_R, t.groove);
            let said =
                crate::scroll::fitted(&painter, &window.crash[0].what, FontId::monospace(11.5), t.text, what.width() - 20.0);
            painter.galley(pos2(what.left() + 10.0, what.center().y - said.size().y * 0.5), said, t.text);
            let more = match window.crash.len() {
                1 => String::new(),
                n => format!(" · and {} more", n - 1),
            };
            let when = format!("{}{more}", ago(window.crash[0].when));
            painter.text(pos2(left, what.bottom() + 11.0), Align2::LEFT_CENTER, when, small.clone(), t.faint);
        } else {
            let mut x = left;
            for (n, kind) in KINDS.iter().enumerate() {
                let w = painter.layout_no_wrap((*kind).into(), FontId::proportional(form::FONT), t.text).size().x + 24.0;
                let rect = Rect::from_min_size(pos2(x, y), vec2(w, KIND_H));
                form::field_box(&painter, &t, rect, false);
                form::choice(&painter, &t, rect, kind, window.kind == n);
                kinds.push(rect);
                x += w + KIND_GAP;
            }
        }
        y += top_h + GAP;

        // The box of what happened, and the email field.
        let hint = match (crash, window.kind) {
            (true, _) => "What were you doing when it happened? (not needed)",
            (false, 1) => "What would you like Moody to do?",
            _ => "What did you do, what did you expect, and what happened instead?",
        };
        let text = Rect::from_min_size(pos2(left, y), vec2(right - left, TEXT_H));
        form::text_box(&painter, &t, text, &window.text, window.field == Field::Text, hint, FontId::proportional(12.0));
        y += TEXT_H + GAP;
        let mail = Rect::from_min_size(pos2(left, y), vec2(right - left, FIELD_H));
        let typing = window.field == Field::Mail;
        form::field_box(&painter, &t, mail, typing);
        let at = pos2(mail.left() + 8.0, mail.center().y);
        if window.mail.is_empty() {
            painter.text(at, Align2::LEFT_CENTER, "Your email, if you would like an answer", FontId::proportional(12.0), t.faint);
            if typing {
                painter.line_segment([pos2(at.x - 1.0, at.y - 8.0), pos2(at.x - 1.0, at.y + 8.0)], Stroke::new(1.0, t.accent));
            }
        } else {
            let caret = if typing { t.accent } else { egui::Color32::TRANSPARENT };
            window.mail.paint(
                &painter.with_clip_rect(mail.shrink(1.0)),
                at,
                FontId::proportional(12.0),
                t.text,
                caret,
                t.selection(),
            );
        }
        y += FIELD_H + GAP;

        // The two checks, each with what it means under it.
        let run = if crash { "that" } else { "this" };
        let second = if crash {
            ("Send crash reports from now on without asking", "Settings → Reports can take it back.")
        } else {
            ("Send a picture of the window", "As it was when you chose Send feedback, without this window.")
        };
        let lines = [
            (
                format!("Send the log of {run} run"),
                format!("The last {LOG_LINES} lines: what Moody did and said. Your home folder is written ~."),
                window.log,
            ),
            (second.0.to_owned(), second.1.to_owned(), window.second),
        ];
        let mut checks = Vec::new();
        for (said, under, on) in lines {
            let mark = Rect::from_min_size(pos2(left, y + 1.0), vec2(form::CHECK, form::CHECK));
            let words = painter.text(
                pos2(left + form::CHECK + 8.0, y + 8.0),
                Align2::LEFT_CENTER,
                said,
                FontId::proportional(12.0),
                t.text,
            );
            painter.text(pos2(words.left(), y + 23.0), Align2::LEFT_CENTER, under, small.clone(), t.faint);
            let rect = Rect::from_min_max(mark.min, pos2(words.right(), mark.bottom()));
            form::check(&painter, &t, mark, on, state(rect));
            checks.push(rect);
            y += CHECK_H;
        }
        y += GAP;

        // What is sent, folded at first.
        let fold = Rect::from_min_size(pos2(left, y), vec2(12.0, WHAT_H));
        let ink = if over(fold) { t.text } else { t.dim };
        crate::kit::button::disclosure(&painter, fold.center(), window.what, ink);
        let words = painter.text(
            pos2(fold.right() + 6.0, y + WHAT_H * 0.5),
            Align2::LEFT_CENTER,
            "What is sent",
            FontId::proportional(11.5),
            t.dim,
        );
        let what = Rect::from_min_max(fold.min, pos2(words.right(), fold.bottom()));
        if window.what {
            let list =
                Rect::from_min_size(pos2(left, y + WHAT_H + 6.0), vec2(right - left, sent.len() as f32 * WHAT_LINE + 12.0));
            painter.rect_filled(list, form::BOX_R, t.groove);
            for (n, said) in sent.iter().enumerate() {
                let at = pos2(list.left() + 10.0, list.top() + 6.0 + (n as f32 + 0.5) * WHAT_LINE);
                let galley =
                    crate::scroll::fitted(&painter, format!("· {said}"), FontId::monospace(10.5), t.dim, list.width() - 20.0);
                painter.galley(pos2(at.x, at.y - galley.size().y * 0.5), galley, t.dim);
            }
        }

        // The foot: where it goes, or what went wrong, and the two buttons.
        let foot = frame.bottom() - FOOT_H;
        painter.line_segment([pos2(frame.left(), foot), pos2(frame.right(), foot)], line);
        let mid = foot + FOOT_H * 0.5;
        let send = Rect::from_min_size(pos2(right - 72.0, mid - BUTTON_H * 0.5), vec2(72.0, BUTTON_H));
        let cancel_w = if crash { 96.0 } else { 76.0 };
        let cancel = Rect::from_min_size(pos2(send.left() - 8.0 - cancel_w, send.top()), vec2(cancel_w, BUTTON_H));
        let said = match (&window.error, window.sending.is_some()) {
            (_, true) => ("Sending…".to_owned(), t.dim),
            (Some(why), _) => (why.clone(), t.armed),
            (None, _) => ("Goes to Moody's makers through Sentry, in the EU".to_owned(), t.faint),
        };
        let note = crate::scroll::fitted(&painter, &said.0, small.clone(), said.1, cancel.left() - 12.0 - left);
        painter.galley(pos2(left, mid - note.size().y * 0.5), note, said.1);
        form::push(&painter, &t, cancel, if crash { "Don't send" } else { "Cancel" }, state(cancel));
        form::primary(&painter, &t, send, "Send", window.can_send());

        window.layout = FeedbackLayout { frame, kinds, text, mail, checks, what, cancel, send, sent };
        self.feedback = Some(window);
    }

    /// The feedback window as it was drawn last, while it is open.
    pub fn feedback_layout(&self) -> Option<&FeedbackLayout> {
        self.feedback.as_ref().map(|window| &window.layout)
    }

    /// Whether the feedback window is about a crash.
    pub fn feedback_is_crash(&self) -> Option<bool> {
        self.feedback.as_ref().map(|window| !window.crash.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_has_a_name_an_at_and_a_host_with_a_dot() {
        assert!(is_address("tester@example.com"));
        assert!(!is_address("tester@example"));
        assert!(!is_address("@example.com"));
        assert!(!is_address("tester example.com"));
        assert!(!is_address("test er@example.com"));
    }
}
