//! Zero-copy macOS Mach `IOSurface` frame receiver pipe into `rune::NativeSurface`.

use crate::protocol::SlatId;
use rune::NativeSurface;
use rune::native_surface::ColorInfo;
use rune::native_surface::macos::PixelBuffer;
use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::mem::{offset_of, size_of};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use thiserror::Error;

/// Maximum Mach bootstrap service name length (`BOOTSTRAP_MAX_NAME_LEN` in `<bootstrap.h>`).
const BOOTSTRAP_MAX_NAME_LEN: usize = 128;

/// Mach message ID for incoming IOSurface frame descriptors.
pub const FRAME_MSG_ID: i32 = 0x534C_4154; // 'SLAT'

/// Mach message ID used internally to wake and stop the receiver thread cleanly.
const SHUTDOWN_MSG_ID: i32 = 0x5354_4F50; // 'STOP'

const MACH_PORT_NULL: u32 = 0;
const MACH_PORT_RIGHT_RECEIVE: u32 = 1;
const MACH_MSG_TYPE_MOVE_SEND: u32 = 17;
const MACH_MSG_TYPE_COPY_SEND: u32 = 19;
const MACH_MSG_TYPE_MAKE_SEND: u32 = 20;
const MACH_MSG_PORT_DESCRIPTOR: u8 = 0;
const MACH_MSGH_BITS_COMPLEX: u32 = 0x8000_0000;

const MACH_SEND_MSG: i32 = 0x0000_0001;
const MACH_RCV_MSG: i32 = 0x0000_0002;
const MACH_SEND_TIMEOUT: i32 = 0x0000_0010;
const MACH_MSG_TIMEOUT_NONE: u32 = 0;

const KERN_SUCCESS: i32 = 0;
const MACH_MSG_SUCCESS: i32 = 0;
const MACH_RCV_INTERRUPTED: i32 = 0x1000_4005;

/// Size of `mach_msg_max_trailer_t` on macOS (`<mach/message.h>`).
const MAX_TRAILER_SIZE: usize = 68;

/// Minimum wire size of a valid frame message (`header + body + port_desc + fields` without trailing struct padding).
const MIN_FRAME_MSG_SIZE: u32 = 68;

static NEXT_SERVICE_NONCE: AtomicU64 = AtomicU64::new(1);

