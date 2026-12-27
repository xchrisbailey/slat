#import <AppKit/AppKit.h>
#import <CoreFoundation/CoreFoundation.h>
#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>

#define CEF_API_VERSION 15800

#include "cef_capi_shim.h"

#include "include/cef_api_hash.h"
#include "include/cef_application_mac.h"
#include "include/capi/cef_app_capi.h"
#include "include/capi/cef_browser_capi.h"
#include "include/capi/cef_browser_process_handler_capi.h"
#include "include/capi/cef_client_capi.h"
#include "include/capi/cef_command_line_capi.h"
#include "include/capi/cef_context_menu_handler_capi.h"
#include "include/capi/cef_devtools_message_observer_capi.h"
#include "include/capi/cef_display_handler_capi.h"
#include "include/capi/cef_download_handler_capi.h"
#include "include/capi/cef_download_item_capi.h"
#include "include/capi/cef_find_handler_capi.h"
#include "include/capi/cef_frame_capi.h"
#include "include/capi/cef_life_span_handler_capi.h"
#include "include/capi/cef_load_handler_capi.h"
#include "include/capi/cef_menu_model_capi.h"
#include "include/capi/cef_preference_capi.h"
#include "include/capi/cef_process_message_capi.h"
#include "include/capi/cef_registration_capi.h"
#include "include/capi/cef_render_handler_capi.h"
#include "include/capi/cef_request_capi.h"
#include "include/capi/cef_request_context_capi.h"
#include "include/capi/cef_request_context_handler_capi.h"
#include "include/capi/cef_request_handler_capi.h"
#include "include/capi/cef_resource_request_handler_capi.h"
#include "include/capi/cef_task_capi.h"
#include "include/capi/cef_values_capi.h"

#include <arpa/inet.h>
#include <crt_externs.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <mach-o/dyld.h>
#include <math.h>
#include <netinet/in.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>

// ---------------------------------------------------------------------------
// Objective-C NSApplication subclass implementing CefAppProtocol
// ---------------------------------------------------------------------------

@interface SlatNsApplication : NSApplication <CefAppProtocol> {
    BOOL _handlingSendEvent;
}
@end

@implementation SlatNsApplication

- (BOOL)isHandlingSendEvent {
    return _handlingSendEvent;
}

- (void)setHandlingSendEvent:(BOOL)handlingSendEvent {
    _handlingSendEvent = handlingSendEvent;
}

- (void)sendEvent:(NSEvent *)event {
    BOOL prev = _handlingSendEvent;
    _handlingSendEvent = YES;
    [super sendEvent:event];
    _handlingSendEvent = prev;
}

@end

// ---------------------------------------------------------------------------
// Dynamic CEF 158.0.7 C-API Function Table
// ---------------------------------------------------------------------------

typedef const char *(*pfn_cef_api_hash)(int, int);
typedef int (*pfn_cef_execute_process)(const cef_main_args_t *, cef_app_t *, void *);
typedef int (*pfn_cef_initialize)(
    const cef_main_args_t *,
    const cef_settings_t *,
    cef_app_t *,
    void *
);
typedef void (*pfn_cef_do_message_loop_work)(void);
typedef void (*pfn_cef_run_message_loop)(void);
typedef void (*pfn_cef_quit_message_loop)(void);
typedef void (*pfn_cef_shutdown)(void);
typedef int (*pfn_cef_post_task)(cef_thread_id_t, cef_task_t *);
typedef cef_browser_t *(*pfn_cef_browser_host_create_browser_sync)(
    const cef_window_info_t *,
    cef_client_t *,
    const cef_string_t *,
    const cef_browser_settings_t *,
    cef_dictionary_value_t *,
    cef_request_context_t *
);
typedef cef_request_context_t *(*pfn_cef_request_context_get_global_context)(void);
typedef cef_request_context_t *(*pfn_cef_request_context_create_context)(
    const cef_request_context_settings_t *,
    cef_request_context_handler_t *
);
typedef cef_value_t *(*pfn_cef_value_create)(void);
typedef cef_process_message_t *(*pfn_cef_process_message_create)(const cef_string_t *);
typedef int (*pfn_cef_string_utf8_to_utf16)(const char *, size_t, cef_string_utf16_t *);
typedef int (*pfn_cef_string_utf16_to_utf8)(const char16_t *, size_t, cef_string_utf8_t *);
typedef void (*pfn_cef_string_utf16_clear)(cef_string_utf16_t *);
typedef void (*pfn_cef_string_utf8_clear)(cef_string_utf8_t *);
typedef void (*pfn_cef_string_userfree_utf16_free)(cef_string_userfree_utf16_t);
typedef void *(*pfn_cef_sandbox_initialize)(int, char **);
typedef void (*pfn_cef_sandbox_destroy)(void *);

typedef struct {
    void *dl_handle;
    pfn_cef_api_hash api_hash;
    pfn_cef_execute_process execute_process;
    pfn_cef_initialize initialize;
    pfn_cef_do_message_loop_work do_message_loop_work;
    pfn_cef_run_message_loop run_message_loop;
    pfn_cef_quit_message_loop quit_message_loop;
    pfn_cef_shutdown shutdown;
    pfn_cef_post_task post_task;
    pfn_cef_browser_host_create_browser_sync create_browser_sync;
    pfn_cef_request_context_get_global_context get_global_context;
    pfn_cef_request_context_create_context create_context;
    pfn_cef_value_create value_create;
    pfn_cef_process_message_create process_message_create;
    pfn_cef_string_utf8_to_utf16 utf8_to_utf16;
    pfn_cef_string_utf16_to_utf8 utf16_to_utf8;
    pfn_cef_string_utf16_clear utf16_clear;
    pfn_cef_string_utf8_clear utf8_clear;
    pfn_cef_string_userfree_utf16_free userfree_utf16_free;
} slat_cef_api_t;

static slat_cef_api_t g_cef = {0};

#define CEF_ADDREF(obj)                                      \
    do {                                                     \
        if ((obj) != NULL && (obj)->base.add_ref != NULL) {  \
            (obj)->base.add_ref(&(obj)->base);               \
        }                                                    \
    } while (0)

#define CEF_RELEASE(obj)                                     \
    do {                                                     \
        if ((obj) != NULL && (obj)->base.release != NULL) {  \
            (obj)->base.release(&(obj)->base);               \
        }                                                    \
    } while (0)

#define CEF_RELEASE_BASE(base_ptr)                           \
    do {                                                     \
        if ((base_ptr) != NULL && (base_ptr)->release != NULL) { \
            (base_ptr)->release((base_ptr));                 \
        }                                                    \
    } while (0)

// ---------------------------------------------------------------------------
// String helpers (UTF-8 <-> CEF UTF-16)
// ---------------------------------------------------------------------------

static char *dup_bytes_cstr(const uint8_t *buf, size_t len) {
    char *out = (char *)malloc(len + 1);
    if (out == NULL) {
        return NULL;
    }
    if (len > 0 && buf != NULL) {
        memcpy(out, buf, len);
    }
    out[len] = '\0';
    return out;
}

static void cef_str_set_bytes(cef_string_t *dst, const uint8_t *src, size_t len) {
    memset(dst, 0, sizeof(*dst));
    if (src != NULL && len > 0 && g_cef.utf8_to_utf16 != NULL) {
        g_cef.utf8_to_utf16((const char *)src, len, dst);
    }
}

static void cef_str_set_cstr(cef_string_t *dst, const char *src) {
    memset(dst, 0, sizeof(*dst));
    if (src != NULL && src[0] != '\0' && g_cef.utf8_to_utf16 != NULL) {
        g_cef.utf8_to_utf16(src, strlen(src), dst);
    }
}

static void cef_str_clear_safe(cef_string_t *s) {
    if (s != NULL && g_cef.utf16_clear != NULL) {
        g_cef.utf16_clear(s);
    }
}

static uint8_t *utf8_copy_from_cef_str(const cef_string_t *src, size_t *out_len) {
    if (out_len != NULL) {
        *out_len = 0;
    }
    if (src == NULL || src->str == NULL || src->length == 0 || g_cef.utf16_to_utf8 == NULL) {
        return NULL;
    }
    cef_string_utf8_t tmp = {0};
    if (g_cef.utf16_to_utf8(src->str, src->length, &tmp) == 0 || tmp.str == NULL) {
        if (g_cef.utf8_clear != NULL) {
            g_cef.utf8_clear(&tmp);
        }
        return NULL;
    }
    uint8_t *copy = (uint8_t *)malloc(tmp.length + 1);
    if (copy != NULL) {
        memcpy(copy, tmp.str, tmp.length);
        copy[tmp.length] = '\0';
        if (out_len != NULL) {
            *out_len = tmp.length;
        }
    }
    if (g_cef.utf8_clear != NULL) {
        g_cef.utf8_clear(&tmp);
    }
    return copy;
}

static uint8_t *utf8_copy_from_userfree(cef_string_userfree_t uf, size_t *out_len) {
    uint8_t *res = utf8_copy_from_cef_str(uf, out_len);
    if (uf != NULL && g_cef.userfree_utf16_free != NULL) {
        g_cef.userfree_utf16_free(uf);
    }
    return res;
}

// ---------------------------------------------------------------------------
// Thread-safe Event Queue (CEF callbacks -> Blood main loop)
// ---------------------------------------------------------------------------

#define SLAT_EV_MAX_SLOTS 5

typedef struct slat_ev_node_s {
    slat_cef_event_t ev;
    uint8_t *slots[SLAT_EV_MAX_SLOTS];
    size_t slot_lens[SLAT_EV_MAX_SLOTS];
    struct slat_ev_node_s *next;
} slat_ev_node_t;

static pthread_mutex_t g_ev_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_ev_cv = PTHREAD_COND_INITIALIZER;
static slat_ev_node_t *g_ev_head = NULL;
static slat_ev_node_t *g_ev_tail = NULL;
static bool g_ev_woken = false;
static slat_ev_node_t *g_current_ev = NULL;

static void free_ev_node(slat_ev_node_t *node) {
    if (node == NULL) {
        return;
    }
    for (int i = 0; i < SLAT_EV_MAX_SLOTS; i++) {
        free(node->slots[i]);
    }
    free(node);
}

static slat_ev_node_t *alloc_ev_node(int32_t kind, uint64_t slat_id) {
    slat_ev_node_t *node = (slat_ev_node_t *)calloc(1, sizeof(slat_ev_node_t));
    if (node != NULL) {
        node->ev.kind = kind;
        node->ev.slat_id = slat_id;
    }
    return node;
}

static void ev_set_slot_owned(slat_ev_node_t *node, int idx, uint8_t *data, size_t len) {
    if (node == NULL || idx < 0 || idx >= SLAT_EV_MAX_SLOTS) {
        free(data);
        return;
    }
    free(node->slots[idx]);
    node->slots[idx] = data;
    node->slot_lens[idx] = data != NULL ? len : 0;
    uint64_t l64 = (uint64_t)(data != NULL ? len : 0);
    switch (idx) {
        case 0: node->ev.len0 = l64; break;
        case 1: node->ev.len1 = l64; break;
        case 2: node->ev.len2 = l64; break;
        case 3: node->ev.len3 = l64; break;
        case 4: node->ev.len4 = l64; break;
        default: break;
    }
}

static void ev_set_slot_copy(slat_ev_node_t *node, int idx, const void *data, size_t len) {
    if (data == NULL || len == 0) {
        ev_set_slot_owned(node, idx, NULL, 0);
        return;
    }
    uint8_t *copy = (uint8_t *)malloc(len + 1);
    if (copy == NULL) {
        return;
    }
    memcpy(copy, data, len);
    copy[len] = '\0';
    ev_set_slot_owned(node, idx, copy, len);
}

static void push_ev_node(slat_ev_node_t *node) {
    if (node == NULL) {
        return;
    }
    pthread_mutex_lock(&g_ev_mu);
    if (g_ev_tail == NULL) {
        g_ev_head = node;
        g_ev_tail = node;
    } else {
        g_ev_tail->next = node;
        g_ev_tail = node;
    }
    g_ev_woken = true;
    pthread_cond_signal(&g_ev_cv);
    pthread_mutex_unlock(&g_ev_mu);
}

int32_t slat_cef_poll_event(slat_cef_event_t *out_ev) {
    free_ev_node(g_current_ev);
    g_current_ev = NULL;

    pthread_mutex_lock(&g_ev_mu);
    slat_ev_node_t *node = g_ev_head;
    if (node != NULL) {
        g_ev_head = node->next;
        if (g_ev_head == NULL) {
            g_ev_tail = NULL;
        }
        node->next = NULL;
    }
    pthread_mutex_unlock(&g_ev_mu);

    if (node == NULL) {
        if (out_ev != NULL) {
            memset(out_ev, 0, sizeof(*out_ev));
        }
        return 0;
    }

    g_current_ev = node;
    if (out_ev != NULL) {
        *out_ev = node->ev;
    }
    return 1;
}

uint64_t slat_cef_event_copy_bytes(int32_t slot, uint8_t *out_buf, size_t out_cap) {
    if (g_current_ev == NULL || slot < 0 || slot >= SLAT_EV_MAX_SLOTS) {
        return 0;
    }
    uint8_t *src = g_current_ev->slots[slot];
    size_t len = g_current_ev->slot_lens[slot];
    if (src == NULL || len == 0 || out_buf == NULL || out_cap == 0) {
        return 0;
    }
    size_t n = len < out_cap ? len : out_cap;
    memcpy(out_buf, src, n);
    return (uint64_t)n;
}

void slat_cef_wait_events_timeout_ms(int32_t timeout_ms) {
    if (timeout_ms <= 0) {
        return;
    }
    pthread_mutex_lock(&g_ev_mu);
    if (g_ev_head == NULL && !g_ev_woken) {
        struct timeval tv;
        gettimeofday(&tv, NULL);
        struct timespec ts;
        int64_t total_ns = (int64_t)tv.tv_usec * 1000LL + (int64_t)timeout_ms * 1000000LL;
        ts.tv_sec = tv.tv_sec + (time_t)(total_ns / 1000000000LL);
        ts.tv_nsec = (long)(total_ns % 1000000000LL);
        (void)pthread_cond_timedwait(&g_ev_cv, &g_ev_mu, &ts);
    }
    g_ev_woken = false;
    pthread_mutex_unlock(&g_ev_mu);
}

