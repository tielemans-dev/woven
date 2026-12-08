# check.sh runs this at 260.

serve

answer_macos() {
  [ "$(uname)" = Darwin ] || return 0
  for _ in $(seq "$1"); do
    send state
    [ "$active" = 1 ] || break
    sleep 0.1
  done
  [ "$active" = 0 ] || return 0
  [ -x "$out/alert" ] ||
    clang++ -fobjc-arc -framework Cocoa -o "$out/alert" check/alert.mm 2> "$out/alert-build.log" ||
    fail "check/alert.mm didn't build: $(cat "$out/alert-build.log")"
  asked=$("$out/alert" 2>&1) || {
    send state
    [ "$active" = 1 ] && return 0
    fail "ilo lost its activation $2, to no question: $asked"
  }
  echo "macOS asked $2, and the run answers Allow: $asked"
  "$out/alert" "" Allow > "$out/alert.txt" 2>&1 || true
  for _ in $(seq 50); do
    send state
    [ "$active" = 1 ] && break
    sleep 0.1
  done
  [ "$active" = 1 ] ||
    fail "ilo wasn't the active app after macOS asked $2: $asked; $(cat "$out/alert.txt")"
}

printf '%s' '<title>loading</title><body style="background:#333">
<script>
const name = decodeURIComponent(location.search.slice(1));
requestAnimationFrame(() => setTimeout(() => document.title = name || "ready"));
let streams = [];
onkeydown = async e => {
  try {
    if (e.key == "c") {
      streams.push(await navigator.mediaDevices.getUserMedia({video: true, audio: true}));
      document.title = "in a call";
    } else if (e.key == "s") {
      streams.push(await navigator.mediaDevices.getDisplayMedia({video: true}));
      document.title = "sharing";
    } else if (e.key == "u") {
      while (navigator.userActivation.isActive) {
        await new Promise(next => setTimeout(next, 100));
      }
      streams.push(await navigator.mediaDevices.getDisplayMedia({video: true}));
      document.title = "shared unasked";
    } else if (e.key == "e") {
      streams.forEach(stream => stream.getTracks().forEach(track => track.stop()));
      streams = [];
      document.title = "ended";
    } else if (e.key == "m") {
      const rate = 8000, n = rate * 10, wav = new DataView(new ArrayBuffer(44 + n));
      const text = (at, s) => [...s].forEach((c, i) => wav.setUint8(at + i, c.charCodeAt(0)));
      text(0, "RIFF"); wav.setUint32(4, 36 + n, true); text(8, "WAVEfmt ");
      wav.setUint32(16, 16, true); wav.setUint16(20, 1, true); wav.setUint16(22, 1, true);
      wav.setUint32(24, rate, true); wav.setUint32(28, rate, true); wav.setUint16(32, 1, true);
      wav.setUint16(34, 8, true); text(36, "data"); wav.setUint32(40, n, true);
      for (let i = 0; i < n; i++) {
        wav.setUint8(44 + i, 128);
      }
      // Kept by the window: a paused element nothing refers to is garbage, and its player goes
      // with it, so Chrome ends the session, and the sidebar loses its player.
      const music = window.music = new Audio(URL.createObjectURL(new Blob([wav], {type: "audio/wav"})));
      music.loop = true;
      music.onplaying = () => document.title = "playing";
      music.onpause = () => document.title = "paused";
      navigator.mediaSession.metadata = new MediaMetadata({title: "Quiet", artist: "Check"});
      navigator.mediaSession.setActionHandler("previoustrack", () => document.title = "previous track");
      navigator.mediaSession.setActionHandler("nexttrack", () => document.title = "next track");
      // Alone in its try: a browser that knows no such action, as an older WebKit, throws, and
      // the music still has to play.
      try {
        navigator.mediaSession.setActionHandler("enterpictureinpicture", async () => {
          const floating = await documentPictureInPicture.requestWindow({width: 320, height: 180});
          floating.onpagehide = () => document.title = "landed";
          document.onvisibilitychange = () => document.hidden || floating.close();
          document.title = "floating";
        });
      } catch {}
      await music.play();
    } else if (e.key == "o" || e.key == "p") {
      window.open(e.key == "o" ? "call.html?Shared" : "call.html?Other");
    }
  } catch (error) {
    document.title = "refused " + error.name;
  }
};
</script>' > "$out/site/call.html"
MSYS2_ARG_CONV_EXCL=/CN= openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=127.0.0.1 \
  -addext subjectAltName=IP:127.0.0.1 -keyout "$out/tls.key" -out "$out/tls.pem" 2> /dev/null ||
  fail "openssl didn't make the floating call's certificate"
spki=$(openssl x509 -in "$out/tls.pem" -pubkey -noout | openssl pkey -pubin -outform der |
  openssl dgst -sha256 -binary | base64)
rm -f "$out/tls.port"
mkfifo "$out/tls.port"
python3 -I -u -c '
import functools, http.server, socketserver, ssl, sys
handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=sys.argv[1])
# TCPServer, as site.sh binds: HTTPServer looks 127.0.0.1 up by name, 35 s on the hosted Mac.
server = socketserver.ThreadingTCPServer(("127.0.0.1", 0), handler)
tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
tls.load_cert_chain(sys.argv[2], sys.argv[3])
server.socket = tls.wrap_socket(server.socket, server_side=True)
# As bytes: text stdout on Windows ends a line with \r, which the driver typed as return (#1196).
sys.stdout.buffer.write(b"%d\n" % server.server_address[1])
sys.stdout.close()
server.serve_forever()
' "$out/site" "$out/tls.pem" "$out/tls.key" > "$out/tls.port" 2> "$out/tls.log" 3>&- 4>&- 5>&- &
tls=$!
read -r tls_port < "$out/tls.port" || true
[ -n "$tls_port" ] || fail "the https server didn't start: $(cat "$out/tls.log")"
secure="https://127.0.0.1:$tls_port/"
log="$out/media.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_DRIVE=1 BROWSER_URL="${site}call.html" "$browser" --use-fake-device-for-media-stream \
  --auto-select-tab-capture-source-by-title=Shared --ignore-certificate-errors-spki-list="$spki" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the call page didn't draw"
a=$(today | cut -d' ' -f1)
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: media. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi

shown() {
  n=$(today | tr ' ' '\n' | grep -nx "$1" | cut -d: -f1)
  switch "$((n + $(pinned | wc -w))) cmd" "$1"
}
shown_again() {
  shown "$1"
  send click $page_point
}
send key o
expect "^browser: today \($a [0-9][0-9]*\|[0-9][0-9]* $a\)\$" \
  "the page didn't open the tab to share"
b=$(today | tr ' ' '\n' | grep -vx "$a")
expect "^browser: title $b Shared\$" "the tab to share didn't draw"
shown_again "$a"
send key p
expect "^browser: today .* .* .*\$" "the page didn't open the tab to share instead"
c=$(today | tr ' ' '\n' | grep -vx "$a" | grep -vx "$b")
expect "^browser: title $c Other\$" "the tab to share instead didn't draw"
shown_again "$a"

send key c
expect "^browser: page $a asks ${site%/} to " "the call didn't ask for the camera and microphone"
expect "^browser: question $a at " "the call's question wasn't drawn"
expect "^browser: question $a takes input\$" "the call's question never took input"
send layout
read -r qx qy qw qh <<EOF
$(grep "^browser: question $a at " "$log" | tail -1 | cut -d' ' -f5-)
EOF
send click $((qx + qw * 3 / 4)) $((qy + qh - 26))
expect "^browser: title $a in a call\$" "Allow didn't give the call the camera and microphone"
expect "^browser: page $a camera 1 microphone 1 sharing 0 shared 0\$" \
  "the call's tab didn't show it uses the camera"
../tools/window-screenshot.sh "$pid" "$out/media-call.png" || fail "no window to capture"
answer_macos 20 "as the call started"

send click $page_point
send key u
expect "^browser: title $a refused InvalidStateError\$" \
  "a share asked for with no click or key wasn't refused"
send click $page_point
send key s
expect "^browser: title $a sharing\$" "the call didn't share the tab titled Shared"
expect "^browser: page $a camera 1 microphone 1 sharing 1 shared 0\$" \
  "the call's tab didn't show it shares"
expect "^browser: page $b camera 0 microphone 0 sharing 0 shared 1\$" \
  "the tab shared didn't show it's shared"
