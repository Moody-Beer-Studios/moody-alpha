//! The test plug-in, built once per test binary and put in bundles in temporary directories.
//! Shared with the `editor` binary, so some of it is unused in each.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

pub const LATENCY: usize = 64;
pub const TAIL_FRAMES: u32 = 2400;
pub const PARAM_GAIN: u32 = 0;
pub const PARAM_PEAK: u32 = 1;
pub const PARAM_THREAD_ERRORS: u32 = 2;
pub const PARAM_LATENCY: u32 = 3;
pub const PARAM_ACTIVATIONS: u32 = 4;
pub const PARAM_RESTART: u32 = 5;
/// How long a bundle whose name has `slow` in it takes over its entry and over making an
/// instance, in both test plug-ins.
pub const SLOW_MS: u64 = 300;

pub mod studio;

/// The test plug-ins are strict about the host, as real ones are, and count what CLAP or
/// VST3 forbids (an index out of bounds, a call on the wrong thread or in the wrong state,
/// events out of order...). Every bundle made here is kept loaded, so that its counts
/// outlive the host's use of it, and a `Bundles` asks for none when its test ends.
static MADE: std::sync::Mutex<Vec<(PathBuf, libloading::Library, &'static [u8])>> = std::sync::Mutex::new(Vec::new());

/// Keeps the library at `binary` loaded and its misbehaviour readable through `symbol`.
/// Not those that kill or stall the process that loads them: only a scan's helper does.
fn keep(binary: &Path, symbol: &'static [u8]) {
    let name = binary.to_string_lossy();
    if ["crash", "hang", "no-instances"].iter().any(|mode| name.contains(mode)) {
        return;
    }
    // SAFETY: the test plug-in's library, whose loading runs nothing of its own.
    let library = unsafe { libloading::Library::new(binary) }.unwrap();
    MADE.lock().unwrap().push((binary.to_owned(), library, symbol));
}

/// What the host did to the test plug-ins in `dir` that their format forbids: a line per
/// kind with how often, under the bundle's name. Empty when it behaved.
pub fn misbehaviour(dir: &Path) -> String {
    let mut out = String::new();
    for (binary, library, symbol) in MADE.lock().unwrap().iter().filter(|(binary, ..)| binary.starts_with(dir)) {
        // SAFETY: the function has this signature in both test plug-ins.
        let text = unsafe {
            let said: libloading::Symbol<unsafe extern "C" fn(*mut u8, usize) -> usize> = library.get(symbol).unwrap();
            let mut buf = vec![0u8; said(std::ptr::null_mut(), 0)];
            said(buf.as_mut_ptr(), buf.len());
            String::from_utf8(buf).unwrap()
        };
        if !text.is_empty() {
            let name = binary.file_stem().unwrap().to_string_lossy();
            let kind = if symbol.starts_with(b"moody_test_clap") { "CLAP" } else { "VST3" };
            out.push_str(&format!("{name} ({kind}):\n{text}"));
        }
    }
    out
}

/// A directory of test bundles that lives as long as its test, and fails it at its end
/// when the host misbehaved toward a plug-in in it.
pub struct Bundles(tempfile::TempDir);

impl Bundles {
    pub fn new() -> Self {
        Bundles(tempfile::tempdir().unwrap())
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Bundles {
    fn drop(&mut self) {
        let said = misbehaviour(self.path());
        MADE.lock().unwrap().retain(|(binary, ..)| !binary.starts_with(self.path()));
        if !said.is_empty() && !std::thread::panicking() {
            panic!("the host misbehaved toward a test plug-in:\n{said}");
        }
    }
}

/// The test plug-in's library, built by a cargo of its own: in its own target directory under
/// cargo's temporary one, so it never waits on the build that runs these tests.
pub fn library() -> &'static Path {
    static LIB: OnceLock<PathBuf> = OnceLock::new();
    LIB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("test-clap");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = Command::new(cargo)
            .current_dir(&root)
            .args(["build", "--quiet", "-p", "moody-test-clap", "--target-dir"])
            .arg(&target)
            .status()
            .expect("cannot run cargo");
        assert!(status.success(), "the test plug-in did not build");
        let name = format!("{}moody_test_clap{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
        target.join("debug").join(name)
    })
}

/// A bundle called `<name>.clap` in `dir` holding the test plug-in, laid out as on this
/// platform. Its name sets its mode: one containing `crash` or `hang` does that on load.
pub fn bundle(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(format!("{name}.clap"));
    if cfg!(target_os = "macos") {
        let macos = path.join("Contents").join("MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::copy(library(), macos.join(name)).unwrap();
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
             <key>CFBundleExecutable</key><string>{name}</string>\
             <key>CFBundlePackageType</key><string>BNDL</string></dict></plist>\n"
        );
        std::fs::write(path.join("Contents").join("Info.plist"), plist).unwrap();
    } else {
        std::fs::copy(library(), &path).unwrap();
    }
    keep(&clap_binary(&path), b"moody_test_clap_misbehaviour");
    path
}

/// The parameters of the plug-ins with editors, and what their editors are like (see
/// `moody-test-clap`'s `gui.rs`).
pub const PARAM_TICKS: u32 = 6;
pub const PARAM_GUI_THREAD_ERRORS: u32 = 7;
pub const PARAM_GUI_REQUEST: u32 = 8;
pub mod gui {
    pub const SIZE: (f64, f64) = (400.0, 300.0);
    pub const MAX: (f64, f64) = (800.0, 600.0);
    pub const ASKED: (f64, f64) = (600.0, 450.0);
    pub const COLOUR: (f64, f64, f64) = (0.2, 0.6, 0.4);
    pub const RESIZE: f64 = 1.0;
    pub const HIDE: f64 = 2.0;
    pub const SHOW: f64 = 3.0;
    pub const CLOSED: f64 = 4.0;
}

/// A test bundle that also holds the plug-ins with editors, in a directory of its own.
pub fn editors() -> (Bundles, PathBuf) {
    let dir = Bundles::new();
    let path = bundle(dir.path(), "moody-editor");
    (dir, path)
}

/// The calls the editors in `bundle` received, one a line, each saying when it came off the
/// main thread. Every bundle is a copy of the library of its own, with a list of its own.
pub fn gui_calls(bundle: &Path) -> Vec<String> {
    let binary = clap_binary(bundle);
    // SAFETY: the library is the test plug-in, loaded already, and the function has this
    // signature there.
    unsafe {
        let library = libloading::Library::new(&binary).unwrap();
        let calls: libloading::Symbol<unsafe extern "C" fn(*mut u8, usize) -> usize> =
            library.get(b"moody_test_clap_gui_calls").unwrap();
        let mut buf = vec![0u8; calls(std::ptr::null_mut(), 0)];
        calls(buf.as_mut_ptr(), buf.len());
        String::from_utf8(buf).unwrap().lines().map(str::to_owned).collect()
    }
}

/// One test bundle in a directory of its own.
pub fn plugins() -> (Bundles, PathBuf) {
    let dir = Bundles::new();
    let path = bundle(dir.path(), "moody-test");
    (dir, path)
}

/// The VST3 test plug-in (`moody-test-vst3`): its class ids, parameters and editor.
pub mod vst3 {
    pub const GAIN: &str = "4D6F6F64795465737456535400000001";
    pub const MONO: &str = "4D6F6F64795465737456535400000002";
    pub const SYNTH: &str = "4D6F6F64795465737456535400000003";
    pub const SPLIT: &str = "4D6F6F64795465737456535400000004";
    pub const EDITOR: &str = "4D6F6F64795465737456535400000006";
    pub const BROKEN: &str = "4D6F6F64795465737456535400000007";
    pub const GAIN_KEY: &str = "vst3:4D6F6F64795465737456535400000001";
    /// Ids and step counts as in `moody-test-vst3`. The gain is 4 × its value, 0…1.
    pub const PARAM_POKE: u32 = 6;
    pub const PARAM_ZOOM: u32 = 7;
    pub const PARAM_CONNECTED: u32 = 8;
    pub const PARAM_GUI_REQUEST: u32 = 9;
    pub const PARAM_GUI_THREAD_ERRORS: u32 = 10;
    pub const MAX_LATENCY: f64 = 65536.0;
    pub mod gui {
        pub const SIZE: (f64, f64) = (400.0, 300.0);
        pub const MAX: (f64, f64) = (800.0, 600.0);
        pub const ASKED: (f64, f64) = (600.0, 450.0);
        pub const COLOUR: (f64, f64, f64) = (0.6, 0.3, 0.2);
        pub const RESIZE: f64 = 1.0;
    }
}

/// The VST3 test plug-in's library, built as `library` builds the CLAP one, in a target
/// directory of its own so that the two builds never wait on each other.
pub fn vst3_library() -> &'static Path {
    static LIB: OnceLock<PathBuf> = OnceLock::new();
    LIB.get_or_init(|| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("test-vst3");
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = Command::new(cargo)
            .current_dir(&root)
            .args(["build", "--quiet", "-p", "moody-test-vst3", "--target-dir"])
            .arg(&target)
            .status()
            .expect("cannot run cargo");
        assert!(status.success(), "the VST3 test plug-in did not build");
        let name = format!("{}moody_test_vst3{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
        target.join("debug").join(name)
    })
}

