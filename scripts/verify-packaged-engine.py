#!/usr/bin/env python3
"""Smoke-test the nested Slat Engine.app inside a packaged Slat.app bundle.

Spawns Slat Engine.app with only --socket and --profile-dir (no CEF path override flags),
connects over AF_UNIX NDJSON, loads a data: page, verifies ready + page title completion,
and confirms zero GPU/Network subprocess crash messages on stderr.
"""

import json
import os
import socket
import subprocess
import sys
import tempfile
import time

EXPECTED_TITLE = "Slat Packaged OK"
FORBIDDEN_STDERR = (
    "GPU process exited unexpectedly",
    "Network service crashed",
)


def resolve_engine_binary(bundle_dir: str) -> str | None:
    """Resolve slat-engine binary from a packaged App bundle or standalone Engine bundle."""
    candidates = (
        os.path.join(bundle_dir, "Contents/Resources/Slat Engine.app/Contents/MacOS/slat-engine"),
        os.path.join(
            bundle_dir, "Contents/Resources/Slat Engine Blood.app/Contents/MacOS/slat-engine"
        ),
        os.path.join(bundle_dir, "Contents/MacOS/slat-engine"),
    )
    for path in candidates:
        if os.path.isfile(path) and os.access(path, os.X_OK):
            return path
    return None


def main() -> int:
    if len(sys.argv) != 2:
        print(
            f"usage: {sys.argv[0]} <path/to/Slat.app|Slat Blood.app|Slat Engine*.app>",
            file=sys.stderr,
        )
        return 2

    app_dir = sys.argv[1]
    engine_bin = resolve_engine_binary(app_dir)
    if engine_bin is None:
        print(f"error: missing slat-engine executable under {app_dir}", file=sys.stderr)
        return 1

    with tempfile.TemporaryDirectory(prefix="slat-engine-smoke-") as td:
        sock_path = os.path.join(td, "ipc.sock")
        prof_dir = os.path.join(td, "profile")
        filt_dir = os.path.join(td, "filters")
        os.makedirs(prof_dir)
        os.makedirs(filt_dir)

        srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        srv.bind(sock_path)
        srv.listen(1)
        srv.settimeout(15.0)

        proc = subprocess.Popen(
            [engine_bin, "--socket", sock_path, "--profile-dir", prof_dir],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )

        saw_ready = False
        saw_loaded_title = False
        conn = None
        try:
            try:
                conn, _ = srv.accept()
            except socket.timeout:
                print(
                    f"error: timed out waiting for slat-engine IPC connection (poll={proc.poll()})",
                    file=sys.stderr,
                )
                return 1

            conn.settimeout(1.0)

            def send(msg: object) -> None:
                assert conn is not None
                conn.sendall((json.dumps(msg) + "\n").encode("utf-8"))

            send(
                {
                    "hello": {
                        "mach_service": "dev.slat.smoke.dummy",
                        "profile_dir": prof_dir,
                        "filter_dir": filt_dir,
                        "widevine_cdm_path": None,
                    }
                }
            )
            send(
                {
                    "create_slat": {
                        "slat_id": 1,
                        "url": f"data:text/html,<title>{EXPECTED_TITLE}</title><h1>OK</h1>",
                        "width_pt": 800.0,
                        "height_pt": 600.0,
                        "scale": 2.0,
                        "container_id": None,
                    }
                }
            )

            buf = ""
            deadline = time.monotonic() + 20.0
            while time.monotonic() < deadline and not (saw_ready and saw_loaded_title):
                try:
                    chunk = conn.recv(4096).decode("utf-8", errors="replace")
                except socket.timeout:
                    if proc.poll() is not None:
                        break
                    continue
                if not chunk:
                    break
                buf += chunk
                while "\n" in buf:
                    line, buf = buf.split("\n", 1)
                    if not line.strip():
                        continue
                    msg = json.loads(line)
                    if isinstance(msg, dict):
                        if "ready" in msg:
                            saw_ready = True
                        elif "slat_meta" in msg:
                            meta = msg["slat_meta"]
                            if (
                                isinstance(meta, dict)
                                and meta.get("title") == EXPECTED_TITLE
                                and meta.get("is_loading") is False
                            ):
                                saw_loaded_title = True

            try:
                send("shutdown")
            except OSError:
                pass
        finally:
            if conn is not None:
                conn.close()
            srv.close()
            try:
                out, err = proc.communicate(timeout=10)
            except subprocess.TimeoutExpired:
                proc.kill()
                out, err = proc.communicate()

        crash_hits = [needle for needle in FORBIDDEN_STDERR if needle in err]
        if (
            not saw_ready
            or not saw_loaded_title
            or proc.returncode != 0
            or crash_hits
        ):
            print(
                f"error: packaged engine smoke failed "
                f"(ready={saw_ready}, loaded={saw_loaded_title}, "
                f"exit={proc.returncode}, crashes={crash_hits})",
                file=sys.stderr,
            )
            if out.strip():
                print(f"stdout:\n{out}", file=sys.stderr)
            if err.strip():
                print(f"stderr:\n{err}", file=sys.stderr)
            return 1

        print(
            f"OK: packaged Slat Engine ready, loaded '{EXPECTED_TITLE}', "
            f"exit=0, no GPU/Network crashes"
        )
        return 0


if __name__ == "__main__":
    raise SystemExit(main())
