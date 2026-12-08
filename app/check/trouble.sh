# check.sh runs this at 310.

serve
printf '%s' '<title>loading</title><body style="background:#333">
<script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
let wakes = 0;
onkeydown = e => {
  if (e.key != "w") {
    return;
  }
  const end = Date.now() + 20000;
  while (Date.now() < end) {}
  document.title = "woke " + ++wakes;
};
</script>' > "$out/site/busy.html"
log="$out/trouble.log"
step=0
rm -f "$saved" "$launch_frame"
ports="$(dirname "$saved")/DevToolsActivePort"
rm -f "$ports"
BROWSER_DRIVE=1 BROWSER_URL="${site}busy.html" "$browser" --remote-debugging-port=0 \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the busy page didn't draw"
tab=$(today | cut -d' ' -f1)
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: trouble. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi

expect_hung() {
  for _ in $(seq 300); do
    sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q "$1" && return 0
    kill -0 "$pid" 2>/dev/null || fail "the app exited"
    sleep 0.1
  done
  fail "$2"
}
send layout
content=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout content' |
  sed 's/^browser: layout content \([0-9]*x[0-9]*\),.*/\1/')
width=${content%x*}
toast_reload="$((width - 18 - 45)) 41"
toast_wait="$((width - 18 - 106)) 41"
hang() {
  send click $page_point
  send key w
  expect_hung "browser: tab $tab page hung" "$1: the busy page wasn't called hung"
  expect "^browser: page $tab trouble hung\$" "$1: the app didn't hear the page hung"
  expect '^browser: toast shown Not responding \[wait, reload\]$' "$1: the toast didn't say Not responding"
  expect '^browser: toast settled$' "$1: the toast didn't settle"
}

hang "hung"
../tools/window-screenshot.sh "$pid" "$out/hung.png" || fail "no window to capture"
expect_hung "^browser: title $tab woke 1\$" "the busy page didn't wake"
expect "^browser: page $tab trouble fine\$" "the page answering didn't make it fine"
expect '^browser: toast hidden$' "the note stayed once the page answered"

hang "wait"
send move $toast_wait
send click $toast_wait
expect '^browser: toast button wait$' "Wait wasn't pressed at $toast_wait"
expect "^browser: page $tab trouble fine\$" "Wait didn't make the page fine"
expect_hung "^browser: title $tab woke 2\$" "the busy page didn't wake after Wait"
none_since "page $tab trouble hung" || fail "the page was called hung again within Wait's time"

hang "reload"
send move $toast_reload
send click $toast_reload
expect '^browser: toast button reload$' "Reload wasn't pressed at $toast_reload"
expect "browser: tab $tab page gone" "Reload didn't end the hung renderer"
expect "^browser: loaded $tab ${site}busy.html\$" "Reload didn't load the hung page again"
none_since "page $tab trouble crashed" || fail "a page Reload ended showed the crash card"

send key t cmd
bar_shown "⌘T didn't open the command bar"
send insert "${site}index.html"
send key return
expect "^browser: today [0-9]* $tab\$" "the second tab didn't open over the first"
second=$(today | cut -d' ' -f1)
expect "^browser: loaded $second " "the second tab didn't load"

kill_pages || fail "no renderer to kill"
expect "browser: tab $second page gone" "a killed renderer didn't report its page gone"
expect "^browser: page $second trouble crashed\$" "the tab shown wasn't called crashed"
expect "^browser: crash card shown $second\$" "the crash card didn't show"
expect "^browser: page $tab unloaded 1\$" "the tab behind wasn't unloaded"
none_since "page $tab trouble crashed" || fail "the tab behind was called crashed"
none_since '^browser: extensions menu $' || fail "the pages' renderers took the extension with them"
../tools/window-screenshot.sh "$pid" "$out/crashed.png" || fail "no window to capture"
at=$(sed -n "s/^browser: crash reload $second at \([0-9]*\) \([0-9]*\) \([0-9]*\) \([0-9]*\)$/\1 \2 \3 \4/p" \
  "$log" | tail -1)
[ -n "$at" ] || fail "the crash card's Reload wasn't drawn"
set -- $at
send click $(($1 + $3 / 2)) $(($2 + $4 / 2))
expect "^browser: crash card reload $second\$" "the crash card's Reload wasn't pressed"
expect "^browser: loaded $second ${site}index.html\$" "Reload didn't load the dead page again"
expect "^browser: page $second trouble fine\$" "the page loaded again wasn't fine"

