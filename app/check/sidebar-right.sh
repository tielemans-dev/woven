# check.sh runs this at 660.

if windows; then
page='data:text/html;charset=utf-8,<title>ready</title><body style="margin:0;height:100vh;background:%23e8edf0">'
log="$out/sidebar-right.log"
step=0
BROWSER_DRIVE=1 BROWSER_URL="$page" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
move_sidebar() {
  send key t cmd
  bar_shown "Ctrl+T didn't open the command bar"
  send type move sidebar
  expect "^browser: command bar commands \"move sidebar\": Move Sidebar to the $1\$" \
    "the command bar didn't list only Move Sidebar to the $1: $(grep '^browser: command bar commands' "$log" | tail -1)"
  send key return
  side=$(echo "$1" | tr '[:upper:]' '[:lower:]')
  expect "^browser: sidebar on the $side\$" "Move Sidebar to the $1 didn't move it"
}
move_sidebar Right
quit_by_key
grep -q '^browser: launch picture taken$' "$log" ||
  fail "Ctrl+Q with the sidebar on the right didn't keep its picture: $(grep '^browser: launch picture' "$log" | tail -1)"
exited
log="$out/sidebar-right-relaunch.log"
step=0
BROWSER_DRIVE=1 BROWSER_LAUNCH_CAPTURE=$(cygpath -w "$PWD/$out/sidebar-right-launch.png") \
  "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await '^browser: first frame at ' || fail "the window didn't draw after the relaunch"
grep -q '^browser: launch picture shown$' "$log" ||
  fail "the launch after Ctrl+Q on the right didn't show the sidebar's picture: $(grep '^browser: launch picture' "$log")"
await '^browser: UI shown at ' || fail "the UI didn't come out from under the launch picture"
[ -s "$out/sidebar-right-launch.png" ] || fail "the launch window wasn't captured"
move_sidebar Left
[ ! -e "$profile_dir/sidebar-right" ] || fail "Left isn't kept: sidebar-right is still in the profile"
quit
echo "ok: Ctrl+Q with the sidebar on the right kept its picture, which the next launch showed: $out/sidebar-right-launch.png"
elif [ "$(uname)" != Darwin ]; then
  echo "skip: sidebar-right checks AppKit's buttons and the launch picture, which Linux hasn't."
else
page='data:text/html;charset=utf-8,<title>ready</title><body style="margin:0;height:100vh;background:%23e8edf0">'
log="$out/sidebar-right.log"
step=0
BROWSER_DRIVE=1 BROWSER_URL="$page" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
side_buttons() {
  send layout
  width=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout content' |
    sed 's/^browser: layout content \([0-9]*\)x.*/\1/')
  line=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout buttons' |
    cut -d' ' -f4-)
  echo "$1: window $width wide, close minimize zoom at $line" >> "$out/sidebar-right.txt"
  set -- "$1" "$2" $(echo "$line" | tr ' ' '\n' | cut -d. -f1 | tr '\n' ' ')
  case $2 in
    left) want="20 43 66" ;;
    right) want="$((width - 20)) $((width - 43)) $((width - 66))" ;;
  esac
  [ "$3 $4 $5" = "$want" ] ||
    fail "$1: the window's buttons are at $line, not at $want across, as on the $2"
}
shot() {
  ../tools/window-screenshot.sh "$pid" "$out/sidebar-right-$1.png" || fail "no window to capture"
}
: > "$out/sidebar-right.txt"
[ ! -e "$profile_dir/sidebar-right" ] || fail "the profile keeps the sidebar on the right already"
side_buttons "at launch, left" left

send menu Settings…
expect '^browser: settings shown ' "Settings… didn't show Settings"
settings_drew
if [ "$(sed -n 's/^browser: settings shown //p' "$log" | tail -1)" != "Window" ]; then
  send clickkey $(drawn "toolbar Window")
  expect '^browser: settings tab Window$' "a click on Window didn't show its tab"
  settings_drew Window
fi
in_sight "sidebar position option Right" || fail "Settings didn't draw Right's drawing"
send clickkey $at
expect '^browser: sidebar on the right$' "a click on Right's drawing didn't move the sidebar"
[ -e "$profile_dir/sidebar-right" ] || fail "Right isn't kept: no sidebar-right in the profile"
expect '^browser: settings sidebar position Right at ' "Sidebar position didn't show Right"
shot settings
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
side_buttons "moved right" right
shot rest

