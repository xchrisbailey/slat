#include "slat_mach.h"

#include <CoreFoundation/CoreFoundation.h>
#include <IOSurface/IOSurface.h>
#include <errno.h>
#include <fcntl.h>
#include <mach/mach.h>
#include <pthread.h>
#include <servers/bootstrap.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define SLAT_BOOTSTRAP_MAX_NAME_LEN 128
#define SLAT_MACH_MAX_TRAILER_SIZE  68
#define SLAT_MIN_FRAME_MSG_SIZE     68

// Fixed-layout Mach complex message matching Rust `crates/slat-ipc/src/mach_rx.rs` byte-for-byte.
typedef struct {
    mach_msg_header_t header;
    mach_msg_body_t body;
    mach_msg_port_descriptor_t port_desc;
    uint64_t slat_id;
    uint64_t frame_id;
    uint32_t width;
    uint32_t height;
    uint32_t scale_x100;
} slat_mach_frame_msg_t;

typedef struct {
    slat_mach_frame_msg_t msg;
    uint8_t trailer[SLAT_MACH_MAX_TRAILER_SIZE];
} slat_mach_frame_recv_buf_t;

static_assert(sizeof(mach_msg_header_t) == 24, "mach_msg_header_t must be 24 bytes");
static_assert(sizeof(mach_msg_body_t) == 4, "mach_msg_body_t must be 4 bytes");
static_assert(sizeof(mach_msg_port_descriptor_t) == 12, "mach_msg_port_descriptor_t must be 12 bytes");
static_assert(sizeof(slat_mach_frame_msg_t) == 72, "slat_mach_frame_msg_t must be 72 bytes");
static_assert(offsetof(slat_mach_frame_msg_t, body) == 24, "body offset must be 24");
static_assert(offsetof(slat_mach_frame_msg_t, port_desc) == 28, "port_desc offset must be 28");
static_assert(offsetof(slat_mach_frame_msg_t, slat_id) == 40, "slat_id offset must be 40");
static_assert(offsetof(slat_mach_frame_msg_t, frame_id) == 48, "frame_id offset must be 48");
static_assert(offsetof(slat_mach_frame_msg_t, width) == 56, "width offset must be 56");
static_assert(offsetof(slat_mach_frame_msg_t, height) == 60, "height offset must be 60");
static_assert(offsetof(slat_mach_frame_msg_t, scale_x100) == 64, "scale_x100 offset must be 64");

typedef struct {
    uint64_t slat_id;
    IOSurfaceRef latest_surface;
    uint64_t frame_id;
    uint64_t revision;
    uint32_t width;
    uint32_t height;
    uint32_t scale_x100;
    bool has_pending;
} slat_slot_t;

typedef struct {
    mach_port_t port;
    int32_t wakeup_write_fd;
    atomic_bool shutdown_flag;
    pthread_t thread;
    bool thread_started;
    pthread_mutex_t mu;
    slat_slot_t *slots;
    size_t slot_len;
    size_t slot_cap;
} slat_mach_pipe_t;

static _Atomic uint64_t g_next_service_nonce = 1;

static void destroy_recv_port(mach_port_t task, mach_port_t port, bool has_send_right) {
    if (port == MACH_PORT_NULL) {
        return;
    }
    if (has_send_right) {
        (void)mach_port_destruct(task, port, -1, 0);
    } else {
        (void)mach_port_destruct(task, port, 0, 0);
    }
}

static kern_return_t register_bootstrap_service(const char *service_name, mach_port_t port) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    return bootstrap_register(bootstrap_port, (char *)service_name, port);
#pragma clang diagnostic pop
}

static slat_slot_t *find_slot_locked(slat_mach_pipe_t *pipe, uint64_t slat_id) {
    for (size_t i = 0; i < pipe->slot_len; i++) {
        if (pipe->slots[i].slat_id == slat_id) {
            return &pipe->slots[i];
        }
    }
    return NULL;
}

