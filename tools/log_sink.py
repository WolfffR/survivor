#!/usr/bin/env python3
"""Приёмник логов с телефона: POST /log -> файл по устройству и сессии.

Зачем: без logcat с устройства правки идут вслепую. Приложение само шлёт
сюда жизненный цикл, коды возврата нативной части и стек при падении.

Безопасность: принимаем только POST на /log с телом до MAX_BODY, пишем
ТОЛЬКО в каталог LOGDIR, имя файла собирается из безопасных символов
(никаких путей из запроса). Порт слушает только этот процесс.
"""
import http.server
import json
import os
import re
import socketserver
import sys
import time
from pathlib import Path

PORT = int(os.environ.get("LOG_PORT", "8788"))
LOGDIR = Path(os.environ.get("LOG_DIR", "/var/log/survivor"))
MAX_BODY = 512 * 1024
SAFE = re.compile(r"[^A-Za-z0-9_.-]")


def safe(name: str, fallback: str) -> str:
    cleaned = SAFE.sub("_", str(name))[:64]
    return cleaned or fallback


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, format, *args):
        sys.stderr.write("%s %s\n" % (self.address_string(), format % args))

    def do_GET(self):
        """Проверка живости приёмника."""
        if self.path == "/":
            body = b"survivor log sink ok\n"
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path.startswith("/list"):
            files = sorted(p.name for p in LOGDIR.glob("*.log"))
            body = ("\n".join(files) + "\n").encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        self.send_error(404)

    def do_POST(self):
        if not self.path.startswith("/log"):
            self.send_error(404)
            return
        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            self.send_error(411)
            return
        if length <= 0 or length > MAX_BODY:
            self.send_error(413)
            return
        raw = self.rfile.read(length)
        # Устройство и сессия — из заголовков, приводятся к безопасным.
        device = safe(self.headers.get("X-Device", "unknown"), "unknown")
        session = safe(self.headers.get("X-Session", "s"), "s")
        LOGDIR.mkdir(parents=True, exist_ok=True)
        path = LOGDIR / f"{device}.log"
        stamp = time.strftime("%Y-%m-%d %H:%M:%S")
        with path.open("a", encoding="utf-8") as f:
            f.write(f"\n===== {stamp} session={session} bytes={len(raw)} =====\n")
            f.write(raw.decode("utf-8", "replace"))
            if not raw.endswith(b"\n"):
                f.write("\n")
        self.send_response(204)
        self.send_header("Content-Length", "0")
        self.end_headers()


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True


if __name__ == "__main__":
    LOGDIR.mkdir(parents=True, exist_ok=True)
    with Server(("0.0.0.0", PORT), Handler) as httpd:
        sys.stderr.write(f"survivor log sink on :{PORT} -> {LOGDIR}\n")
        httpd.serve_forever()
