mkdir "$out/site"
printf '%s' 'function painted(then) {
  let done = false;
  const call = () => done || (done = true, then());
  new PerformanceObserver((entries, observer) => {
    observer.disconnect();
    call();
  }).observe({type: "paint", buffered: true});
  let first;
  const frame = time => {
    first ??= time;
    time - first > 600 ? call() : done || requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}' > "$out/site/painted.js"
printf '%s' '<title>loading</title><link rel="icon" href="icon.png">
<textarea id=text style="position:fixed;left:0;bottom:0;width:100%;height:60px"></textarea>
<a id=d download href="notes.txt"></a><a id=s download href="slow.bin"></a>
<a id=q download="trash.txt" href="notes.txt"></a><a id=v download href="clip.mp4"></a>
<a id=k href="clear.html"></a><a id=x href="check.crx"></a><a id=z href="check.crx?again"></a><a id=y href="check.crx?update"></a>
<a href="notes.txt" style="position:fixed;left:0;top:0;width:40px;height:40px"></a>
<a href="notes.txt" style="position:fixed;left:100px;top:100px;width:200px;height:40px"></a>
<script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
text.oninput = () => document.title = "value " + text.value;
// A click in the page's top right 480 by 140, where the toast's window falls, says so.
onclick = e => {
  if (e.clientX > innerWidth - 480 && e.clientY < 140) {
    document.title = "corner";
  }
};
onkeydown = e => {
  if (e.metaKey || e.ctrlKey || e.altKey) {
    return;
  }
  if (e.key == "a" && e.target == document.body) {
    document.title = "asking";
    getScreenDetails().then(
      () => document.title = "granted", error => document.title = "refused " + error.name);
  }
  const link = e.target == document.body && document.getElementById(e.key);
  if (link && !localStorage[e.key]) {
    localStorage[e.key] = 1;
    link.click();
  }
};
</script>' > "$out/site/index.html"
printf 'notes\n' > "$out/site/notes.txt"
cp check/clip.mp4 "$out/site/clip.mp4"
printf '%s' '<title>loading</title><textarea id=text autofocus></textarea>
<script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
text.oninput = () => document.title = "value " + text.value;
</script>' > "$out/site/autofocus.html"
printf '%s' '<title>loading</title><script>
const dark = matchMedia("(prefers-color-scheme: dark)");
const say = () => document.title = "scheme " + (dark.matches ? "dark" : "light");
say();
dark.onchange = say;
</script>' > "$out/site/scheme.html"
printf '%s' '<title>loading</title><div id=probe></div><script>
const q = (m) => matchMedia(m).matches;
const hex = (c) => (c.match(/[0-9.]+/g) || []).slice(0, 3)
  .map((n) => Math.round(+n).toString(16).padStart(2, "0")).join("") || "none";
const names = ["AccentColor", "AccentColorText", "Canvas", "CanvasText", "Highlight",
  "HighlightText", "LinkText", "SelectedItem", "SelectedItemText", "ButtonFace", "Field", "Mark"];
const colours = names.map((name) => {
  probe.style.color = "";
  probe.style.color = name;
  return name + "=" + (probe.style.color ? hex(getComputedStyle(probe).color) : "none");
});
document.title = "seen scheme=" + (q("(prefers-color-scheme: dark)") ? "dark" : "light") +
  " contrast=" + (q("(prefers-contrast: more)") ? "more"
    : q("(prefers-contrast: less)") ? "less" : "no-preference") +
  " forced=" + (q("(forced-colors: active)") ? "active" : "none") + " " + colours.join(" ");
</script>' > "$out/site/theme.html"
printf '%s' '<title>loading</title><script src="painted.js"></script>
<form method="post" action="login">
<input id=user name=username autocomplete=username
  style="position:fixed;left:0;top:0;width:100%;height:50%;font:24px system-ui">
<input id=pass name=password type=password autocomplete=current-password
  style="position:fixed;left:0;top:50%;width:100%;height:50%;font:24px system-ui">