static void process_incoming_frame(slat_mach_pipe_t *pipe, const slat_mach_frame_msg_t *msg, mach_port_t io_port) {
    if (msg->width == 0 || msg->height == 0) {
        (void)mach_port_deallocate(mach_task_self(), io_port);
        return;
    }

    pthread_mutex_lock(&pipe->mu);
    bool registered = (find_slot_locked(pipe, msg->slat_id) != NULL);
    pthread_mutex_unlock(&pipe->mu);

    if (!registered) {
        (void)mach_port_deallocate(mach_task_self(), io_port);
        return;
    }

    IOSurfaceRef surface = IOSurfaceLookupFromMachPort(io_port);
    (void)mach_port_deallocate(mach_task_self(), io_port);
    if (surface == NULL) {
        return;
    }

    IOSurfaceRef old_surface = NULL;
    bool delivered = false;

    pthread_mutex_lock(&pipe->mu);
    slat_slot_t *slot = find_slot_locked(pipe, msg->slat_id);
    if (slot != NULL) {
        old_surface = slot->latest_surface;
        slot->latest_surface = surface;
        slot->frame_id = msg->frame_id;
        slot->width = msg->width;
        slot->height = msg->height;
        slot->scale_x100 = msg->scale_x100;
        slot->revision += 1;
        slot->has_pending = true;
        delivered = true;
    }
    pthread_mutex_unlock(&pipe->mu);

    if (old_surface != NULL) {
        CFRelease(old_surface);
    }
    if (!delivered) {
        CFRelease(surface);
        return;
    }

    if (pipe->wakeup_write_fd >= 0) {
        uint8_t wake_byte = 1;
        ssize_t n = write(pipe->wakeup_write_fd, &wake_byte, 1);
        (void)n;
    }
}

static void *mach_receiver_thread(void *arg) {
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)arg;
    for (;;) {
        if (atomic_load_explicit(&pipe->shutdown_flag, memory_order_acquire)) {
            break;
        }
        slat_mach_frame_recv_buf_t rx;
        memset(&rx, 0, sizeof(rx));
        kern_return_t kr = mach_msg(
            &rx.msg.header,
            MACH_RCV_MSG,
            0,
            (mach_msg_size_t)sizeof(rx),
            pipe->port,
            MACH_MSG_TIMEOUT_NONE,
            MACH_PORT_NULL
        );
        if (kr == MACH_RCV_INTERRUPTED) {
            continue;
        }
        if (kr != MACH_MSG_SUCCESS) {
            break;
        }

        bool is_complex = (rx.msg.header.msgh_bits & MACH_MSGH_BITS_COMPLEX) != 0;
        if (rx.msg.header.msgh_id == SLAT_MACH_SHUTDOWN_MSG_ID && !is_complex) {
            break;
        }
        if (!is_complex || rx.msg.header.msgh_size < SLAT_MIN_FRAME_MSG_SIZE) {
            continue;
        }
        if (rx.msg.body.msgh_descriptor_count == 0) {
            continue;
        }
        if (rx.msg.port_desc.type != MACH_MSG_PORT_DESCRIPTOR || rx.msg.port_desc.name == MACH_PORT_NULL) {
            continue;
        }
        process_incoming_frame(pipe, &rx.msg, rx.msg.port_desc.name);
    }
    return NULL;
}

static void send_shutdown_wake(mach_port_t port) {
    mach_msg_header_t hdr;
    memset(&hdr, 0, sizeof(hdr));
    hdr.msgh_bits = MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, 0);
    hdr.msgh_size = (mach_msg_size_t)sizeof(hdr);
    hdr.msgh_remote_port = port;
    hdr.msgh_local_port = MACH_PORT_NULL;
    hdr.msgh_id = SLAT_MACH_SHUTDOWN_MSG_ID;
    (void)mach_msg(
        &hdr,
        MACH_SEND_MSG | MACH_SEND_TIMEOUT,
        (mach_msg_size_t)sizeof(hdr),
        0,
        MACH_PORT_NULL,
        250,
        MACH_PORT_NULL
    );
}