/// Errors produced by Mach port setup, bootstrap registration, or frame sending.
#[derive(Debug, Error)]
pub enum MachPipeError {
    #[error("Mach bootstrap service name exceeds {max} bytes (got {len})", max = BOOTSTRAP_MAX_NAME_LEN - 1)]
    ServiceNameTooLong { len: usize },
    #[error("Mach bootstrap service name contains an interior NUL byte")]
    InvalidServiceName,
    #[error("Mach call `{op}` failed with kern_return_t {kr}")]
    MachCall { op: &'static str, kr: i32 },
    #[error("failed to spawn Mach receiver thread: {0}")]
    ThreadSpawn(#[from] std::io::Error),
    #[error("cannot send null IOSurfaceRef")]
    NullSurface,
    #[error("IOSurfaceCreateMachPort returned MACH_PORT_NULL")]
    IoSurfaceMachPortFailed,
}

#[allow(unsafe_code)]
mod ffi {
    use std::ffi::{c_char, c_int, c_void};

    pub type MachPortName = u32;
    pub type KernReturn = c_int;

    #[link(name = "IOSurface", kind = "framework")]
    unsafe extern "C" {
        pub fn IOSurfaceLookupFromMachPort(port: MachPortName) -> *mut c_void;
        pub fn IOSurfaceCreateMachPort(buffer: *mut c_void) -> MachPortName;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        pub fn CFRelease(cf: *const c_void);
    }

    unsafe extern "C" {
        pub static bootstrap_port: MachPortName;
        pub static mach_task_self_: MachPortName;

        pub fn mach_port_allocate(
            task: MachPortName,
            right: u32,
            name: *mut MachPortName,
        ) -> KernReturn;

        pub fn mach_port_insert_right(
            task: MachPortName,
            name: MachPortName,
            poly: MachPortName,
            poly_poly: u32,
        ) -> KernReturn;

        pub fn mach_port_deallocate(task: MachPortName, name: MachPortName) -> KernReturn;

        pub fn mach_port_destroy(task: MachPortName, name: MachPortName) -> KernReturn;

        pub fn mach_msg(
            msg: *mut c_void,
            option: c_int,
            send_size: u32,
            rcv_size: u32,
            rcv_name: MachPortName,
            timeout: u32,
            notify: MachPortName,
        ) -> KernReturn;

        pub fn bootstrap_register(
            bp: MachPortName,
            service_name: *const c_char,
            sp: MachPortName,
        ) -> KernReturn;

        pub fn bootstrap_look_up(
            bp: MachPortName,
            service_name: *const c_char,
            sp: *mut MachPortName,
        ) -> KernReturn;
    }
}

const fn mach_msgh_bits(remote: u32, local: u32) -> u32 {
    (remote & 0x1f) | ((local & 0x1f) << 8)
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MachMsgHeader {
    msgh_bits: u32,
    msgh_size: u32,
    msgh_remote_port: u32,
    msgh_local_port: u32,
    msgh_voucher_port: u32,
    msgh_id: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MachMsgBody {
    msgh_descriptor_count: u32,
}

/// LP64 user-space `mach_msg_port_descriptor_t` (12 bytes).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MachMsgPortDescriptor {
    name: u32,
    pad1: u32,
    /// Packed `pad2: 16` | `disposition: 8` | `type: 8`.
    bits: u32,
}

impl MachMsgPortDescriptor {
    const fn new(name: u32, disposition: u32) -> Self {
        Self {
            name,
            pad1: 0,
            bits: ((disposition & 0xff) << 16) | ((MACH_MSG_PORT_DESCRIPTOR as u32) << 24),
        }
    }

    const fn desc_type(self) -> u8 {
        (self.bits >> 24) as u8
    }
}

/// Fixed-layout Mach complex message carrying an `IOSurface` port right and frame metadata.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MachFrameMessage {
    header: MachMsgHeader,
    body: MachMsgBody,
    port_desc: MachMsgPortDescriptor,
    slat_id: u64,
    frame_id: u64,
    width: u32,
    height: u32,
    scale_x100: u32,
}

#[repr(C)]
struct MachFrameRecvBuffer {
    msg: MachFrameMessage,
    trailer: [u8; MAX_TRAILER_SIZE],
}

impl MachFrameRecvBuffer {
    fn zeroed() -> Self {
        Self {
            msg: MachFrameMessage::default(),
            trailer: [0u8; MAX_TRAILER_SIZE],
        }
    }
}

// Compile-time layout checks matching macOS `<mach/message.h>` LP64 user-space ABI.
const _: () = {
    assert!(size_of::<MachMsgHeader>() == 24);
    assert!(size_of::<MachMsgBody>() == 4);
    assert!(size_of::<MachMsgPortDescriptor>() == 12);
    assert!(size_of::<MachFrameMessage>() == 72);
    assert!(offset_of!(MachFrameMessage, body) == 24);
    assert!(offset_of!(MachFrameMessage, port_desc) == 28);
    assert!(offset_of!(MachFrameMessage, slat_id) == 40);
    assert!(offset_of!(MachFrameMessage, frame_id) == 48);
    assert!(offset_of!(MachFrameMessage, width) == 56);
    assert!(offset_of!(MachFrameMessage, height) == 60);
    assert!(offset_of!(MachFrameMessage, scale_x100) == 64);
};

/// RAII guard that deallocates a received Mach port send right on drop.
struct PortRightGuard(u32);

impl Drop for PortRightGuard {
    fn drop(&mut self) {
        if self.0 != MACH_PORT_NULL {
            deallocate_mach_port(self.0);
        }
    }
}

/// RAII guard that releases a retained `CFTypeRef` (`IOSurfaceRef`) on drop.
struct CfTypeGuard(*const c_void);

impl Drop for CfTypeGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is a non-null `+1` retained CoreFoundation object returned by
            // `IOSurfaceLookupFromMachPort`, and this guard owns that single retain.
            #[allow(unsafe_code)]
            unsafe {
                ffi::CFRelease(self.0);
            }
        }
    }
}