void slat_cef_wake_event_loop(void) {
    pthread_mutex_lock(&g_ev_mu);
    g_ev_woken = true;
    pthread_cond_signal(&g_ev_cv);
    pthread_mutex_unlock(&g_ev_mu);
}

void slat_cef_surface_release(uint64_t surface_ref) {
    if (surface_ref != 0) {
        CFRelease((CFTypeRef)(uintptr_t)surface_ref);
    }
}

// ---------------------------------------------------------------------------
// Engine Runtime State (Mutex-protected for cross-thread access from TID_IO)
// ---------------------------------------------------------------------------

typedef enum {
    SLAT_PREF_BOOL = 0,
    SLAT_PREF_INT = 1,
    SLAT_PREF_STR = 2,
} slat_pref_kind_t;

typedef struct {
    char *name;
    slat_pref_kind_t kind;
    int32_t int_val;
    char *str_val;
} slat_pref_entry_t;

typedef struct {
    uint64_t slat_id;
    float width_pt;
    float height_pt;
    float scale;
    bool visible;
    cef_browser_t *browser;
    cef_registration_t *devtools_reg;
} slat_browser_slot_t;

typedef struct {
    char *cache_path;
    cef_request_context_t *ctx;
} slat_container_ctx_t;

typedef struct {
    uint64_t pending_id;
    cef_request_t *request;
    cef_callback_t *callback;
} slat_pending_resource_t;

typedef struct {
    uint64_t download_id;
    cef_before_download_callback_t *callback;
} slat_pending_download_t;

static pthread_mutex_t g_state_mu = PTHREAD_MUTEX_INITIALIZER;

static slat_pref_entry_t *g_prefs = NULL;
static size_t g_prefs_len = 0;
static size_t g_prefs_cap = 0;

static char *g_disable_features = NULL;
static char *g_farble_seed = NULL;
static char *g_widevine_path = NULL;
static char *g_disabled_shield_csv = NULL;
static uint16_t g_debug_port = 0;

static slat_browser_slot_t *g_slots = NULL;
static size_t g_slots_len = 0;
static size_t g_slots_cap = 0;

static slat_container_ctx_t *g_containers = NULL;
static size_t g_containers_len = 0;
static size_t g_containers_cap = 0;

static slat_pending_resource_t *g_pending_res = NULL;
static size_t g_pending_res_len = 0;
static size_t g_pending_res_cap = 0;
static uint64_t g_next_pending_id = 1;

static slat_pending_download_t *g_pending_dl = NULL;
static size_t g_pending_dl_len = 0;
static size_t g_pending_dl_cap = 0;

static uint64_t *g_canceled_dl = NULL;
static size_t g_canceled_dl_len = 0;
static size_t g_canceled_dl_cap = 0;

static slat_browser_slot_t *find_slot_locked(uint64_t slat_id) {
    for (size_t i = 0; i < g_slots_len; i++) {
        if (g_slots[i].slat_id == slat_id) {
            return &g_slots[i];
        }
    }
    return NULL;
}

static slat_browser_slot_t *get_or_create_slot_locked(uint64_t slat_id) {
    slat_browser_slot_t *existing = find_slot_locked(slat_id);
    if (existing != NULL) {
        return existing;
    }
    if (g_slots_len == g_slots_cap) {
        size_t next_cap = g_slots_cap == 0 ? 16 : g_slots_cap * 2;
        slat_browser_slot_t *next =
            (slat_browser_slot_t *)realloc(g_slots, next_cap * sizeof(slat_browser_slot_t));
        if (next == NULL) {
            return NULL;
        }
        g_slots = next;
        g_slots_cap = next_cap;
    }
    slat_browser_slot_t *slot = &g_slots[g_slots_len++];
    memset(slot, 0, sizeof(*slot));
    slot->slat_id = slat_id;
    slot->width_pt = 1024.0f;
    slot->height_pt = 768.0f;
    slot->scale = 2.0f;
    slot->visible = true;
    return slot;
}

static cef_browser_t *borrow_browser_addref(uint64_t slat_id) {
    pthread_mutex_lock(&g_state_mu);
    slat_browser_slot_t *slot = find_slot_locked(slat_id);
    cef_browser_t *b = slot != NULL ? slot->browser : NULL;
    if (b != NULL) {
        CEF_ADDREF(b);
    }
    pthread_mutex_unlock(&g_state_mu);
    return b;
}

// ---------------------------------------------------------------------------
// Locked RequestContext Preferences
// ---------------------------------------------------------------------------

static void add_pref_entry(const uint8_t *name, size_t name_len, slat_pref_kind_t kind, int32_t int_val, const uint8_t *str_val, size_t str_len) {
    pthread_mutex_lock(&g_state_mu);
    if (g_prefs_len == g_prefs_cap) {
        size_t next_cap = g_prefs_cap == 0 ? 32 : g_prefs_cap * 2;
        slat_pref_entry_t *next =
            (slat_pref_entry_t *)realloc(g_prefs, next_cap * sizeof(slat_pref_entry_t));
        if (next == NULL) {
            pthread_mutex_unlock(&g_state_mu);
            return;
        }
        g_prefs = next;
        g_prefs_cap = next_cap;
    }
    slat_pref_entry_t *e = &g_prefs[g_prefs_len++];
    e->name = dup_bytes_cstr(name, name_len);
    e->kind = kind;
    e->int_val = int_val;
    e->str_val = kind == SLAT_PREF_STR ? dup_bytes_cstr(str_val, str_len) : NULL;
    pthread_mutex_unlock(&g_state_mu);
}

void slat_cef_register_pref_bool(const uint8_t *name, size_t name_len, int32_t value) {
    add_pref_entry(name, name_len, SLAT_PREF_BOOL, value != 0 ? 1 : 0, NULL, 0);
}

void slat_cef_register_pref_int(const uint8_t *name, size_t name_len, int32_t value) {
    add_pref_entry(name, name_len, SLAT_PREF_INT, value, NULL, 0);
}

void slat_cef_register_pref_str(const uint8_t *name, size_t name_len, const uint8_t *value, size_t value_len) {
    add_pref_entry(name, name_len, SLAT_PREF_STR, 0, value, value_len);
}

void slat_cef_set_app_config(
    const uint8_t *disable_features,
    size_t disable_features_len,
    const uint8_t *farble_seed,
    size_t farble_seed_len,
    const uint8_t *widevine_path,
    size_t widevine_path_len,
    uint16_t debug_port
) {
    pthread_mutex_lock(&g_state_mu);
    free(g_disable_features);
    free(g_farble_seed);
    free(g_widevine_path);
    g_disable_features = dup_bytes_cstr(disable_features, disable_features_len);
    g_farble_seed = dup_bytes_cstr(farble_seed, farble_seed_len);
    g_widevine_path = widevine_path_len > 0 ? dup_bytes_cstr(widevine_path, widevine_path_len) : NULL;
    g_debug_port = debug_port;
    pthread_mutex_unlock(&g_state_mu);
}

void slat_cef_set_disabled_shield_hosts(const uint8_t *csv, size_t csv_len) {
    pthread_mutex_lock(&g_state_mu);
    free(g_disabled_shield_csv);
    g_disabled_shield_csv = csv_len > 0 ? dup_bytes_cstr(csv, csv_len) : NULL;
    pthread_mutex_unlock(&g_state_mu);
}

static void apply_locked_prefs_to_context(cef_request_context_t *ctx) {
    if (ctx == NULL || g_cef.value_create == NULL) {
        return;
    }
    cef_preference_manager_t *pm = &ctx->base;

    pthread_mutex_lock(&g_state_mu);
    size_t count = g_prefs_len;
    pthread_mutex_unlock(&g_state_mu);

    for (size_t i = 0; i < count; i++) {
        pthread_mutex_lock(&g_state_mu);
        if (i >= g_prefs_len) {
            pthread_mutex_unlock(&g_state_mu);
            break;
        }
        slat_pref_entry_t entry = g_prefs[i];
        pthread_mutex_unlock(&g_state_mu);

        if (entry.name == NULL) {
            continue;
        }
        cef_string_t pname = {0};
        cef_str_set_cstr(&pname, entry.name);

        if (pm->has_preference(pm, &pname) == 0 || pm->can_set_preference(pm, &pname) == 0) {
            cef_str_clear_safe(&pname);
            continue;
        }

        cef_value_t *val = g_cef.value_create();
        if (val == NULL) {
            cef_str_clear_safe(&pname);
            continue;
        }
        switch (entry.kind) {
            case SLAT_PREF_BOOL:
                val->set_bool(val, entry.int_val != 0 ? 1 : 0);
                break;
            case SLAT_PREF_INT:
                val->set_int(val, entry.int_val);
                break;
            case SLAT_PREF_STR: {
                cef_string_t sval = {0};
                cef_str_set_cstr(&sval, entry.str_val != NULL ? entry.str_val : "");
                val->set_string(val, &sval);
                cef_str_clear_safe(&sval);
                break;
            }
        }
        cef_string_t err_str = {0};
        // set_preference consumes `val`.
        int ok = pm->set_preference(pm, &pname, val, &err_str);
        if (ok == 0) {
            size_t elen = 0;
            uint8_t *emsg = utf8_copy_from_cef_str(&err_str, &elen);
            fprintf(stderr, "slat-engine: failed setting pref %s: %s\n",
                    entry.name, emsg != NULL ? (const char *)emsg : "");
            free(emsg);
        } else {
            cef_value_t *rb = pm->get_preference(pm, &pname);
            if (rb != NULL) {
                bool matched = true;
                switch (entry.kind) {
                    case SLAT_PREF_BOOL:
                        matched = ((rb->get_bool(rb) != 0) == (entry.int_val != 0));
                        break;
                    case SLAT_PREF_INT:
                        matched = (rb->get_int(rb) == entry.int_val);
                        break;
                    case SLAT_PREF_STR: {
                        size_t rlen = 0;
                        uint8_t *rs = utf8_copy_from_userfree(rb->get_string(rb), &rlen);
                        const char *expected = entry.str_val != NULL ? entry.str_val : "";
                        matched = (rs != NULL && strcmp((const char *)rs, expected) == 0);
                        free(rs);
                        break;
                    }
                }
                if (!matched) {
                    fprintf(stderr, "slat-engine: preference readback mismatch for %s\n", entry.name);
                }
                CEF_RELEASE(rb);
            }
        }
        cef_str_clear_safe(&err_str);
        cef_str_clear_safe(&pname);
    }
}

// ---------------------------------------------------------------------------
// Generic Ref-Counted Handler Helpers
// ---------------------------------------------------------------------------

#define DEFINE_CEF_RC_METHODS(STRUCT_TYPE, PREFIX, DESTROY_FN)                             \
    static void CEF_CALLBACK PREFIX##_add_ref(cef_base_ref_counted_t *base) {              \
        STRUCT_TYPE *self = (STRUCT_TYPE *)base;                                           \
        atomic_fetch_add_explicit(&self->ref_count, 1, memory_order_relaxed);              \
    }                                                                                      \
    static int CEF_CALLBACK PREFIX##_release(cef_base_ref_counted_t *base) {               \
        STRUCT_TYPE *self = (STRUCT_TYPE *)base;                                           \
        int prev = atomic_fetch_sub_explicit(&self->ref_count, 1, memory_order_acq_rel);   \
        if (prev == 1) {                                                                   \
            DESTROY_FN(self);                                                              \
            free(self);                                                                    \
            return 1;                                                                      \
        }                                                                                  \
        return 0;                                                                          \
    }                                                                                      \
    static int CEF_CALLBACK PREFIX##_has_one_ref(cef_base_ref_counted_t *base) {           \
        STRUCT_TYPE *self = (STRUCT_TYPE *)base;                                           \
        return atomic_load_explicit(&self->ref_count, memory_order_acquire) == 1 ? 1 : 0;  \
    }                                                                                      \
    static int CEF_CALLBACK PREFIX##_has_at_least_one_ref(cef_base_ref_counted_t *base) {  \
        STRUCT_TYPE *self = (STRUCT_TYPE *)base;                                           \
        return atomic_load_explicit(&self->ref_count, memory_order_acquire) >= 1 ? 1 : 0;  \
    }

#define INIT_CEF_RC_BASE(obj, CEF_TYPE, PREFIX)                                  \
    do {                                                                         \
        (obj)->cef.base.size = sizeof(CEF_TYPE);                                 \
        (obj)->cef.base.add_ref = PREFIX##_add_ref;                              \
        (obj)->cef.base.release = PREFIX##_release;                              \
        (obj)->cef.base.has_one_ref = PREFIX##_has_one_ref;                      \
        (obj)->cef.base.has_at_least_one_ref = PREFIX##_has_at_least_one_ref;    \
        atomic_init(&(obj)->ref_count, 1);                                       \
    } while (0)

static void noop_destroy(void *p) {
    (void)p;
}

// ---------------------------------------------------------------------------
// CEF BrowserProcessHandler & App
// ---------------------------------------------------------------------------

typedef struct {
    cef_browser_process_handler_t cef;
    _Atomic int ref_count;
} slat_bph_t;

DEFINE_CEF_RC_METHODS(slat_bph_t, slat_bph, noop_destroy)

static void CEF_CALLBACK bph_on_context_initialized(cef_browser_process_handler_t *self) {
    (void)self;
    if (g_cef.get_global_context != NULL) {
        cef_request_context_t *ctx = g_cef.get_global_context();
        if (ctx != NULL) {
            apply_locked_prefs_to_context(ctx);
            CEF_RELEASE_BASE(&ctx->base.base);
        }
    }
}

static bool file_exists_cstr(const char *path) {
    if (path == NULL || path[0] == '\0') {
        return false;
    }
    struct stat st;
    return stat(path, &st) == 0;
}