uint64_t slat_mach_pipe_open(
    int32_t wakeup_write_fd,
    uint8_t *out_name,
    size_t out_name_cap,
    uint64_t *out_name_len,
    int32_t *out_kr
) {
    if (out_kr != NULL) {
        *out_kr = KERN_SUCCESS;
    }
    if (out_name_len != NULL) {
        *out_name_len = 0;
    }

    uint64_t nonce = atomic_fetch_add_explicit(&g_next_service_nonce, 1, memory_order_relaxed);
    char service_name[SLAT_BOOTSTRAP_MAX_NAME_LEN];
    int written = snprintf(
        service_name,
        sizeof(service_name),
        "dev.slat.frames.%d.%llu",
        (int)getpid(),
        (unsigned long long)nonce
    );
    if (written <= 0 || (size_t)written >= sizeof(service_name)) {
        if (out_kr != NULL) {
            *out_kr = KERN_INVALID_ARGUMENT;
        }
        return 0;
    }

    mach_port_t task = mach_task_self();
    mach_port_t port = MACH_PORT_NULL;
    kern_return_t kr = mach_port_allocate(task, MACH_PORT_RIGHT_RECEIVE, &port);
    if (kr != KERN_SUCCESS) {
        if (out_kr != NULL) {
            *out_kr = kr;
        }
        return 0;
    }

    kr = mach_port_insert_right(task, port, port, MACH_MSG_TYPE_MAKE_SEND);
    if (kr != KERN_SUCCESS) {
        destroy_recv_port(task, port, false);
        if (out_kr != NULL) {
            *out_kr = kr;
        }
        return 0;
    }

    kr = register_bootstrap_service(service_name, port);
    if (kr != KERN_SUCCESS) {
        destroy_recv_port(task, port, true);
        if (out_kr != NULL) {
            *out_kr = kr;
        }
        return 0;
    }

    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)calloc(1, sizeof(slat_mach_pipe_t));
    if (pipe == NULL) {
        destroy_recv_port(task, port, true);
        if (out_kr != NULL) {
            *out_kr = KERN_RESOURCE_SHORTAGE;
        }
        return 0;
    }

    pipe->port = port;
    pipe->wakeup_write_fd = wakeup_write_fd;
    atomic_init(&pipe->shutdown_flag, false);
    if (pthread_mutex_init(&pipe->mu, NULL) != 0) {
        free(pipe);
        destroy_recv_port(task, port, true);
        if (out_kr != NULL) {
            *out_kr = KERN_FAILURE;
        }
        return 0;
    }

    if (pthread_create(&pipe->thread, NULL, mach_receiver_thread, pipe) != 0) {
        pthread_mutex_destroy(&pipe->mu);
        free(pipe);
        destroy_recv_port(task, port, true);
        if (out_kr != NULL) {
            *out_kr = KERN_FAILURE;
        }
        return 0;
    }
    pipe->thread_started = true;

    size_t name_len = (size_t)written;
    if (out_name != NULL && out_name_cap > 0) {
        size_t copy_len = name_len < out_name_cap ? name_len : out_name_cap;
        memcpy(out_name, service_name, copy_len);
        if (out_name_len != NULL) {
            *out_name_len = (uint64_t)copy_len;
        }
    }

    return (uint64_t)(uintptr_t)pipe;
}

void slat_mach_pipe_close(uint64_t handle) {
    if (handle == 0) {
        return;
    }
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)(uintptr_t)handle;
    bool was_shut_down = atomic_exchange_explicit(&pipe->shutdown_flag, true, memory_order_acq_rel);
    if (!was_shut_down) {
        send_shutdown_wake(pipe->port);
    }
    if (pipe->thread_started) {
        (void)pthread_join(pipe->thread, NULL);
        pipe->thread_started = false;
    }
    if (pipe->port != MACH_PORT_NULL) {
        destroy_recv_port(mach_task_self(), pipe->port, true);
        pipe->port = MACH_PORT_NULL;
    }
    pthread_mutex_lock(&pipe->mu);
    for (size_t i = 0; i < pipe->slot_len; i++) {
        if (pipe->slots[i].latest_surface != NULL) {
            CFRelease(pipe->slots[i].latest_surface);
            pipe->slots[i].latest_surface = NULL;
        }
    }
    free(pipe->slots);
    pipe->slots = NULL;
    pipe->slot_len = 0;
    pipe->slot_cap = 0;
    pthread_mutex_unlock(&pipe->mu);

    pthread_mutex_destroy(&pipe->mu);
    free(pipe);
}

int32_t slat_mach_pipe_register_slat(uint64_t handle, uint64_t slat_id) {
    if (handle == 0) {
        return 0;
    }
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)(uintptr_t)handle;
    pthread_mutex_lock(&pipe->mu);
    slat_slot_t *existing = find_slot_locked(pipe, slat_id);
    if (existing != NULL) {
        pthread_mutex_unlock(&pipe->mu);
        return 1;
    }
    if (pipe->slot_len == pipe->slot_cap) {
        size_t next_cap = pipe->slot_cap == 0 ? 8 : pipe->slot_cap * 2;
        slat_slot_t *next = (slat_slot_t *)realloc(pipe->slots, next_cap * sizeof(slat_slot_t));
        if (next == NULL) {
            pthread_mutex_unlock(&pipe->mu);
            return 0;
        }
        pipe->slots = next;
        pipe->slot_cap = next_cap;
    }
    slat_slot_t *slot = &pipe->slots[pipe->slot_len++];
    memset(slot, 0, sizeof(*slot));
    slot->slat_id = slat_id;
    pthread_mutex_unlock(&pipe->mu);
    return 1;
}

