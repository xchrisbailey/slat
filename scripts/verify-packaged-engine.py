#!/usr/bin/env python3
"""Smoke-test the nested Slat Engine.app inside a packaged Slat.app bundle.

Spawns Slat Engine.app with only --socket and --profile-dir (no CEF path override flags),
connects over AF_UNIX NDJSON, loads a data: page, verifies ready + page title completion,
triggers a local attachment download and verifies download_started/download_done + file bytes,
and confirms zero GPU/Network subprocess crash messages on stderr.
"""

import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer

EXPECTED_TITLE = "Slat Packaged OK"
DOWNLOAD_FILENAME = "smoke-download.bin"
DOWNLOAD_BYTES = b"slat-download-smoke-ok"
FORBIDDEN_STDERR = (
    "GPU process exited unexpectedly",
    "Network service crashed",
)


class _DownloadHandler(BaseHTTPRequestHandler):
    def do_GET(self) -> None:
        if self.path == "/download":
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header(
                "Content-Disposition", f'attachment; filename="{DOWNLOAD_FILENAME}"'
            )
            self.send_header("Content-Length", str(len(DOWNLOAD_BYTES)))
            self.end_headers()
            self.wfile.write(DOWNLOAD_BYTES)
        else:
            self.send_response(404)
            self.end_headers()

    def log_message(self, format: str, *args: object) -> None:
        pass


def main() -> int:
    if len(sys.argv) != 2:
        print(f"usage: {sys.argv[0]} <path/to/Slat.app>", file=sys.stderr)
        return 2

    app_dir = sys.argv[1]
    engine_bin = os.path.join(
        app_dir, "Contents/Resources/Slat Engine.app/Contents/MacOS/slat-engine"
    )
    if not os.path.isfile(engine_bin) or not os.access(engine_bin, os.X_OK):
        print(f"error: missing executable {engine_bin}", file=sys.stderr)
        return 1

    httpd = HTTPServer(("127.0.0.1", 0), _DownloadHandler)
    port = httpd.server_address[1]
    server_thread = threading.Thread(target=httpd.serve_forever, daemon=True)
    server_thread.start()

    try:
        with tempfile.TemporaryDirectory(prefix="slat-engine-smoke-") as td:
            sock_path = os.path.join(td, "ipc.sock")
            prof_dir = os.path.join(td, "profile")
            filt_dir = os.path.join(td, "filters")
            fake_home = os.path.join(td, "home")
            downloads_dir = os.path.join(fake_home, "Downloads")
            os.makedirs(prof_dir)
            os.makedirs(filt_dir)
            os.makedirs(downloads_dir)

            srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            srv.bind(sock_path)
            srv.listen(1)
            srv.settimeout(15.0)

            env = os.environ.copy()
            env["HOME"] = fake_home
            proc = subprocess.Popen(
                [engine_bin, "--socket", sock_path, "--profile-dir", prof_dir],
                stdout=subprocess.PIPE,
                stderr=subprocess.PIPE,
                text=True,
                env=env,
            )

            saw_ready = False
            saw_loaded_title = False
            sent_download = False
            saw_download_started = False
            saw_download_done = False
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
                deadline = time.monotonic() + 25.0
                while time.monotonic() < deadline and not (
                    saw_ready
                    and saw_loaded_title
                    and saw_download_started
                    and saw_download_done
                ):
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
                                    if not sent_download:
                                        send(
                                            {
                                                "navigate": {
                                                    "slat_id": 1,
                                                    "url": f"http://127.0.0.1:{port}/download",
                                                }
                                            }
                                        )
                                        sent_download = True
                            elif "download_started" in msg:
                                dl = msg["download_started"]
                                if (
                                    isinstance(dl, dict)
                                    and dl.get("filename") == DOWNLOAD_FILENAME
                                ):
                                    saw_download_started = True
                            elif "download_done" in msg:
                                dl = msg["download_done"]
                                if isinstance(dl, dict) and dl.get("success") is True:
                                    saw_download_done = True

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

            downloaded_path = os.path.join(downloads_dir, DOWNLOAD_FILENAME)
            downloaded_ok = False
            if os.path.isfile(downloaded_path):
                with open(downloaded_path, "rb") as f:
                    downloaded_ok = f.read() == DOWNLOAD_BYTES

            crash_hits = [needle for needle in FORBIDDEN_STDERR if needle in err]
            if (
                not saw_ready
                or not saw_loaded_title
                or not saw_download_started
                or not saw_download_done
                or not downloaded_ok
                or proc.returncode != 0
                or crash_hits
            ):
                print(
                    f"error: packaged engine smoke failed "
                    f"(ready={saw_ready}, loaded={saw_loaded_title}, "
                    f"dl_started={saw_download_started}, dl_done={saw_download_done}, "
                    f"dl_file_ok={downloaded_ok}, "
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
                f"downloaded '{DOWNLOAD_FILENAME}', exit=0, no GPU/Network crashes"
            )
            return 0
    finally:
        httpd.shutdown()
        httpd.server_close()


if __name__ == "__main__":
    raise SystemExit(main())
