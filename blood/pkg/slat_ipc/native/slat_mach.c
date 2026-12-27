#include "slat_mach.h"

#include <CoreFoundation/CoreFoundation.h>
#include <IOSurface/IOSurface.h>
#include <errno.h>
#include <fcntl.h>
#include <mach/mach.h>
#include <os/lock.h>
#include <pthread.h>
#include <pthread/qos.h>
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
    mach_port_t latest_port;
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
    os_unfair_lock lock;
    _Atomic size_t slot_count;
    _Atomic uint64_t single_seq;
    _Atomic bool single_active;
    _Atomic uint64_t single_slat_id;
    _Atomic uint64_t single_rev;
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

static void sync_single_slot_locked(slat_mach_pipe_t *pipe) {
    uint64_t seq = atomic_load_explicit(&pipe->single_seq, memory_order_relaxed);
    atomic_store_explicit(&pipe->single_seq, seq + 1, memory_order_release);
    if (pipe->slot_len == 1) {
        atomic_store_explicit(&pipe->single_slat_id, pipe->slots[0].slat_id, memory_order_relaxed);
        atomic_store_explicit(&pipe->single_rev, pipe->slots[0].revision, memory_order_relaxed);
        atomic_store_explicit(&pipe->single_active, true, memory_order_relaxed);
    } else {
        atomic_store_explicit(&pipe->single_active, false, memory_order_relaxed);
    }
    atomic_store_explicit(&pipe->single_seq, seq + 2, memory_order_release);
}

static void process_incoming_frame(
    slat_mach_pipe_t *pipe,
    mach_port_t task_self,
    const slat_mach_frame_msg_t *msg,
    mach_port_t io_port
) {
    if (msg->width == 0 || msg->height == 0 ||
        atomic_load_explicit(&pipe->slot_count, memory_order_relaxed) == 0) {
        (void)mach_port_deallocate(task_self, io_port);
        return;
    }

    mach_port_t old_port = MACH_PORT_NULL;
    bool delivered = false;
    int32_t wake_fd = pipe->wakeup_write_fd;

    os_unfair_lock_lock(&pipe->lock);
    slat_slot_t *slot = find_slot_locked(pipe, msg->slat_id);
    if (slot != NULL) {
        old_port = slot->latest_port;
        slot->latest_port = io_port;
        slot->frame_id = msg->frame_id;
        slot->width = msg->width;
        slot->height = msg->height;
        slot->scale_x100 = msg->scale_x100;
        uint64_t next_rev = slot->revision + 1;
        slot->revision = next_rev;
        slot->has_pending = true;
        if (pipe->slot_len == 1) {
            atomic_store_explicit(&pipe->single_rev, next_rev, memory_order_release);
        }
        delivered = true;
    }
    os_unfair_lock_unlock(&pipe->lock);

    // Wake the consumer immediately after publishing the new Mach port right so
    // any superseded port deallocation overlaps with consumer wakeup, and
    // IOSurfaceLookupFromMachPort runs lazily only for frames actually consumed.
    if (delivered && wake_fd >= 0) {
        uint8_t wake_byte = 1;
        ssize_t n = write(wake_fd, &wake_byte, 1);
        (void)n;
    }

    if (!delivered) {
        (void)mach_port_deallocate(task_self, io_port);
    } else if (old_port != MACH_PORT_NULL) {
        (void)mach_port_deallocate(task_self, old_port);
    }
}

