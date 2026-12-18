//! An assistant outside, through `moody mcp` (O-5): while the window has a project with a
//! folder open, and its lock, it listens on 127.0.0.1 (`moody_assistant::relay`) and runs the
//! calls that come in with the same tools `moody mcp` would run on the files, on the song as
//! it is here: unsaved changes and all, a reply drawn at once, and `apply` one undo step,
//! said by Moody through the client. Who is connected is what *@Moody* says when this
//! window has no connection of its own.

use crate::app::App;
use eframe::egui;
use moody_assistant::mcp::{Song, Tools};
use moody_assistant::relay::Listener;
use moody_core::Session;
use moody_model::{ConversationId, EventId};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_secs(5);

/// What the window keeps of the assistants outside.
#[derive(Default)]
pub(crate) struct Outside {
    disabled: bool,
    door: Option<PathBuf>,
    retry_at: Option<Instant>,
    listener: Option<Listener>,
    /// The tools' state of each link: the proposal each made, until it replies.
    tools: HashMap<u64, Tools>,
}

impl Outside {
    /// Retry an unavailable listener without reporting the same failure on every frame.
    fn listen(
        &mut self,
        door: Option<PathBuf>,
        now: Instant,
        open: impl FnOnce(&Path) -> io::Result<Listener>,
    ) -> io::Result<()> {
        let changed = self.door != door;
        if changed {
            *self = Self { door, ..Default::default() };
        }
        let Some(door) = &self.door else { return Ok(()) };
        if self.listener.is_some() || self.retry_at.is_some_and(|at| now < at) {
            return Ok(());
        }
        match open(door) {
            Ok(listener) => {
                self.listener = Some(listener);
                self.retry_at = None;
            }
            Err(error) => {
                self.retry_at = Some(now + RETRY);
                if changed {
                    return Err(error);
                }
            }
        }
        Ok(())
    }
}

/// The song as `Tools` sees it from the window.
struct Window<'a>(&'a mut App);

impl Song for Window<'_> {
    fn session(&mut self) -> Result<&mut Session, String> {
        Ok(&mut self.0.session)
    }

    fn write(&mut self) -> Result<(), String> {
        self.0.write_comments();
        Ok(())
    }

    /// As *Apply* under it: its items selected and its action run as every action is.
    fn apply(&mut self, conversation: ConversationId, message: EventId, via: &str) -> Result<String, String> {
        let app = &mut *self.0;
        app.stop_audition();
        let says = app.session.proposal_of(conversation, message).map(|p| p.says).map_err(|e| e.to_string())?;
        app.message.clear();
        if !app.apply_proposal(conversation, message) {
            return Err(app.message.clone());
        }
        app.session.mark_applied_via(conversation, message, via);
        app.write_comments();
        app.message = format!("Applied by Moody via {via}: {says}");
        Ok(format!("Applied in Moody's window, as one undo step: {says}."))
    }
}

impl App {
    /// Enables external MCP clients for this window. Disabling closes any existing link.
    pub fn set_mcp_enabled(&mut self, enabled: bool) {
        if enabled {
            self.outside.disabled = false;
        } else {
            self.outside = Outside { disabled: true, ..Default::default() };
        }
    }

    /// Each frame: listens while the project has a folder and this window its lock, and
    /// answers the calls that came in.
    pub(crate) fn tick_outside(&mut self, ctx: &egui::Context) {
        if self.outside.disabled {
            return;
        }
        let door = self.store().filter(|_| self.holds_lock()).map(|s| s.door_file());
        if let Err(e) = self.outside.listen(door, Instant::now(), |path| {
            let listener = Listener::open(path)?;
            let ctx = ctx.clone();
            listener.set_waker(move || ctx.request_repaint());
            Ok(listener)
        }) {
            self.message = format!("moody mcp cannot reach this window: {e}");
        }
        let Some(listener) = &self.outside.listener else { return };
        let asked = listener.take();
        let gone: Vec<u64> = self.outside.tools.keys().copied().filter(|link| !listener.connected(*link)).collect();
        for link in gone {
            self.outside.tools.remove(&link);
        }
        for asked in asked {
            let mut tools = self.outside.tools.remove(&asked.link).unwrap_or_else(|| Tools::new(&asked.client));
            tools.client = asked.client.clone();
            let (text, failed) = tools.call(&mut Window(self), &asked.name, &asked.input);
            self.outside.tools.insert(asked.link, tools);
            asked.answer(text, failed);
        }
        self.clear_answered_asks();
    }

    /// The clients connected through `moody mcp` now, by name.
    pub fn outside_clients(&self) -> Vec<String> {
        self.outside.listener.as_ref().map(Listener::clients).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unavailable_listener_retries_quietly_and_reports_again_for_a_new_project() {
        let mut outside = Outside::default();
        let now = Instant::now();
        let mut attempts = Vec::new();
        let mut unavailable = |path: &Path| {
            attempts.push(path.to_owned());
            Err(io::Error::from(io::ErrorKind::AddrNotAvailable))
        };
        let first = Some(PathBuf::from("first"));
        assert!(outside.listen(first.clone(), now, &mut unavailable).is_err());
        outside.listen(first.clone(), now, &mut unavailable).unwrap();
        outside.listen(first, now + RETRY, &mut unavailable).unwrap();
        assert!(outside.listen(Some("second".into()), now + RETRY, &mut unavailable).is_err());
        outside.listen(None, now + RETRY, &mut unavailable).unwrap();
        assert!(outside.listen(Some("second".into()), now + RETRY, &mut unavailable).is_err());
        assert_eq!(attempts, ["first", "first", "second", "second"].map(PathBuf::from));
    }
}
