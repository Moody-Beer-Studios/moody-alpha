//! Moody's plug-in host: CLAP and VST3 bundles are scanned in a helper process (`moody-scan`)
//! so a bad one cannot take the app down, the results are cached, and a scanned plug-in is
//! hosted as an [`Fx`] with a main-thread [`PluginHandle`] beside it, whatever its format
//! (`handle.rs`). [`Plugins`] is what the app holds: the scan, the handles of the plug-ins in
//! the project, and the factory the engine makes them with. A plug-in's editor opens in a
//! window of Moody's (macOS only). Where it is hosted is a switch (`Hosting`): in this
//! process, as the tests have it, or in a helper process of its own, as the app has it
//! (`remote/`; the helper is the app run again, or `moody-host`).

mod bundle;
mod editor;
mod handle;
mod host;
mod info;
mod load;
mod loaded;
mod plugin;
mod plugins;
mod remote;
mod render;
mod scan;
mod vst3;
mod window;

pub use editor::{BarChoice, EditorBar, Place};
pub use handle::{PluginFx, PluginHandle, describe_bundle, format_of};
pub use host::Waker;
pub use info::{ParamInfo, PluginInfo, PortInfo};
pub use load::{LoadStep, PluginLoad};
pub use moody_dsp::fx::Fx;
pub use moody_engine::Workgroup;
pub use moody_model::PluginFormat;
pub use plugin::{ParamChange, Tick};
pub use plugins::{Effect, HOST_LOG_ENV, Plugins};
pub use remote::{
    BlockCosts, EditorLook, EditorTry, HOST_ENV, HelperConfig, Hosting, Patience, SERVE_HOST, default_host_helper,
    helpers_crashed, host_and_exit, serve_host_if_asked,
};
pub use render::{Headless, RenderPlugins, RenderTask, headless};
pub use scan::{
    BundleScan, Outcome, Progress, SERVE_SCAN, Scan, ScanConfig, ScanReport, default_dirs, default_helper, find_bundles,
    load_cache, prime_cache, scan_and_exit, serve_scan_if_asked,
};
pub use vst3::arch_folder as vst3_arch_folder;
pub use window::{app_is_active, keep_editors_off_screen};

/// Why a plug-in could not be loaded or did not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginError(pub String);

impl std::fmt::Display for PluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PluginError {}

/// Opens a plug-in's library so that it is never unmapped, as macOS does for any library with
/// thread-locals. On Linux a plug-in's thread-local destructors (Rust's std, C++
/// `thread_local`) run when a thread of the host ends, after `dlclose` took their code away.
/// A library gone from the disk is refused, though `dlopen` would hand back the one mapped.
///
/// # Safety
/// As `libloading::Library::new`: loading runs the library's initialisers.
unsafe fn open_library(binary: &std::path::Path) -> Result<libloading::Library, PluginError> {
    let cannot = |why: &dyn std::fmt::Display| PluginError(format!("cannot load {}: {why}", binary.display()));
    if !binary.is_file() {
        return Err(cannot(&"it is not there"));
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    let lib = {
        use libloading::os::unix::{Library, RTLD_LOCAL, RTLD_NOW};
        // SAFETY: as this function's.
        unsafe { Library::open(Some(binary), RTLD_NOW | RTLD_LOCAL | libc::RTLD_NODELETE) }.map(Into::into)
    };
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    // SAFETY: as this function's.
    let lib = unsafe { libloading::Library::new(binary) };
    lib.map_err(|e| cannot(&e))
}