static void CEF_CALLBACK bph_on_before_child_process_launch(
    cef_browser_process_handler_t *self,
    cef_command_line_t *command_line
) {
    (void)self;
    if (command_line == NULL) {
        return;
    }
    pthread_mutex_lock(&g_state_mu);
    char *seed = g_farble_seed != NULL ? strdup(g_farble_seed) : NULL;
    char *csv = g_disabled_shield_csv != NULL ? strdup(g_disabled_shield_csv) : NULL;
    char *wv = g_widevine_path != NULL ? strdup(g_widevine_path) : NULL;
    pthread_mutex_unlock(&g_state_mu);

    if (seed != NULL && seed[0] != '\0') {
        cef_string_t k = {0}, v = {0};
        cef_str_set_cstr(&k, "slat-farble-seed");
        cef_str_set_cstr(&v, seed);
        command_line->append_switch_with_value(command_line, &k, &v);
        cef_str_clear_safe(&k);
        cef_str_clear_safe(&v);
    }
    if (csv != NULL && csv[0] != '\0') {
        cef_string_t k = {0}, v = {0};
        cef_str_set_cstr(&k, "slat-farble-disabled-hosts");
        cef_str_set_cstr(&v, csv);
        command_line->append_switch_with_value(command_line, &k, &v);
        cef_str_clear_safe(&k);
        cef_str_clear_safe(&v);
    }
    if (wv != NULL && file_exists_cstr(wv)) {
        cef_string_t k = {0}, v = {0};
        cef_str_set_cstr(&k, "slat-widevine-cdm-path");
        cef_str_set_cstr(&v, wv);
        command_line->append_switch_with_value(command_line, &k, &v);
        cef_str_clear_safe(&k);
        cef_str_clear_safe(&v);
    }

    free(seed);
    free(csv);
    free(wv);
    CEF_RELEASE(command_line);
}

static slat_bph_t *create_bph(void) {
    slat_bph_t *b = (slat_bph_t *)calloc(1, sizeof(slat_bph_t));
    if (b == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(b, cef_browser_process_handler_t, slat_bph);
    b->cef.on_context_initialized = bph_on_context_initialized;
    b->cef.on_before_child_process_launch = bph_on_before_child_process_launch;
    return b;
}

typedef struct {
    cef_app_t cef;
    _Atomic int ref_count;
    slat_bph_t *bph;
} slat_app_t;

static void destroy_app(slat_app_t *self) {
    if (self->bph != NULL) {
        CEF_RELEASE(&self->bph->cef);
        self->bph = NULL;
    }
}

DEFINE_CEF_RC_METHODS(slat_app_t, slat_app, destroy_app)

static void append_switch_cstr(cef_command_line_t *cmd, const char *name) {
    cef_string_t k = {0};
    cef_str_set_cstr(&k, name);
    cmd->append_switch(cmd, &k);
    cef_str_clear_safe(&k);
}

static void append_switch_kv_cstr(cef_command_line_t *cmd, const char *name, const char *val) {
    cef_string_t k = {0}, v = {0};
    cef_str_set_cstr(&k, name);
    cef_str_set_cstr(&v, val);
    cmd->append_switch_with_value(cmd, &k, &v);
    cef_str_clear_safe(&k);
    cef_str_clear_safe(&v);
}

static void CEF_CALLBACK app_on_before_command_line_processing(
    cef_app_t *self,
    const cef_string_t *process_type,
    cef_command_line_t *command_line
) {
    (void)self;
    (void)process_type;
    if (command_line == NULL) {
        return;
    }
    pthread_mutex_lock(&g_state_mu);
    char *df = g_disable_features != NULL ? strdup(g_disable_features) : NULL;
    char *wv = g_widevine_path != NULL ? strdup(g_widevine_path) : NULL;
    uint16_t port = g_debug_port;
    pthread_mutex_unlock(&g_state_mu);

    if (df != NULL && df[0] != '\0') {
        append_switch_kv_cstr(command_line, "disable-features", df);
    }
    append_switch_kv_cstr(command_line, "force-webrtc-ip-handling-policy", "disable_non_proxied_udp");
    append_switch_cstr(command_line, "disable-background-networking");
    append_switch_cstr(command_line, "disable-component-update");
    append_switch_cstr(command_line, "no-first-run");
    append_switch_cstr(command_line, "use-mock-keychain");

    if (port != 0) {
        char origins[256];
        snprintf(
            origins,
            sizeof(origins),
            "http://127.0.0.1:%u,devtools://devtools,https://chrome-devtools-frontend.appspot.com",
            (unsigned)port
        );
        append_switch_kv_cstr(command_line, "remote-allow-origins", origins);
    }
    if (wv != NULL && file_exists_cstr(wv)) {
        append_switch_kv_cstr(command_line, "slat-widevine-cdm-path", wv);
    }

    free(df);
    free(wv);
    CEF_RELEASE(command_line);
}

static cef_browser_process_handler_t *CEF_CALLBACK app_get_browser_process_handler(cef_app_t *base) {
    slat_app_t *self = (slat_app_t *)base;
    if (self->bph != NULL) {
        CEF_ADDREF(&self->bph->cef);
        return &self->bph->cef;
    }
    return NULL;
}

static slat_app_t *create_app(void) {
    slat_app_t *app = (slat_app_t *)calloc(1, sizeof(slat_app_t));
    if (app == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(app, cef_app_t, slat_app);
    app->bph = create_bph();
    app->cef.on_before_command_line_processing = app_on_before_command_line_processing;
    app->cef.get_browser_process_handler = app_get_browser_process_handler;
    return app;
}

static slat_app_t *g_app = NULL;

// ---------------------------------------------------------------------------
// RequestContextHandler (for isolated container contexts)
// ---------------------------------------------------------------------------

typedef struct {
    cef_request_context_handler_t cef;
    _Atomic int ref_count;
} slat_rc_handler_t;

DEFINE_CEF_RC_METHODS(slat_rc_handler_t, slat_rch, noop_destroy)

static void CEF_CALLBACK rch_on_initialized(
    cef_request_context_handler_t *self,
    cef_request_context_t *request_context
) {
    (void)self;
    if (request_context != NULL) {
        apply_locked_prefs_to_context(request_context);
        CEF_RELEASE_BASE(&request_context->base.base);
    }
}

static slat_rc_handler_t *create_rc_handler(void) {
    slat_rc_handler_t *h = (slat_rc_handler_t *)calloc(1, sizeof(slat_rc_handler_t));
    if (h == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(h, cef_request_context_handler_t, slat_rch);
    h->cef.on_request_context_initialized = rch_on_initialized;
    return h;
}

// ---------------------------------------------------------------------------
// DevToolsMessageObserver
// ---------------------------------------------------------------------------

typedef struct {
    cef_dev_tools_message_observer_t cef;
    _Atomic int ref_count;
    uint64_t slat_id;
} slat_devtools_obs_t;

DEFINE_CEF_RC_METHODS(slat_devtools_obs_t, slat_dtobs, noop_destroy)

static void CEF_CALLBACK dtobs_on_method_result(
    cef_dev_tools_message_observer_t *base,
    cef_browser_t *browser,
    int message_id,
    int success,
    const void *result,
    size_t result_size
) {
    slat_devtools_obs_t *self = (slat_devtools_obs_t *)base;
    slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_DEVTOOLS_RESULT, self->slat_id);
    if (node != NULL) {
        node->ev.i32_a = (int32_t)message_id;
        node->ev.i32_b = success != 0 ? 1 : 0;
        ev_set_slot_copy(node, 0, result, result_size);
        push_ev_node(node);
    }
    CEF_RELEASE(browser);
}

static void CEF_CALLBACK dtobs_on_event(
    cef_dev_tools_message_observer_t *base,
    cef_browser_t *browser,
    const cef_string_t *method,
    const void *params,
    size_t params_size
) {
    slat_devtools_obs_t *self = (slat_devtools_obs_t *)base;
    slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_DEVTOOLS_EVENT, self->slat_id);
    if (node != NULL) {
        size_t mlen = 0;
        uint8_t *mstr = utf8_copy_from_cef_str(method, &mlen);
        ev_set_slot_owned(node, 0, mstr, mlen);
        ev_set_slot_copy(node, 1, params, params_size);

        if (browser != NULL) {
            cef_frame_t *mf = browser->get_main_frame(browser);
            if (mf != NULL) {
                size_t ulen = 0;
                uint8_t *ustr = utf8_copy_from_userfree(mf->get_url(mf), &ulen);
                ev_set_slot_owned(node, 2, ustr, ulen);
                CEF_RELEASE(mf);
            }
        }
        push_ev_node(node);
    }
    CEF_RELEASE(browser);
}

static slat_devtools_obs_t *create_devtools_obs(uint64_t slat_id) {
    slat_devtools_obs_t *o = (slat_devtools_obs_t *)calloc(1, sizeof(slat_devtools_obs_t));
    if (o == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(o, cef_dev_tools_message_observer_t, slat_dtobs);
    o->slat_id = slat_id;
    o->cef.on_dev_tools_method_result = dtobs_on_method_result;
    o->cef.on_dev_tools_event = dtobs_on_event;
    return o;
}

// ---------------------------------------------------------------------------
// RenderHandler
// ---------------------------------------------------------------------------

typedef struct {
    cef_render_handler_t cef;
    _Atomic int ref_count;
    uint64_t slat_id;
} slat_render_handler_t;

DEFINE_CEF_RC_METHODS(slat_render_handler_t, slat_rh, noop_destroy)

static void CEF_CALLBACK rh_get_view_rect(
    cef_render_handler_t *base,
    cef_browser_t *browser,
    cef_rect_t *rect
) {
    slat_render_handler_t *self = (slat_render_handler_t *)base;
    if (rect != NULL) {
        float w = 1024.0f;
        float h = 768.0f;
        pthread_mutex_lock(&g_state_mu);
        slat_browser_slot_t *slot = find_slot_locked(self->slat_id);
        if (slot != NULL) {
            w = slot->width_pt;
            h = slot->height_pt;
        }
        pthread_mutex_unlock(&g_state_mu);
        int iw = (int)lroundf(w);
        int ih = (int)lroundf(h);
        rect->x = 0;
        rect->y = 0;
        rect->width = iw > 0 ? iw : 1;
        rect->height = ih > 0 ? ih : 1;
    }
    CEF_RELEASE(browser);
}

static int CEF_CALLBACK rh_get_screen_info(
    cef_render_handler_t *base,
    cef_browser_t *browser,
    cef_screen_info_t *screen_info
) {
    slat_render_handler_t *self = (slat_render_handler_t *)base;
    int ret = 0;
    if (screen_info != NULL) {
        float w = 1024.0f;
        float h = 768.0f;
        float scale = 2.0f;
        pthread_mutex_lock(&g_state_mu);
        slat_browser_slot_t *slot = find_slot_locked(self->slat_id);
        if (slot != NULL) {
            w = slot->width_pt;
            h = slot->height_pt;
            scale = slot->scale;
        }
        pthread_mutex_unlock(&g_state_mu);
        int iw = (int)lroundf(w);
        int ih = (int)lroundf(h);
        if (iw <= 0) iw = 1;
        if (ih <= 0) ih = 1;
        screen_info->device_scale_factor = scale > 0.0f ? scale : 1.0f;
        screen_info->rect.x = 0;
        screen_info->rect.y = 0;
        screen_info->rect.width = iw;
        screen_info->rect.height = ih;
        screen_info->available_rect = screen_info->rect;
        ret = 1;
    }
    CEF_RELEASE(browser);
    return ret;
}

static void CEF_CALLBACK rh_on_paint(
    cef_render_handler_t *base,
    cef_browser_t *browser,
    cef_paint_element_type_t type,
    size_t dirtyRectsCount,
    cef_rect_t const *dirtyRects,
    const void *buffer,
    int width,
    int height
) {
    (void)base;
    (void)type;
    (void)dirtyRectsCount;
    (void)dirtyRects;
    (void)buffer;
    (void)width;
    (void)height;
    CEF_RELEASE(browser);
}

static void CEF_CALLBACK rh_on_accelerated_paint(
    cef_render_handler_t *base,
    cef_browser_t *browser,
    cef_paint_element_type_t type,
    size_t dirtyRectsCount,
    cef_rect_t const *dirtyRects,
    const cef_accelerated_paint_info_t *info
) {
    (void)dirtyRectsCount;
    (void)dirtyRects;
    slat_render_handler_t *self = (slat_render_handler_t *)base;
    if (type == PET_VIEW && info != NULL && info->shared_texture_io_surface != NULL) {
        CFRetain((CFTypeRef)info->shared_texture_io_surface);
        slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_ACCEL_PAINT, self->slat_id);
        if (node != NULL) {
            node->ev.u64_a = (uint64_t)(uintptr_t)info->shared_texture_io_surface;
            node->ev.i32_a = info->extra.coded_size.width > 0 ? info->extra.coded_size.width : 0;
            node->ev.i32_b = info->extra.coded_size.height > 0 ? info->extra.coded_size.height : 0;
            node->ev.i32_c = info->extra.content_rect.width > 0 ? info->extra.content_rect.width : 0;
            node->ev.i32_d = info->extra.content_rect.height > 0 ? info->extra.content_rect.height : 0;
            push_ev_node(node);
        } else {
            CFRelease((CFTypeRef)info->shared_texture_io_surface);
        }
    }
    CEF_RELEASE(browser);
}

static slat_render_handler_t *create_render_handler(uint64_t slat_id) {
    slat_render_handler_t *h = (slat_render_handler_t *)calloc(1, sizeof(slat_render_handler_t));
    if (h == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(h, cef_render_handler_t, slat_rh);
    h->slat_id = slat_id;
    h->cef.get_view_rect = rh_get_view_rect;
    h->cef.get_screen_info = rh_get_screen_info;
    h->cef.on_paint = rh_on_paint;
    h->cef.on_accelerated_paint = rh_on_accelerated_paint;
    return h;
}

// ---------------------------------------------------------------------------
// DisplayHandler
// ---------------------------------------------------------------------------

typedef struct {
    cef_display_handler_t cef;
    _Atomic int ref_count;
    uint64_t slat_id;
} slat_display_handler_t;

DEFINE_CEF_RC_METHODS(slat_display_handler_t, slat_dh, noop_destroy)

static uint32_t browser_nav_flags(cef_browser_t *browser) {
    if (browser == NULL) {
        return 0;
    }
    uint32_t f = 0;
    if (browser->is_loading(browser) != 0) f |= 1u << 0;
    if (browser->can_go_back(browser) != 0) f |= 1u << 1;
    if (browser->can_go_forward(browser) != 0) f |= 1u << 2;
    return f;
}

static void CEF_CALLBACK dh_on_address_change(
    cef_display_handler_t *base,
    cef_browser_t *browser,
    cef_frame_t *frame,
    const cef_string_t *url
) {
    slat_display_handler_t *self = (slat_display_handler_t *)base;
    bool is_main = (frame == NULL || frame->is_main(frame) != 0);
    if (is_main) {
        slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_ADDRESS_CHANGE, self->slat_id);
        if (node != NULL) {
            node->ev.flags = browser_nav_flags(browser);
            size_t ulen = 0;
            uint8_t *ustr = utf8_copy_from_cef_str(url, &ulen);
            ev_set_slot_owned(node, 0, ustr, ulen);
            push_ev_node(node);
        }
    }
    CEF_RELEASE(frame);
    CEF_RELEASE(browser);
}

static void CEF_CALLBACK dh_on_title_change(
    cef_display_handler_t *base,
    cef_browser_t *browser,
    const cef_string_t *title
) {
    slat_display_handler_t *self = (slat_display_handler_t *)base;
    slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_TITLE_CHANGE, self->slat_id);
    if (node != NULL) {
        node->ev.flags = browser_nav_flags(browser);
        if (browser != NULL) {
            cef_frame_t *mf = browser->get_main_frame(browser);
            if (mf != NULL) {
                size_t ulen = 0;
                uint8_t *ustr = utf8_copy_from_userfree(mf->get_url(mf), &ulen);
                ev_set_slot_owned(node, 0, ustr, ulen);
                CEF_RELEASE(mf);
            }
        }
        size_t tlen = 0;
        uint8_t *tstr = utf8_copy_from_cef_str(title, &tlen);
        ev_set_slot_owned(node, 1, tstr, tlen);
        push_ev_node(node);
    }
    CEF_RELEASE(browser);
}