<button style="position:fixed;right:0;bottom:0;width:1px;height:1px"></button>
</form>
<script>
let shown = false;
painted(() => {
  shown = true;
  document.title = "login";
});
let focuses = 0;
for (const field of [user, pass]) {
  field.onfocus = () => { if (shown) document.title = field.id + " " + ++focuses; };
}
let filled = false;
pass.onchange = () => { if (pass.matches(":autofill") && pass.value) document.title = "chosen"; };
setInterval(() => {
  if (shown && pass.matches(":autofill") != filled) {
    filled = !filled;
    document.title = filled ? "filled" : "cleared";
  }
}, 100);
</script>' > "$out/site/login.html"
printf '%s' '<title>loading</title>
<form method="post" action="signup">
<input id=user name=username autocomplete=username
  style="position:fixed;left:0;top:0;width:100%;height:50%;font:24px system-ui">
<input id=pass name=password type=password autocomplete=new-password
  style="position:fixed;left:0;top:50%;width:100%;height:50%;font:24px system-ui">
<button style="position:fixed;right:0;bottom:0;width:1px;height:1px"></button>
</form>
<script src="painted.js"></script>
<script>
let state = "loading";
painted(() => state == "loading" && (document.title = state = "signup"));
setInterval(() => {
  const now = pass.value.length >= 15 ? "generated" : pass.matches(":autofill") ? "offered" :
    state == "offered" ? "own" : state;
  if (now != state) document.title = state = now;
}, 100);
</script>' > "$out/site/signup.html"
printf '%s' '<title>welcome</title><p style="font:24px system-ui">Welcome</p>' \
  > "$out/site/welcome.html"
autofill_form() {
  printf '<title>loading</title><script src="painted.js"></script>'
  printf '<form method="post" action="%s">' "$1"
  printf '<input id=first name=%s autocomplete=%s style="position:fixed;left:0;top:0;' "$2" "$2"
  printf 'width:100%%;height:40%%;font:24px system-ui"><div style="position:fixed;top:45%%">'
  for field in $3; do
    printf '<input name=%s autocomplete=%s>' "$field" "$field"
  done
  printf '</div><button style="position:fixed;right:0;bottom:0;width:1px;height:1px">'
  printf '</button></form><script>
painted(() => document.title = "%s");
let filled = false;
setInterval(() => {
  if (first.matches(":autofill") != filled) {
    filled = !filled;
    document.title = filled ? "filled" : "cleared";
  }
}, 100);
addEventListener("focusout", () => setTimeout(() => {
  if (document.activeElement == document.body) document.title = "unfocused";
}));
</script>' "$1"
}
autofill_form address name 'address-line1 address-level2 address-level1 postal-code country email' \
  > "$out/site/address.html"
autofill_form card cc-name 'cc-number cc-exp-month cc-exp-year' > "$out/site/card.html"
app_link=maps:?q=check
! windows || app_link=ms-settings:
printf '%s' '<title>loading</title>
<script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
onkeydown = e => {
  if (e.metaKey || e.ctrlKey || e.altKey) {
    return;
  }
  if (e.key == "a") {
    alert("The check says hello.");
    document.title = "alerted";
  }
  if (e.key == "h") {
    alert("The check says hello.");
    const held = new XMLHttpRequest();
    held.open("GET", "held", false);
    held.send();
    document.title = "held back";
  }
  if (e.key == "c") {
    document.title = "confirm " + confirm("Go on?");
  }
  if (e.key == "p") {
    document.title = "prompt " + prompt("Your name?", "Ada");
  }
  if (e.key == "l") {
    document.title = "waiting";
    fetch("held").then(() => {
      alert("The check says hello, later.");
      document.title = "alerted later";
    });
  }
  if (e.key == "u") {
    onbeforeunload = e => e.preventDefault();
    document.title = "armed";
  }
  if (e.key == "o") {
    location = "'"$app_link"'";
  }
  if (e.key == "w") {
    open("beside.html");
  }
};
</script>' > "$out/site/dialogs.html"
printf '%s' '<title>loading</title>
<script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
let presses = 0;
onmousedown = () => document.title = "pressed " + ++presses;
const asks = [
  ["hid", () => navigator.hid.requestDevice({filters: []})
    .then(devices => devices.length ? "chosen" : "cancelled")],
  ["usb", () => navigator.usb.requestDevice({filters: []}).then(() => "chosen")],
  ["serial", () => navigator.serial.requestPort().then(() => "chosen")],
  ["bluetooth", () => navigator.bluetooth.requestDevice({acceptAllDevices: true})
    .then(() => "chosen")],
];
onclick = () => {
  const [name, ask] = asks.shift() || [];
  if (!name) {
    document.title = "still here";
    return;
  }
  document.title = name + " asking";
  const answer = navigator[name]
    ? new Promise(resolve => resolve(ask())).catch(e => e.name + ": " + e.message)
    : Promise.resolve("unsupported");
  answer.then(said => document.title = name + " " + said);
};
</script>' > "$out/site/devices.html"
printf '%s' '<title>loading</title><p>c sets a cookie.</p><script src="count.js"></script>
<script src="painted.js"></script>
<script>
painted(() => document.title = "cookie " +
  (document.cookie.split("; ").includes("c=1") ? "c" : "none") + " cache " + count);
