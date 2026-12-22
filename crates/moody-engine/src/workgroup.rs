//! An audio workgroup: how macOS is told that threads work toward the deadline of an audio
//! device's block, so that it keeps fast cores awake and fast for them. A device's IO thread
//! is in the device's own workgroup; a thread elsewhere that works for the same block (the
//! audio thread of a helper process that hosts a plug-in) runs markedly slower until it has
//! joined it too. The engine reads the workgroup of the device it plays through and hands
//! it on; who joins is not its business.
//!
//! macOS only (workgroups came with macOS 11). Elsewhere there is the type and never a
//! value of it.

use std::ffi::c_void;

/// A workgroup, held (retained) for as long as this lives. Cloning it holds it once more.
pub struct Workgroup(*mut c_void);

// SAFETY: a workgroup object is made to be shared between the threads that join it, and
// retaining and releasing one is thread-safe.
unsafe impl Send for Workgroup {}
// SAFETY: as for Send.
unsafe impl Sync for Workgroup {}

impl Workgroup {
    /// The system's object (`os_workgroup_t`), for its own calls.
    pub fn as_ptr(&self) -> *mut c_void {
        self.0
    }

    /// Takes over a workgroup object that the caller holds a reference of.
    ///
    /// # Safety
    /// `object` is an `os_workgroup_t` with a reference that is the caller's to give.
    pub unsafe fn from_retained(object: *mut c_void) -> Option<Workgroup> {
        (!object.is_null()).then_some(Workgroup(object))
    }

    /// Whether this is the same workgroup as `other`, not only one like it.
    pub fn same(&self, other: &Workgroup) -> bool {
        self.0 == other.0
    }
}