fn current_task_self() -> u32 {
    // SAFETY: `mach_task_self_` is an immutable process-wide Mach task port global initialized
    // at process startup by `libSystem`.
    #[allow(unsafe_code)]
    unsafe {
        ffi::mach_task_self_
    }
}

fn deallocate_mach_port(port: u32) {
    // SAFETY: `mach_task_self()` is the current task and `port` is a valid Mach port right name
    // owned by the caller to drop one reference from.
    #[allow(unsafe_code)]
    unsafe {
        let _ = ffi::mach_port_deallocate(current_task_self(), port);
    }
}

fn destroy_mach_port(port: u32) {
    // SAFETY: `port` is a receive/send right allocated in `current_task_self()` and is destroyed
    // only once after the receiver thread has joined.
    #[allow(unsafe_code)]
    unsafe {
        let _ = ffi::mach_port_destroy(current_task_self(), port);
    }
}

fn allocate_and_register_port(service_name: &CString) -> Result<u32, MachPipeError> {
    let task = current_task_self();
    let mut port: u32 = MACH_PORT_NULL;

    // SAFETY: `task` is `mach_task_self()`, `MACH_PORT_RIGHT_RECEIVE` allocates a new receive right,
    // and `&mut port` points to a valid stack `mach_port_t`.
    #[allow(unsafe_code)]
    let kr_alloc = unsafe { ffi::mach_port_allocate(task, MACH_PORT_RIGHT_RECEIVE, &mut port) };
    if kr_alloc != KERN_SUCCESS {
        return Err(MachPipeError::MachCall {
            op: "mach_port_allocate",
            kr: kr_alloc,
        });
    }

    // SAFETY: `port` is a newly allocated receive right in `task`; `MACH_MSG_TYPE_MAKE_SEND`
    // creates a send right under the same port name for bootstrap registration and shutdown wake.
    #[allow(unsafe_code)]
    let kr_insert =
        unsafe { ffi::mach_port_insert_right(task, port, port, MACH_MSG_TYPE_MAKE_SEND) };
    if kr_insert != KERN_SUCCESS {
        destroy_mach_port(port);
        return Err(MachPipeError::MachCall {
            op: "mach_port_insert_right",
            kr: kr_insert,
        });
    }

    // SAFETY: `bootstrap_port` is the process's valid Mach bootstrap port, `service_name` is a
    // NUL-terminated C string shorter than `BOOTSTRAP_MAX_NAME_LEN`, and `port` holds a send right.
    #[allow(unsafe_code)]
    let kr_reg =
        unsafe { ffi::bootstrap_register(ffi::bootstrap_port, service_name.as_ptr(), port) };
    if kr_reg != KERN_SUCCESS {
        destroy_mach_port(port);
        return Err(MachPipeError::MachCall {
            op: "bootstrap_register",
            kr: kr_reg,
        });
    }

    Ok(port)
}