expect "^browser: page $c share instead 1\$" "the other tab wasn't offered to share instead"
shared_at=$step
for _ in $(seq 100); do
  logged "^browser: selected $b\( in .*\)\{0,1\}\$" "$shared_at" && break
  exited_without "^browser: selected $b" "Chrome didn't show the tab shared" "$shared_at"
  sleep 0.1
done
if ! logged "^browser: selected $b\( in .*\)\{0,1\}\$" "$shared_at"; then
  started="page $a camera 1 microphone 1 sharing 1 shared 0"
  order=$(sed -n "/^browser: drive $shared_at: /,\$p" "$log" |
    grep -E "^browser: (window (resigned|became) key|$started)\$" | tr '\n' ';')
  case "$order" in
    *"$started;"*"window became key;"*|*"window resigned key;browser: $started;")
      echo "skip: Chrome showing the tab shared: the window had the keyboard back from the" \
        "share's dialog only after the share started, so Chrome found it inactive (#2148):" \
        "$order"
      shown "$b" ;;
    *) fail "Chrome didn't show the tab shared: $order" ;;
  esac
fi
../tools/window-screenshot.sh "$pid" "$out/media-sharing.png" || fail "no window to capture"

post rightclick $(row "$(($(today | tr ' ' '\n' | grep -nx "$c" | cut -d: -f1) - 1))")
expect "^browser: menu shown .*$(cased 'Share This Tab Instead')" \
  "the other tab's menu didn't offer Share This Tab Instead"
send choose "$(cased 'Share This Tab Instead')"
expect "^browser: page $c camera 0 microphone 0 sharing 0 shared 1\$" \
  "Share This Tab Instead didn't share the other tab"
expect "^browser: page $b camera 0 microphone 0 sharing 0 shared 0\$" \
  "Share This Tab Instead left the first tab shared"

shown "$a"
send click $page_point
send key e
expect "^browser: page $a camera 0 microphone 0 sharing 0 shared 0\$" \
  "the call's tab kept its mark once the call ended"
expect "^browser: page $c camera 0 microphone 0 sharing 0 shared 0\$" \
  "the tab shared kept its mark once the share ended"

mini_player_at() {
  for _ in $(seq 100); do
    [ "$(uname)" = Linux ] || send pip
    at=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep '^browser: pip at ' | tail -1 |
      cut -d' ' -f4-)
    if [ -n "$at" ] && echo "$at" | awk -v px="$px" -v py="$py" -v pw="$pw" -v ph="$ph" \
      "{ x = \$1; y = \$2; w = \$3; h = \$4; exit !($1) }"; then
      read -r px py pw ph <<EOF