static int CEF_CALLBACK dh_on_cursor_change(
    cef_display_handler_t *base,
    cef_browser_t *browser,
    cef_cursor_handle_t cursor,
    cef_cursor_type_t type,
    const cef_cursor_info_t *custom_cursor_info
) {
    (void)cursor;
    (void)custom_cursor_info;
    slat_display_handler_t *self = (slat_display_handler_t *)base;
    slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_CURSOR_CHANGE, self->slat_id);
    if (node != NULL) {
        node->ev.i32_a = (int32_t)type;
        push_ev_node(node);
    }
    CEF_RELEASE(browser);
    return 0;
}

static slat_display_handler_t *create_display_handler(uint64_t slat_id) {
    slat_display_handler_t *h = (slat_display_handler_t *)calloc(1, sizeof(slat_display_handler_t));
    if (h == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(h, cef_display_handler_t, slat_dh);
    h->slat_id = slat_id;
    h->cef.on_address_change = dh_on_address_change;
    h->cef.on_title_change = dh_on_title_change;
    h->cef.on_cursor_change = dh_on_cursor_change;
    return h;
}

// ---------------------------------------------------------------------------
// LifeSpanHandler
// ---------------------------------------------------------------------------

typedef struct {
    cef_life_span_handler_t cef;
    _Atomic int ref_count;
    uint64_t slat_id;
    int32_t is_devtools;
} slat_lifespan_handler_t;

DEFINE_CEF_RC_METHODS(slat_lifespan_handler_t, slat_lsh, noop_destroy)

static int CEF_CALLBACK lsh_on_before_popup(
    cef_life_span_handler_t *base,
    cef_browser_t *browser,
    cef_frame_t *frame,
    int popup_id,
    const cef_string_t *target_url,
    const cef_string_t *target_frame_name,
    cef_window_open_disposition_t target_disposition,
    int user_gesture,
    const cef_popup_features_t *popupFeatures,
    cef_window_info_t *windowInfo,
    cef_client_t **client,
    cef_browser_settings_t *settings,
    cef_dictionary_value_t **extra_info,
    int *no_javascript_access
) {
    (void)popup_id;
    (void)target_frame_name;
    (void)user_gesture;
    (void)popupFeatures;
    (void)windowInfo;
    (void)client;
    (void)settings;
    (void)extra_info;
    (void)no_javascript_access;
    slat_lifespan_handler_t *self = (slat_lifespan_handler_t *)base;
    if (target_url != NULL && target_url->length > 0) {
        slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_BEFORE_POPUP, self->slat_id);
        if (node != NULL) {
            node->ev.i32_a = (int32_t)target_disposition;
            size_t ulen = 0;
            uint8_t *ustr = utf8_copy_from_cef_str(target_url, &ulen);
            ev_set_slot_owned(node, 0, ustr, ulen);
            push_ev_node(node);
        }
    }
    CEF_RELEASE(frame);
    CEF_RELEASE(browser);
    return 1;
}

static void attach_devtools_observer_if_needed(uint64_t slat_id, cef_browser_t *browser, int32_t is_devtools) {
    if (is_devtools != 0 || browser == NULL) {
        return;
    }
    pthread_mutex_lock(&g_state_mu);
    slat_browser_slot_t *slot = get_or_create_slot_locked(slat_id);
    bool already = (slot != NULL && slot->devtools_reg != NULL);
    pthread_mutex_unlock(&g_state_mu);
    if (already) {
        return;
    }
    cef_browser_host_t *host = browser->get_host(browser);
    if (host == NULL) {
        return;
    }
    slat_devtools_obs_t *obs = create_devtools_obs(slat_id);
    if (obs != NULL) {
        // add_dev_tools_message_observer consumes obs.
        cef_registration_t *reg = host->add_dev_tools_message_observer(host, &obs->cef);
        if (reg != NULL) {
            pthread_mutex_lock(&g_state_mu);
            slat_browser_slot_t *s2 = get_or_create_slot_locked(slat_id);
            if (s2 != NULL && s2->devtools_reg == NULL) {
                s2->devtools_reg = reg;
                reg = NULL;
            }
            pthread_mutex_unlock(&g_state_mu);
            CEF_RELEASE(reg);
        }
    }
    CEF_RELEASE(host);
}

static void CEF_CALLBACK lsh_on_after_created(
    cef_life_span_handler_t *base,
    cef_browser_t *browser
) {
    slat_lifespan_handler_t *self = (slat_lifespan_handler_t *)base;
    if (browser != NULL) {
        cef_browser_t *old_browser = NULL;
        pthread_mutex_lock(&g_state_mu);
        slat_browser_slot_t *slot = get_or_create_slot_locked(self->slat_id);
        if (slot != NULL) {
            old_browser = slot->browser;
            slot->browser = browser;
            CEF_ADDREF(browser);
        }
        pthread_mutex_unlock(&g_state_mu);
        CEF_RELEASE(old_browser);

        attach_devtools_observer_if_needed(self->slat_id, browser, self->is_devtools);

        if (self->is_devtools != 0) {
            cef_browser_host_t *host = browser->get_host(browser);
            if (host != NULL) {
                host->was_resized(host);
                host->set_focus(host, 1);
                CEF_RELEASE(host);
            }
        }

        slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_BROWSER_CREATED, self->slat_id);
        if (node != NULL) {
            node->ev.i32_a = self->is_devtools;
            push_ev_node(node);
        }
    }
    CEF_RELEASE(browser);
}

static int CEF_CALLBACK lsh_do_close(
    cef_life_span_handler_t *base,
    cef_browser_t *browser
) {
    (void)base;
    CEF_RELEASE(browser);
    return 0;
}

static void CEF_CALLBACK lsh_on_before_close(
    cef_life_span_handler_t *base,
    cef_browser_t *browser
) {
    slat_lifespan_handler_t *self = (slat_lifespan_handler_t *)base;
    cef_browser_t *old_b = NULL;
    cef_registration_t *old_reg = NULL;
    pthread_mutex_lock(&g_state_mu);
    slat_browser_slot_t *slot = find_slot_locked(self->slat_id);
    if (slot != NULL) {
        old_b = slot->browser;
        old_reg = slot->devtools_reg;
        slot->browser = NULL;
        slot->devtools_reg = NULL;
    }
    pthread_mutex_unlock(&g_state_mu);
    CEF_RELEASE(old_reg);
    CEF_RELEASE(old_b);

    slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_BEFORE_CLOSE, self->slat_id);
    push_ev_node(node);
    CEF_RELEASE(browser);
}

static slat_lifespan_handler_t *create_lifespan_handler(uint64_t slat_id, int32_t is_devtools) {
    slat_lifespan_handler_t *h = (slat_lifespan_handler_t *)calloc(1, sizeof(slat_lifespan_handler_t));
    if (h == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(h, cef_life_span_handler_t, slat_lsh);
    h->slat_id = slat_id;
    h->is_devtools = is_devtools;
    h->cef.on_before_popup = lsh_on_before_popup;
    h->cef.on_after_created = lsh_on_after_created;
    h->cef.do_close = lsh_do_close;
    h->cef.on_before_close = lsh_on_before_close;
    return h;
}

// ---------------------------------------------------------------------------
// LoadHandler
// ---------------------------------------------------------------------------

typedef struct {
    cef_load_handler_t cef;
    _Atomic int ref_count;
    uint64_t slat_id;
} slat_load_handler_t;

DEFINE_CEF_RC_METHODS(slat_load_handler_t, slat_lh, noop_destroy)

static void CEF_CALLBACK lh_on_loading_state_change(
    cef_load_handler_t *base,
    cef_browser_t *browser,
    int isLoading,
    int canGoBack,
    int canGoForward
) {
    slat_load_handler_t *self = (slat_load_handler_t *)base;
    slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_LOADING_STATE_CHANGE, self->slat_id);
    if (node != NULL) {
        uint32_t f = 0;
        if (isLoading != 0) f |= 1u << 0;
        if (canGoBack != 0) f |= 1u << 1;
        if (canGoForward != 0) f |= 1u << 2;
        node->ev.flags = f;
        if (browser != NULL) {
            cef_frame_t *mf = browser->get_main_frame(browser);
            if (mf != NULL) {
                size_t ulen = 0;
                uint8_t *ustr = utf8_copy_from_userfree(mf->get_url(mf), &ulen);
                ev_set_slot_owned(node, 0, ustr, ulen);
                CEF_RELEASE(mf);
            }
        }
        push_ev_node(node);
    }
    CEF_RELEASE(browser);
}

static void CEF_CALLBACK lh_on_load_start(
    cef_load_handler_t *base,
    cef_browser_t *browser,
    cef_frame_t *frame,
    cef_transition_type_t transition_type
) {
    (void)base;
    (void)transition_type;
    CEF_RELEASE(frame);
    CEF_RELEASE(browser);
}

static void CEF_CALLBACK lh_on_load_end(
    cef_load_handler_t *base,
    cef_browser_t *browser,
    cef_frame_t *frame,
    int httpStatusCode
) {
    slat_load_handler_t *self = (slat_load_handler_t *)base;
    if (frame != NULL) {
        slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_LOAD_END, self->slat_id);
        if (node != NULL) {
            node->ev.i32_a = frame->is_main(frame) != 0 ? 1 : 0;
            node->ev.i32_b = (int32_t)httpStatusCode;
            size_t fid_len = 0;
            uint8_t *fid = utf8_copy_from_userfree(frame->get_identifier(frame), &fid_len);
            ev_set_slot_owned(node, 0, fid, fid_len);
            size_t url_len = 0;
            uint8_t *url = utf8_copy_from_userfree(frame->get_url(frame), &url_len);
            ev_set_slot_owned(node, 1, url, url_len);
            push_ev_node(node);
        }
    }
    CEF_RELEASE(frame);
    CEF_RELEASE(browser);
}

static void CEF_CALLBACK lh_on_load_error(
    cef_load_handler_t *base,
    cef_browser_t *browser,
    cef_frame_t *frame,
    cef_errorcode_t errorCode,
    const cef_string_t *errorText,
    const cef_string_t *failedUrl
) {
    (void)errorText;
    slat_load_handler_t *self = (slat_load_handler_t *)base;
    if (frame != NULL && failedUrl != NULL) {
        slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_LOAD_ERROR, self->slat_id);
        if (node != NULL) {
            node->ev.i32_a = frame->is_main(frame) != 0 ? 1 : 0;
            node->ev.i32_b = (int32_t)errorCode;
            size_t ulen = 0;
            uint8_t *ustr = utf8_copy_from_cef_str(failedUrl, &ulen);
            ev_set_slot_owned(node, 0, ustr, ulen);
            push_ev_node(node);
        }
    }
    CEF_RELEASE(frame);
    CEF_RELEASE(browser);
}

static slat_load_handler_t *create_load_handler(uint64_t slat_id) {
    slat_load_handler_t *h = (slat_load_handler_t *)calloc(1, sizeof(slat_load_handler_t));
    if (h == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(h, cef_load_handler_t, slat_lh);
    h->slat_id = slat_id;
    h->cef.on_loading_state_change = lh_on_loading_state_change;
    h->cef.on_load_start = lh_on_load_start;
    h->cef.on_load_end = lh_on_load_end;
    h->cef.on_load_error = lh_on_load_error;
    return h;
}

// ---------------------------------------------------------------------------
// ResourceRequestHandler & RequestHandler (async TID_IO -> Blood -> TID_IO)
// ---------------------------------------------------------------------------

typedef struct {
    cef_resource_request_handler_t cef;
    _Atomic int ref_count;
    uint64_t slat_id;
} slat_rrh_t;

DEFINE_CEF_RC_METHODS(slat_rrh_t, slat_rrh, noop_destroy)

static cef_return_value_t CEF_CALLBACK rrh_on_before_resource_load(
    cef_resource_request_handler_t *base,
    cef_browser_t *browser,
    cef_frame_t *frame,
    cef_request_t *request,
    cef_callback_t *callback
) {
    slat_rrh_t *self = (slat_rrh_t *)base;
    if (request == NULL || callback == NULL) {
        CEF_RELEASE(callback);
        CEF_RELEASE(request);
        CEF_RELEASE(frame);
        CEF_RELEASE(browser);
        return RV_CONTINUE;
    }

    size_t url_len = 0;
    uint8_t *url = utf8_copy_from_userfree(request->get_url(request), &url_len);

    size_t ref_len = 0;
    uint8_t *ref_url = utf8_copy_from_userfree(request->get_referrer_url(request), &ref_len);

    size_t src_len = 0;
    uint8_t *src_url = NULL;
    if (frame != NULL) {
        src_url = utf8_copy_from_userfree(frame->get_url(frame), &src_len);
    }
    if (src_url == NULL && ref_url != NULL && ref_len > 0) {
        src_url = (uint8_t *)malloc(ref_len + 1);
        if (src_url != NULL) {
            memcpy(src_url, ref_url, ref_len + 1);
            src_len = ref_len;
        }
    }

    int32_t rtype = (int32_t)request->get_resource_type(request);
    int32_t is_main_nav = (rtype == (int32_t)RT_MAIN_FRAME) ? 1 : 0;

    uint64_t pending_id = 0;
    pthread_mutex_lock(&g_state_mu);
    if (g_pending_res_len == g_pending_res_cap) {
        size_t next_cap = g_pending_res_cap == 0 ? 32 : g_pending_res_cap * 2;
        slat_pending_resource_t *next = (slat_pending_resource_t *)realloc(
            g_pending_res, next_cap * sizeof(slat_pending_resource_t));
        if (next != NULL) {
            g_pending_res = next;
            g_pending_res_cap = next_cap;
        }
    }
    if (g_pending_res_len < g_pending_res_cap) {
        pending_id = g_next_pending_id++;
        g_pending_res[g_pending_res_len].pending_id = pending_id;
        // Transfer the callback's owned +1 refs to g_pending_res.
        g_pending_res[g_pending_res_len].request = request;
        g_pending_res[g_pending_res_len].callback = callback;
        g_pending_res_len++;
    }
    pthread_mutex_unlock(&g_state_mu);

    CEF_RELEASE(frame);
    CEF_RELEASE(browser);

    if (pending_id == 0) {
        free(url);
        free(src_url);
        free(ref_url);
        CEF_RELEASE(callback);
        CEF_RELEASE(request);
        return RV_CONTINUE;
    }

    slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_BEFORE_RESOURCE_LOAD, self->slat_id);
    if (node == NULL) {
        free(url);
        free(src_url);
        free(ref_url);
        // Remove pending entry and continue synchronously.
        pthread_mutex_lock(&g_state_mu);
        for (size_t i = 0; i < g_pending_res_len; i++) {
            if (g_pending_res[i].pending_id == pending_id) {
                g_pending_res[i] = g_pending_res[g_pending_res_len - 1];
                g_pending_res_len--;
                break;
            }
        }
        pthread_mutex_unlock(&g_state_mu);
        CEF_RELEASE(callback);
        CEF_RELEASE(request);
        return RV_CONTINUE;
    }

    node->ev.u64_a = pending_id;
    node->ev.i32_a = rtype;
    node->ev.i32_b = is_main_nav;
    ev_set_slot_owned(node, 0, url, url_len);
    ev_set_slot_owned(node, 1, src_url, src_len);
    ev_set_slot_owned(node, 2, ref_url, ref_len);
    push_ev_node(node);
    return RV_CONTINUE_ASYNC;
}