fn mach_rcv_frame(rx_buf: &mut MachFrameRecvBuffer, rcv_port: u32) -> i32 {
    // SAFETY: `rx_buf` is a mutable, aligned `#[repr(C)]` buffer sized for `MachFrameMessage` plus
    // `MAX_TRAILER_SIZE`, and `rcv_port` is the live receive right owned by `MachSurfacePipe`.
    #[allow(unsafe_code)]
    unsafe {
        ffi::mach_msg(
            (rx_buf as *mut MachFrameRecvBuffer).cast::<c_void>(),
            MACH_RCV_MSG,
            0,
            size_of::<MachFrameRecvBuffer>() as u32,
            rcv_port,
            MACH_MSG_TIMEOUT_NONE,
            MACH_PORT_NULL,
        )
    }
}

fn send_shutdown_msg(port: u32) -> i32 {
    let mut hdr = MachMsgHeader {
        msgh_bits: mach_msgh_bits(MACH_MSG_TYPE_COPY_SEND, 0),
        msgh_size: size_of::<MachMsgHeader>() as u32,
        msgh_remote_port: port,
        msgh_local_port: MACH_PORT_NULL,
        msgh_voucher_port: MACH_PORT_NULL,
        msgh_id: SHUTDOWN_MSG_ID,
    };
    // SAFETY: `hdr` is a valid simple `MachMsgHeader` targeting `port` (which holds a send right)
    // with a bounded 250ms send timeout.
    #[allow(unsafe_code)]
    unsafe {
        ffi::mach_msg(
            (&mut hdr as *mut MachMsgHeader).cast::<c_void>(),
            MACH_SEND_MSG | MACH_SEND_TIMEOUT,
            size_of::<MachMsgHeader>() as u32,
            0,
            MACH_PORT_NULL,
            250,
            MACH_PORT_NULL,
        )
    }
}

fn iosurface_lookup_from_mach_port(io_port: u32) -> *mut c_void {
    // SAFETY: `io_port` is a Mach send right received from `mach_msg`; `IOSurfaceLookupFromMachPort`
    // returns either null or a `+1` retained `IOSurfaceRef`.
    #[allow(unsafe_code)]
    unsafe {
        ffi::IOSurfaceLookupFromMachPort(io_port)
    }
}

fn import_iosurface_to_pixel_buffer(raw_iosurface: *mut c_void) -> Result<PixelBuffer, String> {
    // SAFETY: `raw_iosurface` is a live `+1` retained `IOSurfaceRef` from
    // `IOSurfaceLookupFromMachPort`; `PixelBuffer::from_iosurface` wraps it in a `CVPixelBuffer`
    // that retains the underlying `IOSurface` before our `CfTypeGuard` releases the lookup ref.
    #[allow(unsafe_code)]
    unsafe {
        PixelBuffer::from_iosurface(raw_iosurface, ColorInfo::default())
    }
}

fn process_frame(
    surfaces: &Arc<Mutex<HashMap<SlatId, NativeSurface>>>,
    msg: &MachFrameMessage,
    io_port: u32,
) {
    let _port_guard = PortRightGuard(io_port);
    if msg.width == 0 || msg.height == 0 {
        return;
    }

    let surface = {
        let guard = surfaces.lock().unwrap_or_else(|e| e.into_inner());
        guard.get(&SlatId(msg.slat_id)).cloned()
    };
    let Some(surface) = surface else {
        return;
    };

    let raw_iosurface = iosurface_lookup_from_mach_port(io_port);
    if raw_iosurface.is_null() {
        return;
    }
    let _cf_guard = CfTypeGuard(raw_iosurface);

    if let Ok(pixel_buffer) = import_iosurface_to_pixel_buffer(raw_iosurface) {
        // `NativeSurface::push` updates the latest frame and invokes the registered `rune::Waker`.
        let _ = surface.push(pixel_buffer, msg.frame_id);
    }
}

