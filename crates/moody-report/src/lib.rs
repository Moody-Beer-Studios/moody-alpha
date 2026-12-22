//! Moody's crash reports, for Moody's project at Sentry. Nothing leaves the computer unless the
//! person says so: a report is kept on disk when Moody crashes (`start`), and sent (`send`) or
//! thrown away (`discard`) when they have chosen on the next start.
//!
//! What a report holds: what went wrong (a panic's message and backtrace, or what the system's
//! crash report says), which Moody on which system, and the end of the log of that run
//! (`moody_log`). Before it is kept, the home folder is written `~` in all of it, and the
//! computer's name is left out: a path to a project still names its folders.
//!
//! A crash that a panic does not see (a plug-in in Moody's process writing where it must not, a
//! stack overflow) ends the process at once. On macOS the system writes its own report of it;
//! `pick_up_system_crashes` turns those into reports on the next start.

#![forbid(unsafe_code)]

use sentry::protocol::{Attachment, Envelope, EnvelopeItem, Event, Level};
use sentry::types::Dsn;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// Moody's project at Sentry (EU). A DSN only lets one send reports to it, so it ships in the app.
pub const DSN: &str = "https://77deddadfa63db8659ae6716f918f3d6@o4512527979446272.ingest.de.sentry.io/4512527987966032";

/// A report's file, and the log that goes with it.
const KEPT: &str = "envelope";
const LOG: &str = "moody.log";
/// How much of the log goes with a report: the end of the run, where it went wrong.
const LOG_LINES: usize = 400;

/// Reports are kept while this lives: hold it for the whole run.
pub struct Guard(#[allow(dead_code)] sentry::ClientInitGuard);

/// Starts keeping reports in `dir`, for Moody `version`. A panic from here on is kept, with
/// its backtrace and the end of this run's log.
pub fn start(dir: &Path, version: &str) -> Guard {
    let keep = Keep { dir: dir.to_owned(), home: home(), log: true };
    let mut options = sentry::ClientOptions::new();
    options.dsn = DSN.parse().ok();
    options.release = Some(format!("moody@{version}").into());
    options.environment = Some(if cfg!(debug_assertions) { "development" } else { "release" }.into());
    // Not the computer's name, which the contexts would fill in.
    options.server_name = Some("".into());
    options.send_default_pii = false;
    // No telemetry: no sessions (release health), and no tracing, which is off by default. The
    // crate is built without its transport and without these features, and `Keep` keeps events
    // alone: nothing leaves without `send`.
    options.auto_session_tracking = false;
    options.transport = Some(Arc::new(Arc::new(keep)));
    Guard(sentry::init(options))
}

/// A report kept on disk, waiting for the person's yes or no.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub path: PathBuf,
    /// What went wrong, in a line.
    pub what: String,
    /// When it was kept.
    pub when: SystemTime,
}

/// The reports waiting in `dir`, oldest first.
pub fn pending(dir: &Path) -> Vec<Report> {
    let Ok(entries) = fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<(SystemTime, Report)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|path| path.extension().is_some_and(|x| x == KEPT))
        .filter_map(|path| {
            let envelope = Envelope::from_slice(&fs::read(&path).ok()?).ok()?;
            let what = envelope.items().find_map(|item| match item {
                EnvelopeItem::Event(event) => Some(summary(event)),
                _ => None,
            })?;
            let when = fs::metadata(&path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            Some((when, Report { path, what, when }))
        })
        .collect();
    found.sort_by_key(|(when, _)| *when);
    found.into_iter().map(|(_, report)| report).collect()
}

/// Sends a report to Sentry and, once it is there, removes it. Blocks: call it off the window's
/// thread.
pub fn send(report: &Report) -> Result<(), String> {
    let body = fs::read(&report.path).map_err(|e| e.to_string())?;
    let dsn: Dsn = DSN.parse().map_err(|e| format!("{e}"))?;
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .proxy(ureq::Proxy::try_from_env())
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(60)))
        .user_agent("Moody")
        .build()
        .new_agent();
    let response = agent
        .post(dsn.envelope_api_url().as_str())
        .header("X-Sentry-Auth", dsn.to_auth(Some("moody")).to_string())
        .header("Content-Type", "application/x-sentry-envelope")
        .send(&body[..])
        .map_err(|e| format!("Sentry cannot be reached: {e}"))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("Sentry refused the report ({status})"));
    }
    discard(report);
    Ok(())
}