kill_pages || fail "no renderer to kill again"
expect "^browser: page $second trouble crashed\$" "the tab shown wasn't called crashed again"
expect "^browser: crash card shown $second\$" "the crash card didn't show again"
send key r cmd shift
expect '^browser: command force-reload via [a-z]*$' "⇧⌘R didn't run Force Refresh on the crash card"
expect "^browser: loaded $second ${site}index.html\$" "⇧⌘R didn't load the dead page again"
expect "^browser: page $second trouble fine\$" "the page ⇧⌘R loaded wasn't fine"

send click $(row 1)
expect "^browser: selected $tab in " "the first tab wasn't shown"
expect "^browser: loaded $tab ${site}busy.html\$" "the tab behind didn't load once shown"
none_since "trouble crashed" || fail "the tab behind showed the crash card"

send key l cmd
bar_shown "⌘L didn't open the command bar"
send insert "https://nothing.invalid/"
send key return
expect '^browser: command bar go https://nothing.invalid/$' "the bar didn't go to the address typed with its scheme"
expect "^browser: page $tab trouble network -105\$" "a host that doesn't resolve wasn't a network error"
await '^browser: title [0-9]* nothing.invalid$' || fail "the error page didn't take the host for its title"
../tools/window-screenshot.sh "$pid" "$out/network-error.png" || fail "no window to capture"
inked() {
  pixel "$1" 0 0 > /dev/null
  python3 -I - "$out/pixel.bmp" << 'PY'
import struct, sys
data = open(sys.argv[1], "rb").read()
offset, = struct.unpack_from("<I", data, 10)
width, height, _, bits = struct.unpack_from("<iiHH", data, 18)
rows = abs(height)
stride = (bits * width + 31) // 32 * 4
count = 0
for y in range(int(rows * 0.35), int(rows * 0.65)):
    start = offset + (y if height < 0 else rows - 1 - y) * stride
    for x in range(int(width * 0.4), int(width * 0.95)):
        at = start + x * bits // 8
        count += max(data[at], data[at + 1], data[at + 2]) < 100
print(count)
PY
}
send menu "$(cased 'Appearance › Light')"
expect '^browser: appearance light$' "View › Appearance › Light didn't change the appearance"
for _ in $(seq 20); do
  ../tools/window-screenshot.sh "$pid" "$out/network-error-light.png" || fail "no window to capture"
  inked=$(inked "$out/network-error-light.png")
  [ "$inked" -ge 20 ] && break
done
[ "$inked" -ge 20 ] ||
  fail "in Light, the error page's words didn't read on its pane: $inked dark pixels where they are"
send menu "$(cased 'Appearance › Automatic')"
expect '^browser: appearance automatic$' \
  "View › Appearance › Automatic didn't give back the system's appearance"
send click 300 120
send key space

free=$(python3 -I -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
send key l cmd
bar_shown "⌘L didn't open the command bar"
send insert "http://127.0.0.1:$free/"
send key return
expect "^browser: page $tab trouble network -102\$" "a port with no server wasn't refused"
python3 -I -c '
import functools, http.server, socketserver, sys
handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=sys.argv[2])
socketserver.ThreadingTCPServer(("127.0.0.1", int(sys.argv[1])), handler).serve_forever()
' "$free" "$out/site" > "$out/late-server.log" 2>&1 &
stuck=$!
expect_hung "^browser: loaded $tab http://127.0.0.1:$free/\$" "the refused page didn't load once the server was there"
expect "^browser: page $tab trouble fine\$" "the page that came wasn't fine"
kill "$stuck"
stuck=
grep -q 'browser: tab [0-9]* game running$' "$log" && fail "Space started a game on a page that wasn't offline"

cat > "$out/network.py" <<'PY'
import base64, json, os, socket, struct, sys, time, urllib.request

port = open(sys.argv[1], encoding="utf-8").read().split()[0]
targets = json.load(urllib.request.urlopen(f"http://127.0.0.1:{port}/json/list"))
url = next(t["webSocketDebuggerUrl"] for t in targets
           if t["type"] == "page" and t["url"].startswith(sys.argv[2]))
