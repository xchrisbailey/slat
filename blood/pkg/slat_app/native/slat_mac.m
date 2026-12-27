#include "slat_mac.h"

#import <AppKit/AppKit.h>
#import <CoreFoundation/CoreFoundation.h>
#import <CoreText/CoreText.h>
#import <Foundation/Foundation.h>
#import <IOSurface/IOSurface.h>

#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <mach-o/dyld.h>
#include <signal.h>
#include <spawn.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

extern char **environ;

static NSString *ns_string_from_bytes(const uint8_t *bytes, size_t len) {
    if (!bytes || len == 0) {
        return nil;
    }
    return [[NSString alloc] initWithBytes:bytes length:len encoding:NSUTF8StringEncoding];
}

static char *c_string_from_bytes(const uint8_t *bytes, size_t len) {
    if (!bytes || len == 0) {
        return NULL;
    }
    for (size_t i = 0; i < len; i++) {
        if (bytes[i] == 0u) {
            return NULL;
        }
    }
    char *out = (char *)malloc(len + 1u);
    if (!out) {
        return NULL;
    }
    memcpy(out, bytes, len);
    out[len] = '\0';
    return out;
}

int32_t slat_mac_register_fonts(const uint8_t *dir_path, size_t dir_len) {
    @autoreleasepool {
        NSString *dir = ns_string_from_bytes(dir_path, dir_len);
        if (!dir) {
            return -1;
        }
        NSFileManager *fm = [NSFileManager defaultManager];
        BOOL isDir = NO;
        if (![fm fileExistsAtPath:dir isDirectory:&isDir] || !isDir) {
            return -1;
        }
        NSError *lsErr = nil;
        NSArray<NSString *> *items = [fm contentsOfDirectoryAtPath:dir error:&lsErr];
        if (!items) {
            return -1;
        }

        int32_t registered = 0;
        for (NSString *name in items) {
            NSString *ext = [[name pathExtension] lowercaseString];
            if (![ext isEqualToString:@"ttf"] && ![ext isEqualToString:@"otf"]) {
                continue;
            }
            NSString *fullPath = [dir stringByAppendingPathComponent:name];
            NSURL *url = [NSURL fileURLWithPath:fullPath];
            CFErrorRef cfErr = NULL;
            bool ok = CTFontManagerRegisterFontsForURL(
                (__bridge CFURLRef)url,
                kCTFontManagerScopeProcess,
                &cfErr
            );
            if (ok) {
                registered += 1;
            } else if (cfErr != NULL) {
                CFIndex code = CFErrorGetCode(cfErr);
                if (code == kCTFontManagerErrorAlreadyRegistered) {
                    registered += 1;
                }
                CFRelease(cfErr);
            }
        }
        return registered;
    }
}

int32_t slat_mac_set_app_icon(const uint8_t *icns_path, size_t path_len) {
    @autoreleasepool {
        NSString *path = ns_string_from_bytes(icns_path, path_len);
        if (!path || NSApp == nil) {
            return 0;
        }
        NSImage *img = [[NSImage alloc] initWithContentsOfFile:path];
        if (!img) {
            return 0;
        }
        [NSApp setApplicationIconImage:img];
        return 1;
    }
}

int32_t slat_mac_system_is_dark(void) {
    @autoreleasepool {
        if (NSApp != nil) {
            NSAppearance *eff = [NSApp effectiveAppearance];
            if (eff != nil) {
                NSAppearanceName best = [eff bestMatchFromAppearancesWithNames:@[
                    NSAppearanceNameAqua,
                    NSAppearanceNameDarkAqua,
                ]];
                if (best != nil) {
                    return [best isEqualToString:NSAppearanceNameDarkAqua] ? 1 : 0;
                }
            }
        }
        NSString *style = [[NSUserDefaults standardUserDefaults] stringForKey:@"AppleInterfaceStyle"];
        return [style isEqualToString:@"Dark"] ? 1 : 0;
    }
}