/// Throws a report away unsent.
pub fn discard(report: &Report) {
    let _ = fs::remove_file(&report.path);
}

/// Keeps a report of something that went wrong without a panic: `message` its line, the end of
/// this run's log with it.
pub fn keep_message(dir: &Path, message: &str) -> std::io::Result<Report> {
    let mut envelope = Envelope::new();
    envelope.add_item(Event { level: Level::Error, message: Some(message.to_owned()), ..Default::default() });
    let keep = Keep { dir: dir.to_owned(), home: home(), log: true };
    let path = keep.keep(&envelope)?.ok_or_else(|| std::io::Error::other("nothing to keep"))?;
    Ok(Report { path, what: message.lines().next().unwrap_or_default().to_owned(), when: SystemTime::now() })
}

/// What a person tells Moody's makers in the feedback window.
#[derive(Clone, Debug, Default)]
pub struct Feedback {
    /// Which of the window's kinds: "something went wrong", "an idea", "something else".
    pub kind: String,
    pub text: String,
    /// Their address, when they would like an answer; empty, nothing names them.
    pub mail: String,
    /// The end of this run's log goes with it.
    pub log: bool,
    /// A picture of the window, as a PNG.
    pub picture: Option<Vec<u8>>,
}

/// The picture's name in a report.
const PICTURE: &str = "window.png";

/// Keeps `feedback` as a report in `dir`, to be sent at once (`send`); one that cannot be sent
/// waits there as a crash's report does.
pub fn keep_feedback(dir: &Path, feedback: &Feedback) -> std::io::Result<Report> {
    let mut event = Event { level: Level::Info, message: Some(feedback.text.trim().to_owned()), ..Default::default() };
    event.tags.insert("feedback".into(), feedback.kind.clone());
    event.user = user(&feedback.mail);
    let mut envelope = Envelope::new();
    envelope.add_item(event);
    if let Some(png) = &feedback.picture {
        envelope.add_item(Attachment {
            buffer: png.clone(),
            filename: PICTURE.into(),
            content_type: Some("image/png".into()),
            ty: None,
        });
    }
    let keep = Keep { dir: dir.to_owned(), home: home(), log: feedback.log };
    let path = keep.keep(&envelope)?.ok_or_else(|| std::io::Error::other("nothing to keep"))?;
    let what = feedback.text.trim().lines().next().unwrap_or_default().to_owned();
    Ok(Report { path, what, when: SystemTime::now() })
}

/// Adds what the person said about a crash to its report, and their address; without `log`
/// the log that went with it is taken out.
pub fn amend(report: &Report, said: &str, mail: &str, log: bool) -> std::io::Result<()> {
    let envelope = Envelope::from_slice(&fs::read(&report.path)?).map_err(std::io::Error::other)?;
    let mut kept = Envelope::new();
    for item in envelope.items() {
        match item {
            EnvelopeItem::Event(event) => {
                let mut event = (**event).clone();
                if !said.trim().is_empty() {
                    event.extra.insert("said".into(), redact(said.trim(), home().as_deref()).into());
                }
                if let Some(user) = user(mail) {
                    event.user = Some(user);
                }
                kept.add_item(event);
            }
            EnvelopeItem::Attachment(attachment) if !log && attachment.filename == LOG => {}
            item => kept.add_item(item.clone()),
        }
    }
    let keep = Keep { dir: report.path.parent().unwrap_or(Path::new(".")).to_owned(), home: home(), log: false };
    keep.write(&kept, &report.path)
}

/// Who a report is from: only an address the person gave.
fn user(mail: &str) -> Option<sentry::User> {
    let mail = mail.trim();
    (!mail.is_empty()).then(|| sentry::User { email: Some(mail.to_owned()), ..Default::default() })
}

/// What went wrong, in a line: a panic's message, or the event's own.
fn summary(event: &Event) -> String {
    let exception = event.exception.values.first().map(|e| e.value.clone().unwrap_or_else(|| e.ty.clone()));
    let line = exception.or_else(|| event.message.clone()).unwrap_or_else(|| "Moody crashed".into());
    line.lines().next().unwrap_or_default().to_owned()
}

/// The home folder as it is written in paths, to write `~` in its place.
fn home() -> Option<String> {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).ok()?;
    let home = home.trim_end_matches(['/', '\\']).to_owned();
    // A home of `/` or nothing would turn every path into nonsense.
    (home.len() > 1).then_some(home)
}