$at
EOF
      return 0
    fi
    sleep 0.1
  done
  fail "$2"
}
drag_full_windows() {
  local user32='[DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint action, uint value, System.IntPtr unused, uint save);'
  powershell -NoProfile -Command "Add-Type -Name Desktop -Namespace Check -MemberDefinition '$user32';
    if ([Check.Desktop]::SystemParametersInfo(0x25, $1, [System.IntPtr]::Zero, 3)) { exit 0 };
    exit 1" > "$out/drag-full-windows.log" 2>&1 ||
    fail "Windows didn't set Show window contents while dragging to $1: $(cat "$out/drag-full-windows.log")"
}
pip_driven() {
  [ "$(uname)" = Linux ]
}
wayland() { [ -n "${WAYLAND_DISPLAY:-}" ]; }
kept_keys() {
  floated_what=${1:-the call floating as its tab hid}
  if [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
    expect 'browser: mini player gave the keyboard back$' \
      "$floated_what didn't give the browser window the keyboard back"
  fi
  for _ in $(seq 100); do
    send state
    [ "$key" = BrowserCoreNSWindow ] && return 0
    sleep 0.1
  done
  fail "$floated_what kept the keyboard in $key"
}
printf '%s' '<title>loading</title><body style="background:#333">
<script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
let asked = 0;
navigator.mediaSession.setActionHandler("enterpictureinpicture", async () => {
  asked++;
  document.title = "asked to float";
  try {
    const floating = await documentPictureInPicture.requestWindow({width: 320, height: 180});
    document.title = "floating";
    floating.addEventListener("pagehide", () => document.title = "landed");
  } catch (error) {
    document.title = "not floating: " + error.name;
  }
});
onkeydown = async e => {
  if (e.key == "c") {
    window.call = await navigator.mediaDevices.getUserMedia({video: true, audio: true});
    document.title = "in a call";
  } else if (e.key == "e") {
    call.getTracks().forEach(track => track.stop());
    document.title = "ended";
  } else if (e.key == "k") {
    document.title = "asked " + asked;
  }
};
</script>' > "$out/site/float.html"
send key t cmd
bar_shown "the command bar didn't open for the floating call"
send type "${secure}float.html"
send key return
expect "^browser: loaded [0-9]* ${secure}float.html\$" "the floating call's page didn't load"
f=$(grep "^browser: loaded [0-9]* ${secure}float.html$" "$log" | tail -1 | cut -d' ' -f3)
expect "^browser: title $f ready\$" "the floating call's page didn't draw"
send click $page_point
send key c
expect "^browser: question $f takes input\$" "the floating call didn't ask for the camera"
send layout
read -r qx qy qw qh <<EOF
$(grep "^browser: question $f at " "$log" | tail -1 | cut -d' ' -f5-)
EOF
send click $((qx + qw * 3 / 4)) $((qy + qh - 26))
expect "^browser: title $f in a call\$" "Allow didn't give the floating call the camera"
shown "$b"
expect "^browser: title $f floating\$" "the call didn't float with its tab hidden"
kept_keys
shown "$f"
expect "^browser: title $f landed\$" "the floating call didn't come back with its tab"
send click $page_point

floats() {
  away
  send move $sidebar_point
  expect '^browser: sidebar tools shown$' "the URL field's buttons didn't fade in"
  send click 206 64
  expect '^browser: site controls .*Automatic picture-in-picture [A-Z]' \
    "the floating call's Site Controls didn't list Automatic picture-in-picture"
  expect '^browser: site controls settled$' "the floating call's Site Controls didn't open"
  [ -z "${2:-}" ] || ../tools/window-screenshot.sh "$pid" "$out/$2" || fail "no window to capture"
  click_placed post "line Automatic picture-in-picture"
  expect "^browser: menu shown .*$1" "Automatic picture-in-picture's menu didn't offer $1"
  send choose "$1"
  expect "^browser: site controls set Automatic picture-in-picture $1\$" "$1 in the menu didn't run"
  send key escape
  expect '^browser: site controls hidden$' "escape didn't close the Site Controls"
  send click $page_point
}
mini_player() {
  send key , cmd
  expect '^browser: settings shown ' "⌘, from the page didn't show Settings"
  expect '^browser: settings drew ' "Settings didn't draw"
  if ! grep '^browser: settings shown ' "$log" | tail -1 | grep -q ' General$'; then
    send clickkey $(drawn "toolbar General")
    expect '^browser: settings tab General$' "a click on General didn't show its section"
    settings_drew General
  fi
  in_sight "switch mini player" '^browser: settings drew General$' ||
    fail "Settings didn't draw the Mini Player's switch"
  send clickkey $at
  expect "^browser: mini player $1\$" "a click on the Mini Player's switch didn't turn it $1"
  [ "$1" = on ] || ../tools/window-screenshot.sh "$pid" "$out/settings-mini-player.png" ||
    fail "no window to capture"
  send key w cmd
  expect '^browser: settings hidden$' "⌘W didn't hide Settings"
}
mini_player off
shown "$b"
shown_again "$f"
send key k
expect "^browser: title $f asked 1\$" "with the Mini Player off in Settings, the call still floated"
send click $page_point
mini_player on
shown "$b"
expect "^browser: title $f floating\$" "with the Mini Player on again, the call didn't float"
kept_keys
shown "$f"
expect "^browser: title $f landed\$" "the call floating again didn't come back with its tab"
send click $page_point
floats Block site-controls-pip.png
shown "$b"
shown_again "$f"
send key k
expect "^browser: title $f asked 2\$" "blocked in its Site Controls, the call still floated"
floats Allow
shown "$b"
expect "^browser: title $f floating\$" "allowed in its Site Controls, the call didn't float"
kept_keys
if pip_driven; then
  px=0 py=0 pw=0 ph=0
  send pip
  mini_player_at 1 "the floating call had no window"
  if ! wayland && [ "$px $py" = "0 0" ]; then
    fail "the floating call floated at the screen's top left, not its bottom right"
  fi
  send pip press $((pw / 2)) 17
  send pip dragto $((pw / 2 - 10)) 17
  send pip dragto $((pw / 2 - 150)) -23
  send pip release $((pw / 2 - 150)) -23
  mini_player_at "x >= px - 150 && x <= px - 140 && y == py - 40 && w == pw && h == ph" \
    "a drag on the floating call's top bar didn't move it"
  if wayland; then
    echo "skip: sizing the floating call from its corner, under Wayland: sway gives its shadow no pointer."
  else
    send pip press $((pw - 3)) $((ph - 3))
    send pip dragto $((pw + 7)) $((ph + 7))
    send pip dragto $((pw + 57)) $((ph + 37))
    send pip release $((pw + 57)) $((ph + 37))
    mini_player_at "x == px && y == py && w >= pw + 50 && w <= pw + 60 && h >= ph + 30 &&
      h <= ph + 40" "a drag from the floating call's corner didn't size it"
  fi
  ../tools/window-screenshot.sh "$pid" "$out/media-call-floating.png" all ||
    fail "no window to capture"
  send click 300 200
elif windows; then
  px=0 py=0 pw=0 ph=0
  send pip
  mini_player_at 1 "the floating call had no window"
  send pip hit $((pw / 2)) 17
  expect '^browser: pip hit caption$' "the floating call's top bar wasn't one a press moves it by"
  send pip hit $((pw - 3)) $((ph - 3))
  expect '^browser: pip hit bottomright$' \
    "the floating call's bottom right corner wasn't one a press sizes it from"
  ../tools/window-screenshot.sh "$pid" "$out/media-call-floating.png" all ||
    fail "no window to capture"
elif [ "$(uname)" = Darwin ] && [ "${GITHUB_ACTIONS:-}" = true ]; then
  clang++ -fobjc-arc -framework Cocoa -o "$out/pointer" check/pointer.mm 2> "$out/pointer.log" ||
    fail "check/pointer.mm didn't build: $(cat "$out/pointer.log")"
  pip_is() {
    for _ in $(seq 30); do
      send pip
      at=$(grep '^browser: pip at ' "$log" | tail -1 | cut -d' ' -f4-)
      if [ -n "$at" ] && echo "$at" | awk -v px="$px" -v py="$py" -v pw="$pw" -v ph="$ph" \
        "{ x = \$1; y = \$2; w = \$3; h = \$4; exit !($1) }"; then
        read -r px py pw ph <<EOF
$at
EOF
        return 0
      fi
      sleep 0.1
    done
    fail "$2, at $at: $(cat "$out/pointer.txt")"
  }
  px=0 py=0 pw=0 ph=0
  pip_is 1 "the floating call had no window"
  "$out/pointer" drag $((px + pw / 2)) $((py + 17)) $((px + pw / 2 - 150)) $((py - 23)) \
    > "$out/pointer.txt" 2>&1 || fail "check/pointer.mm didn't drag: $(cat "$out/pointer.txt")"
  pip_is "x == px - 150 && y == py - 40 && w == pw && h == ph" \
    "a drag on the floating call's top bar didn't move it"
  "$out/pointer" drag $((px + pw - 3)) $((py + ph - 3)) $((px + pw + 47)) $((py + ph + 27)) \
    > "$out/pointer.txt" 2>&1 || fail "check/pointer.mm didn't drag: $(cat "$out/pointer.txt")"
  pip_is "x == px && y == py && w >= pw + 45 && w <= pw + 55 && h >= ph + 25 && h <= ph + 35" \
    "a drag from the floating call's corner didn't size it"
  ../tools/window-screenshot.sh "$pid" "$out/media-call-floating.png" all ||
    fail "no window to capture"
  send click $page_point
else
  if [ "$(uname)" = Darwin ]; then
    echo "skip: moving and sizing the floating call on Darwin outside CI: it takes the real" \
      "pointer."
  else
    echo "skip: moving and sizing the floating call on $(uname)${WAYLAND_DISPLAY:+ Wayland}:" \
      "the driver finds no Picture in Picture window there."
  fi
fi
shown "$f"
expect "^browser: title $f landed\$" "the call allowed to float didn't come back with its tab"
send click $page_point
send key e
expect "^browser: title $f ended\$" "e didn't end the floating call"
shown_again "$a"

send key m
expect "^browser: title $a playing\$" "m in the page didn't play its silence"
expect "^browser: page $a media 1 playing 1 previous 1 next 1 pip 1 Quiet\$" \
  "the page's music had no controls"
none_since "^browser: media players [0-9]" || fail "the tab shown had a player"
shown "$b"
expect "^browser: media players $a\$" "the tab playing out of sight had no player"
player_at() {
  expect "^browser: media player $a at [0-9-]* [0-9-]* [0-9]* $1\$" "$2" "${3:-}"
  read -r mx my mw mh <<EOF
$(grep "^browser: media player $a at [0-9-]* [0-9-]* [0-9]* $1\$" "$log" | tail -1 | cut -d' ' -f6-)
EOF
}
open_stack() {
  send move $((mx + mw / 2)) $((my + mh - 16))
  expect '^browser: media stack open$' "the stack didn't open under the pointer"
  player_at '6[56]' "the open stack's front card wasn't 65.5 tall"
}
player_at 33 "the player wasn't drawn 33 tall at rest"
expect '^browser: media stack rest$' "the stack didn't rest"
../tools/window-screenshot.sh "$pid" "$out/media-player.png" || fail "no window to capture"
send click $((mx + mw / 2)) $((my + mh / 2))
expect '^browser: command media-pause via player$' "the player's pause didn't take the click"
expect "^browser: title $a paused\$" "the player's pause didn't pause the page"
expect "^browser: page $a media 1 playing 0 previous 1 next 1 pip 1 Quiet\$" \
  "the player didn't show it paused"
expect '^browser: media stack open$' "the stack didn't open under the pointer"
player_at '6[56]' "the open stack's front card wasn't 65.5 tall"
../tools/window-screenshot.sh "$pid" "$out/media-player-open.png" || fail "no window to capture"
control_x() { echo $((mx + mw * (2 * $1 + 1) / 10)); }
control_y=$((my + mh - 17))
send click "$(control_x 1)" $control_y
expect '^browser: command media-previous via player$' "the player's previous didn't take the click"
expect "^browser: title $a previous track\$" "the player's previous didn't skip back"
send click "$(control_x 4)" $control_y
expect '^browser: command media-volume via player$' "the player's volume didn't take the click"
expect "^browser: media volume drawer $a open\$" "the volume drawer didn't open"
player_at '9[89]' "the volume drawer didn't grow the card to 98.5"
read -r vx vy vw vh <<EOF
$(grep "^browser: media volume $a at " "$log" | tail -1 | cut -d' ' -f6-)
EOF
[ -n "$vh" ] || fail "the volume drawer's slider wasn't drawn"
send click $((vx + vw / 4)) $((vy + vh / 2))
expect '^browser: command media-volume 0\.2[3-7] via player$' "the slider didn't take the press"
volume=$(grep '^browser: command media-volume 0' "$log" | tail -1 | cut -d' ' -f4)
expect "^browser: page $a volume $volume\$" "the tab's volume didn't come back from the core"
send click "$(control_x 2)" $control_y
resumed=$step
expect "^browser: title $a playing\$" "the player's play didn't play the page again"
expect "browser: tab $a media at volume $volume\$" \
  "the core didn't turn the page's media to $volume"
../tools/window-screenshot.sh "$pid" "$out/media-player-volume.png" || fail "no window to capture"
send click "$(control_x 2)" $control_y
expect "^browser: title $a paused\$" "the player's pause didn't pause the page again"
applied=$(sed -n "/^browser: drive $resumed: /,\$p" "$log" |
  grep -c "browser: tab $a media at volume ")
[ "$applied" -le 10 ] || fail "the core turned the page's media down $applied times as it played"
send click "$(control_x 4)" $control_y
expect '^browser: media volume drawer closed$' \
  "a second click on the volume didn't close its drawer"
player_at '6[56]' "the card didn't shrink to 65.5 as its drawer closed"
button_x() { echo $((mx + mw - 5 - 12 - $1 * 26)); }
title_y=$((my + 19))
send click "$(button_x 1)" $title_y
expect '^browser: command media-picture-in-picture via player$' \
  "the player's Picture in Picture didn't take the click"
expect "^browser: title $a floating\$" "the player's Picture in Picture didn't float the page"
expect "^browser: page $a media 1 playing 0 previous 1 next 1 pip 0 Quiet\$" \
  "the player kept Picture in Picture while the page floated"
floated=$step
send move $page_point
expect '^browser: media stack rest$' "the stack didn't rest once the pointer left it" "$floated"
player_at 33 "the player wasn't drawn at rest once the page floated" "$floated"
send click $((mx + 40)) $((my + mh / 2))
expect "^browser: selected $a\( in .*\)\{0,1\}\$" "a click on the player didn't show its tab"
expect "^browser: title $a landed\$" "the floating page didn't land as its tab showed"
expect '^browser: media players $' "the tab shown kept its player"
send move $page_point
shown "$b"
expect "^browser: media players $a\$" "the paused tab out of sight had no player"
player_at 33 "the paused tab's player wasn't drawn at rest"
open_stack
send click "$(button_x 0)" $title_y
expect '^browser: command media-dismiss via player$' "the player's × didn't take the click"
expect '^browser: media players $' "× didn't put the player away"
send move $page_point

key_a=$(($(today | tr ' ' '\n' | grep -nx "$a" | cut -d: -f1) + $(pinned | wc -w)))
key_b=$(($(today | tr ' ' '\n' | grep -nx "$b" | cut -d: -f1) + $(pinned | wc -w)))
send key n cmd shift
expect '^browser: private window opened [0-9]* profile [0-9]*$' "⇧⌘N didn't open a private window"
private=$(grep '^browser: private window opened ' "$log" | tail -1 | cut -d' ' -f5)
expect "^browser: window opened $private\$" "the private window didn't open"
new_window_bar
send window 2
private_page() {
  if [ -n "${2:-}" ]; then
    send key t cmd
    bar_shown "⌘T over the private window's page didn't open the command bar"
    expect '^browser: new tab plate 1$' \
      "⌘T in the private window didn't give New Tab the selected plate"
  else
    resting_key t "private window"
  fi
  send insert "${site}call.html?$1"
  send key return
  expect "^browser: title [0-9]* $1\$" "the private window's $1 page didn't draw"
  p=$(sed -n "s/^browser: title \([0-9]*\) $1\$/\1/p" "$log" | tail -1)
}
private_page Private
music=$p
send click $page_point
send key m
expect "^browser: title $music playing\$" "m in the private page didn't play its silence"
played=$step
private_page Hidden over
players=$(sed -n "/^browser: drive $played: /,\$p" "$log" | grep '^browser: media players' |
  tail -1)
[ "$players" = "browser: media players $music" ] ||
  fail "the private window's music out of sight had no player alone: ${players:-none}"
expect "^browser: media player $music at " "the private window's player wasn't drawn" "$played"
../tools/window-screenshot.sh "$pid" "$out/media-player-private.png" || fail "no window to capture"
send window 1
switch "$key_a cmd" "$a"
send click $page_point
send key m
expect "^browser: title $a playing\$" "m in the page didn't play its silence again"
switch "$key_b cmd" "$b"
expect "^browser: media players $a\$" "the regular window's players weren't its music alone"
player_at 33 "the regular window's player wasn't drawn again"
../tools/window-screenshot.sh "$pid" "$out/media-player-own.png" || fail "no window to capture"
send click $((mx + mw / 2)) $((my + mh / 2))
expect "^browser: title $a paused\$" "the player's pause didn't pause the page"
expect '^browser: media stack open$' "the stack didn't open under the pointer"
player_at '6[56]' "the open stack's front card wasn't 65.5 tall"
send click "$(button_x 0)" $title_y
expect '^browser: media players $' "× didn't put the player away"
send move $page_point
send window 2
send key w cmd shift
expect "^browser: window closed $private\$" "⇧⌘W didn't close the private window"
send window 1

cp check/card.webm "$out/site/card.webm"
printf '%s' '<title>loading</title><body style="margin:0;background:#333">
<video id=v loop src=card.webm style="width:100vw;height:100vh"></video>
<script>
v.onplaying = () => document.title = "playing";
v.onpause = () => document.title = "paused";
v.onenterpictureinpicture = () => document.title = "floating";
v.onleavepictureinpicture = () => document.title = "landed";
// A handler returning false would keep every other key from the browser, ⌘5 among them.
onkeydown = e => { if (e.key == "m") v.play(); };
</script>' > "$out/site/card.html"
send key t cmd
bar_shown "the command bar didn't open for the card's video"
send type "${site}card.html"
send key return
expect "^browser: loaded [0-9]* ${site}card.html\$" "the card's video page didn't load"
vc=$(grep "^browser: loaded [0-9]* ${site}card.html\$" "$log" | tail -1 | cut -d' ' -f3)
send click $page_point
send key m
expect "^browser: title $vc playing\$" "m didn't play the card's video"
shown "$b"
expect "^browser: media players $vc\$" "the video playing out of sight had no player"
card_at() {
  expect "^browser: media player $vc at " "$1"
  read -r mx my mw mh <<EOF
$(grep "^browser: media player $vc at " "$log" | tail -1 | cut -d' ' -f6-)
EOF
}
card_video() {
  expect "^browser: card video $vc at " "the open card didn't ask for its video"
  expect "browser: card video $vc in its card at " "$1"
  card_at "the open card wasn't drawn"
  ../tools/window-screenshot.sh "$pid" "$out/$2" || fail "no window to capture"
}
card_at "the video's player wasn't drawn"
send move $((mx + mw / 2)) $((my + mh - 16))
expect '^browser: media stack open$' "the stack didn't open over the video's card"
card_video "the core didn't show the video in its open card" media-card-video.png
expect "^browser: title $vc floating\$" "the page didn't see its video go into its card"
send move $page_point
expect '^browser: media stack rest$' "the stack didn't rest once the pointer left it"
expect "browser: card video $vc left its card" "the video stayed as the stack rested"
expect "^browser: title $vc landed\$" "the page didn't see its video leave its card"
card_at "the video's player wasn't drawn at rest"
send click $((mx + mw / 2)) $((my + mh / 2))
expect "^browser: title $vc paused\$" "the player's pause didn't pause the video"
expect '^browser: media stack open$' "the stack didn't open under the pointer on the paused card"
card_video "the core didn't show the paused video in its card" media-card-video-paused.png
send click $((mx + mw - 5 - 12)) $((my + mh - 47))
expect '^browser: command media-dismiss via player$' "the video card's × didn't take the click"
expect '^browser: media players $' "× didn't put the video's player away"
expect "browser: card video $vc left its card" "the video stayed as its card went"
send move $page_point

send menu "Cast…"
expect "^browser: cast $b .* devices [0-9]*\$" "View › Cast… didn't open the tab's Cast dialog"
expect "^browser: cast $b at " "the Cast card wasn't drawn"
read -r kx ky kw kh <<EOF
$(grep "^browser: cast $b at " "$log" | tail -1 | cut -d' ' -f5-)
EOF
../tools/window-screenshot.sh "$pid" "$out/media-cast.png" || fail "no window to capture"
send click $((kx + kw - 18)) $((ky + 18))
expect '^browser: command cast-close via card$' "the Cast card's × didn't take the click"
expect "^browser: cast $b closed\$" "× didn't close the Cast dialog"
post rightclick $page_point
expect '^browser: menu shown .*Cast…' "the page's menu had no Cast…"
send choose "Cast…"
expect "^browser: cast $b .* devices [0-9]*\$" "the page menu's Cast… didn't open the Cast dialog"
send menu "Cast…"
expect "^browser: cast $b closed\$" "View › Cast… again didn't close the Cast dialog"
answer_macos 30 "after the Cast card"

printf '%s' '<title>loading</title><body style="margin:0;background:#333">
<video id=v muted autoplay style="width:100vw;height:100vh"></video>
<script>
const canvas = Object.assign(document.createElement("canvas"), {width: 320, height: 180});
const paint = canvas.getContext("2d");
const frame = time => {
  paint.fillStyle = `hsl(${time / 20 % 360} 50% 40%)`;
  paint.fillRect(0, 0, 320, 180);
  requestAnimationFrame(frame);
};
requestAnimationFrame(frame);
v.srcObject = canvas.captureStream();
v.onplaying = () => document.title = "playing";
v.onenterpictureinpicture = () => document.title = "floating";
v.onleavepictureinpicture = () => document.title = "landed";
onkeydown = e => e.key == "x" && document.exitPictureInPicture();
</script>' > "$out/site/video.html"
send key t cmd
bar_shown "the command bar didn't open for the video"
send type "${site}video.html"
send key return
expect "^browser: loaded [0-9]* ${site}video.html\$" "the video's page didn't load"
v=$(grep "^browser: loaded [0-9]* ${site}video.html\$" "$log" | tail -1 | cut -d' ' -f3)
expect "^browser: title $v playing\$" "the video didn't play"
post rightclick $page_point
expect "^browser: menu shown .*$(cased 'Picture in Picture')" \
  "the video's menu had no Picture in Picture"
../tools/window-screenshot.sh "$pid" "$out/video-menu.png" || fail "no window to capture"
send choose "$(cased 'Picture in Picture')"
floated=$step
expect "^browser: title $v floating\$" "the video menu's Picture in Picture didn't float the video"
placed() {
  grep 'browser: mini player placed at ' "$log" | tail -1 | sed 's/.* placed at //; s/ on / /'
}
expect 'browser: mini player placed at ' "the core didn't place the Mini Player"
read -r fx fy fw fh wx wy ww wh <<PLACED
$(placed)
PLACED
[ "$((fx + fw))" = "$((wx + ww - 10))" ] && [ "$fy" = "$((wy + 10))" ] ||
  fail "the first Mini Player was at $fx $fy $fw $fh, not 10 in from the top right of $wx $wy $ww $wh"
if [ "$(uname)" = Linux ]; then
  kept_keys "the video floating from its menu"
fi

looked=
if engine_has ../core/mini_player.cc ../engine/patches/ours/chromium-core-mini-player.patch; then
  looked=1
  expect 'browser: mini player look ' "the core didn't give the Mini Player its look" "$floated"
  look=$(grep 'browser: mini player look ' "$log" | tail -1)
  case "$look" in
  *" close 12,12 28x28 back "*",12 29x28 origin "*) ;;
  *) fail "the Mini Player's buttons weren't Dia's: $look" ;;
  esac