static slat_rrh_t *create_rrh(uint64_t slat_id) {
    slat_rrh_t *h = (slat_rrh_t *)calloc(1, sizeof(slat_rrh_t));
    if (h == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(h, cef_resource_request_handler_t, slat_rrh);
    h->slat_id = slat_id;
    h->cef.on_before_resource_load = rrh_on_before_resource_load;
    return h;
}

typedef struct {
    cef_request_handler_t cef;
    _Atomic int ref_count;
    uint64_t slat_id;
    slat_rrh_t *rrh;
} slat_req_handler_t;

static void destroy_req_handler(slat_req_handler_t *self) {
    if (self->rrh != NULL) {
        CEF_RELEASE(&self->rrh->cef);
        self->rrh = NULL;
    }
}

DEFINE_CEF_RC_METHODS(slat_req_handler_t, slat_reqh, destroy_req_handler)

static int CEF_CALLBACK reqh_on_before_browse(
    cef_request_handler_t *base,
    cef_browser_t *browser,
    cef_frame_t *frame,
    cef_request_t *request,
    int user_gesture,
    int is_redirect
) {
    (void)base;
    (void)user_gesture;
    (void)is_redirect;
    CEF_RELEASE(request);
    CEF_RELEASE(frame);
    CEF_RELEASE(browser);
    return 0;
}

static cef_resource_request_handler_t *CEF_CALLBACK reqh_get_resource_request_handler(
    cef_request_handler_t *base,
    cef_browser_t *browser,
    cef_frame_t *frame,
    cef_request_t *request,
    int is_navigation,
    int is_download,
    const cef_string_t *request_initiator,
    int *disable_default_handling
) {
    (void)is_navigation;
    (void)is_download;
    (void)request_initiator;
    (void)disable_default_handling;
    slat_req_handler_t *self = (slat_req_handler_t *)base;
    CEF_RELEASE(request);
    CEF_RELEASE(frame);
    CEF_RELEASE(browser);
    if (self->rrh != NULL) {
        CEF_ADDREF(&self->rrh->cef);
        return &self->rrh->cef;
    }
    return NULL;
}

static void CEF_CALLBACK reqh_on_render_process_terminated(
    cef_request_handler_t *base,
    cef_browser_t *browser,
    cef_termination_status_t status,
    int error_code,
    const cef_string_t *error_string
) {
    (void)error_string;
    slat_req_handler_t *self = (slat_req_handler_t *)base;
    slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_RENDER_TERMINATED, self->slat_id);
    if (node != NULL) {
        node->ev.i32_a = (int32_t)status;
        node->ev.i32_b = (int32_t)error_code;
        push_ev_node(node);
    }
    CEF_RELEASE(browser);
}

static slat_req_handler_t *create_req_handler(uint64_t slat_id) {
    slat_req_handler_t *h = (slat_req_handler_t *)calloc(1, sizeof(slat_req_handler_t));
    if (h == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(h, cef_request_handler_t, slat_reqh);
    h->slat_id = slat_id;
    h->rrh = create_rrh(slat_id);
    h->cef.on_before_browse = reqh_on_before_browse;
    h->cef.get_resource_request_handler = reqh_get_resource_request_handler;
    h->cef.on_render_process_terminated = reqh_on_render_process_terminated;
    return h;
}

// Task executing resource load resolution on TID_IO.
typedef struct {
    cef_task_t cef;
    _Atomic int ref_count;
    cef_request_t *request;
    cef_callback_t *callback;
    int32_t allow;
    char *redirect_url;
    int32_t set_referrer;
    char *referrer_url;
    int32_t referrer_policy;
    char *gpc_name;
    char *gpc_val;
} slat_resolve_res_task_t;

static void destroy_resolve_res_task(slat_resolve_res_task_t *self) {
    CEF_RELEASE(self->callback);
    CEF_RELEASE(self->request);
    free(self->redirect_url);
    free(self->referrer_url);
    free(self->gpc_name);
    free(self->gpc_val);
}

DEFINE_CEF_RC_METHODS(slat_resolve_res_task_t, slat_rrt, destroy_resolve_res_task)

static void CEF_CALLBACK rrt_execute(cef_task_t *base) {
    slat_resolve_res_task_t *t = (slat_resolve_res_task_t *)base;
    if (t->allow != 0) {
        if (t->request != NULL) {
            if (t->redirect_url != NULL && t->redirect_url[0] != '\0') {
                cef_string_t u = {0};
                cef_str_set_cstr(&u, t->redirect_url);
                t->request->set_url(t->request, &u);
                cef_str_clear_safe(&u);
            } else {
                if (t->set_referrer != 0) {
                    cef_string_t r = {0};
                    cef_str_set_cstr(&r, t->referrer_url != NULL ? t->referrer_url : "");
                    t->request->set_referrer(t->request, &r, (cef_referrer_policy_t)t->referrer_policy);
                    cef_str_clear_safe(&r);
                }
                if (t->gpc_name != NULL && t->gpc_name[0] != '\0') {
                    cef_string_t k = {0}, v = {0};
                    cef_str_set_cstr(&k, t->gpc_name);
                    cef_str_set_cstr(&v, t->gpc_val != NULL ? t->gpc_val : "");
                    t->request->set_header_by_name(t->request, &k, &v, 1);
                    cef_str_clear_safe(&k);
                    cef_str_clear_safe(&v);
                }
            }
        }
        if (t->callback != NULL) {
            t->callback->cont(t->callback);
        }
    } else {
        if (t->callback != NULL) {
            t->callback->cancel(t->callback);
        }
    }
}

void slat_cef_resolve_resource_load(
    uint64_t pending_id,
    int32_t allow,
    const uint8_t *redirect_url,
    size_t redirect_url_len,
    int32_t set_referrer,
    const uint8_t *referrer_url,
    size_t referrer_url_len,
    int32_t referrer_policy,
    const uint8_t *gpc_name,
    size_t gpc_name_len,
    const uint8_t *gpc_val,
    size_t gpc_val_len
) {
    cef_request_t *req = NULL;
    cef_callback_t *cb = NULL;

    pthread_mutex_lock(&g_state_mu);
    for (size_t i = 0; i < g_pending_res_len; i++) {
        if (g_pending_res[i].pending_id == pending_id) {
            req = g_pending_res[i].request;
            cb = g_pending_res[i].callback;
            g_pending_res[i] = g_pending_res[g_pending_res_len - 1];
            g_pending_res_len--;
            break;
        }
    }
    pthread_mutex_unlock(&g_state_mu);

    if (cb == NULL) {
        CEF_RELEASE(req);
        return;
    }

    slat_resolve_res_task_t *task =
        (slat_resolve_res_task_t *)calloc(1, sizeof(slat_resolve_res_task_t));
    if (task == NULL) {
        cb->cancel(cb);
        CEF_RELEASE(cb);
        CEF_RELEASE(req);
        return;
    }
    INIT_CEF_RC_BASE(task, cef_task_t, slat_rrt);
    task->cef.execute = rrt_execute;
    task->request = req;
    task->callback = cb;
    task->allow = allow;
    task->redirect_url = redirect_url_len > 0 ? dup_bytes_cstr(redirect_url, redirect_url_len) : NULL;
    task->set_referrer = set_referrer;
    task->referrer_url = set_referrer != 0 ? dup_bytes_cstr(referrer_url, referrer_url_len) : NULL;
    task->referrer_policy = referrer_policy;
    task->gpc_name = gpc_name_len > 0 ? dup_bytes_cstr(gpc_name, gpc_name_len) : NULL;
    task->gpc_val = gpc_val_len > 0 ? dup_bytes_cstr(gpc_val, gpc_val_len) : NULL;

    if (g_cef.post_task != NULL) {
        // Hold an extra ref on `cb` in case post_task fails and destroys `task`.
        CEF_ADDREF(cb);
        // post_task consumes task's +1 ref.
        if (g_cef.post_task(TID_IO, &task->cef) == 0) {
            cb->cancel(cb);
        }
        CEF_RELEASE(cb);
    } else {
        cb->cancel(cb);
        CEF_RELEASE(&task->cef);
    }
}

// ---------------------------------------------------------------------------
// FindHandler
// ---------------------------------------------------------------------------

typedef struct {
    cef_find_handler_t cef;
    _Atomic int ref_count;
    uint64_t slat_id;
} slat_find_handler_t;

DEFINE_CEF_RC_METHODS(slat_find_handler_t, slat_fh, noop_destroy)

static void CEF_CALLBACK fh_on_find_result(
    cef_find_handler_t *base,
    cef_browser_t *browser,
    int identifier,
    int count,
    const cef_rect_t *selectionRect,
    int activeMatchOrdinal,
    int finalUpdate
) {
    (void)identifier;
    (void)selectionRect;
    slat_find_handler_t *self = (slat_find_handler_t *)base;
    slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_FIND_RESULT, self->slat_id);
    if (node != NULL) {
        node->ev.i32_a = (int32_t)count;
        node->ev.i32_b = (int32_t)activeMatchOrdinal;
        node->ev.i32_c = finalUpdate != 0 ? 1 : 0;
        push_ev_node(node);
    }
    CEF_RELEASE(browser);
}

static slat_find_handler_t *create_find_handler(uint64_t slat_id) {
    slat_find_handler_t *h = (slat_find_handler_t *)calloc(1, sizeof(slat_find_handler_t));
    if (h == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(h, cef_find_handler_t, slat_fh);
    h->slat_id = slat_id;
    h->cef.on_find_result = fh_on_find_result;
    return h;
}

// ---------------------------------------------------------------------------
// DownloadHandler
// ---------------------------------------------------------------------------

typedef struct {
    cef_download_handler_t cef;
    _Atomic int ref_count;
    uint64_t slat_id;
} slat_dl_handler_t;

DEFINE_CEF_RC_METHODS(slat_dl_handler_t, slat_dlh, noop_destroy)

static int CEF_CALLBACK dlh_can_download(
    cef_download_handler_t *base,
    cef_browser_t *browser,
    const cef_string_t *url,
    const cef_string_t *request_method
) {
    (void)base;
    (void)url;
    (void)request_method;
    CEF_RELEASE(browser);
    return 1;
}

static int CEF_CALLBACK dlh_on_before_download(
    cef_download_handler_t *base,
    cef_browser_t *browser,
    cef_download_item_t *download_item,
    const cef_string_t *suggested_name,
    cef_before_download_callback_t *callback
) {
    slat_dl_handler_t *self = (slat_dl_handler_t *)base;
    if (download_item == NULL) {
        CEF_RELEASE(callback);
        CEF_RELEASE(browser);
        return 0;
    }

    uint64_t download_id = (uint64_t)download_item->get_id(download_item);
    int64_t total_bytes = download_item->get_total_bytes(download_item);

    size_t ulen = 0;
    uint8_t *url = utf8_copy_from_userfree(download_item->get_url(download_item), &ulen);
    size_t nlen = 0;
    uint8_t *sname = utf8_copy_from_cef_str(suggested_name, &nlen);

    if (callback != NULL) {
        pthread_mutex_lock(&g_state_mu);
        if (g_pending_dl_len == g_pending_dl_cap) {
            size_t next_cap = g_pending_dl_cap == 0 ? 8 : g_pending_dl_cap * 2;
            slat_pending_download_t *next = (slat_pending_download_t *)realloc(
                g_pending_dl, next_cap * sizeof(slat_pending_download_t));
            if (next != NULL) {
                g_pending_dl = next;
                g_pending_dl_cap = next_cap;
            }
        }
        if (g_pending_dl_len < g_pending_dl_cap) {
            g_pending_dl[g_pending_dl_len].download_id = download_id;
            g_pending_dl[g_pending_dl_len].callback = callback;
            g_pending_dl_len++;
            callback = NULL; // ownership transferred
        }
        pthread_mutex_unlock(&g_state_mu);
    }

    slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_BEFORE_DOWNLOAD, self->slat_id);
    if (node != NULL) {
        node->ev.u64_a = download_id;
        node->ev.i64_a = total_bytes;
        ev_set_slot_owned(node, 0, url, ulen);
        ev_set_slot_owned(node, 1, sname, nlen);
        push_ev_node(node);
    } else {
        free(url);
        free(sname);
    }

    CEF_RELEASE(callback);
    CEF_RELEASE(download_item);
    CEF_RELEASE(browser);
    return 1;
}

