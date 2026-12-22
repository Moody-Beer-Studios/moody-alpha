//! Where this copy of Moody is, whether it can replace itself there, and the replacing.
//!
//! The replacing is done by a helper: a copy of Moody's binary in the updater's folder, run as
//! `moody --apply-update …` when Moody quits. It waits for Moody to end, puts the new version
//! in place and, when asked, starts it. The copy before is kept until the new one has started
//! once (`State::trial`): one that fails to start twice is replaced by it again.

use crate::state::{State, Trial};
use crate::version::Version;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// What this copy is.
#[derive(Clone, Debug, PartialEq)]
pub enum Install {
    /// It can install updates itself, there.
    Can(Place),
    /// It cannot, and why, with what to do: said where Moody says an update is out.
    Cannot(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// The `.app` bundle.
    MacApp(PathBuf),
    /// Installed by the setup, in this folder.
    Windows(PathBuf),
    /// Unpacked under this prefix (`~/.local`): `bin/moody` and `share/…`.
    Linux(PathBuf),
}

impl Install {
    /// This copy, from where its binary is.
    pub fn here() -> Self {
        match std::env::current_exe().and_then(fs::canonicalize) {
            Ok(exe) => classify(&exe),
            Err(e) => Self::Cannot(format!("Moody cannot tell where it is ({e})")),
        }
    }
}

/// What the copy whose binary is `exe` is.
pub fn classify(exe: &Path) -> Install {
    let cannot = |why: &str| Install::Cannot(why.to_owned());
    let text = exe.to_string_lossy();
    if cfg!(target_os = "macos") {
        let Some(app) = exe.ancestors().nth(3).filter(|a| a.extension().is_some_and(|x| x == "app")) else {
            return cannot("This Moody was built from its source, not installed, so it does not install updates itself.");
        };
        if text.contains("/AppTranslocation/") {
            return cannot(
                "macOS runs this Moody from a hidden copy, as it does an app opened where it was downloaded. Move Moody to Applications and open it from there, and updates install by themselves.",
            );
        }
        if text.starts_with("/Volumes/") {
            return cannot(
                "Moody is running from the disk image, so it can’t install updates itself. Drag it to Applications and they install by themselves.",
            );
        }
        let folder = app.parent().unwrap_or(app);
        if !writable(folder) {
            return Install::Cannot(format!("Moody can’t write in {}, so it can’t install updates itself.", folder.display()));
        }
        Install::Can(Place::MacApp(app.to_owned()))
    } else if cfg!(windows) {
        let Some(folder) = exe.parent() else { return cannot("Moody cannot tell where it is.") };
        if !folder.join("unins000.exe").exists() {
            return cannot(
                "This Moody was unpacked from the .zip, so it does not install updates itself. Install it with the setup to get them.",
            );
        }
        if !writable(folder) {
            return Install::Cannot(format!("Moody can’t write in {}, so it can’t install updates itself.", folder.display()));
        }
        Install::Can(Place::Windows(folder.to_owned()))
    } else {
        let Some(prefix) = exe.parent().filter(|b| b.ends_with("bin")).and_then(Path::parent) else {
            return cannot("This Moody was built from its source, not installed, so it does not install updates itself.");
        };
        if prefix.starts_with("/usr") {
            return cannot(
                "Moody was installed with its package (.deb), so the package manager installs its updates: download the new package.",
            );
        }
        if !prefix.join("share/applications/moody.desktop").exists() {
            return cannot("This Moody was built from its source, not installed, so it does not install updates itself.");
        }
        if !writable(&prefix.join("bin")) {
            return Install::Cannot(format!("Moody can’t write in {}, so it can’t install updates itself.", prefix.display()));
        }
        Install::Can(Place::Linux(prefix.to_owned()))
    }
}

fn writable(folder: &Path) -> bool {
    let probe = folder.join(format!(".moody-write-{}", std::process::id()));
    let ok = fs::write(&probe, b"").is_ok();
    let _ = fs::remove_file(probe);
    ok
}

/// The binary of `place`, to start it.
pub fn binary(place: &Place) -> PathBuf {
    match place {
        Place::MacApp(app) => app.join("Contents/MacOS/moody"),
        Place::Windows(folder) => folder.join("moody.exe"),
        Place::Linux(prefix) => prefix.join("bin/moody"),
    }
}

/// Starts the helper that installs `file` into `place` once this process has ended, and
/// starts the new version when `restart`. Moody quits after this.
pub fn hand_over(dir: &Path, file: &Path, place: &Place, restart: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let helper = dir.join(if cfg!(windows) { "helper.exe" } else { "helper" });
    // A copy: the setup on Windows replaces the binary Moody runs from, and the bundle on macOS
    // moves away.
    fs::copy(&exe, &helper).map_err(|e| format!("the helper cannot be copied: {e}"))?;
    let mut command = Command::new(&helper);
    command.arg("--apply-update").arg(file).arg("--into").arg(binary(place)).arg("--pid").arg(std::process::id().to_string());
    if restart {
        command.arg("--restart");
    }
    command.spawn().map(|_| ()).map_err(|e| format!("the helper cannot start: {e}"))
}

/// The helper's `main`, when Moody is started as `moody --apply-update FILE --into EXE --pid N
/// [--restart]`: None otherwise. Its exit code.
pub fn helper(args: &[String], dir: &Path) -> Option<i32> {
    if args.first().map(String::as_str) != Some("--apply-update") {
        return None;
    }
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));
    let (Some(file), Some(exe)) = (value("--apply-update"), value("--into")) else { return Some(2) };
    if let Some(pid) = value("--pid").and_then(|p| p.parse().ok()) {
        wait_for(pid, Duration::from_secs(60));
    }
    let restart = args.iter().any(|a| a == "--restart");
    let Install::Can(place) = classify(Path::new(exe)) else { return Some(1) };
    let mut state = State::load(dir);
    let ready = state.ready.take();
    let result = apply(Path::new(file), &place, dir, ready.as_ref().map(|r| &r.version));
    match &result {
        Ok(trial) => {
            state.trial = trial.clone();
            log(dir, &format!("installed {}", ready.as_ref().map_or_else(|| "the update".into(), |r| r.version.to_string())));
        }
        Err(why) => log(dir, &format!("the update was not installed: {why}")),
    }
    let _ = state.save(dir);
    let _ = fs::remove_file(file);
    if restart {
        let _ = start(&place);
    }
    Some(if result.is_ok() { 0 } else { 1 })
}