fi

if [ "$(uname)" = Darwin ]; then
  send pip
  at=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: pip at ' | cut -d' ' -f4-)
  [ -n "$at" ] ||
    fail "the driver found no Mini Player for the floating video: $(grep '^browser: pip ' "$log" | tail -1)"
  read -r px py pw ph <<EOF
$at
EOF
  lightness() {
    pixel "$1" 0.125 0.5 | awk '{ max = $1; min = $1
      for (i = 2; i <= 3; i++) { if ($i > max) max = $i; if ($i < min) min = $i }
      print max + min }'
  }
  FRAME="$at" ../tools/window-screenshot.sh "$pid" "$out/mini-player-rest.png" floating ||
    fail "no Mini Player to capture"
  rest=$(lightness "$out/mini-player-rest.png")
  [ "$rest" -ge 170 ] ||
    fail "the Mini Player at rest was dark over its video, at $rest where the video is about 204"
  scrim_ms() { perl -MTime::HiRes=time -e 'printf "%d\n", time * 1000'; }
  ready="$out/mini-player-hover.ready" go="$out/mini-player-hover.go"
  rm -f "$ready" "$go"
  PICTURES=3 FRAME="$at" READY="$ready" GO="$go" ../tools/window-screenshot.sh "$pid" \
    "$out/mini-player-hover.png" floating > "$out/mini-player-hover.times" \
    2> "$out/mini-player-hover.log" &
  capturing=$!
  while [ ! -e "$ready" ] && kill -0 "$capturing" 2> /dev/null; do
    sleep 0.05
  done
  [ -e "$ready" ] || {
    wait "$capturing" || true
    fail "the Mini Player's capture under the pointer didn't get ready: $(tail -1 "$out/mini-player-hover.log")"
  }
  pointer_in='browser: mini player pointer in, controls '
  early=$(sed -n "/^browser: drive $floated: /,\$p" "$log" | grep "$pointer_in" | head -1)
  if [ -n "$early" ]; then
    : > "$go"
    wait "$capturing" || true
    fail "the Mini Player heard a pointer come in before the step's move, so the move can't be told from it: $early"
  fi
  heard=$(grep -c "$pointer_in" "$log" || true)
  moved_at=$(scrim_ms)
  send pip move $((pw / 8)) $((ph / 2))
  while [ "$(grep -c "$pointer_in" "$log" || true)" = "$heard" ] &&
    [ $(($(scrim_ms) - moved_at)) -lt 2000 ]; do
    sleep 0.02
  done
  heard_at=$(($(scrim_ms) - moved_at))
  if [ "$(grep -c "$pointer_in" "$log" || true)" = "$heard" ]; then
    : > "$go"
    wait "$capturing" || true
    fail "the pointer's move on the Mini Player never reached its window: it logged no \"mini player pointer in\" within 2 s of the move, so the driver's move went elsewhere"
  fi
  controls=$(grep "$pointer_in" "$log" | tail -1 | sed 's/.*, controls //')
  echo "media: the Mini Player's window heard the pointer by +$heard_at ms, the controls $controls"
  while [ $(($(scrim_ms) - moved_at)) -lt 250 ]; do
    sleep 0.02
  done
  : > "$go"
  wait "$capturing" ||
    fail "no Mini Player to capture under the pointer: $(tail -1 "$out/mini-player-hover.log")"
  rm -f "$ready" "$go"
  shown='' readings='' in_time=0
  while read -r _ n _ asked_at _ back_at; do
    asked=$((asked_at - moved_at)) came=$((back_at - moved_at))
    picture="$out/mini-player-hover.png"
    [ "$n" = 1 ] || picture="$out/mini-player-hover-$n.png"
    hovered=$(lightness "$picture")
    echo "media: scrim picture $n asked at +$asked ms from the move, back at +$came ms, lightness $hovered"
    readings="$readings${readings:+, }$hovered in picture $n asked at +$asked ms and back at +$came ms"
    [ "$asked" -le 2000 ] || continue
    in_time=$((in_time + 1))
    [ -z "$shown" ] && [ "$hovered" -lt 170 ] && shown=$n scrim=$picture
  done < "$out/mini-player-hover.times"
  [ -n "$readings" ] ||
    fail "the Mini Player's capture under the pointer said no picture's times: $(tail -1 "$out/mini-player-hover.log")"
  [ "$in_time" -gt 0 ] ||
    fail "the Mini Player's pictures under the pointer were all asked late, past 2 s from the move, too near the controls' own hide 2.5 s after it to tell the scrim: $readings"
  [ -n "$shown" ] ||
    fail "the pointer on the Mini Player didn't bring its scrim in any picture asked within 2 s, its window having heard it with the controls $controls: where the video is about 204 and under the scrim about 133, it read $readings"
  echo "media: the scrim showed in picture $shown"
  if engine_has ../core/mini_player.cc; then
    upper=$(pixel "$scrim" 0.125 0.3)
    lower=$(pixel "$scrim" 0.125 0.6)
    echo "$upper $lower" |
      awk '{ for (i = 1; i <= 3; i++) { d = $i - $(i + 3); if (d * d > 16) exit 1 } }' ||
      fail "the Mini Player's scrim wasn't flat: $upper a third down, $lower three fifths down"
  fi
