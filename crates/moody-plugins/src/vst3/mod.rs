//! The VST3 backend, on the `vst3` crate's bindings: loading a `.vst3` module and reading its
//! factory (here), the objects Moody gives plug-ins to call back into (`com.rs`), a hosted
//! instance split into a main-thread handle and an audio half (`instance.rs`), and its editor
//! (`view.rs`).
//!
//! A scan reads the factory's class infos only and makes no instance: making one can be slow
//! or pop up a licence dialog. What the class infos do not say (the buses) is learnt when the
//! plug-in is first loaded.

mod com;
mod instance;
mod view;

use crate::loaded::{Cache, Loaded};
use std::ffi::{c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use moody_model::PluginFormat;
use vst3::Steinberg::Vst::IHostApplication;
use vst3::Steinberg::*;
use vst3::{ComPtr, ComWrapper, Interface};

use crate::{PluginError, PluginInfo};
pub(crate) use instance::Vst3Build;

/// The category of the classes that are plug-ins (`kVstAudioEffectClass`).
const AUDIO_MODULE: &str = "Audio Module Class";

/// A loaded module. Instances hold it, so the library outlives every plug-in made from it.
pub(crate) struct Module {
    pub path: PathBuf,
    /// Taken in `Drop`, as it must be released before the module's exit runs.
    factory: Option<ComPtr<IPluginFactory>>,
    exit: Option<unsafe extern "system" fn() -> bool>,
    /// The `CFBundleRef` the entry was given, released after its exit.
    #[cfg(target_os = "macos")]
    cf_bundle: *const c_void,
    _lib: libloading::Library,
}

// SAFETY: a factory may be called from any thread (VST3 makes it thread-safe), the entry and
// exit run once under the LOADED lock or in Drop, and the library handle is Send and Sync.
unsafe impl Send for Module {}
// SAFETY: as for Send.
unsafe impl Sync for Module {}

/// Modules loaded in this process. VST3 wants the entry called once per load, so a second
/// plug-in from the same module shares the first one's.
static LOADED: Cache<Module> = Mutex::new(Vec::new());

/// What a class info says about one class.
#[derive(Debug, Clone)]
pub(crate) struct ClassInfo {
    pub cid: TUID,
    pub category: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    /// `|`-separated, such as `Fx|Delay`.
    pub sub_categories: String,
}

impl Module {
    pub fn open(path: &Path) -> Result<Loaded<Module>, PluginError> {
        Loaded::open(&LOADED, path, Self::load)
    }

    fn load(path: &Path) -> Result<Module, PluginError> {
        let binary = binary(path);
        // SAFETY: loading a library runs its initialisers; that is the point of hosting it, and
        // the scan does it in a helper process first.
        let lib = unsafe { crate::open_library(&binary) }?;
        type Entry = unsafe extern "system" fn(*mut c_void) -> bool;
        type Exit = unsafe extern "system" fn() -> bool;
        type GetFactory = unsafe extern "system" fn() -> *mut IPluginFactory;
        // SAFETY: each symbol, where there is one, has the signature the VST3 SDK gives it.
        let symbol = |names: &[&[u8]]| names.iter().find_map(|n| unsafe { lib.get::<*mut c_void>(n) }.ok().map(|s| *s));
        let get_factory = symbol(&[b"GetPluginFactory\0"])
            .ok_or_else(|| PluginError("not a VST3 plug-in: it has no GetPluginFactory".into()))?;
        let (entry, exit) = if cfg!(target_os = "macos") {
            (symbol(&[b"bundleEntry\0", b"BundleEntry\0"]), symbol(&[b"bundleExit\0", b"BundleExit\0"]))
        } else if cfg!(windows) {
            (symbol(&[b"InitDll\0"]), symbol(&[b"ExitDll\0"]))
        } else {
            (symbol(&[b"ModuleEntry\0"]), symbol(&[b"ModuleExit\0"]))
        };
        // SAFETY: the symbols' addresses are functions with these signatures (see above).
        let (exit, get_factory) = unsafe {
            (
                exit.map(|e| std::mem::transmute::<*mut c_void, Exit>(e)),
                std::mem::transmute::<*mut c_void, GetFactory>(get_factory),
            )
        };
        #[cfg(target_os = "macos")]
        let cf_bundle = mac::bundle_ref(path);
        #[cfg(target_os = "macos")]
        let entry_arg = cf_bundle as *mut c_void;
        #[cfg(not(target_os = "macos"))]
        let entry_arg = std::ptr::null_mut::<c_void>();
        let release = || {
            #[cfg(target_os = "macos")]
            mac::release(cf_bundle);
        };
        // SAFETY: the entry is called once per load, before anything else: with the bundle on
        // macOS, the library on Linux (which plug-ins rarely read, so none is passed), and
        // nothing on Windows, whose InitDll takes no argument.
        let entered = entry.is_none_or(|entry| unsafe {
            if cfg!(windows) {
                std::mem::transmute::<*mut c_void, Exit>(entry)()
            } else {
                std::mem::transmute::<*mut c_void, Entry>(entry)(entry_arg)
            }
        });
        if !entered {
            release();
            return Err(PluginError("the plug-in's module entry failed".into()));
        }
        // SAFETY: GetPluginFactory returns an owned reference, or null.
        let factory = unsafe { ComPtr::from_raw(get_factory()) };
        let Some(factory) = factory else {
            if let Some(exit) = exit {
                // SAFETY: the entry succeeded, so its exit is due.
                unsafe { exit() };
            }
            release();
            return Err(PluginError("it has no plug-in factory".into()));
        };
        Ok(Module {
            path: path.to_owned(),
            factory: Some(factory),
            exit,
            #[cfg(target_os = "macos")]
            cf_bundle,
            _lib: lib,
        })
    }

    pub fn factory(&self) -> &ComPtr<IPluginFactory> {
        self.factory.as_ref().expect("taken only in Drop")
    }

    /// Gives the factory the host's context, as IPluginFactory3 asks before it makes anything.
    pub fn set_host_context(&self, host: &ComWrapper<com::HostApp>) {
        if let Some(f3) = self.factory().cast::<IPluginFactory3>()
            && let Some(host) = host.to_com_ptr::<IHostApplication>()
        {
            // SAFETY: a live factory and our host object, on the main thread.
            unsafe { f3.setHostContext(host.as_ptr() as *mut FUnknown) };
        }
    }

    /// The factory's vendor, which a class without one of its own has.
    fn vendor(&self) -> String {
        // SAFETY: a zeroed info is a valid out-parameter; the factory fills it.
        unsafe {
            let mut info: PFactoryInfo = std::mem::zeroed();
            if self.factory().getFactoryInfo(&mut info) == kResultOk { string8(&info.vendor) } else { String::new() }
        }
    }

    /// Every class the factory offers, from the newest kind of info it gives.
    pub fn classes(&self) -> Vec<ClassInfo> {
        let factory = self.factory();
        let f2 = factory.cast::<IPluginFactory2>();
        let f3 = factory.cast::<IPluginFactory3>();
        let vendor = self.vendor();
        // SAFETY: the factory's calls with indices below its count and zeroed info structs,
        // which it fills.
        unsafe {
            let count = factory.countClasses().clamp(0, 4096);
            (0..count)
                .filter_map(|i| {
                    if let Some(f3) = &f3 {
                        let mut info: PClassInfoW = std::mem::zeroed();
                        if f3.getClassInfoUnicode(i, &mut info) == kResultOk {
                            return Some(ClassInfo {
                                cid: info.cid,
                                category: string8(&info.category),
                                name: string16(&info.name),
                                vendor: string16(&info.vendor),
                                version: string16(&info.version),
                                sub_categories: string8(&info.subCategories),
                            });
                        }
                    }
                    if let Some(f2) = &f2 {
                        let mut info: PClassInfo2 = std::mem::zeroed();
                        if f2.getClassInfo2(i, &mut info) == kResultOk {
                            return Some(ClassInfo {
                                cid: info.cid,
                                category: string8(&info.category),
                                name: string8(&info.name),
                                vendor: string8(&info.vendor),
                                version: string8(&info.version),
                                sub_categories: string8(&info.subCategories),
                            });
                        }
                    }
                    let mut info: PClassInfo = std::mem::zeroed();
                    (factory.getClassInfo(i, &mut info) == kResultOk).then(|| ClassInfo {
                        cid: info.cid,
                        category: string8(&info.category),
                        name: string8(&info.name),
                        vendor: String::new(),
                        version: String::new(),
                        sub_categories: String::new(),
                    })
                })
                .map(|mut c| {
                    if c.vendor.is_empty() {
                        c.vendor = vendor.clone();
                    }
                    c
                })
                .collect()
        }
    }

    /// The plug-in classes (audio modules), as Moody lists them.
    pub fn plugins(&self) -> Vec<PluginInfo> {
        self.classes()
            .into_iter()
            .filter(|c| c.category == AUDIO_MODULE)
            .map(|c| {
                let mut info = PluginInfo {
                    format: PluginFormat::Vst3,
                    bundle: self.path.clone(),
                    id: hex_id(&c.cid),
                    name: c.name,
                    vendor: c.vendor,
                    version: c.version,
                    description: String::new(),
                    features: c.sub_categories.split('|').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect(),
                    audio_inputs: Vec::new(),
                    audio_outputs: Vec::new(),
                    note_inputs: 0,
                    note_outputs: 0,
                    not_an_effect: None,
                };
                info.judge_by_category();
                info
            })
            .collect()
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        drop(self.factory.take());
        if let Some(exit) = self.exit {
            // SAFETY: the entry succeeded, so its exit runs once, after the factory is released
            // and before the library unloads.
            unsafe { exit() };
        }
        #[cfg(target_os = "macos")]
        mac::release(self.cf_bundle);
    }
}

/// Lists the plug-ins in a module from its factory, making none of them: what the scan
/// helper runs for a `.vst3`.
pub(crate) fn describe_vst3_bundle(path: &Path) -> Result<Vec<PluginInfo>, PluginError> {
    let module = Module::open(path)?;
    // Never unloaded: some plug-ins crash in their exit or unloading, which says nothing about
    // whether they can be hosted.
    std::mem::forget(module.clone());
    Ok(module.plugins())
}

/// The library inside a `.vst3`. On macOS it is a bundle with the binary in `Contents/MacOS`;
/// on Linux in `Contents/<arch>-linux/<name>.so`; on Windows the `.vst3` is the library itself
/// or a folder with it in `Contents/<arch>-win`.
fn binary(path: &Path) -> PathBuf {
    if !path.is_dir() {
        return path.to_owned();
    }
    if cfg!(target_os = "macos") {
        return crate::bundle::binary(path);
    }
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    path.join("Contents").join(arch_folder()).join(if cfg!(windows) { format!("{stem}.vst3") } else { format!("{stem}.so") })
}

/// The folder in a `.vst3`'s `Contents` with the library for this machine, as the SDK names
/// them: `x86_64-win`, `arm64-win`, `x86_64-linux`, `aarch64-linux`.
pub fn arch_folder() -> String {
    match std::env::consts::ARCH {
        "aarch64" if cfg!(windows) => "arm64-win".into(),
        arch if cfg!(windows) => format!("{arch}-win"),
        arch => format!("{arch}-linux"),
    }
}

/// A class id as 32 hex digits, the same on every platform: Windows keeps the first eight
/// bytes as COM does, little-endian, so they are read back as the SDK's `FUID` prints them.
pub(crate) fn hex_id(cid: &TUID) -> String {
    let bytes: Vec<u8> = cid.iter().map(|b| *b as u8).collect();
    let order: [usize; 16] =
        if cfg!(windows) { [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15] } else { std::array::from_fn(|i| i) };
    order.iter().map(|&i| format!("{:02X}", bytes[i])).collect()
}

/// The class id that `hex_id` gave, read back.
pub(crate) fn parse_id(id: &str) -> Option<TUID> {
    if id.len() != 32 || !id.is_ascii() {
        return None;
    }
    let order: [usize; 16] =
        if cfg!(windows) { [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15] } else { std::array::from_fn(|i| i) };
    let mut cid: TUID = [0; 16];
    for (n, &i) in order.iter().enumerate() {
        cid[i] = u8::from_str_radix(&id[n * 2..n * 2 + 2], 16).ok()? as c_char;
    }
    Some(cid)
}

/// A string from a fixed-size 8-bit buffer, which may lack its nul.
pub(crate) fn string8(buf: &[c_char]) -> String {
    let bytes: Vec<u8> = buf.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A string from a fixed-size UTF-16 buffer, which may lack its nul.
pub(crate) fn string16(buf: &[u16]) -> String {
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// The interface's id as VST3's calls take it.
pub(crate) fn iid<I: Interface>() -> *const c_char {
    I::IID.as_ptr() as *const c_char
}

#[cfg(target_os = "macos")]
mod mac {
    //! The `CFBundleRef` that a macOS module's `bundleEntry` is given, made through
    //! CoreFoundation, which every macOS process has.

    use std::ffi::c_void;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(
            allocator: *const c_void,
            buffer: *const u8,
            length: isize,
            is_directory: u8,
        ) -> *const c_void;
        fn CFBundleCreate(allocator: *const c_void, url: *const c_void) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    /// The bundle at `path`, owned; null when it is not one.
    pub fn bundle_ref(path: &Path) -> *const c_void {
        let bytes = path.as_os_str().as_bytes();
        // SAFETY: plain CoreFoundation calls with a buffer of the length given; what is
        // created is released here or by `release`.
        unsafe {
            let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 1);
            if url.is_null() {
                return std::ptr::null();
            }
            let bundle = CFBundleCreate(std::ptr::null(), url);
            CFRelease(url);
            bundle
        }
    }

    pub fn release(bundle: *const c_void) {
        if !bundle.is_null() {
            // SAFETY: a bundle `bundle_ref` made, released once.
            unsafe { CFRelease(bundle) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_class_id_reads_back_from_its_hex() {
        let cid: TUID = std::array::from_fn(|i| (i as u8 * 17) as c_char);
        let hex = hex_id(&cid);
        assert_eq!(hex.len(), 32);
        assert_eq!(parse_id(&hex), Some(cid));
        assert_eq!(parse_id(&hex.to_lowercase()), Some(cid));
        assert_eq!(parse_id("moody.test.gain"), None);
    }

    #[test]
    fn strings_are_read_up_to_their_nul_or_their_end() {
        assert_eq!(string16(&[b'F' as u16, b'x' as u16, 0, b'!' as u16]), "Fx");
        assert_eq!(string8(&[b'a' as c_char, b'b' as c_char]), "ab");
    }
}
