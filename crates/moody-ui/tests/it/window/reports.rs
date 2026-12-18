//! Crash reports a crash left, and feedback: the feedback window opens on a report at the next
//! start, and from Help for feedback. Nothing reaches Sentry here: the rig's sending only takes a
//! report as sent.

use super::*;
use std::path::{Path, PathBuf};

fn help(rig: &Rig) -> Vec<&'static str> {
    let menus = rig.app.menus();
    let help = menus.iter().find(|menu| menu.title == moody_ui::HELP).expect("a Help menu");
    help.lines()
        .into_iter()
        .filter_map(|item| match item {
            moody_ui::MenuItem::Action { id, .. } => Some(*id),
            _ => None,
        })
        .collect()
}

fn reports(test: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}-home")).join("Reports")
}

fn layout(rig: &Rig) -> moody_ui::FeedbackLayout {
    rig.app.feedback_layout().expect("the feedback window is open").clone()
}

/// A window started after a crash that left a report, with `settings`.
fn after_a_crash(test: &str, settings: Option<&str>) -> (Rig, PathBuf) {
    let rig = Rig::new(test);
    assert!(!help(&rig).contains(&"reports.send"), "nothing waits, so Help does not offer to send");
    if let Some(settings) = settings {
        std::fs::write(Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{test}-home")).join("settings.toml"), settings)
            .unwrap();
    }
    let report = moody_report::keep_message(&reports(test), "a test's crash").unwrap();
    drop(rig);
    let mut rig = Rig::restart(test, vec![]);
    rig.frame(vec![], NONE);
    (rig, report.path)
}

/// Waits for what is sent on its thread to be done.
fn until_sent(rig: &mut Rig) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while rig.app.feedback_layout().is_some() || rig.app.message().starts_with("sending") {
        assert!(std::time::Instant::now() < deadline, "the sending never ended");
        rig.frame(vec![], NONE);
    }
}

#[test]
fn after_a_crash_the_window_asks_and_send_sends_what_was_said_with_it() {
    let (mut rig, report) = after_a_crash("reports-send", None);
    assert_eq!(rig.app.feedback_is_crash(), Some(true));
    assert!(rig.texts().iter().any(|(_, text)| text == "Moody quit unexpectedly"));
    assert!(rig.texts().iter().any(|(_, text)| text == "a test's crash"));
    assert!(report.exists(), "nothing goes before the person says so");
    assert!(help(&rig).ends_with(&["logs.show", "reports.send", "reports.discard"]));
    let text = layout(&rig).text.center();
    rig.click(text, NONE);
    rig.text("I was dragging a fade");
    let sent = layout(&rig).sent;
    assert!(sent.iter().any(|line| line == "Your words: 21 characters"), "{sent:?}");
    assert!(!sent.iter().any(|line| line.starts_with("Your email")), "no address was given: {sent:?}");
    let send = layout(&rig).send.center();
    rig.click(send, NONE);
    until_sent(&mut rig);
    assert_eq!(rig.app.message(), "the crash report was sent: thank you");
    assert!(!report.exists());
    assert!(!help(&rig).contains(&"reports.send"));
}

#[test]
fn dont_send_throws_the_crash_report_away_and_so_does_escape() {
    let (mut rig, report) = after_a_crash("reports-discard", None);
    let cancel = layout(&rig).cancel.center();
    rig.click(cancel, NONE);
    assert_eq!(rig.app.message(), "the crash report was thrown away");
    assert!(rig.app.feedback_layout().is_none());
    assert!(!report.exists());
    assert!(!help(&rig).contains(&"reports.discard"));

    let (mut rig, report) = after_a_crash("reports-escape", None);
    rig.key(Key::Escape, NONE);
    assert!(rig.app.feedback_layout().is_none());
    assert!(!report.exists());
}

#[test]
fn the_setting_can_send_crash_reports_without_asking_or_keep_none() {
    let (mut rig, report) = after_a_crash("reports-setting-send", Some("crash_reports = \"send\"\n"));
    assert!(rig.app.feedback_layout().is_none(), "nothing to ask");
    until_sent(&mut rig);
    assert_eq!(rig.app.message(), "the crash report was sent: thank you");
    assert!(!report.exists());

    let (rig, report) = after_a_crash("reports-setting-never", Some("crash_reports = \"never\"\n"));
    assert!(rig.app.feedback_layout().is_none());
    assert!(!report.exists(), "a report found anyway is thrown away");
}

#[test]
fn feedback_needs_words_and_a_real_address_and_goes_with_send() {
    let mut rig = Rig::new("reports-feedback");
    assert!(help(&rig).contains(&"feedback.open"));
    rig.app.run_menu("feedback.open");
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    assert_eq!(rig.app.feedback_is_crash(), Some(false));
    // Send does nothing without words.
    let send = layout(&rig).send.center();
    rig.click(send, NONE);
    assert!(rig.app.feedback_layout().is_some());
    // The second kind, and words: typing goes to the box at once.
    let idea = layout(&rig).kinds[1].center();
    rig.click(idea, NONE);
    rig.text("Fades could snap to beats");
    let mail = layout(&rig).mail.center();
    rig.click(mail, NONE);
    rig.text("not an address");
    rig.key(Key::Enter, Modifiers::COMMAND);
    assert!(rig.texts().iter().any(|(_, text)| text == "that is not an email address"));
    for _ in 0.."not an address".len() {
        rig.key(Key::Backspace, NONE);
    }
    rig.text("tester@example.com");
    let sent = layout(&rig).sent;
    assert!(sent.contains(&"Kind: an idea".to_string()), "{sent:?}");
    assert!(sent.contains(&"Your email: tester@example.com".to_string()), "{sent:?}");
    rig.key(Key::Enter, Modifiers::COMMAND);
    until_sent(&mut rig);
    assert_eq!(rig.app.message(), "your feedback was sent: thank you");
    let left: Vec<_> = std::fs::read_dir(reports("reports-feedback")).map(|d| d.flatten().collect()).unwrap_or_default();
    assert!(left.is_empty(), "sent, so nothing waits");
}

#[test]
fn a_click_beside_the_feedback_window_keeps_what_was_typed() {
    let mut rig = Rig::new("reports-beside");
    rig.app.run_menu("feedback.open");
    rig.frame(vec![], NONE);
    rig.frame(vec![], NONE);
    rig.text("half a thought");
    let beside = layout(&rig).frame.left_top() - vec2(10.0, 10.0);
    rig.click(beside, NONE);
    assert!(rig.app.feedback_layout().is_some());
    assert!(rig.texts().iter().any(|(_, text)| text == "half a thought"));
    rig.key(Key::Escape, NONE);
    assert!(rig.app.feedback_layout().is_none());
}
