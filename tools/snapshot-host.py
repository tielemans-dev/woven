#!/usr/bin/env python3
"""A local reference host for plain-text snapshots. See docs/task-links.md."""

import argparse
import contextlib
import hmac
from http.server import BaseHTTPRequestHandler, HTTPServer
import os
from pathlib import Path
import re
import secrets
import sqlite3
import stat


LIMIT = 512 * 1024
PATH = re.compile(r"/snapshots/([a-f0-9]{32})\.txt")


def storage(folder):
    folder.mkdir(mode=0o700, exist_ok=True)
    metadata = folder.lstat()
    if not stat.S_ISDIR(metadata.st_mode) or metadata.st_uid != os.geteuid() or metadata.st_mode & 0o077:
        raise ValueError("Use a private directory you own with mode 0700.")
    token_file = folder / "writer-token"
    database = folder / "links.db"
    try:
        with token_file.open("x", encoding="ascii") as output:
            output.write(secrets.token_urlsafe(32) + "\n")
    except FileExistsError:
        pass
    for path in (token_file, database):
        try:
            metadata = path.lstat()
        except FileNotFoundError:
            if path == database:
                continue
            raise
        if not stat.S_ISREG(metadata.st_mode) or metadata.st_nlink != 1 or metadata.st_uid != os.geteuid() or metadata.st_mode & 0o077:
            raise ValueError("Only private, user-owned files are supported.")
    token = token_file.read_bytes().strip()
    if not re.fullmatch(rb"[A-Za-z0-9_-]{43}", token):
        raise ValueError("Invalid writer token.")
    with contextlib.closing(sqlite3.connect(database)) as conn:
        conn.execute("CREATE TABLE IF NOT EXISTS links (id TEXT PRIMARY KEY, body BLOB NOT NULL)")
    return database, b"Bearer " + token


class Snapshots(BaseHTTPRequestHandler):
    timeout = 15
    server_version = "Snapshots"
    sys_version = ""

    def log_message(self, *_):
        pass

    def send_error(self, code, *_, **__):
        self.respond(code)

    def respond(self, code, body=b""):
        self.close_connection = True
        self.send_response(code)
        self.send_header("Connection", "close")
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Content-Security-Policy", "default-src 'none'; sandbox")
        self.send_header("Referrer-Policy", "no-referrer")
        if code != 204:
            self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        if body and self.command != "HEAD":
            self.wfile.write(body)

    def request_snapshot(self):
        found = PATH.fullmatch(self.path)
        if not found:
            return self.respond(404)
        key = found.group(1)
        if self.command in ("PUT", "DELETE"):
            auth = self.headers.get_all("Authorization", [])
            if len(auth) != 1 or not hmac.compare_digest(auth[0].encode("latin-1"), self.server.auth):
                return self.respond(403)
        if "Transfer-Encoding" in self.headers or "Content-Encoding" in self.headers:
            return self.respond(400)
        if self.command == "PUT":
            if self.headers.get_all("If-None-Match") != ["*"]:
                return self.respond(428)
            if self.headers.get_content_type() != "text/plain" or "Content-Type" not in self.headers:
                return self.respond(415)
            sizes = self.headers.get_all("Content-Length", [])
            if len(sizes) != 1 or not re.fullmatch(r"[0-9]{1,9}", sizes[0]):
                return self.respond(411)
            size = int(sizes[0])
            if not 0 < size <= LIMIT:
                return self.respond(413)
            data = self.rfile.read(size)
            if len(data) != size or b"\0" in data or self.server.auth[7:] in data:
                return self.respond(400)
            try:
                data.decode("utf-8")
            except UnicodeDecodeError:
                return self.respond(400)
        try:
            with contextlib.closing(sqlite3.connect(self.server.database)) as conn:
                conn.execute("PRAGMA secure_delete = ON")
                if self.command == "PUT":
                    conn.execute("INSERT INTO links VALUES (?, ?)", (key, data))
                    conn.commit()
                    return self.respond(201)
                if self.command == "DELETE":
                    conn.execute("DELETE FROM links WHERE id = ?", (key,))
                    conn.commit()
                    return self.respond(204)
                row = conn.execute("SELECT body FROM links WHERE id = ?", (key,)).fetchone()
                return self.respond(404) if row is None else self.respond(200, row[0])
        except sqlite3.IntegrityError:
            return self.respond(412)
        except sqlite3.Error:
            return self.respond(503)

    do_GET = do_HEAD = do_PUT = do_DELETE = request_snapshot


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="new or private directory for text and the writer token")
    parser.add_argument("--port", type=int, default=8745)
    args = parser.parse_args()
    if os.name != "posix":
        parser.error("Use a Linux or macOS host.")
    os.umask(0o077)
    database, auth = storage(args.folder)
    with HTTPServer(("127.0.0.1", args.port), Snapshots) as server:
        server.database, server.auth = database, auth
        print(f"http://127.0.0.1:{server.server_port}/snapshots/", flush=True)
        try:
            while True:
                server.handle_request()
        except KeyboardInterrupt:
            pass


if __name__ == "__main__":
    main()