fi

px=0 py=0 pw=0 ph=0
send pip
if wayland; then
  mini_player_at 1 "the floating video had no Mini Player"
  echo "skip: the Mini Player 10 in from the top right, and moved with a scroll: under Wayland" \
    "the compositor places it."
else
  mini_player_at "x + w == $((wx + ww - 10)) && y == $((wy + 10))" \
    "the floating video had no Mini Player 10 in from the top right of the screen"
  if [ "$(uname)" = Darwin ]; then
    send pip drag $((pw / 8)) $((ph / 2)) -300 200 150
    expect 'browser: mini player let go at .*, settling at ' "a throw didn't settle the Mini Player"
    mini_player_at "x == $((wx + 10)) && y + h == $((wy + wh - 10))" \
      "a throw down and left didn't settle the Mini Player 10 in at the bottom left of the screen"
    ../tools/window-screenshot.sh "$pid" "$out/mini-player-corner.png" screen ||
      fail "no window to capture"
    send pip drag $((pw / 8)) $((ph / 2)) 30 -300 3000
    expect 'browser: mini player let go at .*, settling at ' \
      "a slow release near the left side didn't settle the Mini Player"
    mini_player_at "x == $((wx + 10)) && (y - (py - 300)) ^ 2 <= 4 && w == pw && h == ph" \
      "a slow release near the left side didn't settle the Mini Player 10 in along it"
    ../tools/window-screenshot.sh "$pid" "$out/mini-player-side.png" screen ||
      fail "no window to capture"
    send pip drag $((pw / 8)) $((ph / 2)) 300 0 3000
    thrown=$step
    expect 'browser: mini player let go at .*, staying$' \
      "a slow release away from the sides didn't leave the Mini Player where it was let go"
    mini_player_at "(x - (px + 300)) ^ 2 <= 4 && y == py" \
      "a slow release away from the sides moved the Mini Player"
    expect 'browser: mini player pressed gave the keyboard back$' \
      "a throw of the Mini Player didn't give the window the keyboard back" "$thrown"
  fi
  send pip wheel $((pw / 2)) $((ph / 3)) -2
  mini_player_at "x == px && y == py + 240 && w == pw && h == ph" \
    "a scroll over the Mini Player didn't move it with the content"