static bool take_canceled_download_locked(uint64_t download_id) {
    for (size_t i = 0; i < g_canceled_dl_len; i++) {
        if (g_canceled_dl[i] == download_id) {
            g_canceled_dl[i] = g_canceled_dl[g_canceled_dl_len - 1];
            g_canceled_dl_len--;
            return true;
        }
    }
    return false;
}

static void CEF_CALLBACK dlh_on_download_updated(
    cef_download_handler_t *base,
    cef_browser_t *browser,
    cef_download_item_t *download_item,
    cef_download_item_callback_t *callback
) {
    slat_dl_handler_t *self = (slat_dl_handler_t *)base;
    if (download_item != NULL) {
        uint64_t download_id = (uint64_t)download_item->get_id(download_item);
        pthread_mutex_lock(&g_state_mu);
        bool should_cancel = take_canceled_download_locked(download_id);
        pthread_mutex_unlock(&g_state_mu);

        if (should_cancel && callback != NULL) {
            callback->cancel(callback);
            CEF_RELEASE(callback);
            CEF_RELEASE(download_item);
            CEF_RELEASE(browser);
            return;
        }

        int64_t received = download_item->get_received_bytes(download_item);
        int64_t total = download_item->get_total_bytes(download_item);
        uint32_t f = 0;
        if (download_item->is_complete(download_item) != 0) f |= 1u << 0;
        if (download_item->is_canceled(download_item) != 0) f |= 1u << 1;

        size_t plen = 0;
        uint8_t *full_path = utf8_copy_from_userfree(download_item->get_full_path(download_item), &plen);

        slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_DOWNLOAD_UPDATED, self->slat_id);
        if (node != NULL) {
            node->ev.u64_a = download_id;
            node->ev.i64_a = received;
            node->ev.i64_b = total;
            node->ev.flags = f;
            ev_set_slot_owned(node, 0, full_path, plen);
            push_ev_node(node);
        } else {
            free(full_path);
        }
    }
    CEF_RELEASE(callback);
    CEF_RELEASE(download_item);
    CEF_RELEASE(browser);
}

static slat_dl_handler_t *create_dl_handler(uint64_t slat_id) {
    slat_dl_handler_t *h = (slat_dl_handler_t *)calloc(1, sizeof(slat_dl_handler_t));
    if (h == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(h, cef_download_handler_t, slat_dlh);
    h->slat_id = slat_id;
    h->cef.can_download = dlh_can_download;
    h->cef.on_before_download = dlh_on_before_download;
    h->cef.on_download_updated = dlh_on_download_updated;
    return h;
}

void slat_cef_continue_download(uint64_t download_id, const uint8_t *dest_path, size_t dest_path_len) {
    cef_before_download_callback_t *cb = NULL;
    pthread_mutex_lock(&g_state_mu);
    for (size_t i = 0; i < g_pending_dl_len; i++) {
        if (g_pending_dl[i].download_id == download_id) {
            cb = g_pending_dl[i].callback;
            g_pending_dl[i] = g_pending_dl[g_pending_dl_len - 1];
            g_pending_dl_len--;
            break;
        }
    }
    pthread_mutex_unlock(&g_state_mu);

    if (cb != NULL) {
        cef_string_t p = {0};
        cef_str_set_bytes(&p, dest_path, dest_path_len);
        cb->cont(cb, &p, 0);
        cef_str_clear_safe(&p);
        CEF_RELEASE(cb);
    }
}

void slat_cef_cancel_download(uint64_t download_id) {
    pthread_mutex_lock(&g_state_mu);
    for (size_t i = 0; i < g_canceled_dl_len; i++) {
        if (g_canceled_dl[i] == download_id) {
            pthread_mutex_unlock(&g_state_mu);
            return;
        }
    }
    if (g_canceled_dl_len == g_canceled_dl_cap) {
        size_t next_cap = g_canceled_dl_cap == 0 ? 8 : g_canceled_dl_cap * 2;
        uint64_t *next = (uint64_t *)realloc(g_canceled_dl, next_cap * sizeof(uint64_t));
        if (next != NULL) {
            g_canceled_dl = next;
            g_canceled_dl_cap = next_cap;
        }
    }
    if (g_canceled_dl_len < g_canceled_dl_cap) {
        g_canceled_dl[g_canceled_dl_len++] = download_id;
    }
    pthread_mutex_unlock(&g_state_mu);
}

// ---------------------------------------------------------------------------
// ContextMenuHandler
// ---------------------------------------------------------------------------

typedef struct {
    cef_context_menu_handler_t cef;
    _Atomic int ref_count;
    uint64_t slat_id;
} slat_cm_handler_t;

DEFINE_CEF_RC_METHODS(slat_cm_handler_t, slat_cmh, noop_destroy)

static void CEF_CALLBACK cmh_on_before_context_menu(
    cef_context_menu_handler_t *base,
    cef_browser_t *browser,
    cef_frame_t *frame,
    cef_context_menu_params_t *params,
    cef_menu_model_t *model
) {
    (void)base;
    if (model != NULL) {
        model->clear(model);
    }
    CEF_RELEASE(model);
    CEF_RELEASE(params);
    CEF_RELEASE(frame);
    CEF_RELEASE(browser);
}

static int CEF_CALLBACK cmh_run_context_menu(
    cef_context_menu_handler_t *base,
    cef_browser_t *browser,
    cef_frame_t *frame,
    cef_context_menu_params_t *params,
    cef_menu_model_t *model,
    cef_run_context_menu_callback_t *callback
) {
    slat_cm_handler_t *self = (slat_cm_handler_t *)base;
    if (callback != NULL) {
        callback->cancel(callback);
    }
    slat_ev_node_t *node = alloc_ev_node(SLAT_CEF_EV_CONTEXT_MENU, self->slat_id);
    if (node != NULL) {
        uint32_t f = 0;
        if (browser != NULL) {
            if (browser->can_go_back(browser) != 0) f |= 1u << 2;
            if (browser->can_go_forward(browser) != 0) f |= 1u << 3;
        }
        if (params != NULL) {
            node->ev.f32_a = (float)params->get_xcoord(params);
            node->ev.f32_b = (float)params->get_ycoord(params);
            if (params->has_image_contents(params) != 0) f |= 1u << 0;
            if (params->is_editable(params) != 0) f |= 1u << 1;

            size_t l0 = 0, l1 = 0, l2 = 0, l3 = 0, l4 = 0;
            ev_set_slot_owned(node, 0, utf8_copy_from_userfree(params->get_link_url(params), &l0), l0);
            ev_set_slot_owned(node, 1, utf8_copy_from_userfree(params->get_source_url(params), &l1), l1);
            ev_set_slot_owned(node, 2, utf8_copy_from_userfree(params->get_selection_text(params), &l2), l2);
            ev_set_slot_owned(node, 3, utf8_copy_from_userfree(params->get_page_url(params), &l3), l3);
            ev_set_slot_owned(node, 4, utf8_copy_from_userfree(params->get_frame_url(params), &l4), l4);
        }
        node->ev.flags = f;
        push_ev_node(node);
    }

    CEF_RELEASE(callback);
    CEF_RELEASE(model);
    CEF_RELEASE(params);
    CEF_RELEASE(frame);
    CEF_RELEASE(browser);
    return 1;
}

static slat_cm_handler_t *create_cm_handler(uint64_t slat_id) {
    slat_cm_handler_t *h = (slat_cm_handler_t *)calloc(1, sizeof(slat_cm_handler_t));
    if (h == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(h, cef_context_menu_handler_t, slat_cmh);
    h->slat_id = slat_id;
    h->cef.on_before_context_menu = cmh_on_before_context_menu;
    h->cef.run_context_menu = cmh_run_context_menu;
    return h;
}

// ---------------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------------

typedef struct {
    cef_client_t cef;
    _Atomic int ref_count;
    slat_render_handler_t *rh;
    slat_display_handler_t *dh;
    slat_lifespan_handler_t *lsh;
    slat_load_handler_t *lh;
    slat_req_handler_t *reqh;
    slat_find_handler_t *fh;
    slat_dl_handler_t *dlh;
    slat_cm_handler_t *cmh;
} slat_client_t;

static void destroy_client(slat_client_t *self) {
    if (self->rh) CEF_RELEASE(&self->rh->cef);
    if (self->dh) CEF_RELEASE(&self->dh->cef);
    if (self->lsh) CEF_RELEASE(&self->lsh->cef);
    if (self->lh) CEF_RELEASE(&self->lh->cef);
    if (self->reqh) CEF_RELEASE(&self->reqh->cef);
    if (self->fh) CEF_RELEASE(&self->fh->cef);
    if (self->dlh) CEF_RELEASE(&self->dlh->cef);
    if (self->cmh) CEF_RELEASE(&self->cmh->cef);
}

DEFINE_CEF_RC_METHODS(slat_client_t, slat_cli, destroy_client)

static cef_render_handler_t *CEF_CALLBACK cli_get_rh(cef_client_t *base) {
    slat_client_t *s = (slat_client_t *)base;
    if (s->rh) { CEF_ADDREF(&s->rh->cef); return &s->rh->cef; }
    return NULL;
}
static cef_display_handler_t *CEF_CALLBACK cli_get_dh(cef_client_t *base) {
    slat_client_t *s = (slat_client_t *)base;
    if (s->dh) { CEF_ADDREF(&s->dh->cef); return &s->dh->cef; }
    return NULL;
}
static cef_life_span_handler_t *CEF_CALLBACK cli_get_lsh(cef_client_t *base) {
    slat_client_t *s = (slat_client_t *)base;
    if (s->lsh) { CEF_ADDREF(&s->lsh->cef); return &s->lsh->cef; }
    return NULL;
}
static cef_load_handler_t *CEF_CALLBACK cli_get_lh(cef_client_t *base) {
    slat_client_t *s = (slat_client_t *)base;
    if (s->lh) { CEF_ADDREF(&s->lh->cef); return &s->lh->cef; }
    return NULL;
}
static cef_request_handler_t *CEF_CALLBACK cli_get_reqh(cef_client_t *base) {
    slat_client_t *s = (slat_client_t *)base;
    if (s->reqh) { CEF_ADDREF(&s->reqh->cef); return &s->reqh->cef; }
    return NULL;
}
static cef_find_handler_t *CEF_CALLBACK cli_get_fh(cef_client_t *base) {
    slat_client_t *s = (slat_client_t *)base;
    if (s->fh) { CEF_ADDREF(&s->fh->cef); return &s->fh->cef; }
    return NULL;
}
static cef_download_handler_t *CEF_CALLBACK cli_get_dlh(cef_client_t *base) {
    slat_client_t *s = (slat_client_t *)base;
    if (s->dlh) { CEF_ADDREF(&s->dlh->cef); return &s->dlh->cef; }
    return NULL;
}
static cef_context_menu_handler_t *CEF_CALLBACK cli_get_cmh(cef_client_t *base) {
    slat_client_t *s = (slat_client_t *)base;
    if (s->cmh) { CEF_ADDREF(&s->cmh->cef); return &s->cmh->cef; }
    return NULL;
}

static slat_client_t *create_client(uint64_t slat_id, int32_t is_devtools) {
    slat_client_t *c = (slat_client_t *)calloc(1, sizeof(slat_client_t));
    if (c == NULL) {
        return NULL;
    }
    INIT_CEF_RC_BASE(c, cef_client_t, slat_cli);
    c->rh = create_render_handler(slat_id);
    c->dh = create_display_handler(slat_id);
    c->lsh = create_lifespan_handler(slat_id, is_devtools);
    c->cef.get_render_handler = cli_get_rh;
    c->cef.get_display_handler = cli_get_dh;
    c->cef.get_life_span_handler = cli_get_lsh;

    if (is_devtools == 0) {
        c->lh = create_load_handler(slat_id);
        c->reqh = create_req_handler(slat_id);
        c->fh = create_find_handler(slat_id);
        c->dlh = create_dl_handler(slat_id);
        c->cmh = create_cm_handler(slat_id);
        c->cef.get_load_handler = cli_get_lh;
        c->cef.get_request_handler = cli_get_reqh;
        c->cef.get_find_handler = cli_get_fh;
        c->cef.get_download_handler = cli_get_dlh;
        c->cef.get_context_menu_handler = cli_get_cmh;
    }
    return c;
}

// ---------------------------------------------------------------------------
// Dynamic Framework Loader & Helper Entrypoint
// ---------------------------------------------------------------------------

uint64_t slat_cef_current_exe_path(uint8_t *out_buf, size_t out_cap) {
    if (out_buf == NULL || out_cap == 0) {
        return 0;
    }
    uint32_t size = 0;
    (void)_NSGetExecutablePath(NULL, &size);
    if (size == 0) {
        return 0;
    }
    char *raw = (char *)malloc(size + 1);
    if (raw == NULL) {
        return 0;
    }
    if (_NSGetExecutablePath(raw, &size) != 0) {
        free(raw);
        return 0;
    }
    char resolved[PATH_MAX];
    const char *src = realpath(raw, resolved) != NULL ? resolved : raw;
    size_t len = strlen(src);
    size_t copy_len = len < out_cap ? len : out_cap;
    memcpy(out_buf, src, copy_len);
    free(raw);
    return (uint64_t)copy_len;
}

static bool resolve_framework_dir_from_exe(const char *exe_path, bool is_helper, char *out_fw_dir, size_t out_cap) {
    char copy[PATH_MAX];
    snprintf(copy, sizeof(copy), "%s", exe_path);
    char *slash = strrchr(copy, '/');
    if (slash == NULL) {
        return false;
    }
    *slash = '\0';

    const char *rel_candidates_helper[] = {
        "../../../../Chromium Embedded Framework.framework",
        "../../../Chromium Embedded Framework.framework",
        "../Frameworks/Chromium Embedded Framework.framework",
    };
    const char *rel_candidates_main[] = {
        "../Frameworks/Chromium Embedded Framework.framework",
        "Chromium Embedded Framework.framework",
    };

    const char **cands = is_helper ? rel_candidates_helper : rel_candidates_main;
    size_t count = is_helper ? 3 : 2;
    for (size_t i = 0; i < count; i++) {
        char probe[PATH_MAX];
        snprintf(probe, sizeof(probe), "%s/%s", copy, cands[i]);
        char canon[PATH_MAX];
        if (realpath(probe, canon) != NULL) {
            char bin[PATH_MAX];
            snprintf(bin, sizeof(bin), "%s/Chromium Embedded Framework", canon);
            if (file_exists_cstr(bin)) {
                snprintf(out_fw_dir, out_cap, "%s", canon);
                return true;
            }
        }
    }
    return false;
}

static bool load_cef_symbols_from_fw_dir(const char *fw_dir) {
    char bin_path[PATH_MAX];
    snprintf(bin_path, sizeof(bin_path), "%s/Chromium Embedded Framework", fw_dir);
    void *dl = dlopen(bin_path, RTLD_LAZY | RTLD_LOCAL | RTLD_FIRST);
    if (dl == NULL) {
        fprintf(stderr, "slat-engine: dlopen(%s) failed: %s\n", bin_path, dlerror());
        return false;
    }

    g_cef.dl_handle = dl;
    g_cef.api_hash = (pfn_cef_api_hash)dlsym(dl, "cef_api_hash");
    g_cef.execute_process = (pfn_cef_execute_process)dlsym(dl, "cef_execute_process");
    g_cef.initialize = (pfn_cef_initialize)dlsym(dl, "cef_initialize");
    g_cef.do_message_loop_work = (pfn_cef_do_message_loop_work)dlsym(dl, "cef_do_message_loop_work");
    g_cef.run_message_loop = (pfn_cef_run_message_loop)dlsym(dl, "cef_run_message_loop");
    g_cef.quit_message_loop = (pfn_cef_quit_message_loop)dlsym(dl, "cef_quit_message_loop");
    g_cef.shutdown = (pfn_cef_shutdown)dlsym(dl, "cef_shutdown");
    g_cef.post_task = (pfn_cef_post_task)dlsym(dl, "cef_post_task");
    g_cef.create_browser_sync =
        (pfn_cef_browser_host_create_browser_sync)dlsym(dl, "cef_browser_host_create_browser_sync");
    g_cef.get_global_context =
        (pfn_cef_request_context_get_global_context)dlsym(dl, "cef_request_context_get_global_context");
    g_cef.create_context =
        (pfn_cef_request_context_create_context)dlsym(dl, "cef_request_context_create_context");
    g_cef.value_create = (pfn_cef_value_create)dlsym(dl, "cef_value_create");
    g_cef.process_message_create =
        (pfn_cef_process_message_create)dlsym(dl, "cef_process_message_create");
    g_cef.utf8_to_utf16 = (pfn_cef_string_utf8_to_utf16)dlsym(dl, "cef_string_utf8_to_utf16");
    g_cef.utf16_to_utf8 = (pfn_cef_string_utf16_to_utf8)dlsym(dl, "cef_string_utf16_to_utf8");
    g_cef.utf16_clear = (pfn_cef_string_utf16_clear)dlsym(dl, "cef_string_utf16_clear");
    g_cef.utf8_clear = (pfn_cef_string_utf8_clear)dlsym(dl, "cef_string_utf8_clear");
    g_cef.userfree_utf16_free =
        (pfn_cef_string_userfree_utf16_free)dlsym(dl, "cef_string_userfree_utf16_free");

    if (g_cef.api_hash == NULL || g_cef.execute_process == NULL || g_cef.initialize == NULL) {
        fprintf(stderr, "slat-engine: missing required CEF symbols in %s\n", bin_path);
        return false;
    }

    (void)g_cef.api_hash(CEF_API_VERSION_LAST, 0);
    return true;
}

int32_t slat_cef_run_helper(void) {
    uint8_t exe_buf[PATH_MAX];
    uint64_t exe_len = slat_cef_current_exe_path(exe_buf, sizeof(exe_buf) - 1);
    if (exe_len == 0) {
        return 1;
    }
    exe_buf[exe_len] = '\0';

    char fw_dir[PATH_MAX];
    if (!resolve_framework_dir_from_exe((const char *)exe_buf, true, fw_dir, sizeof(fw_dir))) {
        fprintf(stderr, "slat-engine-helper: could not locate CEF framework from %s\n", (const char *)exe_buf);
        return 1;
    }

    int argc = *_NSGetArgc();
    char **argv = *_NSGetArgv();

    // Initialize macOS CEF sandbox dynamically from Libraries/libcef_sandbox.dylib before loading CEF.
    void *sb_dl = NULL;
    void *sb_ctx = NULL;
    pfn_cef_sandbox_destroy sb_destroy = NULL;
    char sb_path[PATH_MAX];
    snprintf(sb_path, sizeof(sb_path), "%s/Libraries/libcef_sandbox.dylib", fw_dir);
    if (file_exists_cstr(sb_path)) {
        sb_dl = dlopen(sb_path, RTLD_LAZY | RTLD_LOCAL | RTLD_FIRST);
        if (sb_dl != NULL) {
            pfn_cef_sandbox_initialize sb_init =
                (pfn_cef_sandbox_initialize)dlsym(sb_dl, "cef_sandbox_initialize");
            sb_destroy = (pfn_cef_sandbox_destroy)dlsym(sb_dl, "cef_sandbox_destroy");
            if (sb_init != NULL) {
                sb_ctx = sb_init(argc, argv);
            }
        }
    }

    if (!load_cef_symbols_from_fw_dir(fw_dir)) {
        if (sb_ctx != NULL && sb_destroy != NULL) {
            sb_destroy(sb_ctx);
        }
        return 1;
    }

    cef_main_args_t main_args = { .argc = argc, .argv = argv };
    int code = g_cef.execute_process(&main_args, NULL, NULL);

    if (sb_ctx != NULL && sb_destroy != NULL) {
        sb_destroy(sb_ctx);
    }
    if (sb_dl != NULL) {
        dlclose(sb_dl);
    }
    return (int32_t)code;
}

int32_t slat_cef_load_main_framework(const uint8_t *exe_path, size_t exe_path_len) {
    char *exe_cstr = dup_bytes_cstr(exe_path, exe_path_len);
    if (exe_cstr == NULL) {
        return 0;
    }
    char fw_dir[PATH_MAX];
    bool ok = resolve_framework_dir_from_exe(exe_cstr, false, fw_dir, sizeof(fw_dir));
    free(exe_cstr);
    if (!ok) {
        return 0;
    }
    return load_cef_symbols_from_fw_dir(fw_dir) ? 1 : 0;
}

void slat_cef_init_ns_application(void) {
    @autoreleasepool {
        SlatNsApplication *app = (SlatNsApplication *)[SlatNsApplication sharedApplication];
        [app setActivationPolicy:NSApplicationActivationPolicyProhibited];
    }
}

int32_t slat_cef_execute_process(void) {
    if (g_cef.execute_process == NULL) {
        return -1;
    }
    if (g_app == NULL) {
        g_app = create_app();
    }
    cef_main_args_t main_args = { .argc = *_NSGetArgc(), .argv = *_NSGetArgv() };
    CEF_ADDREF(&g_app->cef);
    return (int32_t)g_cef.execute_process(&main_args, &g_app->cef, NULL);
}

int32_t slat_cef_initialize(
    const uint8_t *subprocess_path,
    size_t subprocess_path_len,
    const uint8_t *framework_dir,
    size_t framework_dir_len,
    const uint8_t *main_bundle_dir,
    size_t main_bundle_dir_len,
    const uint8_t *root_cache_path,
    size_t root_cache_path_len,
    uint16_t debug_port
) {
    if (g_cef.initialize == NULL) {
        return 0;
    }
    if (g_app == NULL) {
        g_app = create_app();
    }
    cef_main_args_t main_args = { .argc = *_NSGetArgc(), .argv = *_NSGetArgv() };

    cef_settings_t settings;
    memset(&settings, 0, sizeof(settings));
    settings.size = sizeof(cef_settings_t);
    settings.no_sandbox = 0;
    settings.external_message_pump = 1;
    settings.windowless_rendering_enabled = 1;
    settings.remote_debugging_port = (int)debug_port;
    settings.persist_session_cookies = 1;

    cef_str_set_bytes(&settings.browser_subprocess_path, subprocess_path, subprocess_path_len);
    cef_str_set_bytes(&settings.framework_dir_path, framework_dir, framework_dir_len);
    cef_str_set_bytes(&settings.main_bundle_path, main_bundle_dir, main_bundle_dir_len);
    cef_str_set_bytes(&settings.root_cache_path, root_cache_path, root_cache_path_len);

    CEF_ADDREF(&g_app->cef);
    int ok = g_cef.initialize(&main_args, &settings, &g_app->cef, NULL);

    cef_str_clear_safe(&settings.browser_subprocess_path);
    cef_str_clear_safe(&settings.framework_dir_path);
    cef_str_clear_safe(&settings.main_bundle_path);
    cef_str_clear_safe(&settings.root_cache_path);

    return ok != 0 ? 1 : 0;
}

void slat_cef_do_message_loop_work(void) {
    if (g_cef.do_message_loop_work != NULL) {
        g_cef.do_message_loop_work();
    }
}

void slat_cef_run_message_loop(void) {
    if (g_cef.run_message_loop != NULL) {
        g_cef.run_message_loop();
    }
}

void slat_cef_quit_message_loop(void) {
    if (g_cef.quit_message_loop != NULL) {
        g_cef.quit_message_loop();
    }
}

void slat_cef_shutdown(void) {
    // Cancel and release any pending async callbacks before cef_shutdown.
    pthread_mutex_lock(&g_state_mu);
    for (size_t i = 0; i < g_pending_res_len; i++) {
        if (g_pending_res[i].callback != NULL) {
            g_pending_res[i].callback->cancel(g_pending_res[i].callback);
            CEF_RELEASE(g_pending_res[i].callback);
        }
        CEF_RELEASE(g_pending_res[i].request);
    }
    g_pending_res_len = 0;

    for (size_t i = 0; i < g_pending_dl_len; i++) {
        CEF_RELEASE(g_pending_dl[i].callback);
    }
    g_pending_dl_len = 0;

    for (size_t i = 0; i < g_slots_len; i++) {
        CEF_RELEASE(g_slots[i].devtools_reg);
        g_slots[i].devtools_reg = NULL;
        CEF_RELEASE(g_slots[i].browser);
        g_slots[i].browser = NULL;
    }
    g_slots_len = 0;

    for (size_t i = 0; i < g_containers_len; i++) {
        if (g_containers[i].ctx != NULL) {
            CEF_RELEASE_BASE(&g_containers[i].ctx->base.base);
        }
        free(g_containers[i].cache_path);
    }
    g_containers_len = 0;
    pthread_mutex_unlock(&g_state_mu);

    // Drain queued events and release any held IOSurfaces.
    free_ev_node(g_current_ev);
    g_current_ev = NULL;
    pthread_mutex_lock(&g_ev_mu);
    slat_ev_node_t *cur = g_ev_head;
    g_ev_head = NULL;
    g_ev_tail = NULL;
    pthread_mutex_unlock(&g_ev_mu);
    while (cur != NULL) {
        slat_ev_node_t *next = cur->next;
        if (cur->ev.kind == SLAT_CEF_EV_ACCEL_PAINT && cur->ev.u64_a != 0) {
            CFRelease((CFTypeRef)(uintptr_t)cur->ev.u64_a);
        }
        free_ev_node(cur);
        cur = next;
    }

    if (g_app != NULL) {
        CEF_RELEASE(&g_app->cef);
        g_app = NULL;
    }

    if (g_cef.shutdown != NULL) {
        g_cef.shutdown();
    }
}

// ---------------------------------------------------------------------------
// Ephemeral Port & Local DevTools /json/list HTTP Fetch
// ---------------------------------------------------------------------------

uint16_t slat_cef_pick_ephemeral_port(void) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) {
        return 0;
    }
    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr.sin_port = 0;
    if (bind(fd, (struct sockaddr *)&addr, sizeof(addr)) != 0) {
        close(fd);
        return 0;
    }
    socklen_t len = sizeof(addr);
    uint16_t port = 0;
    if (getsockname(fd, (struct sockaddr *)&addr, &len) == 0) {
        port = ntohs(addr.sin_port);
    }
    close(fd);
    return port;
}