sock = socket.create_connection(("127.0.0.1", int(port)))
key = base64.b64encode(os.urandom(16)).decode()
sock.sendall((f"GET {url.split(port, 1)[1]} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n"
              "Upgrade: websocket\r\nConnection: Upgrade\r\n"
              f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode())
head = b""
while not head.endswith(b"\r\n\r\n"):
    head += sock.recv(1)
if b" 101 " not in head.split(b"\r\n")[0]:
    sys.exit(head.decode())

def read(size):
    data = b""
    while len(data) < size:
        chunk = sock.recv(size - len(data))
        if not chunk:
            sys.exit("DevTools closed the session")
        data += chunk
    return data

# A message from the browser: its frames aren't masked, and a long one may come in several.
def receive():
    message = b""
    while True:
        first, second = read(2)
        size = second & 0x7F
        if size == 126:
            size = struct.unpack(">H", read(2))[0]
        elif size == 127:
            size = struct.unpack(">Q", read(8))[0]
        data = read(size)
        if first & 0x0F == 8:
            sys.exit(f"DevTools closed the session: {data[2:].decode(errors='replace')}")
        if first & 0x0F in (0, 1, 2):
            message += data
            if first & 0x80:
                return message

calls = 0
events = []
def call(method, **params):
    global calls
    calls += 1
    asked = time.monotonic()
    body = json.dumps({"id": calls, "method": method, "params": params}).encode()
    mask = os.urandom(4)
    size = bytes([0x80 | len(body)]) if len(body) < 126 else bytes([0xFE]) + struct.pack(">H", len(body))
    sock.sendall(b"\x81" + size + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(body)))
    while True:
        reply = json.loads(receive())
        if reply.get("id") == calls:
            if "error" in reply:
                sys.exit(f"{method}: {reply['error']}")
            # For a failure's report: a call Chromium answered late, as it does one that waits on
            # a held request.
            if time.monotonic() - asked > 0.5:
                print(f"{method} answered in {time.monotonic() - asked:.2f} s", flush=True)
            return
        if "method" in reply:
            events.append(reply)

def paused():
    while not events or events[0]["method"] != "Fetch.requestPaused":
        if events:
            events.pop(0)
        else:
            events.append(json.loads(receive()))
    return events.pop(0)["params"]["requestId"]

call("Network.enable")
call("Network.setCacheDisabled", cacheDisabled=True)
held = None
for line in sys.stdin:
    state = line.strip()
    if state == "hold":
        call("Fetch.enable", patterns=[{"urlPattern": sys.argv[3], "resourceType": "Document"}])
        held = paused()
        print(state, flush=True)
        continue
    if held:
        page = base64.b64encode(urllib.request.urlopen(sys.argv[3]).read()).decode()
        call("Fetch.fulfillRequest", requestId=held, responseCode=200, body=page,
             responseHeaders=[{"name": "Content-Type", "value": "text/html"}])
        print("given", flush=True)
        call("Fetch.disable")
        held = None
    call("Network.emulateNetworkConditions", offline=state == "offline", latency=0,
         downloadThroughput=-1, uploadThroughput=-1)
    print(state, flush=True)
PY
rm -f "$out/network"
mkfifo "$out/network"
if windows; then
  cat "$out/network" | python3 -I "$out/network.py" "$ports" "http://127.0.0.1:$free/" \
    "${site}index.html" > "$out/network.log" 2>&1 &
else
  python3 -I "$out/network.py" "$ports" "http://127.0.0.1:$free/" "${site}index.html" \
    < "$out/network" > "$out/network.log" 2>&1 &
fi
network=$!
exec 4> "$out/network"
network() {
  said=$(grep -cx "${3:-$1}" "$out/network.log" || true)
  echo "$1" >&4
  for _ in $(seq 100); do
    [ "$(grep -cx "${3:-$1}" "$out/network.log" || true)" -gt "$said" ] && return 0
    kill -0 "$network" 2>/dev/null || fail "DevTools didn't take the tab $1: $(cat "$out/network.log")"
    sleep 0.1
  done
  [ -n "${2:-}" ] || set -- "$1" "DevTools didn't take the tab $1"
  fail "$2. The DevTools session's last lines:
$(tail -3 "$out/network.log")"
}
network offline
send key l cmd
bar_shown "⌘L didn't open the command bar"
send insert "${site}index.html"
send key return
expect "^browser: page $tab trouble network -106\$" "offline, a load wasn't ERR_INTERNET_DISCONNECTED"
network hold "no auto-reload of the offline page came in 10 s for DevTools to hold"
../tools/window-screenshot.sh "$pid" "$out/offline.png" || fail "no window to capture"
send click $page_point
send key space
expect "browser: tab $tab game running\$" "Space didn't start a run on the offline page"
network online
../tools/window-screenshot.sh "$pid" "$out/offline-game.png" || fail "no window to capture"
expect "^\(.*browser: tab $tab game over\|browser: loaded $tab ${site}index.html\)\$" \
  "the run didn't end at the first column, and the page didn't come back"
sed -n "/browser: tab $tab game running\$/,/browser: tab $tab game over\$/p" "$log" |
  grep -q "^browser: \(page $tab trouble fine\|loaded $tab ${site}index.html\)\$" &&
  fail "the page came back mid-run, which ended the run: the reload under way when it started didn't wait for it"
