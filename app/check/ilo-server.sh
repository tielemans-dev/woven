db="$out/$run-server.db"
server_log="$out/$run-server.log"
rm -f "$db"
stored() {
  python3 -I -c '
import sqlite3, sys
print(sqlite3.connect(sys.argv[1]).execute(sys.argv[2]).fetchone()[0])' "$db" "$1"
}
free_port() {
  python3 -I -c '
import socket
s = socket.socket()
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])'
}
server_port=$(free_port)
server_url="http://localhost:$server_port"
listen_port=$server_port
if [ -n "${sync_faults:-}" ]; then
  : > "$sync_faults"
  listen_port=$(free_port)
  proxy_log="$out/$run-proxy.log"
  python3 -I check/sync-proxy.py "$server_port" "$listen_port" "$sync_faults" > "$proxy_log" 2>&1 3>&- &
  collector=$!
  for _ in $(seq 50); do
    grep -q 'sync-proxy is up' "$proxy_log" && break
    kill -0 "$collector" 2>/dev/null || fail "sync-proxy.py exited: $(tail -1 "$proxy_log")"
    sleep 0.1
  done
  grep -q 'sync-proxy is up' "$proxy_log" || fail "sync-proxy.py didn't start"
fi
db_path=$db
! windows || db_path=$(cygpath -m "$db")
DEV_MODE=1 HOST=127.0.0.1 PORT=$listen_port PUBLIC_URL=$server_url NO_COLOR=1 LOG=info,sqlx::query=debug \
  DATABASE_URL="sqlite:$db_path?mode=rwc" "$ILO_SERVER" > "$server_log" 2>&1 3>&- &
ilo_server=$!
for _ in $(seq 100); do
  grep -q 'ilo-server is up' "$server_log" && break
  kill -0 "$ilo_server" 2>/dev/null || fail "ilo-server exited: $(tail -1 "$server_log")"
  sleep 0.1
done
grep -q 'ilo-server is up' "$server_log" || fail "ilo-server didn't start"
email="check-$(date +%s)@example.org"
label="woven on Linux"
[ "$(uname)" = Darwin ] && label="woven on Mac"
! windows || label="woven on Windows"

