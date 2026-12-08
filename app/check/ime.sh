#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

started() { awk -v p="$1" '{ sub(/.*\) /, ""); print p, $20 }' "/proc/$1/stat" 2>/dev/null; }

if [ "${1:-}" = --steps ]; then
  mode=$2 out=$3
  : > "$out/$mode.failed"
  track() {
    local sid p
    sid=$(cat "$out/$mode.pid")
    for p in $(ps -e -o pid= -o sid= | awk -v s="$sid" '$2 == s { print $1 }') \
      $(pgrep -f -- "$BROWSER_PROFILE_DIR"); do
      case $(cat "/proc/$p/comm" 2>/dev/null) in chrome*) started "$p" || true ;; esac
    done >> "$out/$mode.pids"
  }
  hold= bridge=
  trap 'track; for p in $hold $bridge; do kill "$p" 2>/dev/null || true; done' EXIT
  track
  fail() {
    echo "FAIL ($mode): $1" | tee -a "$out/$mode.failed" >&2
    exit 1
  }
  await() {
    for _ in $(seq 100); do
      tail -n "+$(($2 + 1))" "$LOG" | grep -q -- "$1" && return 0
      sleep 0.1
    done
    fail "no \"$1\" in the log"
  }
  mark() { wc -l < "$LOG"; }
  alive() {
    kill -0 "$(cat "$out/$mode.pid")" 2>/dev/null || fail "the app quit $2"
    ! tail -n "+$(($1 + 1))" "$LOG" | grep -qE 'Received signal|panicked' || fail "the app crashed $2"
  }
  click() { "$VKBD" --click "$1" "$2"; }
  shot() {
    sleep 0.3 # for sway to show the frame the app logged drawing
    grim "$out/$mode-$1.png"
  }
  key() { "$VKBD" "$1"; }
  compose() { key '^;'; key "$1"; }
  if [ "$mode" = x11 ]; then
    "$VKBD" --hold 120 &
    hold=$!
    sleep 0.5 # for the held keyboard to join the seat
  fi

  if [ "$mode" = no-keyboard ]; then
    at=$(mark); click 330 40
    sleep 2 # the 2 s the app crashed in once the input method's keyboard came
    alive "$at" "when the input method's keyboard came with no keymap"
    key abc
    for _ in $(seq 20); do
      sleep 0.5
      alive "$at" "once the keyboard that typed went"
    done
    grim "$out/$mode-after.png"
    mv "$out/$mode.failed" "$out/$mode.passed"
    exit 0
  fi

  at=$(mark); click 330 40
  await "title [0-9]* clicked" "$at"
  at=$(mark); compose abc
  await "title [0-9]* composing abc$" "$at"
  shot page-preedit
  at=$(mark); key $'\n'
  await "title [0-9]* value abc$" "$at"

  if [ -n "${HANGUL:-}" ]; then
    key '^ '
    at=$(mark); key gksr
    await "title [0-9]* composing abc한ㄱ$" "$at"
    at=$(mark); key mf
    await "title [0-9]* composing abc한글$" "$at"
    at=$(mark); key $'\b'
    await "title [0-9]* composing abc한그$" "$at"
    at=$(mark); key f1
    await "title [0-9]* value abc한글1$" "$at"
    at=$(mark); key dkssudgktpdy
    await "title [0-9]* composing abc한글1안녕하세요$" "$at"
    shot page-korean
    at=$(mark); key 2
    await "title [0-9]* value abc한글1안녕하세요2$" "$at"
    key '^ '
    at=$(mark); key '^a'; key $'\b'; key abc
    await "title [0-9]* value abc$" "$at"
  fi

  socket=$(sed -n 's/^browser: agents server on //p' "$LOG" | tail -1)
  [ -n "$socket" ] || fail "the agents' server didn't start for the run's agent"
  rm -f "$out/$mode-agent-in" "$out/$mode-agent-out"
  mkfifo "$out/$mode-agent-in" "$out/$mode-agent-out"
  BROWSER_AGENT_TOKEN=$AGENT_TOKEN build/Browser/mcp-bridge "$socket" < "$out/$mode-agent-in" \
    > "$out/$mode-agent-out" 2>> "$out/$mode-bridge.log" &
  bridge=$!
  exec 4> "$out/$mode-agent-in" 5< "$out/$mode-agent-out"
  agent_line() {
    perl -e 'alarm shift; my $line = "";
      while (sysread STDIN, my $byte, 1) { $line .= $byte; last if $byte eq "\n" }
      print $line; exit($line =~ /\n\z/ ? 0 : 1)' 30 <&5
  }
  printf '%s\n' '{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"ime","version":"1"}}}' >&4
  agent_line > /dev/null || fail "the browser didn't answer the agent's initialize"
  printf '%s\n' '{"jsonrpc":"2.0","method":"notifications/initialized"}' >&4
  printf '%s\n' "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"open_tab\",\"arguments\":{\"url\":\"http://localhost:$AGENT_PORT/\"}}}" >&4
  opened=$(agent_line) || fail "the browser didn't answer the agent's open_tab"
  agent_tab=$(printf '%s\n' "$opened" | grep -o 'Opened tab [0-9]*' | head -1 | cut -d' ' -f3)
  [ -n "$agent_tab" ] || fail "the agent's open_tab answered: $opened"
  await "loaded $agent_tab http://localhost:$AGENT_PORT/" 0
  at=$(mark)
  printf '%s\n' "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{\"name\":\"request\",\"arguments\":{\"tab\":$agent_tab,\"requests\":[{\"method\":\"PUT\",\"path\":\"/note\",\"body\":{},\"what\":\"Replace the note.\"}]}}}" >&4
  await "agent mcp-client stopped Request at Work on pages: localhost$" "$at"
  stopped=$(agent_line) || fail "the browser didn't answer the agent's change"
  case "$stopped" in
    *"$product stopped this: make a change on localhost."*) ;;
    *) fail "the agent's change at Work on pages answered: $stopped" ;;
  esac
  shot agent-stopped
  from=$(mark); click 330 40
  await "title [0-9]* clicked abc$" "$from"
  at=$(mark); compose gh
  await "title [0-9]* composing abcgh$" "$at"
  key $'\n'
  await "title [0-9]* value abcgh$" "$at"
  at=$(mark); key '~A'
  compose kl
  await "title [0-9]* composing abcghkl$" "$at"
  key $'\n'
  await "title [0-9]* value abcghkl$" "$at"
  ! tail -n "+$((from + 1))" "$LOG" | grep -E "ilo keys on |ilo key pressed |task [^ ]* access " ||
    fail "the page's composition, its Enter or Focus Agent Question's key from the page reached ilo's line"
  at=$(mark); key '^a'; key $'\b'; key abc
  await "title [0-9]* value abc$" "$at"

  at=$(mark); compose de
  await "title [0-9]* composing abcde$" "$at"
  at=$(mark); key '^t'
  await "title [0-9]* value abcde$" "$at"
  await "command bar shown" "$at"
  if [ "$mode" = x11 ]; then
    echo "skip (x11): composing in the command bar: wlroots 0.17's Xwayland sends the first bar's X focus back (#2365)" |
      tee "$out/$mode.skipped" >&2
    key $'\e'
    await "command bar hidden" "$at"
  else
    at=$(mark); compose xyz
    await 'command bar drew "xyz"' "$at"
    shot bar-preedit
    at=$(mark); key $'\e'
    await 'command bar drew ""' "$at"
    key q
    await 'command bar drew "q"' "$at"
    at=$(mark); compose xyz
    await 'command bar drew "qxyz"' "$at"
    key $'\n'
    key w
    await 'command bar drew "qxyzw"' "$at"
    ! tail -n "+$((at + 1))" "$LOG" | grep -q "command bar go" || fail "Enter while composing opened the URL"
    shown=qxyzw

    if [ -n "${HANGUL:-}" ]; then
      key '^ '
      at=$(mark); key dkssudgktpdy
      await 'command bar drew "qxyzw안녕하세요"' "$at"
      shot bar-korean
      at=$(mark); key 1
      await 'command bar drew "qxyzw안녕하세요1"' "$at"
      key '^ '
      shown=qxyzw안녕하세요1
    fi

    at=$(mark); compose zz
    await "command bar drew \"${shown}zz\"" "$at"
    clicked=$(mark); click 330 60
    await "title [0-9]* clicked" "$clicked"
    at=$(mark); compose fg
    await "title [0-9]* composing [a-z]*fg[a-z]*$" "$at"
    ! tail -n "+$((clicked + 1))" "$LOG" | grep -q 'command bar drew ".*zzz' || fail "the bar committed its composition twice"
    ! tail -n "+$((at + 1))" "$LOG" | grep -q "title [0-9]* composing .*zz" || fail "the bar's composition went to the page"
    key $'\e'
  fi

  mv "$out/$mode.failed" "$out/$mode.passed"
  exit 0