/// `text` with the home folder written `~`.
fn redact(text: &str, home: Option<&str>) -> String {
    match home {
        Some(home) => text.replace(home, "~"),
        None => text.to_owned(),
    }
}

/// Keeps what Sentry's client would send as a file, for the person to say yes or no to.
struct Keep {
    dir: PathBuf,
    home: Option<String>,
    /// The end of this run's log goes with a report that has no log of its own.
    log: bool,
}

impl sentry::Transport for Keep {
    fn send_envelope(&self, envelope: Envelope) {
        let _ = self.keep(&envelope);
    }
}

impl Keep {
    /// The event of `envelope` and its attachments, with the end of the log when it has none,
    /// in a file of its own: written aside and then renamed, so that a crash while writing
    /// leaves no half a report. Sessions and the rest are not kept.
    fn keep(&self, envelope: &Envelope) -> std::io::Result<Option<PathBuf>> {
        let home = self.home.as_deref();
        let mut kept = Envelope::new();
        let mut has_log = false;
        let mut id = None;
        for item in envelope.items() {
            match item {
                EnvelopeItem::Event(event) => {
                    id = Some(event.event_id);
                    kept.add_item(clean(event, home));
                }
                EnvelopeItem::Attachment(attachment) => {
                    has_log |= attachment.filename == LOG;
                    kept.add_item(clean_attachment(attachment, home));
                }
                _ => {}
            }
        }
        let Some(id) = id else { return Ok(None) };
        if self.log
            && !has_log
            && let Some(tail) = moody_log::tail(LOG_LINES)
        {
            kept.add_item(text_attachment(LOG, &redact(&tail, home)));
        }
        let path = self.dir.join(format!("{}.{KEPT}", id.simple()));
        self.write(&kept, &path)?;
        Ok(Some(path))
    }

    fn write(&self, envelope: &Envelope, path: &Path) -> std::io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let part = path.with_extension("part");
        let mut bytes = Vec::new();
        envelope.to_writer(&mut bytes)?;
        fs::write(&part, bytes)?;
        fs::rename(&part, path)
    }
}

/// The event as kept: without the computer's name or a user, the home folder written `~`.
fn clean(event: &Event<'static>, home: Option<&str>) -> Event<'static> {
    let mut event = event.clone();
    event.server_name = None;
    // Only an address the person gave: never what a library might fill in.
    event.user = event.user.take().and_then(|u| user(u.email.as_deref().unwrap_or_default()));
    let Ok(json) = serde_json::to_string(&event) else { return event };
    serde_json::from_str(&redact(&json, home.map(json_escaped).as_deref())).unwrap_or(event)
}

/// `text` as it is written inside a JSON string (a Windows home's backslashes are doubled).
fn json_escaped(text: &str) -> String {
    let quoted = serde_json::to_string(text).unwrap_or_default();
    quoted[1..quoted.len() - 1].to_owned()
}

fn clean_attachment(attachment: &Attachment, home: Option<&str>) -> Attachment {
    let mut attachment = attachment.clone();
    if let Ok(text) = std::str::from_utf8(&attachment.buffer) {
        attachment.buffer = redact(text, home).into_bytes();
    }
    attachment
}

fn text_attachment(filename: &str, text: &str) -> Attachment {
    Attachment {
        buffer: text.as_bytes().to_vec(),
        filename: filename.to_owned(),
        content_type: Some("text/plain".into()),
        ty: None,
    }
}

/// Where macOS keeps its reports of crashed programs.
fn system_reports_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    cfg!(target_os = "macos").then(|| PathBuf::from(home).join("Library/Logs/DiagnosticReports"))
}

/// Keeps a report for each crash of Moody (or a helper hosting a plug-in) that the system wrote
/// down since the last look, with the log of the run before this one. The first look only notes
/// the time: crashes from before Moody kept reports are not raised. Returns how many it kept.
pub fn pick_up_system_crashes(dir: &Path, previous_log: Option<&Path>) -> usize {
    let Some(reports) = system_reports_dir() else { return 0 };
    pick_up(dir, &reports, previous_log)
}