onkeydown = e => {
  if (e.key == "c") {
    document.cookie = "c=1";
    document.title = "cookie set";
  }
};
</script>' > "$out/site/clear.html"
for clear_page in one two three; do
  printf '<title>Clear %s</title><p style="font:24px system-ui">%s</p>' \
    "$clear_page" "$clear_page" > "$out/site/clear-$clear_page.html"
done
for plain_page in One Two Three; do
  printf '<title>%s</title><h1 style="font:bold 64px system-ui;margin:80px">%s</h1>' \
    "$plain_page" "$plain_page" > "$out/site/$(echo "$plain_page" | tr A-Z a-z).html"
done
printf '%s' '<title>loading</title><script>
fetch("seen?item=" + localStorage.item);
Promise.resolve().then(() => navigator.requestMediaKeySystemAccess("com.widevine.alpha", [{
  initDataTypes: ["cenc"],
  videoCapabilities: [{contentType: `video/mp4; codecs="avc1.42E01E"`}],
}])).catch(() => 0).then(() => document.title = "drm asked");
</script>' > "$out/site/drm.html"
printf '%s' '<title>loading</title><script>
navigator.requestMediaKeySystemAccess("org.w3.clearkey", [{
  initDataTypes: ["webm"],
  videoCapabilities: [{contentType: `video/webm; codecs="vp8"`}],
}]).catch(() => 0).then(() => document.title = "clearkey asked");
</script>' > "$out/site/clearkey.html"
printf '%s' '<title>loading</title>
<button id=b style="position:fixed;left:0;top:0;width:100%;height:100%;font:24px system-ui">Play</button>
<script src="painted.js"></script>
<script>
painted(() => document.title = "press ready");
b.onclick = () => navigator.requestMediaKeySystemAccess("com.widevine.alpha", [{
  initDataTypes: ["cenc"],
  videoCapabilities: [{contentType: `video/mp4; codecs="avc1.42E01E"`}],
}]).catch(() => 0).then(() => document.title = "press asked");
</script>' > "$out/site/drm-press.html"
printf '%s' '<title>loading</title>
<input id=f spellcheck=false autocorrect=off
  style="position:fixed;left:0;top:0;width:100%;height:100%;box-sizing:border-box">