int32_t slat_mach_pipe_unregister_slat(uint64_t handle, uint64_t slat_id) {
    if (handle == 0) {
        return 0;
    }
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)(uintptr_t)handle;
    IOSurfaceRef to_release = NULL;
    int32_t removed = 0;

    pthread_mutex_lock(&pipe->mu);
    for (size_t i = 0; i < pipe->slot_len; i++) {
        if (pipe->slots[i].slat_id == slat_id) {
            to_release = pipe->slots[i].latest_surface;
            pipe->slots[i] = pipe->slots[pipe->slot_len - 1];
            pipe->slot_len -= 1;
            removed = 1;
            break;
        }
    }
    pthread_mutex_unlock(&pipe->mu);

    if (to_release != NULL) {
        CFRelease(to_release);
    }
    return removed;
}

int32_t slat_mach_pipe_has_slat(uint64_t handle, uint64_t slat_id) {
    if (handle == 0) {
        return 0;
    }
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)(uintptr_t)handle;
    pthread_mutex_lock(&pipe->mu);
    int32_t found = (find_slot_locked(pipe, slat_id) != NULL) ? 1 : 0;
    pthread_mutex_unlock(&pipe->mu);
    return found;
}

int32_t slat_mach_pipe_take_latest(
    uint64_t handle,
    uint64_t slat_id,
    slat_mach_frame_t *out_frame
) {
    if (handle == 0 || out_frame == NULL) {
        return 0;
    }
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)(uintptr_t)handle;
    int32_t got = 0;

    pthread_mutex_lock(&pipe->mu);
    slat_slot_t *slot = find_slot_locked(pipe, slat_id);
    if (slot != NULL && slot->has_pending && slot->latest_surface != NULL) {
        out_frame->surface_ref = (uint64_t)(uintptr_t)slot->latest_surface;
        out_frame->slat_id = slot->slat_id;
        out_frame->frame_id = slot->frame_id;
        out_frame->revision = slot->revision;
        out_frame->width = slot->width;
        out_frame->height = slot->height;
        out_frame->scale_x100 = slot->scale_x100;
        out_frame->_pad = 0;
        slot->latest_surface = NULL;
        slot->has_pending = false;
        got = 1;
    }
    pthread_mutex_unlock(&pipe->mu);
    return got;
}

uint64_t slat_mach_pipe_revision(uint64_t handle, uint64_t slat_id) {
    if (handle == 0) {
        return 0;
    }
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)(uintptr_t)handle;
    pthread_mutex_lock(&pipe->mu);
    slat_slot_t *slot = find_slot_locked(pipe, slat_id);
    uint64_t rev = slot != NULL ? slot->revision : 0;
    pthread_mutex_unlock(&pipe->mu);
    return rev;
}

void slat_mach_surface_release(uint64_t surface_ref) {
    if (surface_ref != 0) {
        CFRelease((CFTypeRef)(uintptr_t)surface_ref);
    }
}

uint32_t slat_mach_surface_width(uint64_t surface_ref) {
    if (surface_ref == 0) {
        return 0;
    }
    return (uint32_t)IOSurfaceGetWidth((IOSurfaceRef)(uintptr_t)surface_ref);
}

uint32_t slat_mach_surface_height(uint64_t surface_ref) {
    if (surface_ref == 0) {
        return 0;
    }
    return (uint32_t)IOSurfaceGetHeight((IOSurfaceRef)(uintptr_t)surface_ref);
}

uint64_t slat_mach_tx_connect(
    const uint8_t *service_name,
    size_t service_name_len,
    int32_t *out_kr
) {
    if (out_kr != NULL) {
        *out_kr = KERN_SUCCESS;
    }
    if (service_name == NULL || service_name_len == 0 || service_name_len >= SLAT_BOOTSTRAP_MAX_NAME_LEN) {
        if (out_kr != NULL) {
            *out_kr = KERN_INVALID_ARGUMENT;
        }
        return 0;
    }
    char c_name[SLAT_BOOTSTRAP_MAX_NAME_LEN];
    for (size_t i = 0; i < service_name_len; i++) {
        if (service_name[i] == 0) {
            if (out_kr != NULL) {
                *out_kr = KERN_INVALID_ARGUMENT;
            }
            return 0;
        }
        c_name[i] = (char)service_name[i];
    }
    c_name[service_name_len] = '\0';

    mach_port_t remote_port = MACH_PORT_NULL;
    kern_return_t kr = bootstrap_look_up(bootstrap_port, c_name, &remote_port);
    if (kr != KERN_SUCCESS || remote_port == MACH_PORT_NULL) {
        if (out_kr != NULL) {
            *out_kr = kr;
        }
        return 0;
    }
    return (uint64_t)remote_port;
}