fn receiver_loop(
    port: u32,
    surfaces: Arc<Mutex<HashMap<SlatId, NativeSurface>>>,
    shutdown_flag: Arc<AtomicBool>,
) {
    loop {
        if shutdown_flag.load(Ordering::Acquire) {
            break;
        }
        let mut rx_buf = MachFrameRecvBuffer::zeroed();
        let kr = mach_rcv_frame(&mut rx_buf, port);
        if kr == MACH_RCV_INTERRUPTED {
            continue;
        }
        if kr != MACH_MSG_SUCCESS {
            break;
        }

        let header = rx_buf.msg.header;
        let is_complex = (header.msgh_bits & MACH_MSGH_BITS_COMPLEX) != 0;
        if header.msgh_id == SHUTDOWN_MSG_ID && !is_complex {
            break;
        }

        if !is_complex || header.msgh_size < MIN_FRAME_MSG_SIZE {
            continue;
        }
        if rx_buf.msg.body.msgh_descriptor_count == 0 {
            continue;
        }

        let desc = rx_buf.msg.port_desc;
        if desc.desc_type() != MACH_MSG_PORT_DESCRIPTOR || desc.name == MACH_PORT_NULL {
            continue;
        }

        process_frame(&surfaces, &rx_buf.msg, desc.name);
    }
}

/// Zero-copy macOS Mach `IOSurface` receiver registering `dev.slat.frames.<pid>.<nonce>`
/// and pushing incoming frames directly into per-Slat [`rune::NativeSurface`] handles.
pub struct MachSurfacePipe {
    service_name: String,
    port: u32,
    surfaces: Arc<Mutex<HashMap<SlatId, NativeSurface>>>,
    shutdown_flag: Arc<AtomicBool>,
    port_destroyed: AtomicBool,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for MachSurfacePipe {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MachSurfacePipe")
            .field("service_name", &self.service_name)
            .field("port", &self.port)
            .finish()
    }
}

impl MachSurfacePipe {
    /// Allocates a Mach receive port, registers `dev.slat.frames.<pid>.<nonce>` in the bootstrap
    /// namespace, and starts the background receiver thread.
    pub fn new() -> Result<Self, MachPipeError> {
        let nonce = NEXT_SERVICE_NONCE.fetch_add(1, Ordering::Relaxed);
        let service_name = format!("dev.slat.frames.{}.{}", std::process::id(), nonce);
        if service_name.len() >= BOOTSTRAP_MAX_NAME_LEN {
            return Err(MachPipeError::ServiceNameTooLong {
                len: service_name.len(),
            });
        }
        let c_name =
            CString::new(service_name.as_str()).map_err(|_| MachPipeError::InvalidServiceName)?;

        let port = allocate_and_register_port(&c_name)?;
        let surfaces = Arc::new(Mutex::new(HashMap::new()));
        let shutdown_flag = Arc::new(AtomicBool::new(false));

        let thread_surfaces = Arc::clone(&surfaces);
        let thread_shutdown = Arc::clone(&shutdown_flag);
        let handle = match std::thread::Builder::new()
            .name("slat-mach-rx".into())
            .spawn(move || receiver_loop(port, thread_surfaces, thread_shutdown))
        {
            Ok(h) => h,
            Err(err) => {
                destroy_mach_port(port);
                return Err(MachPipeError::ThreadSpawn(err));
            }
        };

        Ok(Self {
            service_name,
            port,
            surfaces,
            shutdown_flag,
            port_destroyed: AtomicBool::new(false),
            thread: Mutex::new(Some(handle)),
        })
    }

    /// Returns the Mach bootstrap service name advertised to `slat-engine` in `HostMsg::Hello`.
    pub fn service_name(&self) -> &str {
        &self.service_name
    }

    /// Registers or replaces the target [`NativeSurface`] for `slat_id`.
    pub fn register_surface(&self, slat_id: SlatId, surface: NativeSurface) {
        self.surfaces
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(slat_id, surface);
    }

