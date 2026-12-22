//! What CoreAudio says of a device, by its UID: cpal keeps the device's id to itself but
//! gives the UID. Asking opens nothing. macOS only.

use std::ffi::c_void;

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

const fn four(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

const SYSTEM_OBJECT: u32 = 1;
const GLOBAL: u32 = four(b"glob");
const INPUT: u32 = four(b"inpt");
const OUTPUT: u32 = four(b"outp");
const MAIN: u32 = 0;
/// `kAudioHardwarePropertyTranslateUIDToDevice`.
const UID_TO_DEVICE: u32 = four(b"uidd");
/// `kAudioDevicePropertyIOThreadOSWorkgroup`.
const IO_WORKGROUP: u32 = four(b"oswg");
/// `kAudioDevicePropertyLatency`, and `kAudioStreamPropertyLatency` of a stream.
const LATENCY: u32 = four(b"ltnc");
/// `kAudioDevicePropertyStreams`.
const STREAMS: u32 = four(b"stm#");
const UTF8: u32 = 0x0800_0100;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithBytes(
        allocator: *const c_void,
        bytes: *const u8,
        len: isize,
        encoding: u32,
        external: u8,
    ) -> *const c_void;
    fn CFRelease(object: *const c_void);
}

/// The device with this UID.
pub(crate) fn device(uid: &str) -> Option<u32> {
    // SAFETY: CoreAudio's property call with the sizes of what it is given; the string made
    // here is released here.
    unsafe {
        let name = CFStringCreateWithBytes(std::ptr::null(), uid.as_ptr(), uid.len() as isize, UTF8, 0);
        if name.is_null() {
            return None;
        }
        let address = Address { selector: UID_TO_DEVICE, scope: GLOBAL, element: MAIN };
        let (mut device, mut size) = (0u32, size_of::<u32>() as u32);
        let status = AudioObjectGetPropertyData(
            SYSTEM_OBJECT,
            &address,
            size_of::<*const c_void>() as u32,
            &name as *const *const c_void as *const c_void,
            &mut size,
            &mut device as *mut u32 as *mut c_void,
        );
        CFRelease(name);
        (status == 0 && device != 0).then_some(device)
    }
}

/// The workgroup of the device's IO thread (`os_workgroup_t`), with a reference that is the
/// caller's.
pub(crate) fn io_workgroup(device: u32) -> Option<*mut c_void> {
    let address = Address { selector: IO_WORKGROUP, scope: GLOBAL, element: MAIN };
    let (mut group, mut size) = (std::ptr::null_mut::<c_void>(), size_of::<*mut c_void>() as u32);
    // SAFETY: the property gives one object pointer.
    let status = unsafe {
        AudioObjectGetPropertyData(device, &address, 0, std::ptr::null(), &mut size, &mut group as *mut _ as *mut c_void)
    };
    (status == 0).then_some(group)
}

/// The numbers a property holds, up to `N` of them, and how many it gave.
fn numbers<const N: usize>(object: u32, selector: u32, scope: u32) -> Option<([u32; N], usize)> {
    let address = Address { selector, scope, element: MAIN };
    let (mut data, mut size) = ([0u32; N], size_of::<[u32; N]>() as u32);
    // SAFETY: writes at most `size` bytes, the array's own, and says in it how many.
    let status =
        unsafe { AudioObjectGetPropertyData(object, &address, 0, std::ptr::null(), &mut size, data.as_mut_ptr() as *mut c_void) };
    (status == 0).then_some((data, (size as usize / size_of::<u32>()).min(N)))
}

/// Frames between the time CoreAudio stamps a buffer with and the sound at the device's
/// plug, on its way out or in: the device's latency and that of its first stream, which
/// has the channels an output plays on. The buffer and the safety offset are not part of
/// it: the stamp has them already (measured, 2026-12-22: the MacBook's speakers into its
/// microphone take 1714 frames; this gives 1683, with the safety offsets it would be 1910).
pub(crate) fn latency(device: u32, output: bool) -> Option<u32> {
    let scope = if output { OUTPUT } else { INPUT };
    let ([own], _) = numbers::<1>(device, LATENCY, scope)?;
    let (streams, count) = numbers::<32>(device, STREAMS, scope)?;
    let stream = streams[..count].first().and_then(|s| numbers::<1>(*s, LATENCY, GLOBAL)).map_or(0, |([frames], _)| frames);
    Some(own.saturating_add(stream))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait};

    /// Reads properties only: no device is opened. A machine without devices passes.
    #[test]
    fn every_device_of_the_system_says_its_latency_each_way_it_has_channels() {
        let host = cpal::default_host();
        for output in [true, false] {
            let devices: Vec<_> = match output {
                true => host.output_devices().map(|d| d.collect()).unwrap_or_default(),
                false => host.input_devices().map(|d| d.collect()).unwrap_or_default(),
            };
            for d in devices {
                let d: cpal::Device = d;
                let id = d.id().expect("a device has a UID");
                let frames = latency(device(id.id()).expect("the UID is known"), output);
                println!("{} {}: {frames:?} frames", id.id(), if output { "out" } else { "in" });
                assert!(frames.is_some(), "{}", id.id());
            }
        }
        assert_eq!(device("no such device"), None);
    }
}