/// `pick_up_system_crashes`, from the folder `reports`.
fn pick_up(dir: &Path, reports: &Path, previous_log: Option<&Path>) -> usize {
    let mark = dir.join("looked");
    let since = fs::metadata(&mark).and_then(|m| m.modified()).ok();
    let _ = fs::create_dir_all(dir);
    // Not empty: Windows leaves the time of an empty file that is emptied again as it was.
    let _ = fs::write(&mark, format!("{:?}", std::time::SystemTime::now()));
    let Some(since) = since else { return 0 };
    let Ok(entries) = fs::read_dir(reports) else { return 0 };
    let mut kept = 0;
    for path in entries.flatten().map(|e| e.path()) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ours = name.starts_with("moody-") || name.starts_with("moody_") || name.starts_with("moody-host");
        let new = fs::metadata(&path).and_then(|m| m.modified()).is_ok_and(|t| t > since);
        if !(ours && name.ends_with(".ips") && new) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&path) else { continue };
        let log = previous_log.and_then(|p| fs::read_to_string(p).ok());
        let mut event = Event { level: Level::Fatal, message: Some(ips_summary(&text)), ..Default::default() };
        event.tags.insert("crash".into(), "system".into());
        let home = home();
        let mut envelope = Envelope::new();
        envelope.add_item(event);
        envelope.add_item(text_attachment(&name, &text));
        if let Some(log) = log {
            let lines: Vec<&str> = log.lines().collect();
            envelope.add_item(text_attachment(LOG, &lines[lines.len().saturating_sub(LOG_LINES)..].join("\n")));
        }
        let keep = Keep { dir: dir.to_owned(), home, log: true };
        if keep.keep(&envelope).is_ok_and(|p| p.is_some()) {
            kept += 1;
        }
    }
    kept
}

