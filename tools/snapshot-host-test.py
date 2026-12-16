#!/usr/bin/env python3
import http.client
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import unittest
from urllib.parse import urlparse


class Snapshots(unittest.TestCase):
    def setUp(self):
        cache = Path.home() / ".cache"
        cache.mkdir(exist_ok=True)
        scratch = tempfile.TemporaryDirectory(dir=cache)
        self.addCleanup(scratch.cleanup)
        self.folder = Path(scratch.name)
        self.start()

    def start(self):
        script = Path(__file__).with_name("snapshot-host.py")
        self.process = subprocess.Popen(
            [sys.executable, "-I", script, str(self.folder), "--port", "0"],
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
        )
        self.addCleanup(self.stop)
        url = urlparse(self.process.stdout.readline().strip())
        self.assertEqual((url.hostname, url.path), ("127.0.0.1", "/snapshots/"))
        self.port = url.port
        self.path = url.path + "1" * 32 + ".txt"
        self.token = (self.folder / "writer-token").read_text().strip()
        self.headers = {"If-None-Match": "*", "Content-Type": "text/plain; charset=utf-8",
                        "Authorization": "Bearer " + self.token}

    def stop(self):
        if self.process.poll() is not None:
            return
        self.process.send_signal(signal.SIGINT)
        out, err = self.process.communicate(timeout=6)
        self.assertEqual(self.process.returncode, 0)
        self.assertEqual(out + err, "")

    def call(self, method, status, body=b"", headers=None, path=None):
        client = http.client.HTTPConnection("127.0.0.1", self.port, timeout=4)
        try:
            client.request(method, path or self.path, body, headers or {})
            response = client.getresponse()
            self.assertEqual(response.status, status)
            self.assertEqual(response.getheader("X-Content-Type-Options"), "nosniff")
            self.assertEqual(response.getheader("Content-Type"), "text/plain; charset=utf-8")
            self.assertEqual(response.getheader("Cache-Control"), "no-store")
            return response.read()
        finally:
            client.close()

    def test_round_trip_restart_and_revoke(self):
        text = "今日の予定\nPlease review".encode()
        self.call("GET", 404)
        self.call("PUT", 403, text)
        self.call("PUT", 201, text, self.headers)
        self.call("PUT", 412, b"overwrite", self.headers)
        self.assertEqual(self.call("GET", 200), text)
        self.assertEqual(self.call("HEAD", 200), b"")
        for name in ("writer-token", "links.db"):
            self.assertEqual((self.folder / name).stat().st_mode & 0o777, 0o600)
        auth = self.headers
        self.stop()
        self.start()
        self.assertEqual(self.call("GET", 200), text)
        self.call("DELETE", 403, headers={"Authorization": "Bearer wrong"})
        self.call("DELETE", 204, headers=auth)
        self.call("GET", 404)

    def test_limits_and_no_directory_or_credential_access(self):
        for path in ("/", "/snapshots/", "/writer-token", "/snapshots/writer-token", "/links.db", self.path + "?x"):
            self.call("GET", 404, path=path)
        self.call("PUT", 428, b"plain", {"Authorization": self.headers["Authorization"]})
        self.call("PUT", 415, b"plain", dict(self.headers, **{"Content-Type": "text/html"}))
        for value in (b"hello\0", b"\xff", self.token.encode()):
            self.call("PUT", 400, value, self.headers)
        self.call("PUT", 413, b"", self.headers)
        self.call("GET", 404)


if __name__ == "__main__":
    unittest.main()