    /// Unregisters `slat_id` so subsequent in-flight Mach frames for it are safely discarded.
    pub fn unregister_surface(&self, slat_id: SlatId) {
        self.surfaces
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&slat_id);
    }

    /// Returns whether `slat_id` currently has a registered [`NativeSurface`].
    pub fn has_surface(&self, slat_id: SlatId) -> bool {
        self.surfaces
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&slat_id)
    }

    /// Wakes the receiver thread, joins it cleanly, and destroys the Mach receive port.
    /// Safe and idempotent to call multiple times.
    pub fn shutdown(&self) {
        if !self.shutdown_flag.swap(true, Ordering::AcqRel) {
            let _ = send_shutdown_msg(self.port);
        }
        if let Some(handle) = self.thread.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }
        if !self.port_destroyed.swap(true, Ordering::AcqRel) {
            destroy_mach_port(self.port);
        }
    }
}

impl Drop for MachSurfacePipe {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Sender handle used by `slat-engine` (and tests) to transmit `IOSurface` frames over Mach IPC.
#[derive(Debug)]
pub struct MachSurfaceSender {
    remote_port: u32,
}

impl MachSurfaceSender {
    /// Looks up a registered `MachSurfacePipe` service via `bootstrap_look_up`.
    pub fn connect(service_name: &str) -> Result<Self, MachPipeError> {
        if service_name.len() >= BOOTSTRAP_MAX_NAME_LEN {
            return Err(MachPipeError::ServiceNameTooLong {
                len: service_name.len(),
            });
        }
        let c_name = CString::new(service_name).map_err(|_| MachPipeError::InvalidServiceName)?;
        let mut remote_port: u32 = MACH_PORT_NULL;

        // SAFETY: `bootstrap_port` is the process bootstrap port, `c_name` is NUL-terminated,
        // and `&mut remote_port` is valid writable storage for the returned send right.
        #[allow(unsafe_code)]
        let kr = unsafe {
            ffi::bootstrap_look_up(ffi::bootstrap_port, c_name.as_ptr(), &mut remote_port)
        };
        if kr != KERN_SUCCESS {
            return Err(MachPipeError::MachCall {
                op: "bootstrap_look_up",
                kr,
            });
        }

        Ok(Self { remote_port })
    }

    /// Creates a Mach port right for `iosurface` and sends it with frame metadata to the pipe.
    ///
    /// # Safety
    /// `iosurface` must be null or a valid live `IOSurfaceRef` whose pixel contents are complete.
    #[allow(unsafe_code)]
    pub unsafe fn send_iosurface(
        &self,
        iosurface: *mut c_void,
        slat_id: SlatId,
        frame_id: u64,
        width: u32,
        height: u32,
        scale_x100: u32,
    ) -> Result<(), MachPipeError> {
        if iosurface.is_null() {
            return Err(MachPipeError::NullSurface);
        }

        // SAFETY: caller guarantees `iosurface` is a valid live `IOSurfaceRef`.
        let io_port = unsafe { ffi::IOSurfaceCreateMachPort(iosurface) };
        if io_port == MACH_PORT_NULL {
            return Err(MachPipeError::IoSurfaceMachPortFailed);
        }

        let mut msg = MachFrameMessage {
            header: MachMsgHeader {
                msgh_bits: MACH_MSGH_BITS_COMPLEX | mach_msgh_bits(MACH_MSG_TYPE_COPY_SEND, 0),
                msgh_size: size_of::<MachFrameMessage>() as u32,
                msgh_remote_port: self.remote_port,
                msgh_local_port: MACH_PORT_NULL,
                msgh_voucher_port: MACH_PORT_NULL,
                msgh_id: FRAME_MSG_ID,
            },
            body: MachMsgBody {
                msgh_descriptor_count: 1,
            },
            port_desc: MachMsgPortDescriptor::new(io_port, MACH_MSG_TYPE_MOVE_SEND),
            slat_id: slat_id.0,
            frame_id,
            width,
            height,
            scale_x100,
        };

        // SAFETY: `msg` is a valid `#[repr(C)]` complex Mach message with `port_desc` holding a
        // send right moved on success (`MACH_MSG_TYPE_MOVE_SEND`) and `remote_port` a valid send right.
        let kr = unsafe {
            ffi::mach_msg(
                (&mut msg as *mut MachFrameMessage).cast::<c_void>(),
                MACH_SEND_MSG | MACH_SEND_TIMEOUT,
                size_of::<MachFrameMessage>() as u32,
                0,
                MACH_PORT_NULL,
                1000,
                MACH_PORT_NULL,
            )
        };
        if kr != MACH_MSG_SUCCESS {
            // `MACH_MSG_TYPE_MOVE_SEND` only consumes `io_port` on `MACH_MSG_SUCCESS`.
            deallocate_mach_port(io_port);
            return Err(MachPipeError::MachCall { op: "mach_msg", kr });
        }
        Ok(())
    }