int32_t slat_mach_tx_send_iosurface(
    uint64_t tx_handle,
    uint64_t surface_ref,
    uint64_t slat_id,
    uint64_t frame_id,
    uint32_t width,
    uint32_t height,
    uint32_t scale_x100,
    int32_t *out_kr
) {
    if (out_kr != NULL) {
        *out_kr = KERN_SUCCESS;
    }
    if (surface_ref == 0) {
        return -1;
    }
    mach_port_t remote_port = (mach_port_t)tx_handle;
    if (remote_port == MACH_PORT_NULL) {
        if (out_kr != NULL) {
            *out_kr = KERN_INVALID_NAME;
        }
        return -3;
    }

    mach_port_t io_port = IOSurfaceCreateMachPort((IOSurfaceRef)(uintptr_t)surface_ref);
    if (io_port == MACH_PORT_NULL) {
        return -2;
    }

    slat_mach_frame_msg_t msg;
    memset(&msg, 0, sizeof(msg));
    msg.header.msgh_bits = MACH_MSGH_BITS_COMPLEX | MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, 0);
    msg.header.msgh_size = (mach_msg_size_t)sizeof(msg);
    msg.header.msgh_remote_port = remote_port;
    msg.header.msgh_local_port = MACH_PORT_NULL;
    msg.header.msgh_voucher_port = MACH_PORT_NULL;
    msg.header.msgh_id = SLAT_MACH_FRAME_MSG_ID;
    msg.body.msgh_descriptor_count = 1;
    msg.port_desc.name = io_port;
    msg.port_desc.pad1 = 0;
    msg.port_desc.pad2 = 0;
    msg.port_desc.disposition = MACH_MSG_TYPE_MOVE_SEND;
    msg.port_desc.type = MACH_MSG_PORT_DESCRIPTOR;
    msg.slat_id = slat_id;
    msg.frame_id = frame_id;
    msg.width = width;
    msg.height = height;
    msg.scale_x100 = scale_x100;

    kern_return_t kr = mach_msg(
        &msg.header,
        MACH_SEND_MSG | MACH_SEND_TIMEOUT,
        (mach_msg_size_t)sizeof(msg),
        0,
        MACH_PORT_NULL,
        1000,
        MACH_PORT_NULL
    );
    if (kr != MACH_MSG_SUCCESS) {
        // MACH_MSG_TYPE_MOVE_SEND only consumes io_port on MACH_MSG_SUCCESS.
        (void)mach_port_deallocate(mach_task_self(), io_port);
        if (out_kr != NULL) {
            *out_kr = kr;
        }
        return -3;
    }
    return 0;
}

void slat_mach_tx_close(uint64_t tx_handle) {
    mach_port_t remote_port = (mach_port_t)tx_handle;
    if (remote_port != MACH_PORT_NULL) {
        (void)mach_port_deallocate(mach_task_self(), remote_port);
    }
}

uint64_t slat_mach_test_create_iosurface(int32_t width, int32_t height) {
    if (width <= 0 || height <= 0) {
        return 0;
    }
    int32_t bpe = 4;
    int32_t bpr = width * bpe;
    int32_t alloc_size = bpr * height;
    int32_t pixel_format = (int32_t)(('B' << 24) | ('G' << 16) | ('R' << 8) | 'A');

    const void *keys[6] = {
        kIOSurfaceWidth,
        kIOSurfaceHeight,
        kIOSurfaceBytesPerElement,
        kIOSurfaceBytesPerRow,
        kIOSurfaceAllocSize,
        kIOSurfacePixelFormat,
    };
    int32_t vals[6] = { width, height, bpe, bpr, alloc_size, pixel_format };
    CFNumberRef nums[6];
    for (int i = 0; i < 6; i++) {
        nums[i] = CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt32Type, &vals[i]);
    }
    CFDictionaryRef dict = CFDictionaryCreate(
        kCFAllocatorDefault,
        keys,
        (const void **)nums,
        6,
        &kCFTypeDictionaryKeyCallBacks,
        &kCFTypeDictionaryValueCallBacks
    );
    IOSurfaceRef surface = IOSurfaceCreate(dict);
    CFRelease(dict);
    for (int i = 0; i < 6; i++) {
        CFRelease(nums[i]);
    }
    return (uint64_t)(uintptr_t)surface;
}

int32_t slat_ipc_dup_fd(int32_t fd) {
    if (fd < 0) {
        return -1;
    }
    int duped = fcntl(fd, F_DUPFD_CLOEXEC, 0);
    if (duped < 0) {
        return -1;
    }
    return (int32_t)duped;
}