static void sanitize_menu_recursive(NSMenu *menu) {
    if (!menu) {
        return;
    }
    for (NSMenuItem *item in menu.itemArray) {
        NSString *eq = item.keyEquivalent;
        if (eq.length > 0) {
            NSEventModifierFlags mask = item.keyEquivalentModifierMask;
            BOOL has_cmd = (mask & NSEventModifierFlagCommand) != 0;
            BOOL has_shift = (mask & NSEventModifierFlagShift) != 0;
            // Keep Cmd+Q, Cmd+H, Cmd+M, and Cmd+Shift+W intact, but never let AppKit's menu bar
            // swallow Cmd+W (close focused Slat) or Cmd+, (toggle Slat Settings).
            BOOL is_plain_cmd_w = [eq isEqualToString:@"w"] && has_cmd && !has_shift;
            BOOL is_comma = [eq isEqualToString:@","];
            if (is_plain_cmd_w || is_comma) {
                item.keyEquivalent = @"";
                item.keyEquivalentModifierMask = 0;
            }
        }
        if (item.hasSubmenu) {
            sanitize_menu_recursive(item.submenu);
        }
    }
}

static void position_traffic_lights(NSWindow *win, CGFloat left_x, CGFloat top_y) {
    if (!win) {
        return;
    }
    NSButton *closeBtn = [win standardWindowButton:NSWindowCloseButton];
    NSButton *miniBtn = [win standardWindowButton:NSWindowMiniaturizeButton];
    NSButton *zoomBtn = [win standardWindowButton:NSWindowZoomButton];
    if (!closeBtn || !miniBtn || !zoomBtn) {
        return;
    }
    NSView *container = closeBtn.superview;
    if (!container) {
        return;
    }
    CGFloat superH = container.bounds.size.height;
    CGFloat btnH = closeBtn.frame.size.height;
    CGFloat y = container.isFlipped ? top_y : (superH - top_y - btnH);
    if (y < 0.0) {
        y = 0.0;
    }
    NSButton *btns[3] = { closeBtn, miniBtn, zoomBtn };
    CGFloat spacing = 20.0;
    for (int i = 0; i < 3; i++) {
        NSRect f = btns[i].frame;
        CGFloat want_x = left_x + (CGFloat)i * spacing;
        if (fabs(f.origin.x - want_x) > 0.5 || fabs(f.origin.y - y) > 0.5) {
            f.origin.x = want_x;
            f.origin.y = y;
            [btns[i] setFrameOrigin:f.origin];
        }
    }
}

int32_t slat_mac_configure_window_chrome(void) {
    @autoreleasepool {
        if (NSApp == nil) {
            return 0;
        }
        sanitize_menu_recursive([NSApp mainMenu]);
        NSWindow *win = [NSApp keyWindow];
        if (!win) {
            win = [NSApp mainWindow];
        }
        if (!win) {
            NSArray<NSWindow *> *wins = [NSApp windows];
            if (wins.count > 0) {
                win = wins[0];
            }
        }
        if (!win) {
            return 0;
        }
        if ((win.styleMask & NSWindowStyleMaskFullSizeContentView) == 0) {
            win.styleMask |= NSWindowStyleMaskFullSizeContentView;
        }
        if (!win.titlebarAppearsTransparent) {
            win.titlebarAppearsTransparent = YES;
        }
        if (win.titleVisibility != NSWindowTitleHidden) {
            win.titleVisibility = NSWindowTitleHidden;
        }
        if (win.movableByWindowBackground) {
            win.movableByWindowBackground = NO;
        }
        position_traffic_lights(win, 12.0, 10.0);
        return 1;
    }
}

int32_t slat_mac_start_window_drag(void) {
    @autoreleasepool {
        if (NSApp == nil) {
            return 0;
        }
        NSEvent *ev = [NSApp currentEvent];
        NSWindow *win = ev ? ev.window : nil;
        if (!win) {
            win = [NSApp keyWindow];
        }
        if (!ev || !win) {
            return 0;
        }
        [win performWindowDragWithEvent:ev];
        return 1;
    }
}

int32_t slat_mac_clipboard_write(const uint8_t *utf8, size_t len) {
    @autoreleasepool {
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        if (!pb) {
            return 0;
        }
        NSString *str = (utf8 && len > 0)
            ? [[NSString alloc] initWithBytes:utf8 length:len encoding:NSUTF8StringEncoding]
            : @"";
        if (!str) {
            return 0;
        }
        [pb clearContents];
        return [pb setString:str forType:NSPasteboardTypeString] ? 1 : 0;
    }
}