sign_in_window=
sign_in_keys() {
  if [ "$(uname)" != Linux ] || [ -n "${WAYLAND_DISPLAY:-}" ]; then
    send "$@"
    return
  fi
  installed xdotool "giving the sign-in window keys"
  if [ -z "$sign_in_window" ]; then
    sign_in_window=$(timeout 10 xdotool search --sync --all --onlyvisible --pid "$(window_pid)" \
      --name '^localhost$' | head -1)
    [ -n "$sign_in_window" ] || fail "the X server has no sign-in window"
  fi
  xdotool windowactivate --sync "$sign_in_window" 2>/dev/null ||
    xdotool windowfocus --sync "$sign_in_window" ||
    fail "the sign-in window couldn't have the keyboard"
  case $1 in
  type) xdotool type --delay 20 "$2" ;;
  key) xdotool key "${3:+$3+}$(echo "$2" | sed 's/return/Return/; s/tab/Tab/')" ;;
  esac
}
codes=0
sign_in() {
  sign_in_window=
  focus_logged=1
  case ${sign_in_release:-} in
  0.0.* | 0.1.*)
    focus_logged=
    echo "note: ilo $sign_in_release predates the sign-in page's focus line, so its fields are typed into once they load"
    ;;
  esac
  sign_in_type /authorize "$email"
  [ -z "${2:-}" ] || [ -z "$sign_in_window" ] || import -window "$sign_in_window" "$2" || true
  sign_in_keys key return
  await 'browser: sync sign-in loaded /authorize/email$' || fail "the server didn't take the address"
  sent=$codes
  for _ in $(seq 100); do
    sent=$(grep -c ' is your ilo sign-in code' "$server_log" || true)
    [ "$sent" -gt "$codes" ] && break
    sleep 0.1
  done
  [ "$sent" -gt "$codes" ] || fail "ilo-server logged no sign-in code"
  codes=$sent
  code=$(grep -o '[0-9]\{6\} is your ilo sign-in code' "$server_log" | tail -1 | cut -c1-6)
  sign_in_type /authorize/email "$code"
  sign_in_keys key return
  [ "${1:-}" = first ] || [ "${1:-}" = passkey ] || return 0
  await 'browser: sync sign-in loaded /authorize/code$' || fail "the server didn't take the code"
  [ "$1" = first ] || return 0
  sign_in_keys key tab
  sign_in_keys key return
}
sign_in_type() {
  local before=$step typed
  if [ -n "$focus_logged" ]; then
    expect "browser: sync sign-in focused a field on $1\$" "the sign-in page at $1 didn't put its focus in its field"
    expect "browser: sync sign-in painted $1\$" "the sign-in page at $1 didn't paint"
  fi
  sign_in_window_focused
  sign_in_keys type "$2"
  [ -n "$focus_logged" ] && [ "$step" != "$before" ] || return 0
  typed=$step
  sed -n "/^browser: drive $before: /,/^browser: drive $typed: /p" "$log" |
    grep -q "browser: sync sign-in focused a field on $1\$" ||
    fail "the keys for the sign-in page at $1 went in before the page put its focus in its field"
  sed -n "/^browser: drive $before: /,/^browser: drive $typed: /p" "$log" |
    grep -q "browser: sync sign-in painted $1\$" ||
    fail "the keys for the sign-in page at $1 went in before the page had painted"
}
sign_in_window_focused() {
  [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ] || return 0
  installed jq "waiting for sway to focus the sign-in window"
  for _ in $(seq 100); do
    swaymsg -t get_tree 2> /dev/null | jq -e --argjson pid "$pid" \
      'any(.. | objects; .pid? == $pid and .name? == "localhost" and .focused? == true)' \
      > /dev/null && return 0
    sleep 0.1
  done
  fail "sway never focused the sign-in window: it has $(swaymsg -t get_tree 2> /dev/null |
    jq -r '[.. | objects | select(.focused? == true) | "\(.pid?) \(.name?)"] | join(", ")')"
}
settings_keyboard() {
  if [ "$(uname)" = Darwin ]; then
    [ -n "${others:-}" ] || return 0
    take_activation
    [ "$key" = GPUIWindow ] || send menu Settings…
    return 0
  fi
  if windows; then
    python3 -I check/app-windows.py foreground "$(cat "/proc/$pid/winpid")" 'Sync & Import' \
      > /dev/null ||
      fail "Settings couldn't have the keyboard again"
    return 0
  fi
  if [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
    swaymsg "[pid=$pid title=\"^Sync & Import\$\"] focus" > /dev/null ||
      fail "sway couldn't give $on's Settings the keyboard"
    return 0
  fi
  [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ] || return 0
  installed xdotool "giving Settings the keyboard back"
  settings=$(timeout 10 xdotool search --all --onlyvisible --pid "$(window_pid)" \
    --name '^Sync & Import$' | head -1)
  [ -n "$settings" ] || fail "the X server has no Settings window"
  xdotool windowactivate --sync "$settings" 2>/dev/null || xdotool windowfocus --sync "$settings" ||
    fail "Settings couldn't have the keyboard again"
}

installed() {
  command -v "$1" > /dev/null || fail "$2 needs $1, which isn't installed here"
}
clipboard() {
  if windows; then
    clipped=$(python3 -I check/clipboard-windows.py "${1:-text}" 2>/dev/null || true)
  elif [ "$(uname)" = Darwin ]; then
    send pasteboard
    held=text
    [ -z "${1:-}" ] || held=types
    clipped=$(sed -n "/^browser: drive $step: /,\$p" "$log" |
      sed -n "s/^browser: pasteboard $held //p" | tail -1)
    [ "$held" = text ] || clipped=$(echo "$clipped" | tr ' ' '\n')
  elif [ -n "${WAYLAND_DISPLAY:-}" ]; then
    installed wl-paste "reading Wayland's clipboard"
    clipped=$(timeout 5 wl-paste -n ${1:+-l} 2>/dev/null || true)
  else
    installed xclip "reading the X server's clipboard"
    clipped=$(timeout 5 xclip -selection clipboard -o ${1:+-t TARGETS} 2>/dev/null || true)
  fi
}
forward() {
  if [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
    swaymsg "[pid=$pid] focus" > /dev/null || fail "sway couldn't focus $on's window"
  fi
  [ "$(uname)" != Darwin ] || take_activation
  send window 1
  ! windows || python3 -I check/app-windows.py foreground "$(cat "/proc/$pid/winpid")" > /dev/null ||
    fail "$on's window couldn't take the foreground"
}
take_activation() {
  to=$on
  to_pid=$pid
  for d in a b c; do
    eval "d_pid=\${${d}_pid:-}"
    [ "$d" != "$to" ] && [ -n "$d_pid" ] && kill -0 "$d_pid" 2>/dev/null || continue
    device "$d"
    send yield "$to_pid"
  done
  device "$to"
  for _ in $(seq 50); do
    send state
    [ "$active" = 1 ] && return 0
    sleep 0.1
  done
  fail "$to didn't become the active app as the others yielded to it"
}

on=
device() {
  case $on in
  a) a_step=$step ;;
  b) b_step=$step ;;
  c) c_step=$step ;;
  esac
  on=$1
  eval "pid=\$${1}_pid log=\$${1}_log step=\$${1}_step"
  case $1 in
  a) exec 3>&5 ;;
  b) exec 3>&6 ;;
  c) exec 3>&7 ;;
  esac
}
start() {
  eval "${1}_log=\$out/$run-$1.log ${1}_step=0"
  mkdir -p "$2"
  mkfifo "$out/drive-$1"
  # shellcheck disable=SC2086
  BROWSER_DRIVE=1 BROWSER_URL="${device_url:-data:text/html,<title>device $1</title>}" \
    BROWSER_PROFILE_DIR="$2" "$browser" --sync-url="$server_url" ${device_args:-} \
    < "$out/drive-$1" > "$out/$run-$1.log" 2>&1 3>&- 5>&- 6>&- 7>&- &
  eval "${1}_pid=\$!"
  others="$others $!"
  eval "exec $3> \"\$out/drive-$1\""
  device "$1"
  await_load
}
open_sign_in() {
  send menu Settings…
  expect '^browser: settings shown ' "Settings… didn't show Settings on $on"
  send clickkey $(drawn "toolbar Sync & Import")
  expect '^browser: settings tab Sync & Import$' "a click on Sync & Import didn't show its tab on $on"
  at=$(drawn "sync sign-in") || fail "Settings › Sync & Import didn't draw Sign In on $on"
  send clickkey $at
  expect '^browser: account SigningIn None$' "Sign In didn't start signing in on $on"
  await 'browser: sync sign-in loaded /authorize$' ||
    fail "the sign-in window didn't load the server's page on $on"
}