static void *mach_receiver_thread(void *arg) {
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)arg;
    mach_port_t task_self = mach_task_self();
    mach_port_t rcv_port = pipe->port;
    slat_mach_frame_recv_buf_t rx;
    for (;;) {
        if (atomic_load_explicit(&pipe->shutdown_flag, memory_order_acquire)) {
            break;
        }
        rx.msg.header.msgh_bits = 0;
        rx.msg.header.msgh_size = 0;
        kern_return_t kr = mach_msg(
            &rx.msg.header,
            MACH_RCV_MSG,
            0,
            (mach_msg_size_t)sizeof(rx),
            rcv_port,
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
        process_incoming_frame(pipe, task_self, &rx.msg, rx.msg.port_desc.name);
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

    mach_port_limits_t limits = { .mpl_qlimit = 64 };
    (void)mach_port_set_attributes(
        task,
        port,
        MACH_PORT_LIMITS_INFO,
        (mach_port_info_t)&limits,
        MACH_PORT_LIMITS_INFO_COUNT
    );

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
    pipe->lock = OS_UNFAIR_LOCK_INIT;
    atomic_init(&pipe->slot_count, 0);
    atomic_init(&pipe->single_seq, 0);
    atomic_init(&pipe->single_active, false);
    atomic_init(&pipe->single_slat_id, 0);
    atomic_init(&pipe->single_rev, 0);

    pthread_attr_t attr;
    bool attr_ok = (pthread_attr_init(&attr) == 0);
    if (attr_ok) {
        (void)pthread_attr_set_qos_class_np(&attr, QOS_CLASS_USER_INTERACTIVE, 0);
    }
    int create_rc = pthread_create(&pipe->thread, attr_ok ? &attr : NULL, mach_receiver_thread, pipe);
    if (attr_ok) {
        (void)pthread_attr_destroy(&attr);
    }
    if (create_rc != 0) {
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
    mach_port_t task_self = mach_task_self();
    os_unfair_lock_lock(&pipe->lock);
    for (size_t i = 0; i < pipe->slot_len; i++) {
        if (pipe->slots[i].latest_port != MACH_PORT_NULL) {
            (void)mach_port_deallocate(task_self, pipe->slots[i].latest_port);
            pipe->slots[i].latest_port = MACH_PORT_NULL;
        }
    }
    free(pipe->slots);
    pipe->slots = NULL;
    pipe->slot_len = 0;
    pipe->slot_cap = 0;
    atomic_store_explicit(&pipe->slot_count, 0, memory_order_relaxed);
    sync_single_slot_locked(pipe);
    os_unfair_lock_unlock(&pipe->lock);

    free(pipe);
}

int32_t slat_mach_pipe_register_slat(uint64_t handle, uint64_t slat_id) {
    if (handle == 0) {
        return 0;
    }
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)(uintptr_t)handle;
    os_unfair_lock_lock(&pipe->lock);
    slat_slot_t *existing = find_slot_locked(pipe, slat_id);
    if (existing != NULL) {
        os_unfair_lock_unlock(&pipe->lock);
        return 1;
    }
    if (pipe->slot_len == pipe->slot_cap) {
        size_t next_cap = pipe->slot_cap == 0 ? 8 : pipe->slot_cap * 2;
        slat_slot_t *next = (slat_slot_t *)realloc(pipe->slots, next_cap * sizeof(slat_slot_t));
        if (next == NULL) {
            os_unfair_lock_unlock(&pipe->lock);
            return 0;
        }
        pipe->slots = next;
        pipe->slot_cap = next_cap;
    }
    slat_slot_t *slot = &pipe->slots[pipe->slot_len++];
    memset(slot, 0, sizeof(*slot));
    slot->slat_id = slat_id;
    atomic_store_explicit(&pipe->slot_count, pipe->slot_len, memory_order_relaxed);
    sync_single_slot_locked(pipe);
    os_unfair_lock_unlock(&pipe->lock);
    return 1;
}

int32_t slat_mach_pipe_unregister_slat(uint64_t handle, uint64_t slat_id) {
    if (handle == 0) {
        return 0;
    }
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)(uintptr_t)handle;
    mach_port_t to_dealloc = MACH_PORT_NULL;
    int32_t removed = 0;

    os_unfair_lock_lock(&pipe->lock);
    for (size_t i = 0; i < pipe->slot_len; i++) {
        if (pipe->slots[i].slat_id == slat_id) {
            to_dealloc = pipe->slots[i].latest_port;
            pipe->slots[i] = pipe->slots[pipe->slot_len - 1];
            pipe->slot_len -= 1;
            atomic_store_explicit(&pipe->slot_count, pipe->slot_len, memory_order_relaxed);
            sync_single_slot_locked(pipe);
            removed = 1;
            break;
        }
    }
    os_unfair_lock_unlock(&pipe->lock);

    if (to_dealloc != MACH_PORT_NULL) {
        (void)mach_port_deallocate(mach_task_self(), to_dealloc);
    }
    return removed;
}