uint64_t slat_mac_clipboard_read(uint8_t *out_buf, size_t out_cap) {
    if (!out_buf || out_cap == 0) {
        return 0u;
    }
    @autoreleasepool {
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        if (!pb) {
            return 0u;
        }
        NSString *str = [pb stringForType:NSPasteboardTypeString];
        if (!str || str.length == 0) {
            return 0u;
        }
        const char *utf8 = [str UTF8String];
        if (!utf8) {
            return 0u;
        }
        size_t len = strlen(utf8);
        if (len > out_cap) {
            len = out_cap;
        }
        memcpy(out_buf, utf8, len);
        return (uint64_t)len;
    }
}

int32_t slat_mac_open_file(const uint8_t *path, size_t len) {
    @autoreleasepool {
        NSString *nsPath = ns_string_from_bytes(path, len);
        if (!nsPath) {
            return 0;
        }
        NSURL *url = [NSURL fileURLWithPath:nsPath];
        return [[NSWorkspace sharedWorkspace] openURL:url] ? 1 : 0;
    }
}

int32_t slat_mac_open_in_finder(const uint8_t *path, size_t len) {
    @autoreleasepool {
        NSString *nsPath = ns_string_from_bytes(path, len);
        if (!nsPath) {
            return 0;
        }
        NSURL *url = [NSURL fileURLWithPath:nsPath];
        [[NSWorkspace sharedWorkspace] activateFileViewerSelectingURLs:@[url]];
        return 1;
    }
}

uint64_t slat_mac_current_exe_path(uint8_t *out_buf, size_t out_cap) {
    if (!out_buf || out_cap == 0) {
        return 0u;
    }
    char raw[PATH_MAX];
    uint32_t sz = (uint32_t)sizeof(raw);
    if (_NSGetExecutablePath(raw, &sz) != 0) {
        return 0u;
    }
    char resolved[PATH_MAX];
    const char *src = realpath(raw, resolved) ? resolved : raw;
    size_t len = strlen(src);
    if (len > out_cap) {
        return 0u;
    }
    memcpy(out_buf, src, len);
    return (uint64_t)len;
}

uint32_t slat_mac_getpid(void) {
    pid_t pid = getpid();
    return pid > 0 ? (uint32_t)pid : 0u;
}

int32_t slat_mac_spawn_engine(
    const uint8_t *bin,
    size_t bin_len,
    const uint8_t *sock,
    size_t sock_len,
    const uint8_t *prof,
    size_t prof_len,
    const uint8_t *wv,
    size_t wv_len
) {
    char *bin_s = c_string_from_bytes(bin, bin_len);
    char *sock_s = c_string_from_bytes(sock, sock_len);
    char *prof_s = c_string_from_bytes(prof, prof_len);
    char *wv_s = (wv && wv_len > 0) ? c_string_from_bytes(wv, wv_len) : NULL;

    if (!bin_s || !sock_s || !prof_s) {
        free(bin_s);
        free(sock_s);
        free(prof_s);
        free(wv_s);
        return -1;
    }

    char arg_socket[] = "--socket";
    char arg_prof[] = "--profile-dir";
    char arg_wv[] = "--widevine-cdm-path";

    char *argv[8];
    int argc = 0;
    argv[argc++] = bin_s;
    argv[argc++] = arg_socket;
    argv[argc++] = sock_s;
    argv[argc++] = arg_prof;
    argv[argc++] = prof_s;
    if (wv_s) {
        argv[argc++] = arg_wv;
        argv[argc++] = wv_s;
    }
    argv[argc] = NULL;

    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_addopen(&actions, STDIN_FILENO, "/dev/null", O_RDONLY, 0);

    pid_t pid = -1;
    int rc = posix_spawn(&pid, bin_s, &actions, NULL, argv, environ);
    posix_spawn_file_actions_destroy(&actions);

    free(bin_s);
    free(sock_s);
    free(prof_s);
    free(wv_s);

    if (rc != 0 || pid <= 0) {
        return -1;
    }
    return (int32_t)pid;
}

