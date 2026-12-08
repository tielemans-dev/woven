# check.sh runs this at 306, only when named.

if [ "$(uname)" != Linux ]; then
  echo "skip all: Orca reads Linux only; screen-reader runs NVDA on Windows"
  return 0
fi
orca_bin=$(command -v orca || true)
if [ -z "$orca_bin" ] && [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] && sudo -n true 2> /dev/null; then
  { sudo -n env DEBIAN_FRONTEND=noninteractive timeout 900 apt-get install -y -q orca ||
    { sudo -n timeout 600 apt-get update -q &&
      sudo -n env DEBIAN_FRONTEND=noninteractive timeout 900 apt-get install -y -q orca; }; } \
    > "$out/orca-apt.log" 2>&1 || fail "Orca didn't install: $(tail -5 "$out/orca-apt.log")"
  orca_bin=$(command -v orca || true)
fi
if [ -z "$orca_bin" ]; then
  echo "skip all: no Orca: install the orca package; a hosted runner installs it"
  return 0
fi

orca_started=$(dbus-daemon --session --fork --print-address=1 --print-pid=1 2> /dev/null | tr '\n' ' ')
orca_session=$(echo "$orca_started" | cut -d' ' -f1)
buses=$(echo "$orca_started" | cut -d' ' -f2)
orca_a11y=
[ -z "$orca_session" ] || orca_a11y=$(DBUS_SESSION_BUS_ADDRESS=$orca_session busctl --user call \
  org.a11y.Bus /org/a11y/bus org.a11y.Bus GetAddress 2> /dev/null | sed -n 's/^s "\(.*\)"$/\1/p')
orca_registry=
for orca_each in /usr/libexec/at-spi2-registryd /usr/lib/at-spi2-registryd \
  /usr/lib/at-spi2-core/at-spi2-registryd; do
  [ -x "$orca_each" ] && orca_registry=$orca_each && break
done
if [ -z "$orca_a11y" ] || [ -z "$orca_registry" ]; then
  kill $buses 2> /dev/null || true
  buses=
  echo "skip all: no AT-SPI bus answers, as dbus-daemon or at-spi2-core isn't installed"
  return 0
fi
AT_SPI_BUS_ADDRESS=$orca_a11y "$orca_registry" > "$out/orca-registry.log" 2>&1 &
buses="$buses $!"
for _ in $(seq 50); do
  busctl --address="$orca_a11y" status org.a11y.atspi.Registry > /dev/null 2>&1 && break
  sleep 0.1
done
DBUS_SESSION_BUS_ADDRESS=$orca_session busctl --user set-property org.a11y.Bus /org/a11y/bus \
  org.a11y.Status IsEnabled b true || fail "AT-SPI's bus didn't turn on"

orca_log="$out/orca-debug.log"
rm -rf "$out/orca-prefs" "$out/orca-config" "$orca_log"
mkdir -p "$out/orca-prefs" "$out/orca-config/speech-dispatcher"
echo DisableAutoSpawn > "$out/orca-config/speech-dispatcher/speechd.conf"
DBUS_SESSION_BUS_ADDRESS=$orca_session AT_SPI_BUS_ADDRESS=$orca_a11y XDG_CONFIG_HOME="$out/orca-config" \
  SPEECHD_ADDRESS="unix_socket:$out/orca-config/speechd.sock" python3 -I -c '
import builtins, runpy, sys
opened = builtins.open
def line_buffered(file, mode="r", *args, **kwargs):
    if file == sys.argv[-1] and "w" in mode:
        return opened(file, mode, 1)
    return opened(file, mode, *args, **kwargs)
builtins.open = line_buffered
path = sys.argv[1]
sys.argv = [path] + sys.argv[2:]
runpy.run_path(path, run_name="__main__")
' "$orca_bin" -u "$out/orca-prefs" --debug-file "$orca_log" > "$out/orca.log" 2>&1 &
orca_pid=$!
orca_quit() {
  [ -n "${orca_pid:-}" ] || return 0
  kill "$orca_pid" 2> /dev/null || true
  for _ in $(seq 50); do
    kill -0 "$orca_pid" 2> /dev/null || break
    sleep 0.1
  done
  kill -9 "$orca_pid" 2> /dev/null || true
  orca_pid=
}
run_undo=orca_quit
for _ in $(seq 300); do
  grep -q 'SPEECH: Initialized' "$orca_log" 2> /dev/null && break
  kill -0 "$orca_pid" 2> /dev/null || fail "Orca quit as it started: $(tail -5 "$out/orca.log")"
  sleep 0.1
