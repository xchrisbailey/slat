#!/usr/bin/env python3
"""Deterministic local HTTP/1.1 fixture server for Tier 4 Slat E2E benchmarks.

Serves:
  - /static            : minimal deterministic HTML page
  - /heavy             : heavy DOM + 24 ad/tracker subresources matching easylist_bench.txt
  - /scroll            : tall animated/striped scrollable page for 60/120Hz OSR frame pacing
  - /static/style.css  : allowed stylesheet
  - /static/app.js     : allowed script
  - /adserver/slot.js  : blocked ad script endpoint (counts hits if not blocked!)
  - /tracking/pixel.gif: blocked tracker pixel endpoint
  - /ads/banner/*      : blocked ad banner image endpoint
  - /telemetry/collect : blocked XHR/fetch telemetry endpoint
  - /stats             : JSON hit counts (allowed_hits, blocked_hits, blocked_by_prefix)
  - /reset             : resets counters and returns JSON {"ok": true}
"""

from __future__ import annotations

import argparse
import http.server
import json
import signal
import socketserver
import sys
import threading
from urllib.parse import urlsplit

# 1x1 transparent GIF
GIF_1X1 = (
    b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04"
    b"\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;"
)

BLOCKED_PREFIXES = (
    "/adserver/slot.js",
    "/tracking/pixel.gif",
    "/ads/banner/",
    "/telemetry/collect",
)


def build_static_html() -> bytes:
    return (
        "<!doctype html><html><head><meta charset='utf-8'>"
        "<title>Slat Bench Static</title>"
        "<style>body{margin:0;background:#16181f;color:#eef2ff;font-family:system-ui;"
        "display:flex;align-items:center;justify-content:center;height:100vh;}"
        ".card{padding:32px 48px;border-radius:16px;background:#232836;border:1px solid #3c4660;}"
        "</style></head><body><div class='card'><h1>Slat Bench Static</h1>"
        "<p>Deterministic Tier 4 fixture page.</p></div></body></html>"
    ).encode("utf-8")


def build_heavy_html() -> bytes:
    cards = []
    for i in range(200):
        cards.append(
            f"<article class='item' data-idx='{i}'>"
            f"<h2>Article #{i}: Deterministic Benchmark Payload</h2>"
            f"<p>Paragraph content for layout and paint workload item {i} with structured DOM nodes.</p>"
            f"<div class='ad-banner'>Ad placeholder {i}</div>"
            f"</article>"
        )
    blocked_scripts = "".join(
        f"<script src='/adserver/slot.js?id={i}'></script>" for i in range(8)
    )
    blocked_pixels = "".join(
        f"<img src='/tracking/pixel.gif?id={i}' width='1' height='1' alt=''>" for i in range(8)
    )
    blocked_banners = "".join(
        f"<img src='/ads/banner/hero-{i}.png' width='300' height='50' alt=''>" for i in range(4)
    )
    html = (
        "<!doctype html><html><head><meta charset='utf-8'>"
        "<title>Slat Bench Heavy Loading</title>"
        "<link rel='stylesheet' href='/static/style.css'>"
        f"{blocked_scripts}"
        "</head><body>"
        "<header><h1>Slat Heavy Fixture</h1></header>"
        f"<div class='pixels'>{blocked_pixels}{blocked_banners}</div>"
        f"<main id='feed'>{''.join(cards)}</main>"
        "<script src='/static/app.js'></script>"
        "<script>"
        "Promise.all([0,1,2,3].map(i => fetch('/telemetry/collect?id=' + i).catch(() => null)))"
        ".finally(() => { document.title = 'Slat Bench Heavy Done'; });"
        "</script>"
        "</body></html>"
    )
    return html.encode("utf-8")


def build_scroll_html() -> bytes:
    rows = []
    for i in range(400):
        hue = (i * 19) % 360
        rows.append(
            f"<div class='band' style='background:hsl({hue},55%,28%)'>"
            f"<span>Band #{i:03d} — OSR Scroll Pacing Test Surface</span></div>"
        )
    html = (
        "<!doctype html><html><head><meta charset='utf-8'>"
        "<title>Slat Bench Scroll</title>"
        "<style>"
        "html,body{margin:0;padding:0;background:#111318;color:#f4f7ff;font-family:monospace;}"
        "#hud{position:fixed;top:8px;left:8px;padding:6px 12px;background:#000c;border-radius:8px;z-index:10;}"
        ".band{height:56px;display:flex;align-items:center;padding:0 24px;border-bottom:1px solid #fff2;font-size:16px;}"
        "</style></head><body>"
        "<div id='hud'>scrollY=0</div>"
        f"<div id='scroller'>{''.join(rows)}</div>"
        "<script>"
        "const hud = document.getElementById('hud');"
        "let rafCount = 0;"
        "window.addEventListener('scroll', () => { hud.textContent = 'scrollY=' + Math.round(window.scrollY) + ' raf=' + rafCount; }, { passive: true });"
        "function tick(){ rafCount++; hud.textContent = 'scrollY=' + Math.round(window.scrollY) + ' raf=' + rafCount; requestAnimationFrame(tick); }"
        "requestAnimationFrame(tick);"
        "</script>"
        "</body></html>"
    )
    return html.encode("utf-8")