int32_t slat_mach_pipe_has_slat(uint64_t handle, uint64_t slat_id) {
    if (handle == 0) {
        return 0;
    }
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)(uintptr_t)handle;
    os_unfair_lock_lock(&pipe->lock);
    int32_t found = (find_slot_locked(pipe, slat_id) != NULL) ? 1 : 0;
    os_unfair_lock_unlock(&pipe->lock);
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
    mach_port_t io_port = MACH_PORT_NULL;
    slat_mach_frame_t tmp = {0};

    os_unfair_lock_lock(&pipe->lock);
    slat_slot_t *slot = find_slot_locked(pipe, slat_id);
    if (slot != NULL && slot->has_pending && slot->latest_port != MACH_PORT_NULL) {
        io_port = slot->latest_port;
        tmp.slat_id = slot->slat_id;
        tmp.frame_id = slot->frame_id;
        tmp.revision = slot->revision;
        tmp.width = slot->width;
        tmp.height = slot->height;
        tmp.scale_x100 = slot->scale_x100;
        tmp._pad = 0;
        slot->latest_port = MACH_PORT_NULL;
        slot->has_pending = false;
    }
    os_unfair_lock_unlock(&pipe->lock);

    if (io_port == MACH_PORT_NULL) {
        return 0;
    }
    IOSurfaceRef surface = IOSurfaceLookupFromMachPort(io_port);
    (void)mach_port_deallocate(mach_task_self(), io_port);
    if (surface == NULL) {
        return 0;
    }
    tmp.surface_ref = (uint64_t)(uintptr_t)surface;
    *out_frame = tmp;
    return 1;
}

uint64_t slat_mach_pipe_revision(uint64_t handle, uint64_t slat_id) {
    if (handle == 0) {
        return 0;
    }
    slat_mach_pipe_t *pipe = (slat_mach_pipe_t *)(uintptr_t)handle;
    uint64_t s1 = atomic_load_explicit(&pipe->single_seq, memory_order_acquire);
    if ((s1 & 1u) == 0 &&
        atomic_load_explicit(&pipe->single_active, memory_order_relaxed) &&
        atomic_load_explicit(&pipe->single_slat_id, memory_order_relaxed) == slat_id) {
        uint64_t rev = atomic_load_explicit(&pipe->single_rev, memory_order_acquire);
        uint64_t s2 = atomic_load_explicit(&pipe->single_seq, memory_order_acquire);
        if (s1 == s2) {
            return rev;
        }
    }
    os_unfair_lock_lock(&pipe->lock);
    slat_slot_t *slot = find_slot_locked(pipe, slat_id);
    uint64_t rev = slot != NULL ? slot->revision : 0;
    os_unfair_lock_unlock(&pipe->lock);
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

#define SLAT_TX_PORT_CACHE_CAP 4

typedef struct {
    IOSurfaceID surface_id;
    mach_port_t io_port;
} slat_tx_port_cache_entry_t;

typedef struct {
    mach_port_t remote_port;
    os_unfair_lock lock;
    uint32_t cache_len;
    uint32_t next_evict;
    slat_tx_port_cache_entry_t cache[SLAT_TX_PORT_CACHE_CAP];
} slat_mach_tx_t;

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

    slat_mach_tx_t *tx = (slat_mach_tx_t *)calloc(1, sizeof(slat_mach_tx_t));
    if (tx == NULL) {
        (void)mach_port_deallocate(mach_task_self(), remote_port);
        if (out_kr != NULL) {
            *out_kr = KERN_RESOURCE_SHORTAGE;
        }
        return 0;
    }
    tx->remote_port = remote_port;
    tx->lock = OS_UNFAIR_LOCK_INIT;
    return (uint64_t)(uintptr_t)tx;
}

