#pragma once
#include <stddef.h>
#include <stdint.h>

// Event kinds emitted from CEF handlers into the thread-safe event queue polled by Blood.
#define SLAT_CEF_EV_NONE                  0
#define SLAT_CEF_EV_ACCEL_PAINT           1
#define SLAT_CEF_EV_ADDRESS_CHANGE        2
#define SLAT_CEF_EV_TITLE_CHANGE          3
#define SLAT_CEF_EV_CURSOR_CHANGE         4
#define SLAT_CEF_EV_BEFORE_POPUP          5
#define SLAT_CEF_EV_BROWSER_CREATED       6
#define SLAT_CEF_EV_BEFORE_CLOSE          7
#define SLAT_CEF_EV_LOADING_STATE_CHANGE  8
#define SLAT_CEF_EV_LOAD_END              9
#define SLAT_CEF_EV_LOAD_ERROR            10
#define SLAT_CEF_EV_BEFORE_RESOURCE_LOAD  11
#define SLAT_CEF_EV_RENDER_TERMINATED     12
#define SLAT_CEF_EV_FIND_RESULT           13
#define SLAT_CEF_EV_BEFORE_DOWNLOAD       14
#define SLAT_CEF_EV_DOWNLOAD_UPDATED      15
#define SLAT_CEF_EV_CONTEXT_MENU          16
#define SLAT_CEF_EV_DEVTOOLS_RESULT       17
#define SLAT_CEF_EV_DEVTOOLS_EVENT        18

// Flat C ABI struct matching Blood `@repr(C) struct RawCefEvent`.
typedef struct {
    int32_t kind;
    uint32_t flags;
    uint64_t slat_id;
    uint64_t u64_a;
    uint64_t u64_b;
    int64_t i64_a;
    int64_t i64_b;
    int32_t i32_a;
    int32_t i32_b;
    int32_t i32_c;
    int32_t i32_d;
    float f32_a;
    float f32_b;
    uint64_t len0;
    uint64_t len1;
    uint64_t len2;
    uint64_t len3;
    uint64_t len4;
} slat_cef_event_t;

// Process & framework helpers.
uint64_t slat_cef_current_exe_path(uint8_t *out_buf, size_t out_cap);
int32_t slat_cef_run_helper(void);
int32_t slat_cef_load_main_framework(const uint8_t *exe_path, size_t exe_path_len);
void slat_cef_init_ns_application(void);

// Pre-init configuration (locked prefs, command-line switches, child process switches).
void slat_cef_register_pref_bool(const uint8_t *name, size_t name_len, int32_t value);
void slat_cef_register_pref_int(const uint8_t *name, size_t name_len, int32_t value);
void slat_cef_register_pref_str(
    const uint8_t *name,
    size_t name_len,
    const uint8_t *value,
    size_t value_len
);
void slat_cef_set_app_config(
    const uint8_t *disable_features,
    size_t disable_features_len,
    const uint8_t *farble_seed,
    size_t farble_seed_len,
    const uint8_t *widevine_path,
    size_t widevine_path_len,
    uint16_t debug_port
);
void slat_cef_set_disabled_shield_hosts(const uint8_t *csv, size_t csv_len);

// CEF lifecycle & message loop.
int32_t slat_cef_execute_process(void);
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
);
void slat_cef_do_message_loop_work(void);
void slat_cef_run_message_loop(void);
void slat_cef_quit_message_loop(void);
void slat_cef_shutdown(void);

// Policy RPC opcodes executed synchronously by the dedicated Blood policy_worker task.
#define SLAT_POLICY_OP_SHUTDOWN          0
#define SLAT_POLICY_OP_RESOURCE_LOAD     1
#define SLAT_POLICY_OP_RELOAD_FILTERS    2
#define SLAT_POLICY_OP_SET_SITE_SHIELD   3
#define SLAT_POLICY_OP_REMOVE_SLAT       4
#define SLAT_POLICY_OP_LOAD_END          5
#define SLAT_POLICY_OP_LOAD_ERROR        6

// Flat C ABI header matching Blood `@repr(C) struct RawPolicyReq`.
typedef struct {
    int32_t op;
    int32_t flag;
    int32_t rtype;
    int32_t _pad;
    uint64_t slat_id;
    uint64_t len0;
    uint64_t len1;
    uint64_t len2;
} slat_policy_req_hdr_t;

// Event queue polling & zero-latency CFRunLoop wakeup.
int32_t slat_cef_poll_event(slat_cef_event_t *out_ev);
uint64_t slat_cef_event_copy_bytes(int32_t slot, uint8_t *out_buf, size_t out_cap);
void slat_cef_pump_runloop_once(int32_t max_timeout_ms);
void slat_cef_wake_main_loop(void);
void slat_cef_wake_event_loop(void);
void slat_cef_surface_release(uint64_t surface_ref);

