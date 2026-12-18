//! `moody --moody-host`: the app as its own helper for hosting a plug-in, which is how it
//! hosts. What a helper does with a plug-in is tested in moody-plugins; here, that the
//! binary becomes one, with no window.

#![cfg(target_os = "macos")]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn moody_serves_as_a_plugin_s_helper_and_ends_when_its_host_goes() {
    let mut helper = Command::new(env!("CARGO_BIN_EXE_moody"))
        .arg(moody_plugins::SERVE_HOST)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // An ask of the control channel, answered as a helper that holds no plug-in answers.
    let mut stdin = helper.stdin.take().unwrap();
    writeln!(stdin, r#"{{"id":7,"ask":"SaveState"}}"#).unwrap();
    let mut answer = String::new();
    BufReader::new(helper.stdout.take().unwrap()).read_line(&mut answer).unwrap();
    assert!(answer.contains(r#""re":7"#) && answer.contains("it holds no plug-in"), "{answer}");
    assert!(helper.try_wait().unwrap().is_none(), "it waits to be asked more");
    // Its host gone, so is it.
    drop(stdin);
    let closed = Instant::now();
    while helper.try_wait().unwrap().is_none() {
        assert!(closed.elapsed() < Duration::from_secs(10), "it outlived its host");
        std::thread::sleep(Duration::from_millis(5));
    }
}