int32_t slat_mac_kill_wait_pid(int32_t pid) {
    if (pid <= 0) {
        return 0;
    }
    pid_t p = (pid_t)pid;
    (void)kill(p, SIGKILL);
    int status = 0;
    for (int i = 0; i < 10; i++) {
        pid_t r = waitpid(p, &status, 0);
        if (r == p) {
            return 1;
        }
        if (r < 0 && errno != EINTR) {
            return 0;
        }
    }
    return 0;
}

int32_t slat_mac_wake_pipe_create(int32_t *out_fds) {
    if (!out_fds) {
        return 0;
    }
    int fds[2] = { -1, -1 };
    if (pipe(fds) != 0) {
        return 0;
    }
    for (int i = 0; i < 2; i++) {
        int fl = fcntl(fds[i], F_GETFL, 0);
        if (fl >= 0) {
            (void)fcntl(fds[i], F_SETFL, fl | O_NONBLOCK);
        }
        int fdfl = fcntl(fds[i], F_GETFD, 0);
        if (fdfl >= 0) {
            (void)fcntl(fds[i], F_SETFD, fdfl | FD_CLOEXEC);
        }
    }
    out_fds[0] = (int32_t)fds[0];
    out_fds[1] = (int32_t)fds[1];
    return 1;
}

void slat_mac_wake_pipe_signal(int32_t write_fd) {
    if (write_fd < 0) {
        return;
    }
    uint8_t byte = 1u;
    ssize_t n = write(write_fd, &byte, 1u);
    (void)n;
}

void slat_mac_wake_pipe_drain(int32_t read_fd) {
    if (read_fd < 0) {
        return;
    }
    uint8_t buf[64];
    for (;;) {
        ssize_t n = read(read_fd, buf, sizeof(buf));
        if (n <= 0) {
            break;
        }
    }
}

void slat_mac_wake_pipe_close(int32_t read_fd, int32_t write_fd) {
    if (read_fd >= 0) {
        (void)close(read_fd);
    }
    if (write_fd >= 0 && write_fd != read_fd) {
        (void)close(write_fd);
    }
}

uint64_t slat_mac_realpath(const uint8_t *path, size_t path_len, uint8_t *out_buf, size_t out_cap) {
    if (!path || path_len == 0 || !out_buf || out_cap == 0) {
        return 0u;
    }
    char *path_s = c_string_from_bytes(path, path_len);
    if (!path_s) {
        return 0u;
    }
    char resolved[PATH_MAX];
    char *r = realpath(path_s, resolved);
    free(path_s);
    if (!r) {
        return 0u;
    }
    size_t len = strlen(resolved);
    if (len > out_cap) {
        return 0u;
    }
    memcpy(out_buf, resolved, len);
    return (uint64_t)len;
}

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
) {
    char *sc = c_string_from_bytes(script, script_len);
    char *ps = c_string_from_bytes(pid_s, pid_len);
    char *tg = c_string_from_bytes(target, target_len);
    char *st = c_string_from_bytes(staged, staged_len);
    char *bk = c_string_from_bytes(backup, backup_len);
    if (!sc || !ps || !tg || !st || !bk) {
        free(sc);
        free(ps);
        free(tg);
        free(st);
        free(bk);
        return 0;
    }

    char sh_bin[] = "/bin/sh";
    char arg_c[] = "-c";
    char arg_dd[] = "--";
    char *argv[9] = { sh_bin, arg_c, sc, arg_dd, ps, tg, st, bk, NULL };

    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_addopen(&actions, STDIN_FILENO, "/dev/null", O_RDONLY, 0);
    posix_spawn_file_actions_addopen(&actions, STDOUT_FILENO, "/dev/null", O_WRONLY, 0);
    posix_spawn_file_actions_addopen(&actions, STDERR_FILENO, "/dev/null", O_WRONLY, 0);

    pid_t pid = -1;
    int rc = posix_spawn(&pid, sh_bin, &actions, NULL, argv, environ);
    posix_spawn_file_actions_destroy(&actions);

    free(sc);
    free(ps);
    free(tg);
    free(st);
    free(bk);

    return (rc == 0 && pid > 0) ? 1 : 0;
}
