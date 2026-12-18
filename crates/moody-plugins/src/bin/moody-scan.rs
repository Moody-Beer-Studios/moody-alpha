//! `moody-scan <bundle>`: opens one CLAP or VST3 bundle, lists its plug-ins and prints the result as one
//! line of JSON. The scanner runs it in its own process so a bundle that crashes or hangs takes
//! only this down.

fn main() {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("usage: moody-scan <path to .clap or .vst3>");
        std::process::exit(2);
    };
    moody_plugins::scan_and_exit(path.as_ref());
}
