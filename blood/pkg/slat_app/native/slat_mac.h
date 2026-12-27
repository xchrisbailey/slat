#ifndef SLAT_MAC_H
#define SLAT_MAC_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/// Registers all `.ttf` and `.otf` font files in `dir_path` for the current process
/// via `CTFontManagerRegisterFontsForURL`. Returns count of registered fonts, or -1 on error.
int32_t slat_mac_register_fonts(const uint8_t *dir_path, size_t dir_len);

/// Loads an `.icns` image from `icns_path` and installs it as `NSApp.applicationIconImage`.
/// Returns 1 on success, 0 otherwise.
int32_t slat_mac_set_app_icon(const uint8_t *icns_path, size_t path_len);

/// Queries macOS effective appearance (`NSApp.effectiveAppearance` / `AppleInterfaceStyle`).
/// Returns 1 when dark mode is active, 0 for light mode.
int32_t slat_mac_system_is_dark(void);

/// Applies unified transparent titlebar polish and traffic-light inset `(12.0, 10.0)`
/// to the active/key `NSWindow`. Returns 1 when applied, 0 when no window exists.
int32_t slat_mac_configure_window_chrome(void);

/// Initiates native window dragging for the current mouse event (Space rail / sidebar drag).
/// Returns 1 if drag started, 0 otherwise.
int32_t slat_mac_start_window_drag(void);

/// Writes UTF-8 bytes to `NSPasteboard.generalPasteboard`. Returns 1 on success, 0 on error.
int32_t slat_mac_clipboard_write(const uint8_t *utf8, size_t len);

/// Reads UTF-8 text from `NSPasteboard.generalPasteboard` into `out_buf`.
/// Returns bytes written (0 when empty or unavailable).
uint64_t slat_mac_clipboard_read(uint8_t *out_buf, size_t out_cap);

/// Opens `path` with its default macOS application via `NSWorkspace`. Returns 1 on success.
int32_t slat_mac_open_file(const uint8_t *path, size_t len);

/// Reveals `path` in Finder via `NSWorkspace.activateFileViewerSelectingURLs:`. Returns 1 on success.
int32_t slat_mac_open_in_finder(const uint8_t *path, size_t len);

/// Writes the current executable's absolute path (UTF-8, no NUL) into `out_buf`. Returns byte count.
uint64_t slat_mac_current_exe_path(uint8_t *out_buf, size_t out_cap);

/// Returns the current process ID.
uint32_t slat_mac_getpid(void);

/// Spawns `slat-engine` / `slat-engine-blood` directly via `posix_spawn` with
/// `--socket <sock> --profile-dir <prof>` (and optional `--widevine-cdm-path <wv>`).
/// Returns child PID (> 0) on success, or -1 on error.
int32_t slat_mac_spawn_engine(
    const uint8_t *bin,
    size_t bin_len,
    const uint8_t *sock,
    size_t sock_len,
    const uint8_t *prof,
    size_t prof_len,
    const uint8_t *wv,
    size_t wv_len
);

/// Sends SIGTERM/SIGKILL and reaps `pid` via `waitpid`. Returns 1 if reaped, 0 otherwise.
int32_t slat_mac_kill_wait_pid(int32_t pid);

/// Creates a non-blocking `O_CLOEXEC` pipe writing `[read_fd, write_fd]` into `out_fds`.
/// Returns 1 on success, 0 on failure.
int32_t slat_mac_wake_pipe_create(int32_t *out_fds);

/// Writes a single wakeup byte to `write_fd` (non-blocking, ignores EAGAIN/EPIPE).
void slat_mac_wake_pipe_signal(int32_t write_fd);

/// Drains all queued wakeup bytes from `read_fd` (non-blocking).
void slat_mac_wake_pipe_drain(int32_t read_fd);

/// Closes `read_fd` and `write_fd` if >= 0.
void slat_mac_wake_pipe_close(int32_t read_fd, int32_t write_fd);

/// Resolves `path` via POSIX `realpath` into `out_buf`. Returns byte count (0 on failure).
uint64_t slat_mac_realpath(const uint8_t *path, size_t path_len, uint8_t *out_buf, size_t out_cap);

/// Spawns detached `/bin/sh -c <script> -- <pid> <target> <staged> <backup>` with stdio redirected
/// to `/dev/null` for atomic macOS `.app` bundle replacement and relaunch. Returns 1 on success.
int32_t slat_mac_spawn_update_swap(
    const uint8_t *script,
    size_t script_len,
    const uint8_t *pid_s,
    size_t pid_len,
    const uint8_t *target,
    size_t target_len,
    const uint8_t *staged,
    size_t staged_len,
    const uint8_t *backup,
    size_t backup_len
);

#ifdef __cplusplus
}
#endif

#endif // SLAT_MAC_H