// Direct zero-hop Mach IOSurface transmitter used by rh_on_accelerated_paint.
int32_t slat_cef_connect_mach_tx(const uint8_t *service_name, size_t service_name_len);
void slat_cef_close_mach_tx(void);

// Synchronous policy worker RPC (TID_IO & UI -> Blood policy_worker).
int32_t slat_cef_policy_wait_req(slat_policy_req_hdr_t *out_req);
uint64_t slat_cef_policy_copy_slot(int32_t slot, uint8_t *out_buf, size_t out_cap);
void slat_cef_policy_reply_resource(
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
);
void slat_cef_policy_reply_str(int32_t status, const uint8_t *out_str, size_t out_str_len);
int32_t slat_cef_policy_call(
    int32_t op,
    uint64_t slat_id,
    int32_t flag,
    const uint8_t *arg0,
    size_t arg0_len,
    uint8_t *out_buf,
    size_t out_cap,
    uint64_t *out_len
);
uint64_t slat_cef_policy_copy_ui_out(uint8_t *out_buf, size_t out_cap);
void slat_cef_policy_shutdown(void);

// Ephemeral port & local DevTools /json/list fetch.
uint16_t slat_cef_pick_ephemeral_port(void);
uint64_t slat_cef_fetch_devtools_json_list(uint16_t port, uint8_t *out_buf, size_t out_cap);

// Browser & viewport operations.
int32_t slat_cef_set_viewport(
    uint64_t slat_id,
    float width_pt,
    float height_pt,
    float scale,
    int32_t visible,
    int32_t reset_slot
);
int32_t slat_cef_create_browser(
    uint64_t slat_id,
    const uint8_t *url,
    size_t url_len,
    const uint8_t *container_cache_path,
    size_t container_cache_path_len,
    int32_t is_devtools
);
void slat_cef_close_browser(uint64_t slat_id, int32_t force_close);
void slat_cef_load_url(uint64_t slat_id, const uint8_t *url, size_t url_len);
void slat_cef_go_back(uint64_t slat_id);
void slat_cef_go_forward(uint64_t slat_id);
void slat_cef_reload(uint64_t slat_id, int32_t ignore_cache);
void slat_cef_stop_load(uint64_t slat_id);
void slat_cef_was_resized(uint64_t slat_id);
void slat_cef_was_hidden(uint64_t slat_id, int32_t hidden);
void slat_cef_set_focus(uint64_t slat_id, int32_t focus);
void slat_cef_set_zoom_level(uint64_t slat_id, double zoom_level);
void slat_cef_send_mouse_move(
    uint64_t slat_id,
    int32_t x,
    int32_t y,
    uint32_t modifiers,
    int32_t mouse_leave
);
void slat_cef_send_mouse_click(
    uint64_t slat_id,
    int32_t x,
    int32_t y,
    uint32_t modifiers,
    int32_t button,
    int32_t mouse_up,
    int32_t click_count
);
void slat_cef_send_mouse_wheel(
    uint64_t slat_id,
    int32_t x,
    int32_t y,
    uint32_t modifiers,
    int32_t delta_x,
    int32_t delta_y
);
void slat_cef_send_key_event(
    uint64_t slat_id,
    int32_t event_type,
    uint32_t modifiers,
    int32_t windows_key_code,
    int32_t native_key_code,
    uint16_t character,
    uint16_t unmodified_character
);
void slat_cef_find(
    uint64_t slat_id,
    const uint8_t *query,
    size_t query_len,
    int32_t forward,
    int32_t match_case,
    int32_t find_next
);
void slat_cef_stop_finding(uint64_t slat_id, int32_t clear_selection);
void slat_cef_edit_action(uint64_t slat_id, int32_t action);
void slat_cef_execute_javascript(uint64_t slat_id, const uint8_t *code, size_t code_len);
int32_t slat_cef_send_dev_tools_message(uint64_t slat_id, const uint8_t *json, size_t json_len);
void slat_cef_send_farble_process_msg(uint64_t slat_id, const uint8_t *csv, size_t csv_len);
uint64_t slat_cef_get_main_frame_url(uint64_t slat_id, uint8_t *out_buf, size_t out_cap);

// Async callback completion for downloads.
void slat_cef_continue_download(uint64_t download_id, const uint8_t *dest_path, size_t dest_path_len);
void slat_cef_cancel_download(uint64_t download_id);