/// What a macOS crash report says went wrong, in a line: the exception, and the function and
/// library it happened in ("EXC_BAD_ACCESS (SIGSEGV) in process_block, Surge XT"). A helper
/// that hosts a plug-in is the same program as Moody: said as one, as Moody went on without it,
/// and so is a crash while it let go of its plug-in, when nothing was lost (MOODY-2).
fn ips_summary(text: &str) -> String {
    // The first line is a header of its own; the rest is the report.
    let mut parts = text.splitn(2, '\n');
    let header: serde_json::Value = parts.next().and_then(|h| serde_json::from_str(h).ok()).unwrap_or_default();
    let body: serde_json::Value = parts.next().and_then(|b| serde_json::from_str(b).ok()).unwrap_or_default();
    let app = header["app_name"].as_str().or(body["procName"].as_str()).unwrap_or("moody");
    let exception = &body["exception"];
    let mut what = match (exception["type"].as_str(), exception["signal"].as_str()) {
        (Some(ty), Some(signal)) => format!("{ty} ({signal})"),
        (Some(ty), None) => ty.to_owned(),
        _ => "a crash".to_owned(),
    };
    let thread = body["faultingThread"].as_u64().and_then(|n| body["threads"].get(n as usize));
    if let Some(frame) = thread.and_then(|t| t["frames"].get(0)) {
        let image = frame["imageIndex"].as_u64().and_then(|n| body["usedImages"].get(n as usize));
        let library = image.and_then(|i| i["name"].as_str());
        match (frame["symbol"].as_str(), library) {
            (Some(symbol), Some(library)) => what += &format!(" in {symbol}, {library}"),
            (None, Some(library)) => what += &format!(" in {library}"),
            (Some(symbol), None) => what += &format!(" in {symbol}"),
            (None, None) => {}
        }
    }
    // The helper's main thread serves Moody's asks; `Helper::quit` lets go of its plug-in.
    let main = body["threads"].get(0).and_then(|t| t["frames"].as_array()).cloned().unwrap_or_default();
    let on_main = |name: &str| main.iter().any(|f| f["symbol"].as_str().is_some_and(|s| s.contains(name)));
    if on_main("serve_host_if_asked") {
        let when = if on_main("6Helper4quit") { " as it let go of its plug-in" } else { "" };
        return format!("a plug-in helper crashed{when} (Moody went on): {what}");
    }
    format!("{app} crashed: {what}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panic_event(message: &str) -> Event<'static> {
        let exception = sentry::protocol::Exception { ty: "panic".into(), value: Some(message.into()), ..Default::default() };
        Event {
            exception: vec![exception].into(),
            server_name: Some("Beers-MacBook".into()),
            level: Level::Fatal,
            ..Default::default()
        }
    }

    #[test]
    fn a_kept_report_has_no_home_folder_or_computer_name_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let keep = Keep { dir: dir.path().to_owned(), home: Some("/Users/someone".into()), log: true };
        let mut envelope = Envelope::new();
        envelope.add_item(panic_event("cannot open /Users/someone/Music/Moody/Ideas/song.moody\nmore"));
        envelope.add_item(text_attachment(LOG, "opened /Users/someone/Music/Moody/Ideas/song.moody"));
        let path = keep.keep(&envelope).unwrap().unwrap();
        let bytes = fs::read(&path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("/Users/someone"), "{text}");
        assert!(!text.contains("Beers-MacBook"), "{text}");
        assert!(text.contains("opened ~/Music/Moody/Ideas/song.moody"), "{text}");
        let pending = pending(dir.path());
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].what, "cannot open ~/Music/Moody/Ideas/song.moody");
        discard(&pending[0]);
        assert!(super::pending(dir.path()).is_empty());
    }

    #[test]
    fn a_panic_is_kept_with_its_backtrace_and_nothing_is_sent() {
        let dir = tempfile::tempdir().unwrap();
        let _guard = start(dir.path(), "9.9.9");
        let panicked = std::thread::spawn(|| panic!("a test's panic")).join();
        assert!(panicked.is_err());
        let pending = pending(dir.path());
        assert_eq!(pending.len(), 1, "{pending:?}");
        assert_eq!(pending[0].what, "a test's panic");
        let text = String::from_utf8_lossy(&fs::read(&pending[0].path).unwrap()).into_owned();
        assert!(text.contains("\"release\":\"moody@9.9.9\""), "{text}");
        assert!(text.contains("\"stacktrace\""), "{text}");
    }

    #[test]
    fn feedback_is_kept_with_its_kind_the_address_given_and_the_picture() {
        let dir = tempfile::tempdir().unwrap();
        let feedback = Feedback {
            kind: "an idea".into(),
            text: "A fade could snap to beats.\nMore below.".into(),
            mail: " tester@example.com ".into(),
            log: false,
            picture: Some(vec![0x89, b'P', b'N', b'G']),
        };
        let report = keep_feedback(dir.path(), &feedback).unwrap();
        assert_eq!(report.what, "A fade could snap to beats.");
        let envelope = Envelope::from_slice(&fs::read(&report.path).unwrap()).unwrap();
        let mut names = Vec::new();
        for item in envelope.items() {
            match item {
                EnvelopeItem::Event(event) => {
                    assert_eq!(event.level, Level::Info);
                    assert_eq!(event.tags.get("feedback").map(String::as_str), Some("an idea"));
                    assert_eq!(event.user.as_ref().and_then(|u| u.email.as_deref()), Some("tester@example.com"));
                }
                EnvelopeItem::Attachment(a) => names.push(a.filename.clone()),
                _ => {}
            }
        }
        assert_eq!(names, [PICTURE], "no log asked for, so none goes");
        let anonymous = keep_feedback(dir.path(), &Feedback { text: "x".into(), ..Default::default() }).unwrap();
        let text = String::from_utf8_lossy(&fs::read(&anonymous.path).unwrap()).into_owned();
        assert!(!text.contains("\"user\""), "{text}");
    }

    #[test]
    fn what_a_person_says_of_a_crash_goes_into_its_report_and_the_log_can_stay_home() {
        let dir = tempfile::tempdir().unwrap();
        let keep = Keep { dir: dir.path().to_owned(), home: None, log: true };
        let mut envelope = Envelope::new();
        envelope.add_item(panic_event("boom"));
        envelope.add_item(text_attachment(LOG, "the run"));
        keep.keep(&envelope).unwrap();
        let report = pending(dir.path()).remove(0);
        amend(&report, "I was dragging a fade", "tester@example.com", false).unwrap();
        let envelope = Envelope::from_slice(&fs::read(&report.path).unwrap()).unwrap();
        let items: Vec<&EnvelopeItem> = envelope.items().collect();
        assert_eq!(items.len(), 1, "the log is taken out");
        let EnvelopeItem::Event(event) = items[0] else { panic!("an event") };
        assert_eq!(event.extra.get("said").and_then(|v| v.as_str()), Some("I was dragging a fade"));
        assert_eq!(event.user.as_ref().and_then(|u| u.email.as_deref()), Some("tester@example.com"));
        assert_eq!(pending(dir.path())[0].what, "boom");
    }

    #[test]
    fn what_is_not_an_event_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let keep = Keep { dir: dir.path().to_owned(), home: None, log: true };
        let mut envelope = Envelope::new();
        envelope.add_item(text_attachment("x.txt", "only an attachment"));
        assert_eq!(keep.keep(&envelope).unwrap(), None);
        assert_eq!(fs::read_dir(dir.path()).map(|d| d.count()).unwrap_or(0), 0);
    }

    #[test]
    fn a_home_in_a_json_string_is_found_with_its_backslashes_doubled() {
        let event = panic_event(r"cannot open C:\Users\someone\song.moody");
        let cleaned = clean(&event, Some(r"C:\Users\someone"));
        assert_eq!(cleaned.exception.values[0].value.as_deref(), Some(r"cannot open ~\song.moody"));
        assert_eq!(cleaned.server_name, None);
    }

    const IPS: &str = concat!(
        r#"{"app_name":"moody","timestamp":"2026-12-01 20:00:00.00 +0100","bug_type":"309"}"#,
        "\n",
        r#"{"procName":"moody","procPath":"/Users/someone/Applications/Moody.app/Contents/MacOS/moody","exception":{"type":"EXC_BAD_ACCESS","signal":"SIGSEGV"},"faultingThread":1,"threads":[{"frames":[]},{"frames":[{"imageIndex":1,"symbol":"process_block"}]}],"usedImages":[{"name":"moody"},{"name":"Surge XT"}]}"#
    );

    #[test]
    fn a_system_crash_report_says_what_crashed_where() {
        assert_eq!(ips_summary(IPS), "moody crashed: EXC_BAD_ACCESS (SIGSEGV) in process_block, Surge XT");
        assert_eq!(ips_summary("not a report"), "moody crashed: a crash");
    }

    #[test]
    fn a_crash_of_a_plugin_helper_is_told_from_one_of_moody() {
        let main = |frames: &str| {
            let body = format!(
                r#"{{"procName":"moody","exception":{{"type":"EXC_BAD_ACCESS","signal":"SIGSEGV"}},"faultingThread":1,"threads":[{{"frames":[{frames}]}},{{"frames":[{{"imageIndex":1}}]}}],"usedImages":[{{"name":"moody"}},{{"name":"Helix Native"}}]}}"#
            );
            ips_summary(&format!("{{\"app_name\":\"moody\"}}\n{body}"))
        };
        let serving = r#"{"symbol":"_RNvNtNtCslrB6n0zlYj8_13moody_plugins6remote6helper5serve"},{"symbol":"_RNvNtCslrB6n0zlYj8_13moody_plugins6remote19serve_host_if_asked"}"#;
        let quitting =
            format!(r#"{{"symbol":"_RNvMNtNtCslrB6n0zlYj8_13moody_plugins6remote6helperNtB2_6Helper4quit"}},{serving}"#);
        assert_eq!(main(serving), "a plug-in helper crashed (Moody went on): EXC_BAD_ACCESS (SIGSEGV) in Helix Native");
        assert_eq!(
            main(&quitting),
            "a plug-in helper crashed as it let go of its plug-in (Moody went on): EXC_BAD_ACCESS (SIGSEGV) in Helix Native"
        );
        assert_eq!(main(r#"{"symbol":"_main"}"#), "moody crashed: EXC_BAD_ACCESS (SIGSEGV) in Helix Native");
    }

    #[test]
    fn system_crashes_are_picked_up_once_and_only_after_the_first_look() {
        let (dir, reports) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let ips = |name: &str| fs::write(reports.path().join(name), IPS).unwrap();
        ips("moody-2026-11-30-100000.ips");
        // The first look only notes the time: an old crash is not raised.
        assert_eq!(pick_up(dir.path(), reports.path(), None), 0);
        std::thread::sleep(Duration::from_millis(20));
        ips("moody-2026-12-01-200000.ips");
        ips("Logic Pro-2026-12-01-200000.ips");
        let log = dir.path().join("previous.log");
        fs::write(&log, "the run before").unwrap();
        assert_eq!(pick_up(dir.path(), reports.path(), Some(&log)), 1);
        assert_eq!(pick_up(dir.path(), reports.path(), Some(&log)), 0);
        let pending = pending(dir.path());
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].what, "moody crashed: EXC_BAD_ACCESS (SIGSEGV) in process_block, Surge XT");
        let text = String::from_utf8_lossy(&fs::read(&pending[0].path).unwrap()).into_owned();
        assert!(text.contains("the run before"));
    }
}