send resize 1000 700
side_buttons "resized" right
send resize 1280 800
side_buttons "resized back" right

send key s cmd
expect '^browser: sidebar hidden$' "⌘S didn't hide the sidebar"
edge=$((width - $(token shell edge-strip)))
send move $((width - 400)) 300
send move $edge 300
send move $edge 306
expect '^browser: reveal shown$' "the pointer at the right edge didn't bring the sidebar out"
expect '^browser: reveal window shown$' "the sidebar out didn't come on screen"
shot revealed
send move $((width - 400)) 300
send key s cmd
expect '^browser: sidebar shown$' "⌘S didn't bring the sidebar back"
side_buttons "docked again" right

send fullscreen
expect '^browser: window entered full screen$' "the window didn't go full screen"
shot fullscreen
send fullscreen
expect '^browser: window left full screen$' "the window didn't leave full screen"
side_buttons "after full screen" right

first=$(space)
send menu New Space…
expect '^browser: command new-space via ui$' "New Space in the menu didn't run new-space"
expect "^browser: spaces $first [0-9]*\$" "New Space didn't make a second Space"
second=$(grep '^browser: spaces' "$log" | tail -1 | cut -d' ' -f4)
expect "^browser: space $second in " "the window didn't show the new Space"
expect '^browser: field Space name has the keyboard$' "New Space's name didn't have the keyboard"
send type second
send key return
expect "^browser: create space $second second\$" "return didn't name the second Space"
expect '^browser: space form gone$' "the form didn't leave after Create"
swipe_point="$((width - 110)) 500"
library_to() {
  send swipe $swipe_point $1
  expect '^browser: command view-library via swipe$' "a swipe of $1 didn't reach the Library"
  expect "^browser: library $2\$" "a swipe of $1 didn't leave the Library $2"
}
record sidebar-right-library 8
send swipe $swipe_point 60 0 40
expect '^browser: command select-space via swipe$' "a long swipe right from the second Space didn't page"
expect "^browser: space $first in " "a long swipe right from the second Space didn't show the first"
expect "^browser: settled space $first\$" "the first Space's page didn't settle after the swipe"
none_since '^browser: library section ' ||
  fail "a long swipe right from the second Space went on into the Library"
library_to "12 0 10" shown
across=$(grep '^browser: library across ' "$log" | tail -1 | cut -d' ' -f4-)
echo "$across" | grep -q "^[1-9][0-9]* to $width of $width\$" ||
  fail "the Library opened across $across, not at the window's right edge"
library_to "-12 0 10" hidden
recorded

send screen
corner=$(grep '^browser: screen at ' "$log" | tail -1 | cut -d' ' -f4,5)
send place $((${corner% *} + 40)) $((${corner#* } + 60)) 900 560
expect '^browser: drawn at 900x560$' "the window didn't draw at 900 by 560"
quit_by_key
grep -q '^browser: launch picture taken$' "$log" ||
  fail "⌘Q with the sidebar on the right didn't keep its picture: $(grep '^browser: launch picture' "$log" | tail -1)"
exited
log="$out/sidebar-right-relaunch.log"
step=0
BROWSER_DRIVE=1 BROWSER_LAUNCH_CAPTURE="$PWD/$out/sidebar-right-launch.png" "$browser" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await '^browser: first frame at ' || fail "the window didn't draw after the relaunch"
grep -q '^browser: launch picture shown$' "$log" ||
  fail "the launch after ⌘Q on the right didn't show the sidebar's picture: $(grep '^browser: launch picture' "$log")"
[ -s "$out/sidebar-right-launch.png" ] || fail "the launch window wasn't captured"
side_buttons "relaunched" right

send key t cmd
bar_shown "⌘T didn't open the command bar"
send type move sidebar
expect '^browser: command bar commands "move sidebar": Move Sidebar to the Left$' \
  "the command bar didn't list only Move Sidebar to the Left: $(grep '^browser: command bar commands' "$log" | tail -1)"
shot command-bar
send key return
expect '^browser: sidebar on the left$' "Move Sidebar to the Left didn't move it back"
side_buttons "moved back left" left
[ ! -e "$profile_dir/sidebar-right" ] || fail "Left isn't kept: sidebar-right is still in the profile"
shot back-left
quit
echo "ok: the window's buttons followed the sidebar to the right and back: $out/sidebar-right.txt"
fi