STATIC_HTML = build_static_html()
HEAVY_HTML = build_heavy_html()
SCROLL_HTML = build_scroll_html()
STYLE_CSS = (
    b"body{margin:0;background:#141720;color:#e8ecf8;font-family:system-ui;}"
    b"main{display:grid;grid-template-columns:repeat(2,1fr);gap:12px;padding:16px;}"
    b".item{background:#1f2433;border:1px solid #303952;border-radius:8px;padding:12px;}"
    b".ad-banner{background:#402020;padding:4px;font-size:12px;}"
)
APP_JS = b"window.__slatBenchLoaded = true;\n"


class FixtureState:
    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.allowed_hits = 0
        self.blocked_hits = 0
        self.blocked_by_prefix: dict[str, int] = {p: 0 for p in BLOCKED_PREFIXES}

    def record_allowed(self) -> None:
        with self.lock:
            self.allowed_hits += 1

    def record_blocked(self, prefix: str) -> None:
        with self.lock:
            self.blocked_hits += 1
            self.blocked_by_prefix[prefix] = self.blocked_by_prefix.get(prefix, 0) + 1

    def reset(self) -> None:
        with self.lock:
            self.allowed_hits = 0
            self.blocked_hits = 0
            self.blocked_by_prefix = {p: 0 for p in BLOCKED_PREFIXES}

    def snapshot(self) -> dict[str, object]:
        with self.lock:
            return {
                "allowed_hits": self.allowed_hits,
                "blocked_hits": self.blocked_hits,
                "blocked_by_prefix": dict(self.blocked_by_prefix),
            }


class ThreadingHTTPServer(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True


def make_handler(state: FixtureState):
    class FixtureHandler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, format: str, *args: object) -> None:
            return

        def _send(self, code: int, content_type: str, body: bytes) -> None:
            self.send_response(code)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self) -> None:
            path = urlsplit(self.path).path

            if path == "/stats":
                payload = json.dumps(state.snapshot()).encode("utf-8")
                self._send(200, "application/json", payload)
                return

            if path == "/reset":
                state.reset()
                self._send(200, "application/json", b'{"ok":true}')
                return

            for prefix in BLOCKED_PREFIXES:
                if path.startswith(prefix):
                    state.record_blocked(prefix)
                    if path.endswith(".js"):
                        self._send(200, "application/javascript", b"/* blocked-ad-script */\n")
                    elif path.endswith(".gif") or path.endswith(".png"):
                        self._send(200, "image/gif", GIF_1X1)
                    else:
                        self._send(200, "application/json", b'{"tracked":true}')
                    return

            if path in ("/", "/static"):
                state.record_allowed()
                self._send(200, "text/html; charset=utf-8", STATIC_HTML)
            elif path == "/heavy":
                state.record_allowed()
                self._send(200, "text/html; charset=utf-8", HEAVY_HTML)
            elif path == "/scroll":
                state.record_allowed()
                self._send(200, "text/html; charset=utf-8", SCROLL_HTML)
            elif path == "/static/style.css":
                state.record_allowed()
                self._send(200, "text/css; charset=utf-8", STYLE_CSS)
            elif path == "/static/app.js":
                state.record_allowed()
                self._send(200, "application/javascript; charset=utf-8", APP_JS)
            elif path == "/favicon.ico":
                self._send(204, "image/x-icon", b"")
            else:
                self._send(404, "text/plain", b"not found")

    return FixtureHandler


def main() -> int:
    parser = argparse.ArgumentParser(description="Slat Tier 4 deterministic HTTP fixture server")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=0, help="Port to bind (0 = ephemeral)")
    parser.add_argument("--port-file", default="", help="Write bound port to this file when ready")
    args = parser.parse_args()

    state = FixtureState()
    server = ThreadingHTTPServer((args.host, args.port), make_handler(state))
    bound_port = server.server_address[1]

    def _shutdown(_signum: int, _frame: object) -> None:
        threading.Thread(target=server.shutdown, daemon=True).start()

    signal.signal(signal.SIGTERM, _shutdown)
    signal.signal(signal.SIGINT, _shutdown)

    if args.port_file:
        with open(args.port_file, "w", encoding="utf-8") as fh:
            fh.write(f"{bound_port}\n")
    print(f"READY http://{args.host}:{bound_port}", flush=True)
    try:
        server.serve_forever()
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
