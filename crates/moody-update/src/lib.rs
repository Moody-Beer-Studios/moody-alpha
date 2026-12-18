//! Moody's updates (the design page's `#updates`, `docs/design/details/updates.md`).
//!
//! When the person said yes, Moody asks GitHub once a day which release is the newest
//! (`look`): one request, with no id and nothing about them. A newer one is downloaded in the
//! background, with its signature, and checked against the key built into the app (`sign`);
//! one that does not verify is thrown away and never run. It waits in `State::ready` and is
//! put in place when Moody quits, by a helper (`install`), which starts the new version when
//! the person asked for a restart. The version before is kept until the new one has started
//! once, and put back if it fails to twice (`on_start`).
//!
//! Blocking, as the reports are: call `look` off the window's thread.

pub mod install;
pub mod notes;
pub mod release;
pub mod sign;
pub mod state;
pub mod version;

pub use install::{Install, Place};
pub use release::Release;
pub use state::{Ready, State, Trial};
pub use version::Version;

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How long between two looks.
pub const DAY: u64 = 24 * 60 * 60;
/// The most a download may be: Moody packed is a few tens of MB.
const MOST: u64 = 512 * 1024 * 1024;

/// The version this is.
pub fn running() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo.toml's version is a version")
}

/// The updater's folder: its state, downloads and helper. A cache: losing it loses nothing
/// but the download.
pub fn default_dir() -> PathBuf {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let home = var("HOME").or_else(|| var("USERPROFILE")).unwrap_or_default();
    if cfg!(target_os = "macos") {
        home.join("Library/Caches/Moody/Update")
    } else if cfg!(windows) {
        var("LOCALAPPDATA").unwrap_or(home).join("Moody").join("Cache").join("Update")
    } else {
        var("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache")).join("moody").join("update")
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What a look found.
#[derive(Clone, Debug, PartialEq)]
pub enum Found {
    /// Nothing newer than this one.
    Latest,
    /// A newer version, downloaded and checked: it waits for a restart.
    Ready(Ready),
    /// A newer version this copy cannot install itself: its page, and why.
    Out { version: Version, page: String, notes: String, why: String },
}

/// Asks GitHub for the newest release and, when it is newer, downloads and checks it into
/// `dir`. Records the look in the state.
pub fn look(dir: &Path, install: &Install) -> Result<Found, String> {
    let agent = agent(Duration::from_secs(30));
    let url = format!("https://api.github.com/repos/{}/releases?per_page=20", release::REPO);
    let text = agent
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("GitHub cannot be reached: {e}"))?
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("GitHub's answer cannot be read: {e}"))?;
    let list: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("GitHub's answer cannot be read: {e}"))?;
    let mut state = State::load(dir);
    state.last_check = now();
    let found = release::newest(&list, &running(), state.skip.as_ref());
    let result = match found {
        None => {
            state.ready = None;
            Ok(Found::Latest)
        }
        Some(release) => match install {
            Install::Cannot(why) => {
                Ok(Found::Out { version: release.version, page: release.page, notes: release.notes, why: why.clone() })
            }
            Install::Can(_) => match &state.ready {
                Some(ready) if ready.version == release.version && ready.file.exists() => Ok(Found::Ready(ready.clone())),
                _ => fetch(&release, dir).map(|ready| {
                    state.ready = Some(ready.clone());
                    Found::Ready(ready)
                }),
            },
        },
    };
    let _ = state.save(dir);
    result
}

/// Downloads a release's file and signature, and keeps the file only when it verifies.
fn fetch(release: &Release, dir: &Path) -> Result<Ready, String> {
    let key = sign::key().ok_or("this Moody has no key to check updates with")?;
    let agent = agent(Duration::from_secs(30 * 60));
    let get = |url: &str| -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        agent
            .get(url)
            .call()
            .map_err(|e| format!("the download failed: {e}"))?
            .into_body()
            .into_reader()
            .take(MOST)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("the download failed: {e}"))?;
        Ok(bytes)
    };
    let signature = get(&release.sig_url)?;
    let bytes = get(&release.url)?;
    if !sign::verify(&key, &bytes, &signature) {
        return Err(format!("{} did not pass the signature check: not installed", release.version));
    }
    let folder = dir.join("downloads");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let file = folder.join(&release.asset);
    fs::write(&file, &bytes).map_err(|e| format!("the download cannot be kept: {e}"))?;
    Ok(Ready { version: release.version.clone(), file, notes: release.notes.clone(), page: release.page.clone() })
}

fn agent(timeout: Duration) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .proxy(ureq::Proxy::try_from_env())
        .timeout_global(Some(timeout))
        .user_agent(concat!("Moody/", env!("CARGO_PKG_VERSION")))
        .build()
        .new_agent()
}

/// What a start found.
#[derive(Clone, Debug, PartialEq)]
pub enum Start {
    /// The versions since the one that ran last, when this is an update: What's changed.
    Updated {
        had: Version,
    },
    /// The version installed did not start twice; the one before is back and has been started.
    /// This process should end.
    WentBack,
    Plain,
}

/// Called as Moody starts, before its window: counts the starts of a version just installed,
/// and goes back to the one before after two that did not get as far as `started_fine`.
pub fn on_start(dir: &Path) -> Start {
    let mut state = State::load(dir);
    let running = running();
    if let Some(trial) = state.trial.as_mut().filter(|t| t.version == running) {
        trial.starts += 1;
        if trial.starts > 2 {
            let trial = trial.clone();
            if install::go_back(&trial).is_ok() {
                state.trial = None;
                state.skip = Some(trial.version.clone());
                let _ = state.save(dir);
                let place = if trial.place.extension().is_some_and(|x| x == "app") {
                    Place::MacApp(trial.place.clone())
                } else {
                    Place::Linux(trial.place.parent().and_then(Path::parent).unwrap_or(Path::new("/")).to_owned())
                };
                let _ = install::start(&place);
                return Start::WentBack;
            }
        }
    }
    let had = state.last_run.replace(running.clone());
    // The download that was waiting is installed now, or older than this.
    if state.ready.as_ref().is_some_and(|r| r.version <= running) {
        state.ready = None;
    }
    let _ = state.save(dir);
    match had {
        Some(had) if had < running => Start::Updated { had },
        _ => Start::Plain,
    }
}

/// The window has opened: the version installed works, so the copy before can go.
pub fn started_fine(dir: &Path) {
    let mut state = State::load(dir);
    if let Some(trial) = state.trial.take() {
        install::forget(&trial);
        let _ = state.save(dir);
    }
}

/// Whether a look is due: a day after the last.
pub fn due(dir: &Path) -> bool {
    now().saturating_sub(State::load(dir).last_check) >= DAY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_after_an_update_says_which_version_ran_before() {
        let dir = tempfile::tempdir().unwrap();
        let older = Version::parse("0.0.1").unwrap();
        State { last_run: Some(older.clone()), ..Default::default() }.save(dir.path()).unwrap();
        assert_eq!(on_start(dir.path()), Start::Updated { had: older });
        // Once only.
        assert_eq!(on_start(dir.path()), Start::Plain);
    }

    #[test]
    fn the_first_start_ever_shows_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(on_start(dir.path()), Start::Plain);
        assert_eq!(State::load(dir.path()).last_run, Some(running()));
    }

    #[test]
    fn a_look_is_due_a_day_after_the_last() {
        let dir = tempfile::tempdir().unwrap();
        assert!(due(dir.path()));
        State { last_check: now(), ..Default::default() }.save(dir.path()).unwrap();
        assert!(!due(dir.path()));
    }
}