fi
grown="(2 * x + w - 2 * px - pw) ^ 2 <= 16 && (2 * y + h - 2 * py - ph) ^ 2 <= 16"
if windows && [ "${BROWSER_DRIVE_REAL:-}" != 1 ]; then
  echo "skip: moving the Mini Player with a drag on Windows without real input: Windows moves" \
    "it with the desktop's pointer."
elif [ "$(uname)" = Darwin ] && [ "${GITHUB_ACTIONS:-}" != true ]; then
  echo "skip: moving the Mini Player with a drag on Darwin outside CI: it takes the real pointer."
elif [ "$(uname)" = Darwin ]; then
  [ -x "$out/pointer" ] ||
    clang++ -fobjc-arc -framework Cocoa -o "$out/pointer" check/pointer.mm 2> "$out/pointer.log" ||
    fail "check/pointer.mm didn't build: $(cat "$out/pointer.log")"
  "$out/pointer" drag $((px + pw / 8)) $((py + ph / 2)) $((px + pw / 8 - 200)) $((py + ph / 2)) \
    > "$out/pointer.txt" 2>&1 || fail "check/pointer.mm didn't drag: $(cat "$out/pointer.txt")"
  expect 'browser: mini player pressed at ' \
    "a press off its controls didn't reach the Mini Player: $(cat "$out/pointer.txt")"
  expect 'browser: mini player moving from ' "a drag didn't start moving the Mini Player"
  mini_player_at "x >= px - 200 && x <= px - 190 && y == py && w == pw && h == ph" \
    "a drag didn't move the Mini Player: $(cat "$out/pointer.txt")"
else
  if windows; then
    drag_full=$(reg query 'HKCU\Control Panel\Desktop' //v DragFullWindows 2> /dev/null |
      awk '/DragFullWindows/ { print $3 }')
    drag_full_windows 1
  fi
  send pip press $((pw / 8)) $((ph / 2))
  expect 'browser: mini player pressed at ' "a press off its controls didn't reach the Mini Player"
  send pip dragto $((pw / 8 - 10)) $((ph / 2))
  expect 'browser: mini player moving from ' "a drag didn't start moving the Mini Player"
  send pip dragto $((pw / 8 - 200)) $((ph / 2))
  if windows; then
    for _ in $(seq 50); do
      send pip
      dragged=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep '^browser: pip at ' | tail -1 |
        cut -d' ' -f4)
      [ -n "$dragged" ] && [ "$dragged" -le $((px - 190)) ] && break
      sleep 0.1
    done
    # Twice the core's 100 ms release history, so the release comes after the move, not with it.
    sleep 0.2
  fi
  send pip release $((pw / 8 - 200)) $((ph / 2))
  if windows; then
    drag_full_windows "${drag_full:-1}"
    [ -n "$dragged" ] && [ "$dragged" -le $((px - 190)) ] ||
      fail "the Mini Player didn't follow the pointer as it was dragged: it stayed at ${dragged:-none}"
    expect 'browser: mini player let go at ' "the Mini Player wasn't let go"
    let_go=$(grep 'browser: mini player let go at ' "$log" | tail -1 | sed 's/.*browser: //')
    case $let_go in
    *", staying") ;;
    *) fail "the Mini Player let go after a rest was thrown: $let_go" ;;
    esac
  fi
  moved="x == px - 200"
  ! windows || moved="x >= px - 200 && x <= px - 190"
  ! wayland || moved="x >= px - 200 && x <= px - 190" grown="x == px && y == py"
  mini_player_at "$moved && y == py && w == pw && h == ph" "a drag didn't move the Mini Player"
  if windows; then
    drag_full_windows 0
    send pip press $((pw / 8)) $((ph / 2))
    expect 'browser: mini player pressed at ' \
      "a press off its controls didn't reach the Mini Player with the outline drag"
    send pip dragto $((pw / 8 - 10)) $((ph / 2))
    expect 'browser: mini player moving from ' \
      "a drag didn't start moving the Mini Player with the outline drag"
    # The move loop starts a moment after the drag passes its threshold, and moves the outline only
    # for moves of the pointer it hears: a jump made before it started reaches it with the release,
    # as a throw. A hand goes on moving, so the pointer goes on in steps once it has started.
    sleep 0.3
    for x in 50 100 150 200; do
      send pip dragto $((pw / 8 - x)) $((ph / 2))
      sleep 0.05
    done
    sleep 0.2 # the rest, past the 100 ms of moves a release is read from
    send pip release $((pw / 8 - 200)) $((ph / 2))
    drag_full_windows "${drag_full:-1}"
    expect 'browser: mini player let go at ' "the Mini Player wasn't let go from the outline drag"
    let_go=$(grep 'browser: mini player let go at ' "$log" | tail -1 | sed 's/.*browser: //')
    case $let_go in
    *", staying") ;;
    *) fail "with contents off while dragging, a rest before the release still threw it: $let_go" ;;
    esac
    mini_player_at "$moved && y == py && w == pw && h == ph" \
      "a drag with window contents off while dragging didn't move the Mini Player"
  fi
fi
send pip wheel $((pw / 2)) $((ph / 3)) -2 cmd
mini_player_at "w > pw * 1.15 && h > ph * 1.15 && $grown" \
  "Ctrl, ⌘ on the Mac, with a scroll didn't grow the Mini Player in place"
../tools/window-screenshot.sh "$pid" "$out/mini-player.png" || fail "no window to capture"
send click $(row $(($(today | tr ' ' '\n' | grep -nx "$b" | cut -d: -f1) - 1)))
expect "^browser: selected $b in " "a click on its row didn't show tab $b of \"$(today)\""
send pip doubleclick $((pw / 2)) $((ph / 4))
expect "^browser: selected $v\( in .*\)\{0,1\}\$" \
  "a double-click on the Mini Player didn't show its tab"
expect "^browser: title $v landed\$" "a double-click on the Mini Player didn't land it"
if [ "$(uname)" != Linux ]; then
  for _ in $(seq 100); do
    send pip
    sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q '^browser: pip none$' && break
    sleep 0.1
  done
  sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q '^browser: pip none$' ||
    fail "the Mini Player stayed after a double-click"
else
  expect '^browser: pip gone$' "the Mini Player stayed after a double-click"
fi
read -r lx ly lw lh <<LEFT
$(grep 'browser: mini player left at ' "$log" | tail -1 | sed 's/.* left at //')
LEFT
[ -n "$lh" ] || fail "the core didn't hear where the Mini Player was left"
post rightclick $page_point
expect "^browser: menu shown .*$(cased 'Picture in Picture')" \
  "the video's menu had no Picture in Picture the second time"
send choose "$(cased 'Picture in Picture')"
expect "^browser: title $v floating\$" "the video didn't float a second time"
expect 'browser: mini player placed at ' "the core didn't place the second Mini Player"
placed_where_left() {
  read -r nx ny nw nh wx wy ww wh <<PLACED
$(placed)
PLACED
  ex=$lx across="x == $lx"
  if [ $((lx + lw / 2)) -gt $((wx + ww / 2)) ]; then
    ex=$((lx + lw - nw)) across="x + w == $((lx + lw))"
  fi
  ey=$ly down="y == $ly"
  if [ $((ly + lh / 2)) -gt $((wy + wh / 2)) ]; then
    ey=$((ly + lh - nh)) down="y + h == $((ly + lh))"
  fi
  [ "$nx $ny" = "$ex $ey" ]
}
placed_where_left ||
  fail "the second Mini Player was at $nx $ny, not $ex $ey, where the last was left at $lx $ly $lw $lh"
none_since 'browser: mini player back in its tab$' ||
  fail "the Mini Player went back to its tab as the menu that floated it closed"
if ! wayland; then
  send pip
  mini_player_at "$across && $down" "the second Mini Player didn't show where the last was left"