/// The binary inside a `.vst3` bundle that `vst3_bundle` made.
/// The library of a `.clap` made by `bundle`: inside it on macOS, the file itself elsewhere.
pub fn clap_binary(bundle: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        bundle.join("Contents").join("MacOS").join(bundle.file_stem().unwrap())
    } else {
        bundle.to_owned()
    }
}

pub fn vst3_binary(bundle: &Path) -> PathBuf {
    let name = bundle.file_stem().unwrap().to_string_lossy().into_owned();
    if cfg!(target_os = "macos") {
        bundle.join("Contents").join("MacOS").join(name)
    } else {
        let file = if cfg!(windows) { format!("{name}.vst3") } else { format!("{name}.so") };
        bundle.join("Contents").join(moody_plugins::vst3_arch_folder()).join(file)
    }
}

/// A bundle called `<name>.vst3` in `dir` holding the VST3 test plug-in, laid out as on this
/// platform. Its name sets its mode: `crash`, `hang` or `editor`.
pub fn vst3_bundle(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(format!("{name}.vst3"));
    let binary = vst3_binary(&path);
    std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
    std::fs::copy(vst3_library(), &binary).unwrap();
    if cfg!(target_os = "macos") {
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
             <key>CFBundleExecutable</key><string>{name}</string>\
             <key>CFBundlePackageType</key><string>BNDL</string></dict></plist>\n"
        );
        std::fs::write(path.join("Contents").join("Info.plist"), plist).unwrap();
    }
    keep(&binary, b"moody_test_vst3_misbehaviour");
    path
}

