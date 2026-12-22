//! Loading a `.clap` bundle: finding its binary, calling its entry once per process, and its
//! plug-in factory.

use std::ffi::{CStr, CString, c_char};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use clap_sys::entry::clap_plugin_entry;
use clap_sys::factory::plugin_factory::*;
use clap_sys::plugin::clap_plugin_descriptor;
use clap_sys::version::clap_version_is_compatible;

use crate::PluginError;
use crate::loaded::{Cache, Loaded};

/// A loaded bundle. Instances hold it, so the library outlives every plug-in made from it.
pub(crate) struct Bundle {
    pub path: PathBuf,
    entry: *const clap_plugin_entry,
    pub factory: *const clap_plugin_factory,
    _lib: libloading::Library,
}

// SAFETY: the entry and factory are immutable tables of thread-safe functions (CLAP requires
// the factory to be callable from any thread); the library handle is Send and Sync.
unsafe impl Send for Bundle {}
// SAFETY: as for Send.
unsafe impl Sync for Bundle {}

/// Bundles loaded in this process. CLAP wants `init` and `deinit` called once per load, so a
/// second plug-in from the same bundle shares the first one's.
static LOADED: Cache<Bundle> = Mutex::new(Vec::new());

impl Bundle {
    pub fn open(path: &Path) -> Result<Loaded<Bundle>, PluginError> {
        Loaded::open(&LOADED, path, Self::load)
    }

    fn load(path: &Path) -> Result<Bundle, PluginError> {
        let binary = binary(path);
        // SAFETY: loading a library runs its initialisers; that is the point of hosting it, and
        // the scan does it in a helper process first.
        let lib = unsafe { crate::open_library(&binary) }?;
        // SAFETY: `clap_entry` is a static `clap_plugin_entry` in every CLAP binary; the symbol's
        // value is its address.
        let entry = unsafe { lib.get::<*const clap_plugin_entry>(b"clap_entry\0") }
            .map(|s| *s)
            .map_err(|_| PluginError("not a CLAP plug-in: it has no clap_entry".into()))?;
        // SAFETY: as above; the table lives as long as the library.
        let e = unsafe { &*entry };
        if !clap_version_is_compatible(e.clap_version) {
            let v = e.clap_version;
            return Err(PluginError(format!("made for CLAP {}.{}.{}, which Moody cannot host", v.major, v.minor, v.revision)));
        }
        let c_path = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| PluginError("path has a nul byte".into()))?;
        // SAFETY: the entry's functions are valid; `init` gets the bundle's path as CLAP asks.
        unsafe {
            let (Some(init), Some(get_factory)) = (e.init, e.get_factory) else {
                return Err(PluginError("the entry lacks init or get_factory".into()));
            };
            if !init(c_path.as_ptr()) {
                return Err(PluginError("the plug-in's entry failed to initialise".into()));
            }
            let factory = get_factory(CLAP_PLUGIN_FACTORY_ID.as_ptr()) as *const clap_plugin_factory;
            if factory.is_null() {
                if let Some(deinit) = e.deinit {
                    deinit();
                }
                return Err(PluginError("it has no plug-in factory".into()));
            }
            Ok(Bundle { path: path.to_owned(), entry, factory, _lib: lib })
        }
    }

    /// Descriptors of every plug-in in the bundle.
    pub fn descriptors(&self) -> Vec<&clap_plugin_descriptor> {
        // SAFETY: the factory is valid while the bundle is loaded; descriptors are owned by it.
        unsafe {
            let f = &*self.factory;
            let (Some(count), Some(get)) = (f.get_plugin_count, f.get_plugin_descriptor) else { return Vec::new() };
            (0..count(self.factory)).filter_map(|i| get(self.factory, i).as_ref()).collect()
        }
    }
}

impl Drop for Bundle {
    fn drop(&mut self) {
        // SAFETY: init succeeded, so deinit is called once before the library unloads.
        unsafe {
            if let Some(deinit) = (*self.entry).deinit {
                deinit();
            }
        }
    }
}

/// The library inside a bundle. On macOS a `.clap` is a bundle directory with its binary in
/// `Contents/MacOS`; elsewhere it is the library itself.
pub(crate) fn binary(path: &Path) -> PathBuf {
    if !path.is_dir() {
        return path.to_owned();
    }
    let dir = path.join("Contents").join("MacOS");
    let from_plist = std::fs::read_to_string(path.join("Contents").join("Info.plist")).ok().and_then(|p| plist_executable(&p));
    let stem = path.file_stem().map(PathBuf::from);
    for name in from_plist.map(PathBuf::from).into_iter().chain(stem) {
        if dir.join(&name).is_file() {
            return dir.join(name);
        }
    }
    // A bundle whose names disagree: take the only file there is.
    std::fs::read_dir(&dir)
        .ok()
        .and_then(|d| d.flatten().map(|e| e.path()).find(|p| p.is_file()))
        .unwrap_or_else(|| dir.join(path.file_stem().unwrap_or_default()))
}

/// `CFBundleExecutable` from an XML property list, read without a plist parser: plug-in
/// bundles use the XML form.
fn plist_executable(plist: &str) -> Option<String> {
    let after = &plist[plist.find("<key>CFBundleExecutable</key>")? + "<key>CFBundleExecutable</key>".len()..];
    let start = after.find("<string>")? + "<string>".len();
    let end = after[start..].find("</string>")?;
    Some(after[start..start + end].trim().to_owned())
}

/// A string the plug-in owns, or empty.
pub(crate) fn string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: CLAP strings are nul-terminated.
    unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
}

/// A string from a fixed-size CLAP buffer, which may lack its nul.
pub(crate) fn string_from(buf: &[c_char]) -> String {
    let bytes: Vec<u8> = buf.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Feature tags from a descriptor's null-terminated list.
pub(crate) fn features(desc: &clap_plugin_descriptor) -> Vec<String> {
    let mut out = Vec::new();
    if desc.features.is_null() {
        return out;
    }
    // SAFETY: the list is terminated by a null pointer.
    unsafe {
        let mut p = desc.features;
        while !(*p).is_null() && out.len() < 64 {
            out.push(string(*p));
            p = p.add(1);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_executable_is_read_from_an_xml_plist() {
        let plist = "<dict>\n\t<key>CFBundleExecutable</key>\n\t<string>Surge XT</string>\n</dict>";
        assert_eq!(plist_executable(plist).as_deref(), Some("Surge XT"));
        assert_eq!(plist_executable("<dict></dict>"), None);
    }
}
