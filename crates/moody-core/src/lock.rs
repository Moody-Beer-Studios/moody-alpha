//! The lock file (ARCHITECTURE §9): `.moody/lock` names who has a project open, so that a
//! second opener can tell and keep its hands off. It is a line of JSON with the process
//! id, the host name and the time. Disposable like the rest of `.moody/`.
//!
//! A lock is stale, and taken over silently, when its process is gone, when it is from
//! another host and older than a day, or when it cannot be read.
//!
//! A process may take its own lock again (a project opened twice, the window's and an
//! action's): the file is one per process, so it goes when the last `Lock` of the process
//! on it is dropped, whichever that is.

use crate::store::Store;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

const DAY: u64 = 86_400;

/// Who holds a project that is open elsewhere.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub pid: u32,
    pub host: String,
}

/// Our claim on a project. Released, if still ours, when the last of this process's
/// claims on it is dropped.
#[derive(Debug)]
pub struct Lock {
    path: PathBuf,
}

/// How many `Lock`s of this process hold each lock file.
static HOLDERS: Mutex<Option<HashMap<PathBuf, usize>>> = Mutex::new(None);

impl Lock {
    fn held(path: PathBuf) -> Lock {
        *HOLDERS.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().entry(path.clone()).or_default() += 1;
        Lock { path }
    }
}

impl Lock {
    /// Takes the lock of the project, or says who has it. A lock of our own process is
    /// ours to take again. If the file cannot be written the project opens all the same:
    /// the lock only guards against a second opener, it is not what keeps data safe.
    pub fn acquire(store: &Store) -> Result<Lock, Held> {
        let path = store.lock_file();
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        // Held by another `Lock` of ours already: shared, not claimed afresh, so that the
        // file stays while either is alive.
        let ours = HOLDERS.lock().unwrap_or_else(PoisonError::into_inner).as_ref().is_some_and(|h| h.contains_key(&path));
        if ours && fs::read_to_string(&path).ok().and_then(|text| parse(&text)).is_some_and(|(held, _)| mine(&held)) {
            return Ok(Lock::held(path));
        }
        let line = format!("{}\n", json!({ "pid": std::process::id(), "host": host(), "time": now() }));
        // A lock found stale, or our own, is set aside and claimed afresh; another opener
        // may claim it in between, so a few tries.
        for _ in 0..3 {
            match claim(&path, &line) {
                Ok(true) => return Ok(Lock::held(path)),
                Ok(false) => match holder(&path) {
                    Some(held) => return Err(held),
                    None => {
                        let _ = fs::remove_file(&path);
                    }
                },
                // No way to claim it whole here (no hard links): written as it is.
                Err(_) => {
                    let _ = fs::write(&path, &line);
                    return Ok(Lock::held(path));
                }
            }
        }
        match holder(&path) {
            Some(held) => Err(held),
            None => Ok(Lock::held(path)),
        }
    }
}

/// Who holds the lock at `path`, if it is live and not this process's.
fn holder(path: &Path) -> Option<Held> {
    let (held, _) = fs::read_to_string(path).ok().and_then(|text| parse(&text)).filter(live)?;
    (!mine(&held)).then_some(held)
}

fn mine(held: &Held) -> bool {
    held.pid == std::process::id() && held.host == host()
}

/// Puts `line` at `path` if nothing is there, in one step: written beside it, then linked
/// to it, which fails if another opener got there first. Two openers that both read the
/// lock as free cannot both win, and no opener reads a half-written one.
fn claim(path: &Path, line: &str) -> std::io::Result<bool> {
    static CLAIMS: AtomicUsize = AtomicUsize::new(0);
    let n = CLAIMS.fetch_add(1, Relaxed);
    let beside = path.with_file_name(format!("lock.{}.{n}", std::process::id()));
    fs::write(&beside, line)?;
    let linked = fs::hard_link(&beside, path);
    let _ = fs::remove_file(&beside);
    match linked {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        {
            let mut holders = HOLDERS.lock().unwrap_or_else(PoisonError::into_inner);
            let count = holders.get_or_insert_default().entry(self.path.clone()).or_default();
            *count = count.saturating_sub(1);
            if *count > 0 {
                return;
            }
            holders.get_or_insert_default().remove(&self.path);
        }
        let ours = fs::read_to_string(&self.path).ok().and_then(|text| parse(&text)).is_some_and(|(held, _)| mine(&held));
        if ours {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn parse(text: &str) -> Option<(Held, u64)> {
    let value: Value = serde_json::from_str(text.lines().next()?).ok()?;
    let pid = u32::try_from(value.get("pid")?.as_u64()?).ok()?;
    Some((Held { pid, host: value.get("host")?.as_str()?.to_string() }, value.get("time")?.as_u64()?))
}

/// Whether the lock still means something.
fn live((held, time): &(Held, u64)) -> bool {
    if held.host != host() {
        return now().saturating_sub(*time) < DAY;
    }
    alive(held.pid, *time)
}

#[cfg(unix)]
fn alive(pid: u32, _time: u64) -> bool {
    // Not 0 or a negative pid: those signal process groups.
    let Ok(pid) = libc::pid_t::try_from(pid) else { return false };
    if pid <= 0 {
        return false;
    }
    // SAFETY: signal 0 sends nothing; it only asks whether the process is there.
    if unsafe { libc::kill(pid, 0) } == 0 {
        return true;
    }
    // A process of another user is there all the same; only "no such process" is gone.
    std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
}

#[cfg(windows)]
fn alive(pid: u32, time: u64) -> bool {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    // No console flashes up from the window's process.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // `tasklist` answers as `ps` does: a line for the process, quoted in CSV, or none.
    let listed = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    match listed {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\"")),
        _ => now().saturating_sub(time) < DAY,
    }
}

/// Without a way to ask, a lock is live for a day.
#[cfg(not(any(unix, windows)))]
fn alive(_pid: u32, time: u64) -> bool {
    now().saturating_sub(time) < DAY
}

/// The name of this machine, as the lock file spells it.
#[cfg(unix)]
pub fn host_name() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: `gethostname` writes at most `buf.len()` bytes into the buffer it is given.
    let ok = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len() - 1) } == 0;
    let len = buf.iter().position(|&b| b == 0).unwrap_or(0);
    if ok && len > 0 { String::from_utf8_lossy(&buf[..len]).into_owned() } else { "unknown".into() }
}

#[cfg(not(unix))]
pub fn host_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_else(|_| "unknown".into())
}

fn host() -> String {
    host_name()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_claim_never_writes_over_a_lock_that_is_there() {
        let dir = std::env::temp_dir().join(format!("moody-lock-claim-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("lock");
        assert!(claim(&path, "first\n").unwrap());
        assert!(!claim(&path, "second\n").unwrap(), "the second opener loses");
        assert_eq!(fs::read_to_string(&path).unwrap(), "first\n");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "nothing is left beside it");
        let _ = fs::remove_dir_all(&dir);
    }
}