    /// Safely transmits an [`OwnedIoSurface`] over Mach IPC without exposing raw pointers.
    pub fn send_owned_iosurface(
        &self,
        surface: &OwnedIoSurface,
        slat_id: SlatId,
        frame_id: u64,
        scale_x100: u32,
    ) -> Result<(), MachPipeError> {
        // SAFETY: `OwnedIoSurface` guarantees `surface.ptr` is a live, retained BGRA `IOSurfaceRef`.
        #[allow(unsafe_code)]
        unsafe {
            self.send_iosurface(
                surface.ptr,
                slat_id,
                frame_id,
                surface.width,
                surface.height,
                scale_x100,
            )
        }
    }

    #[cfg(test)]
    fn remote_port(&self) -> u32 {
        self.remote_port
    }
}

impl Drop for MachSurfaceSender {
    fn drop(&mut self) {
        if self.remote_port != MACH_PORT_NULL {
            deallocate_mach_port(self.remote_port);
        }
    }
}

#[allow(unsafe_code)]
mod iosurface_alloc {
    use std::ffi::c_void;
    use std::ptr;

    const K_CF_NUMBER_SINT32_TYPE: isize = 3;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFNumberCreate(
            allocator: *const c_void,
            the_type: isize,
            value_ptr: *const c_void,
        ) -> *const c_void;
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    #[link(name = "IOSurface", kind = "framework")]
    unsafe extern "C" {
        static kIOSurfaceWidth: *const c_void;
        static kIOSurfaceHeight: *const c_void;
        static kIOSurfaceBytesPerElement: *const c_void;
        static kIOSurfaceBytesPerRow: *const c_void;
        static kIOSurfaceAllocSize: *const c_void;
        static kIOSurfacePixelFormat: *const c_void;
        fn IOSurfaceCreate(properties: *const c_void) -> *mut c_void;
    }

