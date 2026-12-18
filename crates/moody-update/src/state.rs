//! What the updater remembers between runs, in `state.json` in its folder: when it last
//! looked, the version skipped, the last version that ran, the update downloaded and waiting,
//! and the trial of a version just installed.

use crate::version::Version;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Seconds since 1970 of the last look at GitHub.
    pub last_check: u64,
    pub skip: Option<Version>,
    /// The version that ran last: an update is one that is newer than this.
    pub last_run: Option<Version>,
    pub ready: Option<Ready>,
    pub trial: Option<Trial>,
}

/// A downloaded, checked update, waiting for a restart.
#[derive(Clone, Debug, PartialEq)]
pub struct Ready {
    pub version: Version,
    pub file: PathBuf,
    pub notes: String,
    pub page: String,
}

/// A version just installed, until it has started once: the copy before it, kept to go back to.
#[derive(Clone, Debug, PartialEq)]
pub struct Trial {
    pub version: Version,
    /// The copy before (a `.app` on macOS, the binary on Linux), and where it goes back to.
    pub previous: PathBuf,
    pub place: PathBuf,
    pub was: Version,
    /// How many times it has been started without getting as far as its window.
    pub starts: u32,
}

impl State {
    pub fn load(dir: &Path) -> Self {
        let Ok(text) = fs::read_to_string(dir.join("state.json")) else { return Self::default() };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { return Self::default() };
        let version = |v: &Value| v.as_str().and_then(Version::parse);
        let path = |v: &Value| v.as_str().map(PathBuf::from);
        Self {
            last_check: v["last_check"].as_u64().unwrap_or(0),
            skip: version(&v["skip"]),
            last_run: version(&v["last_run"]),
            ready: (|| {
                let r = &v["ready"];
                Some(Ready {
                    version: version(&r["version"])?,
                    file: path(&r["file"])?,
                    notes: r["notes"].as_str().unwrap_or_default().to_owned(),
                    page: r["page"].as_str().unwrap_or_default().to_owned(),
                })
            })(),
            trial: (|| {
                let t = &v["trial"];
                Some(Trial {
                    version: version(&t["version"])?,
                    previous: path(&t["previous"])?,
                    place: path(&t["place"])?,
                    was: version(&t["was"])?,
                    starts: t["starts"].as_u64().unwrap_or(0) as u32,
                })
            })(),
        }
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        let s = |v: &Option<Version>| v.as_ref().map(Version::to_string);
        let value = json!({
            "last_check": self.last_check,
            "skip": s(&self.skip),
            "last_run": s(&self.last_run),
            "ready": self.ready.as_ref().map(|r| json!({
                "version": r.version.to_string(), "file": r.file, "notes": r.notes, "page": r.page,
            })),
            "trial": self.trial.as_ref().map(|t| json!({
                "version": t.version.to_string(), "previous": t.previous, "place": t.place,
                "was": t.was.to_string(), "starts": t.starts,
            })),
        });
        fs::create_dir_all(dir)?;
        let tmp = dir.join("state.json.new");
        fs::write(&tmp, serde_json::to_string_pretty(&value).unwrap_or_default())?;
        fs::rename(tmp, dir.join("state.json"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_reads_back_as_it_was_saved() {
        let dir = tempfile::tempdir().unwrap();
        let v = |t: &str| Version::parse(t).unwrap();
        let state = State {
            last_check: 1_797_600_000,
            skip: Some(v("0.1.0-alpha.3")),
            last_run: Some(v("0.1.0-alpha.1")),
            ready: Some(Ready { version: v("0.1.0-alpha.2"), file: "/c/u/a.tar.gz".into(), notes: "n".into(), page: "p".into() }),
            trial: Some(Trial {
                version: v("0.1.0-alpha.2"),
                previous: "/p".into(),
                place: "/a".into(),
                was: v("0.1.0-alpha.1"),
                starts: 1,
            }),
        };
        state.save(dir.path()).unwrap();
        assert_eq!(State::load(dir.path()), state);
    }

    #[test]
    fn no_file_or_a_broken_one_is_a_fresh_state() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(State::load(dir.path()), State::default());
        fs::write(dir.path().join("state.json"), "{ not json").unwrap();
        assert_eq!(State::load(dir.path()), State::default());
    }
}