fi
if [ "$(uname)" = Linux ]; then
  kept_keys "the video floating from its menu a second time"
fi
send key n cmd
expect '^browser: window opened [0-9]' "⌘N didn't open a second window"
second=$(grep -c '^browser: window opened ' "$log")
opened=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
expect "^browser: window $opened main true\$" "the window ⌘N opened didn't become the main one"
send window 1
expect 'browser: mini player back in its tab$' \
  "coming back to the video's window didn't put the Mini Player back in its tab"
expect "^browser: title $v landed\$" "the Mini Player didn't land as its window came back"
if [ "$(uname)" = Darwin ]; then
  first=$(grep -m1 '^browser: window opened ' "$log" | cut -d' ' -f4)
  keys=$(grep '^browser: key window [0-9]*$' "$log" | tail -2 | tr '\n' ' ')
  case "$keys" in
  *"key window $first ") ;;
  *)
    fail "the video's window didn't keep the keyboard from the new window: $keys"
    ;;
  esac
fi
if [ "$(uname)" = Darwin ]; then
  post rightclick $page_point
  expect "^browser: menu shown .*$(cased 'Picture in Picture')" \
    "the video's menu had no Picture in Picture for the Mini Player's keys"
  send choose "$(cased 'Picture in Picture')"
  expect "^browser: title $v floating\$" "the video didn't float for the Mini Player's keys"
  px=0 py=0 pw=0 ph=0
  send pip
  mini_player_at "w > 0" "the floating video had no Mini Player for its keys"
  send pip key
  [ "$key" != BrowserCoreNSWindow ] && [ "$key" != none ] ||
    fail "the Mini Player didn't take the keyboard as VoiceOver gives it, which stayed in $key"
  floating_key=$key
  pressed=$step
  send pip press $((pw / 8)) $((ph / 2))
  send pip release $((pw / 8)) $((ph / 2))
  [ "$key" = "$floating_key" ] ||
    fail "a press on the Mini Player that had the keyboard gave it to $key"
  logged 'browser: mini player pressed gave the keyboard back$' "$pressed" &&
    fail "a press on the Mini Player that had the keyboard gave it back"
  send window 1
  [ "$key" = BrowserCoreNSWindow ] || fail "the video's window didn't take the keyboard: $key"
  pressed=$step
  send pip press $((pw / 2)) $((ph / 2))
  send pip release $((pw / 2)) $((ph / 2))
  expect 'browser: mini player pressed gave the keyboard back$' \
    "a click on the Mini Player's play button didn't give the keyboard back" "$pressed"
  send key x
  expect "^browser: title $v landed\$" \
    "a key after a click on the Mini Player's play button didn't reach the page"
fi
x11_other_app() { [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ] && ! sway_xwayland; }
if x11_other_app || wayland || windows || [ "$(uname)" = Darwin ]; then
  if [ "$(uname)" = Darwin ]; then
    clang++ -fobjc-arc -framework Cocoa -o "$out/other-app" check/other-app.mm \
      2> "$out/other-app-build.log" ||
      fail "check/other-app.mm didn't build: $(cat "$out/other-app-build.log")"
  fi
  post rightclick $page_point
  expect "^browser: menu shown .*$(cased 'Picture in Picture')" \
    "the video's menu had no Picture in Picture the third time"
  send choose "$(cased 'Picture in Picture')"
  expect "^browser: title $v floating\$" "the video didn't float a third time"
  ! wayland || kept_keys "the video floating from its menu a third time"
  post rightclick $page_point
  expect "^browser: menu shown " "the video's page had no menu over its Mini Player"
  if windows; then
    rm -f "$out/cover-front"
    : > "$out/other-window.log"
    python3 -I -u check/app-windows.py cover "$(cat "/proc/$pid/winpid")" away \
      "$(cygpath -w "$out/cover-front")" > "$out/other-window.log" 2>&1 &
    other=$!
    for _ in $(seq 100); do
      grep -q '^cover ' "$out/other-window.log" || ! kill -0 "$other" 2>/dev/null && break
      sleep 0.1
    done
    grep -q '^cover .*, foreground away$' "$out/other-window.log" ||
      fail "another app's window didn't open and take the foreground: $(cat "$out/other-window.log")"
  elif wayland; then
    other_app_click
  elif [ "$(uname)" = Darwin ]; then
    rm -f "$out/other-in"
    mkfifo "$out/other-in"
    : > "$out/other-window.log"
    "$out/other-app" < "$out/other-in" > "$out/other-window.log" 2>&1 &
    other=$!
    exec 7> "$out/other-in"
    for _ in $(seq 50); do grep -q '^ready ' "$out/other-window.log" && break; sleep 0.1; done
    grep -q "^ready $other\$" "$out/other-window.log" ||
      fail "another app's window didn't open: $(cat "$out/other-window.log")"
    send yield "$other"
    for _ in $(seq 50); do grep -q '^active$' "$out/other-window.log" && break; sleep 0.1; done
    grep -q '^active$' "$out/other-window.log" ||
      fail "another app didn't become the active one as the app yielded to it: $(cat \
        "$out/other-window.log")"
  else
    rm -f "$out/other-in"
    mkfifo "$out/other-in"
    : > "$out/other-window.log"
    python3 -I check/other-window.py < "$out/other-in" > "$out/other-window.log" 2>&1 &
    other=$!
    exec 7> "$out/other-in"
    for _ in $(seq 50); do grep -q '^[0-9]' "$out/other-window.log" && break; sleep 0.1; done
    xdotool windowactivate --sync "$(head -1 "$out/other-window.log")" 2> /dev/null ||
      fail "another app's window didn't open and take the keyboard: $(cat "$out/other-window.log")"
  fi
  expect '^browser: menu window hidden$' "the menu stayed open as another app took the keyboard"
  if windows; then
    touch "$out/cover-front"
  elif [ "$(uname)" = Darwin ]; then
    echo "back $pid" >&7
  else
    send window 1
  fi
  expect 'browser: mini player back in its tab$' \
    "coming back from another app with a menu open didn't put the Mini Player back in its tab"
  expect "^browser: title $v landed\$" "the Mini Player didn't land as its window came back"
  if wayland; then
    other_app_closes
  else
    windows || exec 7>&-
    wait "$other" 2> /dev/null || true
  fi
else
  echo "skip: coming back from another app with a menu open, under sway's Xwayland: no other app's window to go to."
fi
read -r lx ly lw lh <<LEFT
$(grep 'browser: mini player left at ' "$log" | tail -1 | sed 's/.* left at //')
LEFT
[ -n "$lh" ] || fail "the core didn't hear where the last Mini Player was left"
send window "$second"
send key w cmd shift
expect '^browser: window closed [0-9]' "⇧⌘W didn't close the second window"
exec 3>&-
quit
log="$out/media-relaunched.log"
step=0
BROWSER_DRIVE=1 BROWSER_URL="${site}video.html?again" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await "^browser: loaded [0-9]* ${site}video.html?again\$" ||
  fail "the video's page didn't load after a relaunch"
v=$(grep "^browser: loaded [0-9]* ${site}video.html?again\$" "$log" | tail -1 | cut -d' ' -f3)
await "^browser: title $v playing\$" || fail "the video didn't play after a relaunch"
post rightclick $page_point
expect "^browser: menu shown .*$(cased 'Picture in Picture')" \
  "the video's menu had no Picture in Picture after a relaunch"
send choose "$(cased 'Picture in Picture')"
expect "^browser: title $v floating\$" "the video didn't float after a relaunch"
expect 'browser: mini player placed at ' "the core didn't place the Mini Player after a relaunch"
placed_where_left ||
  fail "after a relaunch the Mini Player was at $nx $ny, not $ex $ey, where the last was left at $lx $ly $lw $lh"
if engine_has ../core/mini_player.cc; then
  send click $page_point
  send key x
  expect "^browser: title $v landed\$" "x in the page didn't land the relaunched video"
  printf '%s' '<title>loading</title><body style="margin:0;background:#333">
