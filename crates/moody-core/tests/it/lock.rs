use moody_core::{Held, Lock, Store, host_name};
use std::fs;
use std::path::Path;
#[cfg(unix)]
use std::process::{Child, Command, Stdio};

fn scratch(test: &str) -> Store {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    let _ = fs::remove_dir_all(&dir);
    Store::create(&dir).unwrap()
}

fn write_lock(store: &Store, pid: u32, host: &str, time: u64) {
    fs::create_dir_all(store.lock_file().parent().unwrap()).unwrap();
    fs::write(store.lock_file(), format!("{{\"pid\":{pid},\"host\":\"{host}\",\"time\":{time}}}\n")).unwrap();
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

#[cfg(unix)]
fn sleeper() -> Child {
    Command::new("sleep").arg("60").stdout(Stdio::null()).spawn().unwrap()
}

/// The pid of a process that has just ended.
#[cfg(unix)]
fn dead_pid() -> u32 {
    let mut child = Command::new("true").spawn().unwrap();
    child.wait().unwrap();
    child.id()
}

#[test]
fn a_lock_names_this_process_and_goes_with_the_lock() {
    let store = scratch("lock-own");
    let lock = Lock::acquire(&store).unwrap();
    let text = fs::read_to_string(store.lock_file()).unwrap();
    let value: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
    assert_eq!(value["pid"], std::process::id());
    assert_eq!(value["host"], host_name());
    assert!(value["time"].as_u64().unwrap() > 0);
    assert_eq!(text.lines().count(), 1);
    drop(lock);
    assert!(!store.lock_file().exists());
}

#[test]
fn our_own_lock_is_taken_again() {
    let store = scratch("lock-again");
    let first = Lock::acquire(&store).unwrap();
    let second = Lock::acquire(&store).expect("a project already open in this process is not held by another");
    drop((first, second));
}

/// The pid in the lock file, if there is one.
fn holder(store: &Store) -> Option<u64> {
    let text = fs::read_to_string(store.lock_file()).ok()?;
    serde_json::from_str::<serde_json::Value>(text.trim()).ok()?["pid"].as_u64()
}

#[test]
fn a_lock_taken_twice_holds_until_both_are_dropped_in_either_order() {
    let store = scratch("lock-twice");
    let me = Some(u64::from(std::process::id()));
    for newer_first in [false, true] {
        let older = Lock::acquire(&store).unwrap();
        let newer = Lock::acquire(&store).unwrap();
        let (first, last) = if newer_first { (newer, older) } else { (older, newer) };
        drop(first);
        assert_eq!(holder(&store), me, "another opener still finds the project held (newer first: {newer_first})");
        drop(last);
        assert_eq!(holder(&store), None, "newer first: {newer_first}");
    }
}

#[cfg(unix)]
#[test]
fn a_live_process_on_this_host_holds_the_project() {
    let store = scratch("lock-live");
    let parent = std::os::unix::process::parent_id();
    write_lock(&store, parent, &host_name(), now());
    assert_eq!(Lock::acquire(&store).unwrap_err(), Held { pid: parent, host: host_name() });

    let mut child = sleeper();
    write_lock(&store, child.id(), &host_name(), now() - 5 * 86_400);
    assert_eq!(Lock::acquire(&store).unwrap_err().pid, child.id(), "on this host only the process counts, not the age");
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(Lock::acquire(&store).is_ok(), "once the process has ended its lock is stale");
}

#[cfg(unix)]
#[test]
fn a_lock_of_a_dead_process_is_taken_over() {
    let store = scratch("lock-dead");
    write_lock(&store, dead_pid(), &host_name(), now());
    let lock = Lock::acquire(&store).unwrap();
    assert!(fs::read_to_string(store.lock_file()).unwrap().contains(&std::process::id().to_string()));
    drop(lock);
}

#[test]
fn a_lock_from_another_host_holds_for_a_day() {
    let store = scratch("lock-host");
    write_lock(&store, 1, "elsewhere", now() - 3_600);
    assert_eq!(Lock::acquire(&store).unwrap_err(), Held { pid: 1, host: "elsewhere".into() });
    write_lock(&store, 1, "elsewhere", now() - 2 * 86_400);
    assert!(Lock::acquire(&store).is_ok());
}

#[test]
fn a_lock_that_cannot_be_read_is_taken_over() {
    let store = scratch("lock-junk");
    for junk in ["", "not json", "{\"pid\":\"x\"}", "{\"pid\":1}"] {
        fs::create_dir_all(store.lock_file().parent().unwrap()).unwrap();
        fs::write(store.lock_file(), junk).unwrap();
        assert!(Lock::acquire(&store).is_ok(), "{junk:?}");
    }
}

#[test]
fn a_lock_that_is_not_ours_is_left_when_ours_is_dropped() {
    let store = scratch("lock-left");
    let lock = Lock::acquire(&store).unwrap();
    write_lock(&store, 1, "elsewhere", now());
    drop(lock);
    assert!(store.lock_file().exists());
}
