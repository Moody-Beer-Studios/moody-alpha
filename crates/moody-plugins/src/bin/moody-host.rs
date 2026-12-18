//! `moody-host`: holds one plug-in for a running Moody, which talks to it over its stdin and
//! stdout and plays through it in shared memory (`remote`). In a process of its own, so that
//! loading the plug-in, its editor and its crashes stay out of Moody's.

fn main() {
    moody_plugins::host_and_exit();
}
