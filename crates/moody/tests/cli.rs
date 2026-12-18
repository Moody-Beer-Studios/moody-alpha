//! What `moody` says about itself: help and version, which never open a window.

use std::process::{Command, Output};

fn moody(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_moody")).args(args).output().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

#[test]
fn help_and_h_list_every_command_and_open_no_window() {
    for flag in ["--help", "-h", "help"] {
        let o = moody(&[flag]);
        assert!(o.status.success(), "{flag}: {o:?}");
        let text = out(&o);
        assert!(text.starts_with("usage: moody"), "{flag}: {text}");
        for command in ["render PROJECT", "mcp PROJECT", "import-reaper SONG.rpp", "--version", "MOODY_DEVICE"] {
            assert!(text.contains(command), "{flag} lacks {command}: {text}");
        }
    }
}

#[test]
fn each_command_prints_its_own_help_either_way_round() {
    for (command, usage) in
        [("render", "usage: moody render"), ("mcp", "usage: moody mcp"), ("import-reaper", "usage: moody import-reaper")]
    {
        for args in [vec![command, "--help"], vec![command, "-h"], vec!["help", command]] {
            let o = moody(&args);
            assert!(o.status.success(), "{args:?}: {o:?}");
            assert!(out(&o).starts_with(usage), "{args:?}: {}", out(&o));
        }
    }
}

#[test]
fn version_prints_the_version() {
    for flag in ["--version", "-V"] {
        let o = moody(&[flag]);
        assert!(o.status.success());
        assert_eq!(out(&o), format!("moody {}\n", env!("CARGO_PKG_VERSION")));
    }
}

#[test]
fn an_unknown_option_or_command_to_help_is_refused_with_the_help() {
    for args in [vec!["--nonsense"], vec!["help", "nonsense"]] {
        let o = moody(&args);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.starts_with("moody: no option or command") && err.contains("usage: moody"), "{args:?}: {err}");
    }
}