impl std::fmt::Debug for Workgroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Workgroup({:p})", self.0)
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::Workgroup;
    use std::ffi::{CString, c_char, c_void};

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
    const MAIN: u32 = 0;
    /// `kAudioHardwarePropertyTranslateUIDToDevice`.
    const UID_TO_DEVICE: u32 = four(b"uidd");
    /// `kAudioDevicePropertyIOThreadOSWorkgroup`.
    const IO_WORKGROUP: u32 = four(b"oswg");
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

    unsafe extern "C" {
        fn os_retain(object: *mut c_void) -> *mut c_void;
        fn os_release(object: *mut c_void);
    }

    /// `AudioWorkIntervalCreate`, where the system has it (macOS 11): looked up rather than
    /// linked, so that Moody starts on a system without.
    type Create = unsafe extern "C" fn(*const c_char, u32, *const c_void) -> *mut c_void;

    impl Workgroup {
        /// The IO workgroup of the audio device with this CoreAudio UID: the one its IO
        /// thread is in while it runs. Asks CoreAudio; opens nothing.
        pub(crate) fn of_device(uid: &str) -> Option<Workgroup> {
            // SAFETY: CoreAudio's property calls with the sizes of what they are given; the
            // string made here is released here.
            unsafe {
                let name = CFStringCreateWithBytes(std::ptr::null(), uid.as_ptr(), uid.len() as isize, UTF8, 0);
                if name.is_null() {
                    return None;
                }
                let address = Address { selector: UID_TO_DEVICE, scope: GLOBAL, element: MAIN };
                let (mut device, mut size) = (0u32, size_of::<u32>() as u32);
                let qualifier = &name as *const *const c_void as *const c_void;
                let status = AudioObjectGetPropertyData(
                    SYSTEM_OBJECT,
                    &address,
                    size_of::<*const c_void>() as u32,
                    qualifier,
                    &mut size,
                    &mut device as *mut u32 as *mut c_void,
                );
                CFRelease(name);
                if status != 0 || device == 0 {
                    return None;
                }
                Workgroup::of_device_id(device)
            }
        }

        /// The IO workgroup of a CoreAudio device.
        pub(crate) fn of_device_id(device: u32) -> Option<Workgroup> {
            let address = Address { selector: IO_WORKGROUP, scope: GLOBAL, element: MAIN };
            let (mut group, mut size) = (std::ptr::null_mut::<c_void>(), size_of::<*mut c_void>() as u32);
            // SAFETY: the property gives one object pointer, with a reference that is the
            // caller's.
            unsafe {
                let status = AudioObjectGetPropertyData(
                    device,
                    &address,
                    0,
                    std::ptr::null(),
                    &mut size,
                    &mut group as *mut _ as *mut c_void,
                );
                if status != 0 {
                    return None;
                }
                Workgroup::from_retained(group)
            }
        }

        /// A workgroup that belongs to no device, as an app makes one for audio threads of
        /// its own: for tests, which open no device. None on a system without workgroups.
        pub fn without_device(name: &str) -> Option<Workgroup> {
            /// `OS_CLOCK_MACH_ABSOLUTE_TIME`.
            const MACH_ABSOLUTE_TIME: u32 = 32;
            let name = CString::new(name).ok()?;
            // SAFETY: a function of the system's looked up by its name, with the signature it
            // has where it is there; the name lives for the call.
            unsafe {
                let create = libc::dlsym(libc::RTLD_DEFAULT, c"AudioWorkIntervalCreate".as_ptr());
                if create.is_null() {
                    return None;
                }
                let create = std::mem::transmute::<*mut c_void, Create>(create);
                Workgroup::from_retained(create(name.as_ptr(), MACH_ABSOLUTE_TIME, std::ptr::null()))
            }
        }
    }

    /// What a thread holds while it is in a workgroup (`os_workgroup_join_token_s`, with room).
    #[repr(C, align(8))]
    struct Token([u8; 64]);

    type Join = unsafe extern "C" fn(*mut c_void, *mut Token) -> i32;
    type Leave = unsafe extern "C" fn(*mut c_void, *mut Token);

    /// `os_workgroup_join` and `os_workgroup_leave`, looked up as `AudioWorkIntervalCreate` is.
    fn calls() -> Option<(Join, Leave)> {
        static CALLS: std::sync::OnceLock<Option<(Join, Leave)>> = std::sync::OnceLock::new();
        *CALLS.get_or_init(|| {
            // SAFETY: functions of the system's looked up by name, with the signatures they have
            // where they are there (`os/workgroup_object.h`).
            unsafe {
                let join = libc::dlsym(libc::RTLD_DEFAULT, c"os_workgroup_join".as_ptr());
                let leave = libc::dlsym(libc::RTLD_DEFAULT, c"os_workgroup_leave".as_ptr());
                (!join.is_null() && !leave.is_null())
                    .then(|| (std::mem::transmute::<*mut c_void, Join>(join), std::mem::transmute::<*mut c_void, Leave>(leave)))
            }
        })
    }

    /// The calling thread's membership of a workgroup, to be left by the same thread.
    pub struct Membership {
        group: Workgroup,
        token: Box<Token>,
    }

    /// Puts the calling thread in `group`. None when the system refuses.
    pub fn join(group: Workgroup) -> Option<Membership> {
        let (join, _) = calls()?;
        let mut token = Box::new(Token([0; 64]));
        // SAFETY: the token lives, where it is, until `leave`.
        (unsafe { join(group.as_ptr(), &mut *token) } == 0).then_some(Membership { group, token })
    }

    /// Takes the calling thread, which joined, out again.
    pub fn leave(mut membership: Membership) {
        if let Some((_, leave)) = calls() {
            // SAFETY: the token of this thread's `join` of this workgroup.
            unsafe { leave(membership.group.as_ptr(), &mut *membership.token) };
        }
    }

    /// Makes the calling thread a real-time one, as an audio device's thread is: it works
    /// every `period_secs` and must be done within that. As a plug-in helper's audio thread.
    pub fn realtime(period_secs: f64) -> bool {
        #[allow(deprecated)]
        let (numer, denom) = {
            let mut timebase = libc::mach_timebase_info { numer: 0, denom: 0 };
            // SAFETY: fills the struct.
            unsafe { libc::mach_timebase_info(&mut timebase) };
            (timebase.numer.max(1) as f64, timebase.denom.max(1) as f64)
        };
        let ticks = |secs: f64| (secs * 1e9 * denom / numer) as u32;
        let mut policy = libc::thread_time_constraint_policy {
            period: ticks(period_secs),
            computation: ticks(period_secs * 0.5),
            constraint: ticks(period_secs),
            preemptible: 1,
        };
        // SAFETY: the policy struct is the one this flavour takes, with its count.
        unsafe {
            libc::thread_policy_set(
                libc::pthread_mach_thread_np(libc::pthread_self()),
                libc::THREAD_TIME_CONSTRAINT_POLICY as libc::thread_policy_flavor_t,
                &mut policy as *mut _ as libc::thread_policy_t,
                libc::THREAD_TIME_CONSTRAINT_POLICY_COUNT,
            ) == 0
        }
    }

    type Start = unsafe extern "C" fn(*mut c_void, u64, u64, *mut c_void) -> i32;
    type Finish = unsafe extern "C" fn(*mut c_void, *mut c_void) -> i32;

    /// `os_workgroup_interval_start` and `_finish`, looked up as the others are.
    fn interval_calls() -> Option<(Start, Finish)> {
        static CALLS: std::sync::OnceLock<Option<(Start, Finish)>> = std::sync::OnceLock::new();
        *CALLS.get_or_init(|| {
            // SAFETY: functions of the system's looked up by name, with the signatures they have
            // where they are there (`os/workgroup_interval.h`).
            unsafe {
                let start = libc::dlsym(libc::RTLD_DEFAULT, c"os_workgroup_interval_start".as_ptr());
                let finish = libc::dlsym(libc::RTLD_DEFAULT, c"os_workgroup_interval_finish".as_ptr());
                (!start.is_null() && !finish.is_null()).then(|| {
                    (std::mem::transmute::<*mut c_void, Start>(start), std::mem::transmute::<*mut c_void, Finish>(finish))
                })
            }
        })
    }

    /// Tells the system that a cycle of a workgroup that has no device (`without_device`)
    /// begins now and is due in `period_secs`, as a device's IO thread does for its own each
    /// buffer: without it the system knows no deadline to keep the group's threads fast for.
    /// Only from a thread that joined it.
    #[allow(deprecated)]
    pub fn cycle_start(group: &Workgroup, period_secs: f64) {
        let Some((start, _)) = interval_calls() else { return };
        // SAFETY: plain calls; `mach_timebase_info` fills the struct.
        unsafe {
            let mut timebase = libc::mach_timebase_info { numer: 0, denom: 0 };
            libc::mach_timebase_info(&mut timebase);
            let ticks = (period_secs * 1e9 * timebase.denom.max(1) as f64 / timebase.numer.max(1) as f64) as u64;
            let now = libc::mach_absolute_time();
            start(group.as_ptr(), now, now + ticks, std::ptr::null_mut());
        };
    }

    /// The cycle `cycle_start` began is done.
    pub fn cycle_end(group: &Workgroup) {
        if let Some((_, finish)) = interval_calls() {
            // SAFETY: a live workgroup, from the thread that started its cycle.
            unsafe { finish(group.as_ptr(), std::ptr::null_mut()) };
        }
    }

    impl Clone for Workgroup {
        fn clone(&self) -> Workgroup {
            // SAFETY: a live object, retained once more for the clone.
            Workgroup(unsafe { os_retain(self.0) })
        }
    }

    impl Drop for Workgroup {
        fn drop(&mut self) {
            // SAFETY: the reference this held.
            unsafe { os_release(self.0) };
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) use mac::{cycle_end, cycle_start, join, leave, realtime};
#[cfg(not(target_os = "macos"))]
pub(crate) use other::{cycle_end, cycle_start, join, leave, realtime};

#[cfg(not(target_os = "macos"))]
mod other {
    use super::Workgroup;

    /// Never made: there are no workgroups to be in.
    pub struct Membership;

    pub fn join(_: Workgroup) -> Option<Membership> {
        None
    }

    pub fn leave(_: Membership) {}

    pub fn cycle_start(_: &Workgroup, _: f64) {}

    pub fn cycle_end(_: &Workgroup) {}

    /// Real-time threads need privileges here that an app does not have; the system's
    /// scheduler is left to it.
    pub fn realtime(_: f64) -> bool {
        false
    }

    impl Workgroup {
        /// No workgroups on this system.
        pub fn without_device(_: &str) -> Option<Workgroup> {
            None
        }
    }

    impl Clone for Workgroup {
        fn clone(&self) -> Workgroup {
            Workgroup(self.0)
        }
    }
}
