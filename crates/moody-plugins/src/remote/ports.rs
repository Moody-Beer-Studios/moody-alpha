//! Handing a workgroup to a helper, and a thread's membership of one. A workgroup crosses
//! processes as a mach port: the helper checks a name in with the bootstrap server as it
//! starts, Moody looks the name up and sends the workgroup's port there, and the helper makes
//! its own handle of the workgroup from it. Joining and leaving act on the calling thread,
//! so the helper's audio thread does them itself (`Membership`).
//!
//! The workgroup calls are looked up when first needed rather than linked (they came with
//! macOS 11), as the wait on shared memory is.

use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::OnceLock;

use moody_engine::Workgroup;

pub type Port = u32;

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Header {
    bits: u32,
    size: u32,
    remote: Port,
    local: Port,
    voucher: Port,
    id: i32,
}

/// A message that carries one port.
#[repr(C, packed(4))]
#[derive(Default, Clone, Copy)]
struct Carrier {
    header: Header,
    descriptors: u32,
    port: Port,
    pad: u32,
    pad2: u16,
    disposition: u8,
    kind: u8,
}

/// Room for a message and the trailer the kernel adds on receipt.
#[repr(C, align(8))]
struct Inbox([u8; 256]);

const SEND: i32 = 0x1;
const RECEIVE: i32 = 0x2;
const SEND_TIMEOUT: i32 = 0x10;
const RECEIVE_TIMEOUT: i32 = 0x100;
const COMPLEX: u32 = 0x8000_0000;
const COPY_SEND: u32 = 19;

unsafe extern "C" {
    static bootstrap_port: Port;
    static mach_task_self_: Port;
    fn bootstrap_check_in(bootstrap: Port, name: *const c_char, port: *mut Port) -> i32;
    fn bootstrap_look_up(bootstrap: Port, name: *const c_char, port: *mut Port) -> i32;
    fn mach_msg(msg: *mut Header, option: i32, send: u32, receive: u32, on: Port, timeout_ms: u32, notify: Port) -> i32;
    fn mach_port_deallocate(task: Port, name: Port) -> i32;
}

/// What a thread holds while it is in a workgroup (`os_workgroup_join_token_s`, with room).
#[repr(C, align(8))]
struct Token([u8; 64]);

type CopyPort = unsafe extern "C" fn(*mut c_void, *mut Port) -> c_int;
type CreateWithPort = unsafe extern "C" fn(*const c_char, Port) -> *mut c_void;
type Join = unsafe extern "C" fn(*mut c_void, *mut Token) -> c_int;
type Leave = unsafe extern "C" fn(*mut c_void, *mut Token);

struct Calls {
    copy_port: CopyPort,
    create_with_port: CreateWithPort,
    join: Join,
    leave: Leave,
}

fn calls() -> Option<&'static Calls> {
    static CALLS: OnceLock<Option<Calls>> = OnceLock::new();
    CALLS
        .get_or_init(|| {
            let find = |name: &std::ffi::CStr| {
                // SAFETY: looking up a function of the system's by its name.
                let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
                (!found.is_null()).then_some(found)
            };
            // SAFETY: where they are there, they have these signatures (`os/workgroup_object.h`).
            unsafe {
                Some(Calls {
                    copy_port: std::mem::transmute::<*mut c_void, CopyPort>(find(c"os_workgroup_copy_port")?),
                    create_with_port: std::mem::transmute::<*mut c_void, CreateWithPort>(find(c"os_workgroup_create_with_port")?),
                    join: std::mem::transmute::<*mut c_void, Join>(find(c"os_workgroup_join")?),
                    leave: std::mem::transmute::<*mut c_void, Leave>(find(c"os_workgroup_leave")?),
                })
            }
        })
        .as_ref()
}

/// The name a helper is found under for this.
fn name_of(pid: u32) -> CString {
    CString::new(format!("moody.host.{pid}")).expect("no nul byte in it")
}

/// The helper's end: a port under this process's name, for Moody to send workgroups to.
pub fn listen() -> Option<Port> {
    let mut port = 0;
    // SAFETY: registers a name of this process's own and gives its receive right.
    (unsafe { bootstrap_check_in(bootstrap_port, name_of(std::process::id()).as_ptr(), &mut port) } == 0).then_some(port)
}

/// Moody's end: sends the helper `pid` the workgroup. Whether it was sent; it waits for
/// nothing but a full queue, briefly.
pub fn give(pid: u32, group: &Workgroup) -> bool {
    let Some(calls) = calls() else { return false };
    // SAFETY: plain mach calls on ports of this process's own, each let go of again; the
    // message is as large as said.
    unsafe {
        let (mut helper, mut port) = (0, 0);
        if (calls.copy_port)(group.as_ptr(), &mut port) != 0 {
            return false;
        }
        let found = bootstrap_look_up(bootstrap_port, name_of(pid).as_ptr(), &mut helper) == 0;
        let sent = found && {
            let mut msg = Carrier {
                header: Header {
                    bits: COMPLEX | COPY_SEND,
                    size: size_of::<Carrier>() as u32,
                    remote: helper,
                    ..Header::default()
                },
                descriptors: 1,
                port,
                disposition: COPY_SEND as u8,
                ..Carrier::default()
            };
            mach_msg(&mut msg.header, SEND | SEND_TIMEOUT, size_of::<Carrier>() as u32, 0, 0, 100, 0) == 0
        };
        if found {
            mach_port_deallocate(mach_task_self_, helper);
        }
        mach_port_deallocate(mach_task_self_, port);
        sent
    }
}

/// The helper's end: the workgroup Moody sent to `port`, waiting for it `timeout_ms` at most.
pub fn take(port: Port, timeout_ms: u32) -> Option<Workgroup> {
    let calls = calls()?;
    let mut inbox = Inbox([0; 256]);
    // SAFETY: the buffer is as large as said; a port that came is made a workgroup of and
    // let go of.
    unsafe {
        if mach_msg(inbox.0.as_mut_ptr() as *mut Header, RECEIVE | RECEIVE_TIMEOUT, 0, 256, port, timeout_ms, 0) != 0 {
            return None;
        }
        let got = *(inbox.0.as_ptr() as *const Carrier);
        if got.header.bits & COMPLEX == 0 || got.descriptors != 1 {
            return None;
        }
        let group = Workgroup::from_retained((calls.create_with_port)(c"moody-host".as_ptr(), got.port));
        mach_port_deallocate(mach_task_self_, got.port);
        group
    }
}

/// The calling thread's membership of a workgroup: joined when made, to be left by the same
/// thread before it ends or joins another.
pub struct Membership {
    group: Workgroup,
    token: Box<Token>,
}

impl Membership {
    /// Puts the calling thread in `group`. None when the system refuses.
    pub fn join(group: Workgroup) -> Option<Membership> {
        let mut token = Box::new(Token([0; 64]));
        // SAFETY: the token lives, where it is, until `leave`.
        (unsafe { (calls()?.join)(group.as_ptr(), &mut *token) } == 0).then_some(Membership { group, token })
    }

    /// Takes the calling thread, which joined, out again.
    pub fn leave(mut self) {
        if let Some(calls) = calls() {
            // SAFETY: the token of this thread's `join` of this workgroup.
            unsafe { (calls.leave)(self.group.as_ptr(), &mut *self.token) };
        }
    }
}
