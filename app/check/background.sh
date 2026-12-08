# check.sh runs this at 282.

if [ "$(uname)" != Darwin ]; then
  echo "skip: background: \`open -g\` and the activation it holds back are the Mac's alone"
  exit 0
fi

frontmost() {
  osascript -l JavaScript -e '
    ObjC.import("AppKit");
    const app = $.NSWorkspace.sharedWorkspace.frontmostApplication;
    app.isNil() ? 0 : app.processIdentifier;'
}
app_active() {
  osascript -l JavaScript -e "
    ObjC.import('AppKit');
    const app = \$.NSRunningApplication.runningApplicationWithProcessIdentifier($pid);
    !app.isNil() && app.isActive ? 1 : 0;"
}
finder_in_front() {
  finder=$(pgrep -x Finder) || fail "Finder isn't running to be in front"
  open "$PWD/$out"
  for _ in $(seq 100); do
    [ "$(frontmost)" = "$finder" ] && return 0
    sleep 0.1
  done
  fail "Finder didn't come to the front: the app in front is $(frontmost)"
}
launch() {
  log="$out/background-$1.log"
  : > "$log"
  g=
  [ "$1" = front ] || g=-g
  set -- "$1" --env BROWSER_DISPLAY="$BROWSER_DISPLAY" --env BROWSER_CHECK=1
  if [ "$1" = acted ]; then
    rm -f "$out/drive"
    mkfifo "$out/drive"
    exec 3<> "$out/drive"
    step=0
    set -- "$@" --env BROWSER_DRIVE=1 --env BROWSER_DRIVE_EVENTS="$BROWSER_DRIVE_EVENTS" \
      --stdin "$out/drive"
  fi
  shift
  # shellcheck disable=SC2086
  open $g -a "$app" "$@" --stdout "$log" --stderr "$log"
  pid=
  for _ in $(seq 100); do
    pid=$(pgrep -nf "$browser" || true)
    [ -n "$pid" ] && break
    sleep 0.1
  done
  [ -n "$pid" ] || fail "open $g didn't launch the app"
}
quit_launched() {
  quit_app
  for _ in $(seq 200); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.1
  done
  ! kill -0 "$pid" 2>/dev/null || fail "the app didn't quit"
  for _ in $(seq 100); do
    pgrep -f "$procs" > /dev/null || break
    sleep 0.1
  done
  ! pgrep -f "$procs" > /dev/null || fail "Chromium helper processes were left running"
}
system_activates_background() {
  pkill -x Calculator 2> /dev/null || true
  open -g -a Calculator
  osascript -l JavaScript -e '
    ObjC.import("AppKit");
    let active = 0;
    for (let i = 0; i < 100 && !active; i++) {
      const all = $.NSRunningApplication.runningApplicationsWithBundleIdentifier("com.apple.calculator");
      if (all.count > 0 && all.objectAtIndex(0).isActive) active = 1;
      else delay(0.05);
    }
    active;'
  osascript -e 'tell application id "com.apple.calculator" to quit' > /dev/null 2>&1 || true
  for _ in $(seq 50); do
    pgrep -x Calculator > /dev/null || break
    sleep 0.1
  done
}

finder_in_front
launch front
await '^browser: launched by the system$' ||
  fail "open's launch wasn't the system's: $(grep -m1 '^browser: launched ' "$log")"
await '^browser: first frame at ' || fail "the window launched in front didn't draw"
! grep -q '^browser: launched behind$' "$log" ||
  await '^browser: launched behind, brought forward by the activation$' ||
  fail "the launch by open put its window behind, the system's activation having come at $(grep -m1 '^browser: activated by the system at ' "$log" | cut -d' ' -f7-)"
for _ in $(seq 100); do
  [ "$(app_active)" = 1 ] && break
  sleep 0.1
done
[ "$(app_active)" = 1 ] ||
  fail "the launch by open with no -g didn't make the app active: the app in front is $(frontmost)"