<script src="painted.js"></script>
<script>
document.title = "engine " + (/Chrome\//.test(navigator.userAgent) ? "chromium" : "safari");
/Chrome\//.test(navigator.userAgent) && painted(() => fetch("/painted", {cache: "no-store"}));
let presses = 0;
onmousedown = () => document.title = "pressed " + ++presses;
const selected = () => f.value.slice(f.selectionStart, f.selectionEnd);
f.oninput = e => e.isComposing || (document.title = "value " + f.value);
f.onselect = document.onselectionchange = () => selected() && (document.title = "select " + selected());
oncopy = () => document.title = "copy " + selected();
f.addEventListener("compositionend", e => document.title = "committed " + e.data);
let escapes = 0;
onkeydown = e => { if (e.key == "Escape") { e.preventDefault(); document.title = "escape " + ++escapes; } };
</script>' > "$out/site/engine.html"
printf '%s' '<title>loading</title><link rel="icon" href="icon.png">
<script>document.title = "icon " + (/Chrome\//.test(navigator.userAgent) ? "chromium" : "safari");</script>' \
  > "$out/site/icon.html"
printf '%s' '<title>loading</title><script>
const port = location.port;
if (location.search == "?set") {
  document.cookie = `n=${port}; path=/; max-age=3600`;
  localStorage.item = "chromium";
} else if (location.search == "?webkit") {
  document.cookie = `w=${port}; path=/; max-age=3600`;
  localStorage.back = "safari";
} else if (location.search == "?private") {
  document.cookie = `p=${port}; path=/; max-age=3600`;
  localStorage.mine = "private";
}
const cookies = document.cookie.split("; ");
const items = {item: "chromium", back: "safari", mine: "private"};
const found = ["h", "hw", "n", "p", "w"].filter(name => cookies.includes(`${name}=${port}`))
  .concat(Object.keys(items).filter(name => localStorage[name] == items[name]));
document.title = "session " + (/Chrome\//.test(navigator.userAgent) ? "chromium" : "safari") +
  " sees " + (found.join(" ") || "none");
</script>' > "$out/site/session.html"
printf '%s' '<title>loading</title><p>s signs in.</p><script src="painted.js"></script>
<script>
// A sign-in kept four ways: a session cookie, a persistent cookie, localStorage and
// sessionStorage. s signs in; with &set the page signs itself in once drawn, unless it finds
// any of them, so a check needs no click (and so no active app) and a relaunch that lost
// everything shows ", set" again rather than ", drawn".
const mine = "'"$(date +%s)"'";
const words = location.search.slice(1).split("&");
const auto = words.includes("set");
const tag = words.filter(word => word && word != "set")[0];
const name = "sign-in" + (tag ? "-" + tag : "");
const cookie = cookie => document.cookie.split("; ").includes(cookie + "=" + mine);
const kept = [
  ["cookie", () => cookie(name)],
  ["persistent", () => cookie(name + "-p")],
  ["local", () => localStorage.getItem(name) == mine],
  ["storage", () => sessionStorage.getItem("sign-in") == mine],
];
const found = () => "sign-in " + kept.map(([what, has]) => what + " " + (has() ? "kept" : "none")).join(" ");
const signIn = () => {
  document.cookie = name + "=" + mine + "; path=/";
  document.cookie = name + "-p=" + mine + "; path=/; max-age=86400";
  localStorage.setItem(name, mine);
  sessionStorage.setItem("sign-in", mine);
  document.title = found() + ", set";
};
painted(() => auto && !kept.some(([, has]) => has()) ? signIn() : document.title = found() + ", drawn");
onkeydown = e => {
  if (e.key == "s") {
    signIn();
  }
};
</script>' > "$out/site/session-sign-in.html"
printf '%s' '<title>loading</title><a id=a style="position:fixed;inset:0"></a><script>
const other = "http://localhost:" + location.port;
const back = "http://127.0.0.1:" + location.port + "/engine.html";
const to = location.search == "?away" ? other + "/engine.html" :
  other + "/bounce?to=" + encodeURIComponent(back);
a.href = "/bounce?to=" + encodeURIComponent(to);
document.title = "hop " + (/Chrome\//.test(navigator.userAgent) ? "chromium" : "safari");
</script>' > "$out/site/hop.html"
printf '%s' iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAGUlEQVR42mN44GDwnxLMMGrAqAGjBgwXAwCb4E8fp7RFqwAAAABJRU5ErkJggg== |
  base64 -d > "$out/site/icon.png"
python3 -I - "$out/site" << 'PY'
import random, struct, sys, zlib
def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
random.seed(292)
for n in range(12):
    tint = [random.randrange(256) for _ in range(3)]
    rows = b"".join(b"\0" + bytes((tint[c] + random.randrange(96)) % 256
                                   for _ in range(320) for c in range(3)) for _ in range(180))
    png = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 320, 180, 8, 2, 0, 0, 0))
           + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
    open(f"{sys.argv[1]}/thumb{n}.png", "wb").write(png)
PY
cp /System/Library/Fonts/Supplemental/Georgia.ttf "$out/site/font.ttf" 2> /dev/null || true
printf '%s' '<title>loading</title>
<style>
@font-face { font-family: Grid; src: url(font.ttf); }
body { margin: 0; font: 14px Grid, system-ui; }
header { position: sticky; top: 0; z-index: 1; height: 56px; display: flex; align-items: center;
  gap: 16px; padding: 0 16px; background: #fff; box-shadow: 0 1px 4px #0003; }
main { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 16px;
  padding: 16px; }
img { display: block; width: 100%; aspect-ratio: 16 / 9; object-fit: cover; border-radius: 12px; }
p { margin: 6px 0 0; } .meta { color: #606060; font-size: 12px; }
</style>
<header><b>Grid</b><input placeholder=Search style="flex:1;max-width:560px"></header>
<main id=grid></main>
<script>
const tiles = [];
for (let i = 0; i < 300; i++) {
  tiles.push(`<div><img src="thumb${i % 12}.png?${i}"><p><b>Tile ${i}, with a title long enough to
    wrap onto a second line</b></p><p class=meta>Channel ${i % 37} · ${i * 7 % 900}K views ·
    ${i % 11 + 1} days ago</p></div>`);
}
grid.innerHTML = tiles.join("");
Promise.all([document.fonts.ready, ...[...document.images].map(image => image.decode().catch(() => 0))])
  .then(() => requestAnimationFrame(() => setTimeout(() => document.title = "grid")));
</script>' > "$out/site/grid.html"
python3 -I -u -c '
import base64, functools, http.server, os, socketserver, sys, time, urllib.parse

class Handler(http.server.SimpleHTTPRequestHandler):
    sent = 0
    # Chrome takes an extension only with its type.
    extensions_map = {
        **http.server.SimpleHTTPRequestHandler.extensions_map,
        ".crx": "application/x-chrome-extension",
    }

    # Each request logged in printable ASCII alone. Older Pythons wrote a request line as it came,
    # so a TLS hello the browser sent to this port put NUL bytes in site.log, and grep then
    # took the file for binary and printed none of its lines (#3314).
    def log_message(self, format, *args):
        message = "".join(c if " " <= c <= "~" else "\\x%02x" % ord(c) for c in format % args)
        sys.stderr.write("%s - - [%s] %s\n"
                         % (self.address_string(), self.log_date_time_string(), message))

    def do_GET(self):
        agent = self.headers.get("User-Agent", "")
        cookies = sorted(c.strip() for c in self.headers.get("Cookie", "").split(";") if c.strip())
        # In one write: print writes each part on its own, so two requests at once, on their own
        # threads, ran their lines into each other and a run looking for one found neither.
        sys.stdout.write(" ".join(["GET", "chromium" if "Chrome/" in agent else "safari",
            self.headers.get("Host", "") + self.path, "cookie", "; ".join(cookies) or "none"]) + "\n")
        path, _, query = self.path.partition("?")
        if path == "/bounce":
            self.send_response(302)
            self.send_header("Location", urllib.parse.parse_qs(query)["to"][0])
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        # A script that adds its n to the list ran of the page, with the other parts of its query as
        # headers; with to, a 302 to that address instead.
        if path == "/headed":
            fields = urllib.parse.parse_qs(query)
            body = b"" if "to" in fields else ("ran.push(%r);" % fields.get("n", ["?"])[0]).encode()
            self.send_response(302 if "to" in fields else 200)
            for name, values in fields.items():
                if name not in ("n", "to"):
                    self.send_header(name, values[0])
            if "to" in fields:
                self.send_header("Location", fields["to"][0])
            self.send_header("Content-Type", "text/javascript")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if path == "/session":
            body = open(sys.argv[1] + "/session.html", "rb").read()
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            name = {"set": "h", "webkit": "hw"}.get(query)
            if name:
                self.send_header("Set-Cookie", "%s=%d; Path=/; Max-Age=3600; HttpOnly; SameSite=Lax"
                                 % (name, self.server.server_address[1]))
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path == "/count.js":
            Handler.sent += 1
            body = b"var count = %d;" % Handler.sent
            self.send_response(200)
            self.send_header("Content-Type", "text/javascript")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "max-age=3600")
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path == "/wait":
            time.sleep(3600)
            return
        if path == "/slow":
            time.sleep(1)
            body = b"slow"
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if path == "/held":
            # Every request waiting is let go at once, so one Chrome asked for ahead is no matter.
            while not os.path.exists(sys.argv[1] + "/held.go"):
                time.sleep(0.05)
            body = (b"<title>held</title><script>"
                    b"onkeydown = event => document.title = \"held has \" + event.key</script>")
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if path == "/api/me":
            # The session a request from an agent carries and the agent must never see: a cookie
            # the answer sets, and a token in its body.
            port = self.server.server_address[1]
            body = b"{\"name\":\"Ada\",\"accessToken\":\"tok-%d-secret\"}" % port
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Set-Cookie", "api=s3cret%d; Path=/; Max-Age=3600; HttpOnly" % port)
            self.end_headers()
            self.wfile.write(body)
            return
        if path == "/sign-in":
            signed_in = self.headers.get("Authorization") == "Basic " + base64.b64encode(
                b"ada:zq7lovelace").decode()
            body = b"<title>signed in ada</title>" if signed_in else b"<title>signed out</title>"
            self.send_response(200 if signed_in else 401)
            if not signed_in:
                self.send_header("WWW-Authenticate", "Basic realm=\"check\"")
            self.send_header("Content-Type", "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path != "/slow.bin":
            return super().do_GET()
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Length", "100000000")
        self.end_headers()
        try:
            while True:
                self.wfile.write(bytes(1000))
                time.sleep(0.1)
        except OSError:
            pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        if self.path.startswith("/api/"):
            # Logged as "POST <host><path> cookie <cookies sorted, or none> body <body>", in one
            # write as GET lines are, so no line another request logs at once lands inside it.
            cookies = sorted(c.strip() for c in self.headers.get("Cookie", "").split(";") if c.strip())
            sys.stdout.write(" ".join(["POST", self.headers.get("Host", "") + self.path, "cookie",
                "; ".join(cookies) or "none", "body", body.decode()]) + "\n")
            body = b"{\"id\":8," + body[1:]
            self.send_response(201)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        self.send_response(303)
        self.send_header("Location", "welcome.html")
        self.send_header("Content-Length", "0")
        self.end_headers()

# HTTPServer.server_bind names the server by a reverse lookup of 127.0.0.1, which takes 35 s on
# the macos-26 runners, so the server binds as TCPServer does and takes its name as given.
class Server(http.server.ThreadingHTTPServer):
    def server_bind(self):
        socketserver.TCPServer.server_bind(self)
        self.server_name = "127.0.0.1"
        self.server_port = self.server_address[1]

handler = functools.partial(Handler, directory=sys.argv[1])
server = Server(("127.0.0.1", 0), handler)
print("Serving HTTP on 127.0.0.1 port", server.server_address[1], "...")
server.serve_forever()
' "$out/site" > "$out/site.log" 2>&1 3>&- 4>&- 5>&- &
server=$!
for _ in $(seq 50); do
  grep -q '^Serving HTTP' "$out/site.log" && break
  sleep 0.1
done
port=$(sed -n 's/^Serving HTTP on .* port \([0-9]*\) .*/\1/p' "$out/site.log")
[ -n "$port" ] || fail "the page server didn't start"
site="http://127.0.0.1:$port/"