done

orca_marks="$out/orca-marks.txt"
: > "$orca_marks"
orca_settled() {
  local size last=-1 still=0
  for _ in $(seq 50); do
    size=$(wc -c < "$orca_log" 2> /dev/null || echo 0)
    if [ "$size" = "$last" ]; then
      still=$((still + 1))
      [ "$still" -lt 6 ] || break
    else
      still=0
      last=$size
    fi
    sleep 0.1
  done
}
orca_mark() {
  echo "$(date '+%H:%M:%S.%6N') $1" >> "$orca_marks"
}
orca_press() {
  orca_mark "key $*"
  send key "$@"
  orca_settled
}

log="$out/orca-ilo.log"
step=0
rm -f "$saved" "$profile_dir/Account"
mkdir -p "$out/orca-home"
orca_mark launch
DBUS_SESSION_BUS_ADDRESS=$orca_session BROWSER_IMPORT_HOME="$out/orca-home" BROWSER_DRIVE=1 \
  BROWSER_ONBOARDING=light "$browser" --daily-count-url=http://127.0.0.1:9/v1/daily \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await '^browser: onboarding started$' || fail "the onboarding didn't start"
for orca_step in $(onboarding_steps); do
  step_settled "$orca_step" "the onboarding's step $orca_step didn't draw"
  orca_settled
  case $orca_step in
    4)
      orca_press tab
      orca_press tab
      orca_press tab shift
      orca_press tab shift
      orca_press right
      ;;
    7)
      orca_press tab
      orca_press tab
      orca_press tab
      orca_press tab shift
      orca_press tab shift
      orca_press tab shift
      ;;
  esac
  orca_mark "leave $orca_step"
  pass_step "$orca_step"
done
expect '^browser: onboarding done$' "the onboarding didn't end after its last step"
orca_settled
bar_shown "the command bar didn't come up after the onboarding"
orca_mark "command bar after the onboarding"
orca_settled
orca_press escape
orca_press tab
orca_press tab
orca_press tab shift
orca_press down
orca_press down
orca_press up
orca_mark "two pages opened"
for orca_title in First Second; do
  send key t cmd
  bar_shown "⌘T didn't open the command bar for the $orca_title page"
  send type "data:text/html,<title>$orca_title</title><p>$orca_title</p>"
  send key return
  expect '^browser: loaded [0-9]* data:text/html' "the $orca_title page didn't load"
done
orca_settled
orca_press f6
orca_press down
orca_press down
orca_press up
orca_press escape
../tools/window-screenshot.sh "$pid" "$out/f10-before.png" || fail "no window to capture"
orca_press f10
expect '^browser: menu ring at ' "F10 from the page didn't draw the menu control's ring"
../tools/window-screenshot.sh "$pid" "$out/f10-ring.png" || fail "no window to capture"
orca_press f10
orca_mark end
exec 3>&-
quit
orca_quit
run_undo=
kill $buses 2> /dev/null || true
buses=

orca_speech="$out/orca-speech.txt"
awk -v marks="$orca_marks" '
  BEGIN { while ((getline line < marks) > 0) { n++; at[n] = substr(line, 1, 15); what[n] = substr(line, 17) } }
  /^[0-9][0-9]:[0-9][0-9]:[0-9][0-9]\.[0-9]* - / {
    time = substr($0, 1, 15)
    while (i < n && time >= at[i + 1]) { i++; print "== " what[i] }
    if ($0 ~ / - (SPEECH OUTPUT:|SPEECH: Not available|SPEECH: Using speech server|FOCUS MANAGER: Request to set locus of focus)/) print substr($0, 19)
  }
  END { while (i < n) { i++; print "== " what[i] } }' "$orca_log" > "$orca_speech"
orca_said=$(grep -c '^SPEECH OUTPUT:' "$orca_speech" || true)
echo "ok: recorded what Orca said through the onboarding and the sidebar, $orca_said utterances: $orca_speech"