/// A line in the updater's own log, `helper.log`: Moody's log is closed while it runs.
fn log(dir: &Path, line: &str) {
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir.join("helper.log")) {
        let _ = writeln!(f, "{line}");
    }
}

/// Starts the copy at `place`.
pub fn start(place: &Place) -> std::io::Result<()> {
    match place {
        Place::MacApp(app) => Command::new("open").arg("-n").arg(app).spawn().map(|_| ()),
        _ => Command::new(binary(place)).spawn().map(|_| ()),
    }
}

/// Puts `file` in place. The copy before is kept (macOS and Linux) for `State::trial`.
pub fn apply(file: &Path, place: &Place, dir: &Path, version: Option<&Version>) -> Result<Option<Trial>, String> {
    let trial = |previous: PathBuf, at: PathBuf| {
        version.map(|v| Trial {
            version: v.clone(),
            previous,
            place: at,
            was: Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_else(|| v.clone()),
            starts: 0,
        })
    };
    match place {
        Place::MacApp(app) => {
            let folder = app.parent().ok_or("the app has no folder")?;
            let staging = folder.join(".Moody-update");
            let _ = fs::remove_dir_all(&staging);
            fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
            run(Command::new("tar").arg("-xzf").arg(file).arg("-C").arg(&staging))?;
            let new = fs::read_dir(&staging)
                .map_err(|e| e.to_string())?
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "app"))
                .ok_or("the download holds no app")?;
            // Apple's signature too: what macOS will check when it opens.
            run(Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(&new))?;
            let previous = folder.join(".Moody-previous.app");
            let _ = fs::remove_dir_all(&previous);
            fs::rename(app, &previous).map_err(|e| format!("the app cannot be moved aside: {e}"))?;
            if let Err(e) = fs::rename(&new, app) {
                let _ = fs::rename(&previous, app);
                return Err(format!("the new app cannot be put in place: {e}"));
            }
            let _ = fs::remove_dir_all(&staging);
            Ok(trial(previous, app.clone()))
        }
        Place::Windows(_) => {
            run(Command::new(file).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/CLOSEAPPLICATIONS"]))?;
            Ok(None)
        }
        Place::Linux(prefix) => {
            let at = prefix.join("bin/moody");
            let previous = dir.join("previous-moody");
            fs::copy(&at, &previous).map_err(|e| format!("the binary cannot be kept: {e}"))?;
            // Removed first, not written over: a binary may still be open.
            fs::remove_file(&at).map_err(|e| e.to_string())?;
            if let Err(e) = run(Command::new("tar").arg("-xzf").arg(file).arg("-C").arg(prefix).arg("--strip-components=1")) {
                let _ = fs::copy(&previous, &at);
                return Err(e);
            }
            Ok(trial(previous, at))
        }
    }
}

