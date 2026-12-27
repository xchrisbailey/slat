#pragma once
#include <stddef.h>
#include <stdint.h>

// Wire-compatible Mach message IDs matching Rust `crates/slat-ipc/src/mach_rx.rs`.
#define SLAT_MACH_FRAME_MSG_ID    0x534C4154 // 'SLAT'
#define SLAT_MACH_SHUTDOWN_MSG_ID 0x53544F50 // 'STOP'

// Received IOSurface frame metadata + retained `IOSurfaceRef` handle.
typedef struct {
    uint64_t surface_ref;
    uint64_t slat_id;
    uint64_t frame_id;
    uint64_t revision;
    uint32_t width;
    uint32_t height;
    uint32_t scale_x100;
    uint32_t _pad;
} slat_mach_frame_t;

// Allocates a Mach receive port, registers `dev.slat.frames.<pid>.<nonce>` in
// the Mach bootstrap namespace, and spawns the background receiver thread.
// If `wakeup_write_fd >= 0`, writes 1 byte (non-blocking) whenever a frame
// arrives for a registered Slat.
// Returns non-zero opaque pipe handle on success, or 0 on failure (`*out_kr`).
uint64_t slat_mach_pipe_open(
    int32_t wakeup_write_fd,
    uint8_t *out_name,
    size_t out_name_cap,
    uint64_t *out_name_len,
    int32_t *out_kr
);

// Wakes the receiver thread, joins it cleanly, destroys the Mach port, and
// releases any unconsumed `IOSurfaceRef`s. Safe to call with 0.
void slat_mach_pipe_close(uint64_t handle);

// Registers a Slat ID to accept incoming frames. Returns 1 on success, 0 on error.
int32_t slat_mach_pipe_register_slat(uint64_t handle, uint64_t slat_id);

// Unregisters a Slat ID and releases any pending retained `IOSurfaceRef` for it.
int32_t slat_mach_pipe_unregister_slat(uint64_t handle, uint64_t slat_id);

// Returns 1 if `slat_id` is currently registered, 0 otherwise.
int32_t slat_mach_pipe_has_slat(uint64_t handle, uint64_t slat_id);

// Takes the latest unconsumed frame for `slat_id`, transferring ownership of the
// `+1` retained `IOSurfaceRef` to the caller (release via `slat_mach_surface_release`).
// Returns 1 if a new frame was written into `out_frame`, 0 if none was pending.
int32_t slat_mach_pipe_take_latest(
    uint64_t handle,
    uint64_t slat_id,
    slat_mach_frame_t *out_frame
);

// Returns the latest frame revision counter for `slat_id` (0 if none received).
uint64_t slat_mach_pipe_revision(uint64_t handle, uint64_t slat_id);

// Releases a retained `IOSurfaceRef` (`CFRelease`). Safe on 0.
void slat_mach_surface_release(uint64_t surface_ref);

// Queries width and height of an `IOSurfaceRef` (0 on 0).
uint32_t slat_mach_surface_width(uint64_t surface_ref);
uint32_t slat_mach_surface_height(uint64_t surface_ref);

// Connects to a registered `MachSurfacePipe` via `bootstrap_look_up`.
// Returns non-zero opaque sender handle (Mach port send right) on success, 0 on error.
uint64_t slat_mach_tx_connect(
    const uint8_t *service_name,
    size_t service_name_len,
    int32_t *out_kr
);

// Creates a Mach port right for `surface_ref` and sends it with frame metadata.
// Returns 0 on success, -1 if null surface, -2 if IOSurfaceCreateMachPort failed,
// -3 if mach_msg failed (`*out_kr` holds the kern_return_t).
int32_t slat_mach_tx_send_iosurface(
    uint64_t tx_handle,
    uint64_t surface_ref,
    uint64_t slat_id,
    uint64_t frame_id,
    uint32_t width,
    uint32_t height,
    uint32_t scale_x100,
    int32_t *out_kr
);

// Returns the underlying Mach send right port name for `tx_handle` (0 on 0).
uint64_t slat_mach_tx_raw_port(uint64_t tx_handle);

// Deallocates the sender's Mach port send right and cached IOSurface port rights. Safe on 0.
void slat_mach_tx_close(uint64_t tx_handle);

// Test helper: creates an in-memory BGRA `IOSurfaceRef` (`+1` retained).
uint64_t slat_mach_test_create_iosurface(int32_t width, int32_t height);

// Duplicates a socket file descriptor with `FD_CLOEXEC` for split reader/writer halves.
// Returns the new fd >= 0 on success, or -1 on error.
int32_t slat_ipc_dup_fd(int32_t fd);