fi

modes=${1:-"wayland x11 no-keyboard"}
for tool in sway grim magick fcitx5 dbus-run-session xkbcli cargo; do
  command -v "$tool" >/dev/null || { echo "FAIL: needs $tool" >&2; exit 1; }
done
[ -x build/Browser/chrome ] || { echo "FAIL: no build/Browser/chrome; run ./build.sh" >&2; exit 1; }
cargo build -q --release --manifest-path check/vkbd/Cargo.toml --target-dir target
export VKBD=$PWD/target/release/vkbd
out=$PWD/build/check/ime
rm -rf "$out"
mkdir -p "$out"
home=$(mktemp -d)
rm -f "$out/agent.port"
mkfifo "$out/agent.port"
python3 -I -u -c '
import http.server, socketserver, sys
class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(b"<title>agent</title><p>The agent page.</p>")
    def log_message(self, *_):
        pass
server = socketserver.ThreadingTCPServer(("127.0.0.1", 0), Handler)
sys.stdout.buffer.write(b"%d\n" % server.server_address[1])
sys.stdout.close()
server.serve_forever()
' > "$out/agent.port" 2> "$out/agent-server.err" &
server=$!
read -r AGENT_PORT < "$out/agent.port" || true
[ -n "$AGENT_PORT" ] || { echo "FAIL: the agent's server didn't start: $(cat "$out/agent-server.err")" >&2; exit 1; }
AGENT_TOKEN=$(python3 -I -c 'import secrets; print(secrets.token_hex(32))')
export AGENT_PORT AGENT_TOKEN
trap 'kill "$server" 2>/dev/null || true; rm -rf "$home" || true' EXIT
mkdir -p "$home/config/fcitx5/conf"
HANGUL=
[ -f /usr/share/fcitx5/addon/hangul.conf ] && HANGUL=1
export HANGUL
[ -n "$HANGUL" ] || echo "skip: Korean: no fcitx5-hangul" >&2
cat > "$home/config/fcitx5/profile" <<EOF
[Groups/0]
Name=Default
Default Layout=us
DefaultIM=keyboard-us