fn run(command: &mut Command) -> Result<(), String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let out = command.output().map_err(|e| format!("{name} cannot run: {e}"))?;
    if out.status.success() { Ok(()) } else { Err(format!("{name} failed: {}", String::from_utf8_lossy(&out.stderr).trim())) }
}

/// Puts the copy before back in place of a version that did not start.
pub fn go_back(trial: &Trial) -> Result<(), String> {
    if trial.place.extension().is_some_and(|x| x == "app") {
        let broken = trial.place.with_extension("broken");
        let _ = fs::remove_dir_all(&broken);
        fs::rename(&trial.place, &broken).map_err(|e| e.to_string())?;
        fs::rename(&trial.previous, &trial.place).map_err(|e| e.to_string())?;
        let _ = fs::remove_dir_all(broken);
    } else {
        let tmp = trial.place.with_extension("back");
        fs::copy(&trial.previous, &tmp).map_err(|e| e.to_string())?;
        fs::rename(&tmp, &trial.place).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Removes the copy before, once the new version has started.
pub fn forget(trial: &Trial) {
    if trial.previous.is_dir() {
        let _ = fs::remove_dir_all(&trial.previous);
    } else {
        let _ = fs::remove_file(&trial.previous);
    }
}

/// Waits for the process `pid` to end, at most `limit`.
fn wait_for(pid: u32, limit: Duration) {
    let since = Instant::now();
    while alive(pid) && since.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// As `moody_core::lock`'s, which this crate does not depend on.
#[cfg(unix)]
fn alive(pid: u32) -> bool {
    // Not 0 or a negative pid: those signal process groups, or every process there is.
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
fn alive(pid: u32) -> bool {
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
        fn WaitForSingleObject(handle: *mut std::ffi::c_void, ms: u32) -> u32;
        fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_TIMEOUT: u32 = 0x102;
    // SAFETY: plain Win32 calls; the handle is closed.
    unsafe {
        let handle = OpenProcess(SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            return false;
        }
        let running = WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
        CloseHandle(handle);
        running
    }
}

// Every test here is of a Linux install.
#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_copy_under_local_with_its_menu_entry_can_install_updates() {
        let home = tempfile::tempdir().unwrap();
        let prefix = home.path().join(".local");
        fs::create_dir_all(prefix.join("bin")).unwrap();
        fs::create_dir_all(prefix.join("share/applications")).unwrap();
        fs::write(prefix.join("share/applications/moody.desktop"), "").unwrap();
        assert_eq!(classify(&prefix.join("bin/moody")), Install::Can(Place::Linux(prefix)));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_copy_from_the_package_or_a_build_cannot() {
        assert!(matches!(classify(Path::new("/usr/bin/moody")), Install::Cannot(why) if why.contains(".deb")));
        assert!(
            matches!(classify(Path::new("/home/x/moody/target/release/moody")), Install::Cannot(why) if why.contains("source"))
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_update_replaces_the_binary_and_keeps_the_one_before_until_it_has_started() {
        let root = tempfile::tempdir().unwrap();
        let prefix = root.path().join(".local");
        fs::create_dir_all(prefix.join("bin")).unwrap();
        fs::write(prefix.join("bin/moody"), "old").unwrap();
        // The release's tarball: a folder of its name holding bin/ and share/.
        let pack = root.path().join("pack/moody-0.1.0-alpha.2-linux-x86_64");
        fs::create_dir_all(pack.join("bin")).unwrap();
        fs::write(pack.join("bin/moody"), "new").unwrap();
        let file = root.path().join("update.tar.gz");
        run(Command::new("tar")
            .arg("-czf")
            .arg(&file)
            .arg("-C")
            .arg(root.path().join("pack"))
            .arg("moody-0.1.0-alpha.2-linux-x86_64"))
        .unwrap();
        let dir = root.path().join("update");
        fs::create_dir_all(&dir).unwrap();
        let v = Version::parse("0.1.0-alpha.2").unwrap();
        let trial = apply(&file, &Place::Linux(prefix.clone()), &dir, Some(&v)).unwrap().unwrap();
        assert_eq!(fs::read_to_string(prefix.join("bin/moody")).unwrap(), "new");
        assert_eq!(fs::read_to_string(&trial.previous).unwrap(), "old");
        go_back(&trial).unwrap();
        assert_eq!(fs::read_to_string(prefix.join("bin/moody")).unwrap(), "old");
    }
}