uint64_t slat_cef_fetch_devtools_json_list(uint16_t port, uint8_t *out_buf, size_t out_cap) {
    if (port == 0 || out_buf == NULL || out_cap == 0) {
        return 0;
    }
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) {
        return 0;
    }
    struct timeval tv = { .tv_sec = 0, .tv_usec = 500000 };
    (void)setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    (void)setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));

    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    addr.sin_port = htons(port);

    if (connect(fd, (struct sockaddr *)&addr, sizeof(addr)) != 0) {
        close(fd);
        return 0;
    }

    char req[160];
    int req_len = snprintf(
        req,
        sizeof(req),
        "GET /json/list HTTP/1.1\r\nHost: 127.0.0.1:%u\r\nConnection: close\r\n\r\n",
        (unsigned)port
    );
    if (req_len <= 0 || send(fd, req, (size_t)req_len, 0) != req_len) {
        close(fd);
        return 0;
    }

    size_t cap = 65536;
    char *raw = (char *)malloc(cap);
    if (raw == NULL) {
        close(fd);
        return 0;
    }
    size_t total = 0;
    for (;;) {
        if (total + 4096 > cap) {
            if (cap >= 1024 * 1024) {
                break;
            }
            size_t next_cap = cap * 2;
            char *next = (char *)realloc(raw, next_cap);
            if (next == NULL) {
                break;
            }
            raw = next;
            cap = next_cap;
        }
        ssize_t n = recv(fd, raw + total, cap - total - 1, 0);
        if (n <= 0) {
            break;
        }
        total += (size_t)n;
    }
    close(fd);
    raw[total] = '\0';

    const char *body = strstr(raw, "\r\n\r\n");
    if (body != NULL) {
        body += 4;
    } else {
        body = raw;
    }
    size_t body_len = total - (size_t)(body - raw);
    size_t copy_len = body_len < out_cap ? body_len : out_cap;
    memcpy(out_buf, body, copy_len);
    free(raw);
    return (uint64_t)copy_len;
}

// ---------------------------------------------------------------------------
// Browser & Viewport Operations
// ---------------------------------------------------------------------------

