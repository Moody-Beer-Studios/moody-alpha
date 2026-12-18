//! The beat video's frames and sound (`it/beat.rs`): a drum pattern and a synth line
//! programmed in the window and played, with EZdrummer 3 and Surge XT. Not a test: it does
//! nothing unless asked, with
//!
//! ```text
//! MOODY_BEAT=1 cargo test --release -p moody-ui --test beat
//! swift tools/showcase/assemble.swift
//! ```
//!
//! `MOODY_BEAT=key` makes the key video instead: keys typed into the Key lane and a melody
//! drawn in the piano roll that follows them, with Surge XT.
//!
//! It has no harness (`harness = false` in Cargo.toml) and runs on the main thread, whose
//! run loop EZdrummer loads its kit on. No window, device or screen is used.

#[path = "it/rig/mod.rs"]
#[allow(dead_code)]
mod rig;
#[path = "it/showcase.rs"]
#[allow(dead_code)]
mod showcase;

fn main() {
    if std::env::var_os("MOODY_BEAT").is_none() {
        println!("\nthe beat video is made only when asked: MOODY_BEAT=1\n");
    } else {
        #[cfg(target_os = "macos")]
        {
            let mtm = objc2::MainThreadMarker::new().expect("the storyboard runs on the main thread");
            let _ = objc2_app_kit::NSApplication::sharedApplication(mtm);
            moody_plugins::keep_editors_off_screen(true);
            showcase::beat::run();
        }
        #[cfg(not(target_os = "macos"))]
        println!("\nthe beat video is made on macOS only\n");
    }
}