quit_launched

finder_in_front
if [ "$(system_activates_background)" = 1 ]; then
  echo "skip: background: the launch by open -g, as this Mac's system activates Calculator launched so too"
  exit 0
fi
finder_in_front
launch behind
steps=
await '^browser: launched by the system$' ||
  fail "open -g's launch wasn't the system's: $(grep -m1 '^browser: launched ' "$log")"
steps="$steps launched:$(app_active)"
await '^browser: window on screen at ' || fail "the window launched behind didn't come on screen"
steps="$steps shown:$(app_active)"
grep -q '^browser: launched behind$' "$log" ||
  fail "the launch by open -g put its window in front, by step$steps: $(grep -m1 '^browser: activated by the system at ' "$log")"
await '^browser: UI shown at ' || fail "the UI launched behind didn't come out from under the launch picture"
steps="$steps ui:$(app_active)"
[ "$(app_active)" = 0 ] ||
  fail "the app launched by open -g came forward, by step$steps: $(grep -m1 '^browser: activated by the system at ' "$log")"
front=$(frontmost)
[ "$front" = "$finder" ] || fail "the launch by open -g took the front from Finder, to $front"
quit_launched

dock_choose() {
  osascript - "$(basename "$app" .app)" "$1" << 'EOF' > "$out/background-dock.txt" 2>&1
on run argv
  tell application "System Events" to tell process "Dock"
    set icon to UI element (item 1 of argv) of list 1
    perform action "AXShowMenu" of icon
    repeat 50 times
      if exists menu 1 of icon then exit repeat
      delay 0.1
    end repeat
    click menu item (item 2 of argv) of menu 1 of icon
  end tell
end run
EOF
}
finder_in_front
launch acted
await '^browser: UI shown at ' || fail "the UI launched behind to be acted on didn't come out from under the launch picture"
grep -q '^browser: launched behind$' "$log" || fail "the launch by open -g to be acted on put its window in front"
[ "$(app_active)" = 0 ] || fail "the app launched by open -g to be acted on came forward by itself"
opened=$(grep -c '^browser: window opened ' "$log")
if ! dock_choose "New Window"; then
  echo "skip: background: the Dock menu's New Window after a launch by open -g, as System Events can't use the Dock here: $(tail -1 "$out/background-dock.txt")"
  quit_launched
  exec 3>&-
  exit 0
fi
for _ in $(seq 100); do
  [ "$(grep -c '^browser: window opened ' "$log")" -gt "$opened" ] && break
  sleep 0.1
done
[ "$(grep -c '^browser: window opened ' "$log")" -gt "$opened" ] || fail "the Dock menu's New Window opened no window"
grep -q '^browser: activations let go, as the user acted$' "$log" ||
  fail "the Dock menu's New Window didn't let go of the activations held after a launch by open -g"
for _ in $(seq 100); do
  [ "$(app_active)" = 1 ] && break
  sleep 0.1
done
active_after=$(app_active)
send window "$(grep -c '^browser: window opened ' "$log")" behind
send stack
../tools/window-screenshot.sh "$pid" "$out/background-acted.png" all || fail "no window to capture"
[ "$active_after" = 1 ] ||
  fail "the Dock menu's New Window after a launch by open -g left the app behind $(frontmost): $(grep '^browser: stack ' "$log" | tail -1)"
[ "$(frontmost)" = "$pid" ] || fail "the Dock menu's New Window left $(frontmost) in front"
case $(grep '^browser: stack ' "$log" | tail -1) in
  "browser: stack driven") ;;
  *) fail "the window the Dock menu's New Window opened isn't in front: $(grep '^browser: stack ' "$log" | tail -1)" ;;
esac
quit_launched
exec 3>&-
echo "ok: background: a launch by open with no -g activates the app; one by open -g leaves Finder in front, and the Dock menu's New Window after it brings the app forward with its window in front"