uint64_t slat_mach_tx_raw_port(uint64_t tx_handle) {
    if (tx_handle == 0) {
        return 0;
    }
    slat_mach_tx_t *tx = (slat_mach_tx_t *)(uintptr_t)tx_handle;
    return (uint64_t)tx->remote_port;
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
    if (tx_handle == 0) {
        if (out_kr != NULL) {
            *out_kr = KERN_INVALID_NAME;
        }
        return -3;
    }
    slat_mach_tx_t *tx = (slat_mach_tx_t *)(uintptr_t)tx_handle;
    mach_port_t remote_port = tx->remote_port;
    if (remote_port == MACH_PORT_NULL) {
        if (out_kr != NULL) {
            *out_kr = KERN_INVALID_NAME;
        }
        return -3;
    }

    IOSurfaceRef surf = (IOSurfaceRef)(uintptr_t)surface_ref;
    IOSurfaceID surf_id = IOSurfaceGetID(surf);

    if (surf_id != 0) {
        mach_port_t evicted_port = MACH_PORT_NULL;
        os_unfair_lock_lock(&tx->lock);
        mach_port_t cached_port = MACH_PORT_NULL;
        for (uint32_t i = 0; i < tx->cache_len; i++) {
            if (tx->cache[i].surface_id == surf_id) {
                cached_port = tx->cache[i].io_port;
                break;
            }
        }
        if (cached_port == MACH_PORT_NULL) {
            cached_port = IOSurfaceCreateMachPort(surf);
            if (cached_port == MACH_PORT_NULL) {
                os_unfair_lock_unlock(&tx->lock);
                return -2;
            }
            if (tx->cache_len < SLAT_TX_PORT_CACHE_CAP) {
                uint32_t idx = tx->cache_len++;
                tx->cache[idx].surface_id = surf_id;
                tx->cache[idx].io_port = cached_port;
            } else {
                uint32_t idx = tx->next_evict;
                tx->next_evict = (idx + 1u) % SLAT_TX_PORT_CACHE_CAP;
                evicted_port = tx->cache[idx].io_port;
                tx->cache[idx].surface_id = surf_id;
                tx->cache[idx].io_port = cached_port;
            }
        }

        slat_mach_frame_msg_t msg = {
            .header = {
                .msgh_bits = MACH_MSGH_BITS_COMPLEX | MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, 0),
                .msgh_size = (mach_msg_size_t)sizeof(msg),
                .msgh_remote_port = remote_port,
                .msgh_local_port = MACH_PORT_NULL,
                .msgh_voucher_port = MACH_PORT_NULL,
                .msgh_id = SLAT_MACH_FRAME_MSG_ID,
            },
            .body = {
                .msgh_descriptor_count = 1,
            },
            .port_desc = {
                .name = cached_port,
                .pad1 = 0,
                .pad2 = 0,
                .disposition = MACH_MSG_TYPE_COPY_SEND,
                .type = MACH_MSG_PORT_DESCRIPTOR,
            },
            .slat_id = slat_id,
            .frame_id = frame_id,
            .width = width,
            .height = height,
            .scale_x100 = scale_x100,
        };

        kern_return_t kr = mach_msg(
            &msg.header,
            MACH_SEND_MSG | MACH_SEND_TIMEOUT | MACH_SEND_OVERRIDE,
            (mach_msg_size_t)sizeof(msg),
            0,
            MACH_PORT_NULL,
            0,
            MACH_PORT_NULL
        );
        os_unfair_lock_unlock(&tx->lock);

        if (evicted_port != MACH_PORT_NULL) {
            (void)mach_port_deallocate(mach_task_self(), evicted_port);
        }
        if (kr == MACH_MSG_SUCCESS) {
            return 0;
        }
        if (kr != MACH_SEND_TIMED_OUT) {
            if (out_kr != NULL) {
                *out_kr = kr;
            }
            return -3;
        }
        // Queue full under burst: fall through to blocking 1000ms MOVE_SEND outside lock.
    }

    mach_port_t io_port = IOSurfaceCreateMachPort(surf);
    if (io_port == MACH_PORT_NULL) {
        return -2;
    }

    slat_mach_frame_msg_t msg = {
        .header = {
            .msgh_bits = MACH_MSGH_BITS_COMPLEX | MACH_MSGH_BITS(MACH_MSG_TYPE_COPY_SEND, 0),
            .msgh_size = (mach_msg_size_t)sizeof(msg),
            .msgh_remote_port = remote_port,
            .msgh_local_port = MACH_PORT_NULL,
            .msgh_voucher_port = MACH_PORT_NULL,
            .msgh_id = SLAT_MACH_FRAME_MSG_ID,
        },
        .body = {
            .msgh_descriptor_count = 1,
        },
        .port_desc = {
            .name = io_port,
            .pad1 = 0,
            .pad2 = 0,
            .disposition = MACH_MSG_TYPE_MOVE_SEND,
            .type = MACH_MSG_PORT_DESCRIPTOR,
        },
        .slat_id = slat_id,
        .frame_id = frame_id,
        .width = width,
        .height = height,
        .scale_x100 = scale_x100,
    };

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
    if (tx_handle == 0) {
        return;
    }
    slat_mach_tx_t *tx = (slat_mach_tx_t *)(uintptr_t)tx_handle;
    mach_port_t task_self = mach_task_self();
    os_unfair_lock_lock(&tx->lock);
    for (uint32_t i = 0; i < tx->cache_len; i++) {
        if (tx->cache[i].io_port != MACH_PORT_NULL) {
            (void)mach_port_deallocate(task_self, tx->cache[i].io_port);
            tx->cache[i].io_port = MACH_PORT_NULL;
        }
    }
    tx->cache_len = 0;
    mach_port_t remote_port = tx->remote_port;
    tx->remote_port = MACH_PORT_NULL;
    os_unfair_lock_unlock(&tx->lock);

    if (remote_port != MACH_PORT_NULL) {
        (void)mach_port_deallocate(task_self, remote_port);
    }
    free(tx);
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