void slat_cef_set_viewport(
    uint64_t slat_id,
    float width_pt,
    float height_pt,
    float scale,
    int32_t visible
) {
    pthread_mutex_lock(&g_state_mu);
    slat_browser_slot_t *slot = get_or_create_slot_locked(slat_id);
    if (slot != NULL) {
        if (isfinite(width_pt) && width_pt > 0.0f) slot->width_pt = width_pt;
        if (isfinite(height_pt) && height_pt > 0.0f) slot->height_pt = height_pt;
        if (isfinite(scale) && scale > 0.0f) slot->scale = scale;
        slot->visible = visible != 0;
    }
    pthread_mutex_unlock(&g_state_mu);
}

static cef_request_context_t *get_or_create_container_context(const uint8_t *path, size_t path_len) {
    if (path == NULL || path_len == 0 || g_cef.create_context == NULL) {
        return NULL;
    }
    char *cpath = dup_bytes_cstr(path, path_len);
    if (cpath == NULL) {
        return NULL;
    }

    pthread_mutex_lock(&g_state_mu);
    for (size_t i = 0; i < g_containers_len; i++) {
        if (strcmp(g_containers[i].cache_path, cpath) == 0 && g_containers[i].ctx != NULL) {
            cef_request_context_t *existing = g_containers[i].ctx;
            existing->base.base.add_ref(&existing->base.base);
            pthread_mutex_unlock(&g_state_mu);
            free(cpath);
            return existing;
        }
    }
    pthread_mutex_unlock(&g_state_mu);

    cef_request_context_settings_t settings;
    memset(&settings, 0, sizeof(settings));
    settings.size = sizeof(cef_request_context_settings_t);
    settings.persist_session_cookies = 1;
    cef_str_set_cstr(&settings.cache_path, cpath);

    slat_rc_handler_t *handler = create_rc_handler();
    cef_request_context_t *ctx = g_cef.create_context(&settings, handler != NULL ? &handler->cef : NULL);
    cef_str_clear_safe(&settings.cache_path);

    if (ctx == NULL) {
        free(cpath);
        return NULL;
    }

    apply_locked_prefs_to_context(ctx);

    pthread_mutex_lock(&g_state_mu);
    if (g_containers_len == g_containers_cap) {
        size_t next_cap = g_containers_cap == 0 ? 8 : g_containers_cap * 2;
        slat_container_ctx_t *next = (slat_container_ctx_t *)realloc(
            g_containers, next_cap * sizeof(slat_container_ctx_t));
        if (next != NULL) {
            g_containers = next;
            g_containers_cap = next_cap;
        }
    }
    if (g_containers_len < g_containers_cap) {
        ctx->base.base.add_ref(&ctx->base.base);
        g_containers[g_containers_len].cache_path = cpath;
        g_containers[g_containers_len].ctx = ctx;
        g_containers_len++;
        cpath = NULL;
    }
    pthread_mutex_unlock(&g_state_mu);
    free(cpath);
    return ctx;
}

int32_t slat_cef_create_browser(
    uint64_t slat_id,
    const uint8_t *url,
    size_t url_len,
    const uint8_t *container_cache_path,
    size_t container_cache_path_len,
    int32_t is_devtools
) {
    if (g_cef.create_browser_sync == NULL) {
        return 0;
    }
    slat_client_t *client = create_client(slat_id, is_devtools);
    if (client == NULL) {
        return 0;
    }

    cef_window_info_t wi;
    memset(&wi, 0, sizeof(wi));
    wi.size = sizeof(cef_window_info_t);
    wi.windowless_rendering_enabled = 1;
    wi.shared_texture_enabled = 1;

    cef_browser_settings_t bs;
    memset(&bs, 0, sizeof(bs));
    bs.size = sizeof(cef_browser_settings_t);
    bs.windowless_frame_rate = 120;

    cef_string_t cef_url = {0};
    cef_str_set_bytes(&cef_url, url, url_len);

    cef_request_context_t *req_ctx =
        get_or_create_container_context(container_cache_path, container_cache_path_len);

    // create_browser_sync consumes `client` and `req_ctx` (if non-null).
    cef_browser_t *browser = g_cef.create_browser_sync(
        &wi,
        &client->cef,
        &cef_url,
        &bs,
        NULL,
        req_ctx
    );
    cef_str_clear_safe(&cef_url);

    if (browser == NULL) {
        return 0;
    }

    cef_browser_t *old_b = NULL;
    pthread_mutex_lock(&g_state_mu);
    slat_browser_slot_t *slot = get_or_create_slot_locked(slat_id);
    if (slot != NULL) {
        old_b = slot->browser;
        slot->browser = browser;
        CEF_ADDREF(browser);
    }
    pthread_mutex_unlock(&g_state_mu);
    CEF_RELEASE(old_b);

    attach_devtools_observer_if_needed(slat_id, browser, is_devtools);

    cef_browser_host_t *host = browser->get_host(browser);
    if (host != NULL) {
        if (is_devtools != 0) {
            host->was_resized(host);
        }
        host->set_focus(host, 1);
        CEF_RELEASE(host);
    }

    CEF_RELEASE(browser);
    return 1;
}

void slat_cef_close_browser(uint64_t slat_id, int32_t force_close) {
    cef_browser_t *b = NULL;
    cef_registration_t *reg = NULL;

    pthread_mutex_lock(&g_state_mu);
    for (size_t i = 0; i < g_slots_len; i++) {
        if (g_slots[i].slat_id == slat_id) {
            b = g_slots[i].browser;
            reg = g_slots[i].devtools_reg;
            g_slots[i] = g_slots[g_slots_len - 1];
            g_slots_len--;
            break;
        }
    }
    pthread_mutex_unlock(&g_state_mu);

    CEF_RELEASE(reg);
    if (b != NULL) {
        cef_browser_host_t *host = b->get_host(b);
        if (host != NULL) {
            host->close_browser(host, force_close != 0 ? 1 : 0);
            CEF_RELEASE(host);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_load_url(uint64_t slat_id, const uint8_t *url, size_t url_len) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b == NULL) {
        return;
    }
    cef_frame_t *mf = b->get_main_frame(b);
    if (mf != NULL) {
        cef_string_t s = {0};
        cef_str_set_bytes(&s, url, url_len);
        mf->load_url(mf, &s);
        cef_str_clear_safe(&s);
        CEF_RELEASE(mf);
    }
    CEF_RELEASE(b);
}

void slat_cef_go_back(uint64_t slat_id) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        if (b->can_go_back(b) != 0) {
            b->go_back(b);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_go_forward(uint64_t slat_id) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        if (b->can_go_forward(b) != 0) {
            b->go_forward(b);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_reload(uint64_t slat_id, int32_t ignore_cache) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        if (ignore_cache != 0) {
            b->reload_ignore_cache(b);
        } else {
            b->reload(b);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_stop_load(uint64_t slat_id) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        b->stop_load(b);
        CEF_RELEASE(b);
    }
}

void slat_cef_was_resized(uint64_t slat_id) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        cef_browser_host_t *host = b->get_host(b);
        if (host != NULL) {
            host->was_resized(host);
            CEF_RELEASE(host);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_was_hidden(uint64_t slat_id, int32_t hidden) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        cef_browser_host_t *host = b->get_host(b);
        if (host != NULL) {
            host->was_hidden(host, hidden != 0 ? 1 : 0);
            CEF_RELEASE(host);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_set_focus(uint64_t slat_id, int32_t focus) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        cef_browser_host_t *host = b->get_host(b);
        if (host != NULL) {
            host->set_focus(host, focus != 0 ? 1 : 0);
            CEF_RELEASE(host);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_set_zoom_level(uint64_t slat_id, double zoom_level) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        cef_browser_host_t *host = b->get_host(b);
        if (host != NULL) {
            host->set_zoom_level(host, zoom_level);
            CEF_RELEASE(host);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_send_mouse_move(
    uint64_t slat_id,
    int32_t x,
    int32_t y,
    uint32_t modifiers,
    int32_t mouse_leave
) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        cef_browser_host_t *host = b->get_host(b);
        if (host != NULL) {
            cef_mouse_event_t ev = { .x = x, .y = y, .modifiers = modifiers };
            host->send_mouse_move_event(host, &ev, mouse_leave != 0 ? 1 : 0);
            CEF_RELEASE(host);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_send_mouse_click(
    uint64_t slat_id,
    int32_t x,
    int32_t y,
    uint32_t modifiers,
    int32_t button,
    int32_t mouse_up,
    int32_t click_count
) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        cef_browser_host_t *host = b->get_host(b);
        if (host != NULL) {
            cef_mouse_event_t ev = { .x = x, .y = y, .modifiers = modifiers };
            cef_mouse_button_type_t btn = MBT_LEFT;
            if (button == 1) btn = MBT_MIDDLE;
            else if (button == 2) btn = MBT_RIGHT;
            host->send_mouse_click_event(host, &ev, btn, mouse_up != 0 ? 1 : 0, click_count);
            CEF_RELEASE(host);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_send_mouse_wheel(
    uint64_t slat_id,
    int32_t x,
    int32_t y,
    uint32_t modifiers,
    int32_t delta_x,
    int32_t delta_y
) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        cef_browser_host_t *host = b->get_host(b);
        if (host != NULL) {
            cef_mouse_event_t ev = { .x = x, .y = y, .modifiers = modifiers };
            host->send_mouse_wheel_event(host, &ev, delta_x, delta_y);
            CEF_RELEASE(host);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_send_key_event(
    uint64_t slat_id,
    int32_t event_type,
    uint32_t modifiers,
    int32_t windows_key_code,
    int32_t native_key_code,
    uint16_t character,
    uint16_t unmodified_character
) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        cef_browser_host_t *host = b->get_host(b);
        if (host != NULL) {
            cef_key_event_t ev;
            memset(&ev, 0, sizeof(ev));
            ev.size = sizeof(cef_key_event_t);
            ev.type = (cef_key_event_type_t)event_type;
            ev.modifiers = modifiers;
            ev.windows_key_code = windows_key_code;
            ev.native_key_code = native_key_code;
            ev.is_system_key = 0;
            ev.character = (char16_t)character;
            ev.unmodified_character = (char16_t)unmodified_character;
            ev.focus_on_editable_field = 0;
            host->send_key_event(host, &ev);
            CEF_RELEASE(host);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_find(
    uint64_t slat_id,
    const uint8_t *query,
    size_t query_len,
    int32_t forward,
    int32_t match_case,
    int32_t find_next
) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        cef_browser_host_t *host = b->get_host(b);
        if (host != NULL) {
            cef_string_t q = {0};
            cef_str_set_bytes(&q, query, query_len);
            host->find(host, &q, forward != 0 ? 1 : 0, match_case != 0 ? 1 : 0, find_next != 0 ? 1 : 0);
            cef_str_clear_safe(&q);
            CEF_RELEASE(host);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_stop_finding(uint64_t slat_id, int32_t clear_selection) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b != NULL) {
        cef_browser_host_t *host = b->get_host(b);
        if (host != NULL) {
            host->stop_finding(host, clear_selection != 0 ? 1 : 0);
            CEF_RELEASE(host);
        }
        CEF_RELEASE(b);
    }
}

void slat_cef_edit_action(uint64_t slat_id, int32_t action) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b == NULL) {
        return;
    }
    cef_frame_t *frame = b->get_focused_frame(b);
    if (frame == NULL) {
        frame = b->get_main_frame(b);
    }
    if (frame != NULL) {
        switch (action) {
            case 0: frame->copy(frame); break;
            case 1: frame->cut(frame); break;
            case 2: frame->paste(frame); break;
            case 3: frame->select_all(frame); break;
            case 4: frame->undo(frame); break;
            case 5: frame->redo(frame); break;
            default: break;
        }
        CEF_RELEASE(frame);
    }
    CEF_RELEASE(b);
}

void slat_cef_execute_javascript(uint64_t slat_id, const uint8_t *code, size_t code_len) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b == NULL) {
        return;
    }
    cef_frame_t *mf = b->get_main_frame(b);
    if (mf != NULL) {
        cef_string_t js = {0};
        cef_string_t url = {0};
        cef_str_set_bytes(&js, code, code_len);
        mf->execute_java_script(mf, &js, &url, 0);
        cef_str_clear_safe(&js);
        CEF_RELEASE(mf);
    }
    CEF_RELEASE(b);
}

int32_t slat_cef_send_dev_tools_message(uint64_t slat_id, const uint8_t *json, size_t json_len) {
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b == NULL) {
        return 0;
    }
    int ok = 0;
    cef_browser_host_t *host = b->get_host(b);
    if (host != NULL) {
        ok = host->send_dev_tools_message(host, json, json_len);
        CEF_RELEASE(host);
    }
    CEF_RELEASE(b);
    return ok != 0 ? 1 : 0;
}

void slat_cef_send_farble_process_msg(uint64_t slat_id, const uint8_t *csv, size_t csv_len) {
    if (g_cef.process_message_create == NULL) {
        return;
    }
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b == NULL) {
        return;
    }
    cef_frame_t *mf = b->get_main_frame(b);
    if (mf != NULL) {
        cef_string_t name = {0};
        cef_str_set_cstr(&name, "slat.farble_disabled_hosts");
        cef_process_message_t *msg = g_cef.process_message_create(&name);
        cef_str_clear_safe(&name);
        if (msg != NULL) {
            cef_list_value_t *args = msg->get_argument_list(msg);
            if (args != NULL) {
                cef_string_t val = {0};
                cef_str_set_bytes(&val, csv, csv_len);
                (void)args->set_string(args, 0, &val);
                cef_str_clear_safe(&val);
                CEF_RELEASE(args);
            }
            // send_process_message consumes `msg`.
            mf->send_process_message(mf, PID_RENDERER, msg);
        }
        CEF_RELEASE(mf);
    }
    CEF_RELEASE(b);
}

uint64_t slat_cef_get_main_frame_url(uint64_t slat_id, uint8_t *out_buf, size_t out_cap) {
    if (out_buf == NULL || out_cap == 0) {
        return 0;
    }
    cef_browser_t *b = borrow_browser_addref(slat_id);
    if (b == NULL) {
        return 0;
    }
    uint64_t written = 0;
    cef_frame_t *mf = b->get_main_frame(b);
    if (mf != NULL) {
        size_t ulen = 0;
        uint8_t *ustr = utf8_copy_from_userfree(mf->get_url(mf), &ulen);
        if (ustr != NULL && ulen > 0) {
            size_t n = ulen < out_cap ? ulen : out_cap;
            memcpy(out_buf, ustr, n);
            written = (uint64_t)n;
        }
        free(ustr);
        CEF_RELEASE(mf);
    }
    CEF_RELEASE(b);
    return written;
}