/// One VST3 test bundle in a directory of its own.
pub fn vst3_plugins() -> (Bundles, PathBuf) {
    let dir = Bundles::new();
    let path = vst3_bundle(dir.path(), "moody-test");
    (dir, path)
}

/// A VST3 test bundle that also holds the plug-ins with editors, in a directory of its own.
pub fn vst3_editors() -> (Bundles, PathBuf) {
    let dir = Bundles::new();
    let path = vst3_bundle(dir.path(), "moody-editor");
    (dir, path)
}

/// The calls the VST3 editors in `bundle` received, as `gui_calls` has them for CLAP's.
pub fn vst3_gui_calls(bundle: &Path) -> Vec<String> {
    // SAFETY: the library is the test plug-in, loaded already, and the function has this
    // signature there.
    unsafe {
        let library = libloading::Library::new(vst3_binary(bundle)).unwrap();
        let calls: libloading::Symbol<unsafe extern "C" fn(*mut u8, usize) -> usize> =
            library.get(b"moody_test_vst3_gui_calls").unwrap();
        let mut buf = vec![0u8; calls(std::ptr::null_mut(), 0)];
        calls(buf.as_mut_ptr(), buf.len());
        String::from_utf8(buf).unwrap().lines().map(str::to_owned).collect()
    }
}