<video id=v playsinline loop src=card.webm style="width:100vw;height:100vh"></video>
<script>
const audio = new AudioContext();
const tone = audio.createOscillator();
const gain = audio.createGain();
gain.gain.value = 0.05;
tone.connect(gain).connect(audio.destination);
tone.start();
v.onplaying = () => document.title = "playing";
v.onenterpictureinpicture = () => document.title = "floating";
onclick = () => { audio.resume(); v.play(); };
navigator.mediaSession.setActionHandler("enterpictureinpicture", () => v.requestPictureInPicture());
// Ready once it has drawn: a click on a page before its first frame can be lost (#3512).
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
</script>' > "$out/site/switch.html"
  switch_file=$(native_path "$PWD/$out/site/switch.html" | sed 's|\\|/|g')
  case "$switch_file" in /*) ;; *) switch_file="/$switch_file" ;; esac
  send key t cmd
  bar_shown "⌘T didn't open the command bar for the switch's video"
  send type "file://$switch_file"
  send key return
  expect "^browser: title [0-9]* ready\$" "the switch's video page didn't load"
  w=$(grep '^browser: title [0-9]* ready$' "$log" | tail -1 | cut -d' ' -f3)
  send click $page_point
  expect "^browser: title $w playing\$" "a click didn't play the switch's video"
  expect "^browser: page $w audible 1 " "the switch's video didn't become audible"
  expect "^browser: page $w media 1 playing 1 " "the switch's video's media session didn't play"
  shown "$v"
  expect "^browser: title $w floating\$" "the video playing with sound didn't float as a switch hid it"
  expect '^browser: handover mini player on screen ' \
    "the core didn't time the Mini Player's first frame after the switch"
  on_screen=$(grep '^browser: handover mini player on screen ' "$log" | tail -1)
  sizes=$(awk '/browser: mini player placed at /{ placed = $(NF-6) "x" $(NF-5) }
    /^browser: handover mini player on screen /{
      match($0, /\([0-9]+x[0-9]+/); framed = substr($0, RSTART + 1, RLENGTH - 1); at = placed
    }
    END { print at " " framed }' "$log")
  [ "${sizes% *}" = "${sizes#* }" ] ||
    fail "the Mini Player's first frame was ${sizes#* }, not ${sizes% *} as the core last placed it"
  echo "the Mini Player's first frame was ${sizes#* }, as the core last placed it"
  heard=$(echo "$on_screen" | sed 's/.* +\([0-9.]*\) ms.*/\1/')
  on_screen=$(echo "$on_screen" | sed -n 's/.*, presented at \([0-9.]*\) ms)$/\1/p')
  if [ -n "$on_screen" ]; then
    late=$(awk -v heard="$heard" -v shown="$on_screen" 'BEGIN { printf "%.1f", heard - shown }')
    echo "the Mini Player was on screen $on_screen ms after the switch, and the browser heard" \
      "$late ms later"
  else
    on_screen=$heard
    echo "the Mini Player was on screen by $on_screen ms after the switch, when the browser heard"
  fi
  if [ -n "${GITHUB_ACTIONS:-}" ]; then
    echo "skip: the Mini Player on screen within twice Dia's 125 ms of the switch: a hosted" \
      "runner only reports it (#2822)."
  else
    awk -v ms="$on_screen" 'BEGIN { exit !(ms <= 250) }' ||
      fail "the Mini Player was on screen $on_screen ms after the switch, over twice Dia's 125 ms"
  fi
else
  echo "skip: the Mini Player's time from a switch: an engine older than its core doesn't time it (#2822)."
fi
exec 3>&-
quit
kill "$tls" 2> /dev/null || true
tls= tls_port=

if [ -n "$looked" ]; then
  bad=$(grep 'browser: mini player look ' "$log" | sed 's/.*mini player look //' | tr ',x' '  ' |
    awk '{
      right = $4 + $6; ends = $14 + $16
      clear = $13 == "origin" && $16 > 0 && $14 >= right && ends <= $9 && 2 * $15 + $17 == 2 * $5 + $7
      if ($19 != "none") clear = clear && ends <= $19 && $19 >= right && $19 + $21 <= $9
      if (!clear) { print; exit }
    }')
  [ -z "$bad" ] || fail "the Mini Player's origin or its \"–\" was over its buttons: $bad"
fi

webkit_player=
if [ "$(uname)" = Darwin ] && [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 14 ]; then
  forget_engine_sites
  webkit=$(plutil -extract CFBundleVersion raw \
    /System/Library/Frameworks/WebKit.framework/Resources/Info.plist 2> /dev/null) || webkit=unknown
  echo "note: Safari's engine is WebKit $webkit on macOS $(sw_vers -productVersion)"
  log="$out/media-safari.log"
  step=0
  rm -f "$saved" "$launch_frame"
  BROWSER_DRIVE=1 BROWSER_STREAMING_TEST_HOST=127.0.0.1 BROWSER_URL="${site}call.html" \
    "$browser" < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await_load
  await '^browser: title [0-9]* ready$' || fail "the call page didn't draw in Safari's engine"
  grep -q '^browser: system engine loaded for ' "$log" ||
    fail "the streaming host's call page opened in Chromium, not Safari's engine"
  a=$(today | cut -d' ' -f1)
  send click $page_point
  if [ "$active" = 1 ]; then
    send key m
    expect "^browser: title $a playing\$" "m in Safari's engine's page didn't play its silence"
    expect "^browser: page $a media 1 playing 1 previous 1 next 1 pip 0 Quiet\$" \
      "the music in Safari's engine had no player's controls: $(grep "^browser: page $a media " "$log" | tail -1)"
    send key o
    expect "^browser: today \($a [0-9][0-9]*\|[0-9][0-9]* $a\)\$" "the page in Safari's engine didn't open a tab"
    b=$(today | tr ' ' '\n' | grep -vx "$a")
    expect "^browser: media players $a\$" "the tab playing in Safari's engine out of sight had no player"
    player_at 33 "the player of Safari's engine's music wasn't drawn 33 tall at rest"
    send click $((mx + mw / 2)) $((my + mh / 2))
    expect '^browser: command media-pause via player$' "the player's pause didn't take the click"
    expect "^browser: title $a paused\$" "the player's pause didn't pause the music in Safari's engine"
    expect "^browser: page $a media 1 playing 0 previous 1 next 1 pip 0 Quiet\$" \
      "the player didn't show the music in Safari's engine paused"
    expect '^browser: media stack open$' "the stack didn't open under the pointer"
    player_at '6[56]' "the open stack's front card wasn't 65.5 tall"
    control_y=$((my + mh - 17))
    send click "$(control_x 1)" $control_y
    expect '^browser: command media-previous via player$' "the player's previous didn't take the click"
    expect "^browser: title $a previous track\$" "the player's previous didn't reach the page's handler in Safari's engine"
    send click "$(control_x 3)" $control_y
    expect '^browser: command media-next via player$' "the player's next didn't take the click"
    expect "^browser: title $a next track\$" "the player's next didn't reach the page's handler in Safari's engine"
    send click "$(control_x 2)" $control_y
    expect "^browser: title $a playing\$" "the player's play didn't play the music in Safari's engine again"
    expect "^browser: page $a media 1 playing 1 previous 1 next 1 pip 0 Quiet\$" \
      "the player didn't show the music in Safari's engine playing again"
    ../tools/window-screenshot.sh "$pid" "$out/media-player-safari.png" || fail "no window to capture"
    shown "$a"
    go_from_bar "localhost:$port/call.html"
    expect "^browser: tab $a back to Chromium for http://localhost:$port/call.html\$" \
      "another site didn't take the music's tab back to Chromium"
    expect "^browser: page $a media 0 " "the tab back in Chromium kept the player of Safari's engine's music"
    shown "$b"
    none_since "^browser: media players [0-9]" || fail "the tab back in Chromium had a player"
    webkit_player="; music in Safari's engine has a player too, named from the page, whose pause, previous, next and play reach the page, and none once its tab is back in Chromium"
  else
    echo "skip: media's player for Safari's engine. Browser wasn't the active app, so the page ignored the click."
  fi
  exec 3>&-
  quit
  forget_engine_sites
fi

echo "ok: a tab in a call marks its row with the camera, then the screen while it shares a tab, the tab it shares shows the screen too, another tab's Share This Tab Instead moves the share there, and the marks go when the call ends; a call floats while its tab is hidden, unless its Site Controls or Settings turn that off, and its window moves by its top bar and sizes from its corner; music playing out of sight has a player that pauses it, skips back, sets its volume from a drawer, floats it in Picture in Picture, shows its tab and goes on ×, and a private window's music has one there alone; the Cast card opens from View and the page menu and closes on ×; a video's menu floats it in Picture in Picture, 10 in from the top right of the screen, where a scroll or a drag moves it, Ctrl with a scroll sizes it and a double-click shows its tab, the next shows where the last was left, after a relaunch too, and coming back to its tab's window from another window, or from another app with a menu open, puts it back in the tab$webkit_player."
