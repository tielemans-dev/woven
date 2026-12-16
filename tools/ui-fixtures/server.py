"""Seeded pages for tools/ui-smoke.sh, served on 127.0.0.1 at a free port.

Any *.localhost name reaches it without resolver flags, so each page can live on
its own site (light.localhost, dark.localhost) and keep its own favicon.
"""

import http.server
import struct
import sys
import zlib


def png(width, height, pixel):
    rows = b"".join(
        b"\x00" + b"".join(bytes(pixel(x, y)) for x in range(width)) for y in range(height)
    )

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(rows, 9))
        + chunk(b"IEND", b"")
    )


def colorful(x, y):
    quadrant = (x >= 16) + 2 * (y >= 16)
    return [(0xE5, 0x48, 0x4D, 255), (0x30, 0xA4, 0x6C, 255),
            (0x3E, 0x63, 0xDD, 255), (0xF5, 0xB0, 0x2E, 255)][quadrant]


def monochrome(x, y):
    ring = 9 <= ((x - 15.5) ** 2 + (y - 15.5) ** 2) ** 0.5 <= 13
    bar = 13 <= x <= 18 and 7 <= y <= 24
    return (0x11, 0x14, 0x18, 255) if ring or bar else (0, 0, 0, 0)


FAVICONS = {
    "/favicon-color.png": png(32, 32, colorful),
    "/favicon-mono.png": png(32, 32, monochrome),
}

PROSE = " ".join(
    ["The quick brown fox considers the lazy dog, and the dog, unmoved, considers lunch."] * 6
)


def page(title, icon, background, ink, body):
    return f"""<!doctype html>
<html><head><meta charset="utf-8"><title>{title}</title>
<link rel="icon" type="image/png" href="{icon}">
<style>
html, body {{ margin: 0; background: {background}; color: {ink}; }}
body {{ font: 17px/1.55 Georgia, 'Times New Roman', serif; }}
main {{ max-width: 760px; margin: 0 auto; padding: 48px 32px; }}
header {{ position: sticky; top: 0; height: 52px; display: flex; align-items: center;
  justify-content: center; background: #1F2933; color: #F5F7FA; font: 600 15px system-ui; }}
</style></head>
<body>{body}</body></html>
""".encode()


def prose(heading):
    paragraphs = "".join(f"<p>{PROSE}</p>" for _ in range(12))
    return f"<main><h1>{heading}</h1>{paragraphs}</main>"


PAGES = {
    "/light": page("Light Fixture", "/favicon-color.png", "#FFFFFF", "#15171A",
                   prose("A bright page of dense serif text")),
    "/dark": page("Dark Fixture", "/favicon-mono.png", "#0E1117", "#D7DCE2",
                  prose("A deep page with a monochrome favicon")),
    "/occupied": page("Occupied Fixture", "/favicon-color.png", "#FFFFFF", "#15171A",
                      "<header>Sticky header, 52 px, top centre</header>"
                      + prose("A page whose top is taken")),
    "/saved": page("Saved Fixture", "/favicon-color.png", "#FFFFFF", "#15171A",
                   "<a style='display:block;min-height:100vh' href='/dark'>Next page</a>"),
    "/": page("Fixtures", "/favicon-color.png", "#FFFFFF", "#15171A",
              "<main><a href='/light'>light</a> <a href='/dark'>dark</a> "
              "<a href='/occupied'>occupied</a> <a href='/download'>download</a></main>"),
}

REPORT = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n" \
    b"2 0 obj<</Type/Pages/Kids[]/Count 0>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF\n"


class Fixtures(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def do_GET(self):
        path = self.path.split("?", 1)[0]
        if path in PAGES:
            self.send(200, "text/html; charset=utf-8", PAGES[path])
        elif path in FAVICONS:
            self.send(200, "image/png", FAVICONS[path])
        elif path == "/download":
            self.send(200, "application/pdf", REPORT,
                      {"Content-Disposition": 'attachment; filename="report.pdf"'})
        else:
            self.send(404, "text/plain", b"not a fixture\n")

    def send(self, status, kind, body, headers=None):
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        for name, value in (headers or {}).items():
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, form, *args):
        sys.stderr.write("fixture: %s %s\n" % (self.headers.get("Host", "-"), form % args))


def main():
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fixtures)
    print(f"FIXTURE_PORT={server.server_address[1]}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