    pub(super) fn create_bgra_iosurface(width: i32, height: i32) -> *mut c_void {
        if width <= 0 || height <= 0 {
            return ptr::null_mut();
        }
        let bpe: i32 = 4;
        let bpr: i32 = width.saturating_mul(bpe);
        let alloc_size: i32 = bpr.saturating_mul(height);
        let pixel_format: i32 = u32::from_be_bytes(*b"BGRA") as i32;

        let vals = [width, height, bpe, bpr, alloc_size, pixel_format];
        // SAFETY: creating temporary CoreFoundation numbers and dictionary with valid pointers and
        // static IOSurface keys to allocate an in-memory BGRA IOSurface.
        unsafe {
            let keys = [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfaceBytesPerRow,
                kIOSurfaceAllocSize,
                kIOSurfacePixelFormat,
            ];
            let cf_nums: Vec<*const c_void> = vals
                .iter()
                .map(|v| {
                    CFNumberCreate(
                        ptr::null(),
                        K_CF_NUMBER_SINT32_TYPE,
                        (v as *const i32).cast::<c_void>(),
                    )
                })
                .collect();
            let dict = CFDictionaryCreate(
                ptr::null(),
                keys.as_ptr(),
                cf_nums.as_ptr(),
                keys.len() as isize,
                (&raw const kCFTypeDictionaryKeyCallBacks).cast::<c_void>(),
                (&raw const kCFTypeDictionaryValueCallBacks).cast::<c_void>(),
            );
            let surface = IOSurfaceCreate(dict);
            CFRelease(dict);
            for n in cf_nums {
                CFRelease(n);
            }
            surface
        }
    }
}

/// Safe RAII owner for an in-memory BGRA macOS `IOSurface` (used in tests and benchmarks).
pub struct OwnedIoSurface {
    ptr: *mut c_void,
    width: u32,
    height: u32,
}

impl OwnedIoSurface {
    /// Allocates a new BGRA `IOSurface` of `width x height` pixels.
    pub fn new_bgra(width: i32, height: i32) -> Option<Self> {
        let ptr = iosurface_alloc::create_bgra_iosurface(width, height);
        if ptr.is_null() {
            None
        } else {
            Some(Self {
                ptr,
                width: width as u32,
                height: height as u32,
            })
        }
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }
}

impl Drop for OwnedIoSurface {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: `self.ptr` is a valid `+1` retained `IOSurfaceRef` allocated by `IOSurfaceCreate`.
            #[allow(unsafe_code)]
            unsafe {
                ffi::CFRelease(self.ptr.cast_const());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::{Duration, Instant};

    #[test]
    fn mach_pipe_lifecycle_and_surface_registry() {
        let pipe = MachSurfacePipe::new().expect("create MachSurfacePipe");
        let expected_prefix = format!("dev.slat.frames.{}.", std::process::id());
        assert!(pipe.service_name().starts_with(&expected_prefix));

        let slat = SlatId(10);
        let surface = NativeSurface::new();
        assert!(!pipe.has_surface(slat));
        pipe.register_surface(slat, surface);
        assert!(pipe.has_surface(slat));
        pipe.unregister_surface(slat);
        assert!(!pipe.has_surface(slat));

        // Idempotent shutdown.
        pipe.shutdown();
        pipe.shutdown();
    }

    #[test]
    fn mach_pipe_bootstrap_lookup_and_end_to_end_iosurface_delivery() {
        let pipe = MachSurfacePipe::new().expect("create MachSurfacePipe");
        let sender = MachSurfaceSender::connect(pipe.service_name())
            .expect("bootstrap_look_up registered service");
        assert_ne!(sender.remote_port(), MACH_PORT_NULL);

        let slat = SlatId(77);
        let surface = NativeSurface::new();
        let initial_rev = surface.revision();
        let wake_count = Arc::new(AtomicUsize::new(0));
        let wake_flag = Arc::clone(&wake_count);
        surface.set_waker(Arc::new(move || {
            wake_flag.fetch_add(1, Ordering::SeqCst);
        }));
        pipe.register_surface(slat, surface.clone());

        let iosurface = OwnedIoSurface::new_bgra(8, 8).expect("IOSurfaceCreate must succeed");

        sender
            .send_owned_iosurface(&iosurface, slat, 1, 200)
            .expect("send IOSurface frame over Mach IPC");

        // Wait up to 2 seconds for receiver thread to import the frame and invoke Rune's waker.
        let deadline = Instant::now() + Duration::from_secs(2);
        while wake_count.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }

        assert!(
            wake_count.load(Ordering::SeqCst) >= 1,
            "NativeSurface waker must fire on frame arrival"
        );
        assert!(
            surface.revision() > initial_rev,
            "NativeSurface revision must advance"
        );
        assert_eq!(surface.last_error(), None);

        // Sending to an unregistered Slat should still succeed on the Mach channel without crashing
        // or leaking Mach port rights.
        sender
            .send_owned_iosurface(&iosurface, SlatId(999), 2, 200)
            .expect("send to unregistered slat");

        pipe.shutdown();
    }
}
