# check.sh runs this at 830, only when named.
if [ "$(uname)" != Linux ] || [ -z "${WAYLAND_DISPLAY:-}" ]; then
  echo "skip: tab-drag. A row's own drag between windows runs only in Wayland's sessions; the windows run checks the rest."
  return 0
fi
serve
log="$out/tab-drag.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_DRIVE=1 BROWSER_URL="$(echo "$site" | sed 's/127\.0\.0\.1/localhost/')autofocus.html" "$browser" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the page to drag didn't draw"
await '^browser: window opened [0-9]' || fail "the app didn't say which window opened"
first=$(grep -m1 '^browser: window opened ' "$log" | cut -d' ' -f4)
c=$(grep '^browser: title [0-9]* ready$' "$log" | tail -1 | cut -d' ' -f3)
send click 380 28
send type kept
expect "^browser: title $c value kept\$" "the page to drag didn't take what was typed"
kept() {
  [ "$(grep -c "^browser: loaded $c " "$log")" = 1 ] || fail "$1: the page loaded again"
  send click 380 28
  send type x
  expect "^browser: title $c value kept\(x*\)x\$" "$1: the page's field lost what was typed"
}
row_of() {
  index=0
  for each in $(today); do
    [ "$each" = "$1" ] && row $index && return
    index=$((index + 1))
  done
}
send key t cmd
bar_shown "⌘T didn't open the command bar"
send insert "${site}notes.txt"
send key return
expect "^browser: loaded [0-9]* ${site}notes.txt\$" "the first window's other tab didn't load"
send click $(row_of $c)
expect "^browser: window $first shows $c\$" "a click on the page's row didn't show it"
left=10 right=640 wide=620
send key n cmd
expect '^browser: window opened [0-9]' "⌘N didn't open a second window"
second=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
new_window_bar
send window 2
send place $right 40 $wide 700
send window 1
send place $left 40 $wide 700
set -- $(row_of $c)
send press $1 $2
send dragto $1 $(($2 + 10))
send dragto $1 705
expect "^browser: tab $c window drag\$" "the row dragged past the window's edge didn't leave it"
expect "^browser: tab $c drag picture [1-9][0-9]*x[1-9][0-9]*\$" "the tab's drag showed no picture of its row"
over=$((right - left + 100))
set -- $(row 0)
send dragto $over $(($2 - 17))
expect '^browser: drop line in today 0$' "no line marked the tab's place in the second window's list"
../tools/window-screenshot.sh "$pid" "$out/tab-drag-line.png" all || fail "no window to capture"
send release $over $(($2 - 17))
expect "^browser: tab $c dropped from window $first in today 0\$" \
  "the second window's list didn't put the tab where its line was"
expect "^browser: window $second shows $c\$" "the tab dropped on the second window's list didn't show there"
../tools/window-screenshot.sh "$pid" "$out/tab-drag-dropped.png" all || fail "no window to capture"
send window 2
kept "dropped on the other window's list"
send click 100 600
send key z cmd
expect "^browser: window $first shows $c\$" "⌘Z didn't send the dropped tab back to the first window"
send key z cmd shift
expect "^browser: window $second shows $c\$" "⇧⌘Z didn't bring the tab back to the second window's list"
set -- $(row_of $c)
send press $1 $2
send dragto $1 $(($2 + 10))
send dragto $1 705
expect "^browser: tab $c window drag\$" "the row dragged past the second window's edge didn't leave it"
send dragto $((wide - 100)) 400
send release $((wide - 100)) 400
expect "^browser: tab $c window drag to a new window\$" "let go where nothing took it, the tab's drag opened no window"
expect "^browser: window [0-9]* took $c from window $second\$" "no window took the tab let go where nothing took it"
third=$(grep "^browser: window [0-9]* took $c from window $second\$" "$log" | tail -1 | cut -d' ' -f3)
expect "^browser: window $third shows $c\$" "the window opened for the tab didn't show it"
../tools/window-screenshot.sh "$pid" "$out/tab-drag-out.png" all || fail "no window to capture"
send window 3
kept "let go where nothing took it"
send click 100 600
send key z cmd
expect "^browser: window closed $third\$" "⌘Z didn't close the window the tab's drag opened"
expect "^browser: window $second shows $c\$" "⌘Z didn't send the tab back to the window it came from"
exec 3>&-
quit
echo "ok: on Wayland, a tab's row dragged past its window's edge leaves it as the data device's drag, with a picture of the row, and let go over the other window's list moves the tab there live, which ⌘Z sends back and ⇧⌘Z takes again, or let go over a page opens it live in a window of its own, which ⌘Z closes, sending it back. Windows: $out/tab-drag-line.png, $out/tab-drag-dropped.png, $out/tab-drag-out.png"