expect "browser: tab $tab game over\$" "the run didn't end at the first column"
expect "^browser: loaded $tab ${site}index.html\$" "the page didn't load once the run ended"
expect "^browser: page $tab trouble fine\$" "the page that came back wasn't fine"
network offline
send key l cmd
bar_shown "⌘L didn't open the command bar"
send insert "${site}index.html"
send key return
expect "^browser: page $tab trouble network -106\$" "offline again, a load wasn't ERR_INTERNET_DISCONNECTED"
network hold "offline again, no auto-reload of the offline page came in 10 s for DevTools to hold"
send click $page_point
send key space
expect "browser: tab $tab game running\$" "Space didn't start a second run on the offline page"
second_run=$(grep -n "browser: tab $tab game running\$" "$log" | tail -1 | cut -d: -f1)
network online "DevTools didn't give the held auto-reload its page" given
send key r cmd
expect "^\(browser: loaded $tab ${site}index.html\|.*browser: tab $tab game over\)\$" \
  "⌘R mid-run neither loaded the page nor did the run end"
tail -n +"$second_run" "$log" |
  grep -m1 "^\(browser: loaded $tab ${site}index.html\|.*browser: tab $tab game over\)\$" |
  grep -q "^browser: loaded " ||
  fail "⌘R mid-run waited for the run to end: the user's own reload was held with the auto-reload"
exec 4>&-
wait "$network" || fail "DevTools' session ended badly: $(cat "$out/network.log")"

send key l cmd
bar_shown "⌘L didn't open the command bar"
send insert "chrome://dino"
send key return
expect "^browser: page $tab trouble network -106\$" "chrome://dino didn't open the offline page"
send click $page_point
send key space
expect "browser: tab $tab game running\$" "Space didn't start a run at chrome://dino"
send key l cmd
bar_shown "⌘L didn't open the command bar over a run"
expect "browser: tab $tab game over\$" "the run at chrome://dino didn't end with the command bar open"
run="$(grep -E "browser: tab $tab game (running|over)\$" "$log" | tail -2 |
  sed -E 's|^[^/]*/([0-9]{2})([0-9]{2})([0-9.]+):.*|\1 \2 \3|' |
  awk '{ t = $1 * 3600 + $2 * 60 + $3 } NR == 2 { printf "%.2f", t - last } { last = t }')"
awk -v run="$run" 'BEGIN { exit !(run != "" && run < 2) }' ||
  fail "the run at chrome://dino lasted ${run:-?} s: the command bar didn't end it"
loads=$(tail -n +"$second_run" "$log" | grep -c "^browser: loaded $tab ${site}index.html\$")
[ "$loads" = 1 ] ||
  fail "the page loaded $loads times after ⌘R mid-run: the held auto-reload came back over the user's"
send key escape
bar_hidden "escape didn't close the command bar"

for _ in 1 2 3 4; do
  [ -z "$(today)" ] && break
  send key w cmd
  expect '^browser: tab [0-9]* closed$' "⌘W didn't close the Space's tab"
  expect '^browser: today' "the Space's Today didn't change as its tab closed"
done
[ -z "$(today)" ] || fail "⌘W left the Space's Today as \"$(today)\""
python3 -I - "$(head -1 "$ports")" "${site}index.html" << 'PY' || fail "DevTools didn't answer PUT /json/new"
import sys, urllib.request
port, url = sys.argv[1:]
urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{port}/json/new?{url}", method="PUT"))
PY
expect '^browser: tab [0-9]* opened by 0 in the foreground$' "/json/new's tab didn't open in the window"
opened=$(grep '^browser: tab [0-9]* opened by 0 in the foreground$' "$log" | tail -1 | cut -d' ' -f3)
expect_tabs "$opened" "$opened" "/json/new's tab"
expect "^browser: loaded $opened ${site}index.html\$" "/json/new's tab didn't load its page"

quit_by_key
exited
echo "ok: a page that stops answering gets Not responding with Wait and Reload and goes by itself once it answers, Wait gives it longer and Reload ends its renderer and loads it again without the crash card, a dead page's pane shows This page stopped, whose Reload loads it again, a tab behind whose renderer dies is unloaded and loads once shown, a host that doesn't resolve shows the core's error page, readable in Light too, and a refused page loads by itself once its server comes. Offline, Space starts the game and a click doesn't, a page whose network comes back mid-run loads only once the run ends while ⌘R mid-run loads at once, chrome://dino opens it, and ⌘L opens the bar over a run, which ends it. DevTools' /json/new opens its tab at the top of the window's Today, with the Space empty. Windows: $out/hung.png, $out/crashed.png, $out/network-error.png, $out/network-error-light.png, $out/offline.png, $out/offline-game.png"