[Groups/0/Items/0]
Name=keyboard-us

$([ -z "$HANGUL" ] || printf '[Groups/0/Items/1]\nName=hangul\n')

[GroupOrder]
0=Default
EOF
printf 'Choose Modifier=None\nSpell=False\n\n[TriggerKey]\n0=Control+semicolon\n' \
  > "$home/config/fcitx5/conf/quickphrase.conf"
printf '[Hotkey/TriggerKeys]\n0=Control+space\n' > "$home/config/fcitx5/config"
echo UseOnTheSpot=True > "$home/config/fcitx5/conf/xim.conf"
cat > "$home/bus.conf" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=$home</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
EOF
cat > "$home/run.sh" <<EOF
#!/bin/bash
echo \$\$ > "$out/\$1.pid"
[ -z "\${WAYLAND_DISPLAY:-}" ] || [ "\$1" = no-keyboard ] || "$VKBD" --hold 600 &
env XDG_CONFIG_HOME=$home/config XDG_DATA_HOME=$home/data XDG_CACHE_HOME=$home/cache \\
  fcitx5 --disable=notificationitem,notifications,kimpanel,clipboard,fcitx4frontend \\
  > "$out/\$1-fcitx5.log" 2>&1 &
shift
for _ in \$(seq 100); do
  dbus-send --session --print-reply --dest=org.freedesktop.DBus / \\
    org.freedesktop.DBus.NameHasOwner string:org.fcitx.Fcitx5 2>/dev/null | grep -q true && break
  sleep 0.1
done
export XMODIFIERS=@im=fcitx GTK_IM_MODULE=fcitx QT_IM_MODULE=fcitx
exec "\$@"
EOF
chmod +x "$home/run.sh"
page='<title>start</title><textarea id=t autofocus style="font-size:24px;width:400px;height:120px"></textarea><script>
const t=document.getElementById("t");let c=0;
function u(){document.title=(c?"composing ":"value ")+t.value}
t.addEventListener("compositionstart",()=>{c=1;u()});
t.addEventListener("compositionupdate",()=>setTimeout(u));
t.addEventListener("compositionend",()=>{c=0;setTimeout(u)});
t.addEventListener("input",()=>setTimeout(u));
t.addEventListener("pointerdown",()=>{document.title="clicked "+t.value});
</script>'
url="data:text/html,$(python3 -I -c 'import sys, urllib.parse; print(urllib.parse.quote(sys.argv[1]))' "$page")"
failed=
for mode in $modes; do
  x11=; [ "$mode" = x11 ] && x11=--x11
  mkdir -p "$home/profile-$mode"
  printf '{"on":true,"agents":[{"client":"mcp-client","token":"%s","name":"%s"}]}' "$AGENT_TOKEN" "$product" \
    > "$home/profile-$mode/Agents"
  chmod 600 "$home/profile-$mode/Agents"
  dbus-run-session --config-file="$home/bus.conf" -- \
    env BROWSER_PROFILE_DIR="$home/profile-$mode" BROWSER_URL="$url" BROWSER_CHECK=1 \
    ../tools/headless.sh $x11 --then "$PWD/check/ime.sh --steps $mode $out" \
    "$out/$mode.png" 'browser: loaded' "$home/run.sh" "$mode" build/Browser/chrome \
    > "$out/$mode-run.log" 2>&1 || true
  if [ -s "$out/$mode.pids" ]; then
    sort -u "$out/$mode.pids" | while read -r p start; do
      [ "$(started "$p")" = "$p $start" ] || continue
      ps -o stat=,pid=,ppid=,sid=,etimes=,args= -p "$p" | awk -v m="$mode" '$1 !~ /^Z/ {
        printf "still running after the %s leg: pid %s, parent %s, session %s, up %s s: ", m, $2, $3, $4, $5
        $1 = $2 = $3 = $4 = $5 = ""; sub(/^ +/, ""); print substr($0, 1, 300) }' || true
    done | tee "$out/$mode.alive"
  fi
  if [ ! -f "$out/$mode.passed" ]; then
    failed=1
    cat "$out/$mode.failed" 2>/dev/null || echo "FAIL ($mode): see $out/$mode-run.log" >&2
  else
    echo "ok: $mode"
  fi
done
[ -z "$failed" ]
