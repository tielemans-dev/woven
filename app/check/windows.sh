# check.sh runs this at 210.

page='data:text/html,<title>loading</title>
<script>
onbeforeunload = () => {};
let count = 0;
requestAnimationFrame(() => setTimeout(() =>
  setInterval(() => document.title = "count " + ++count, 200)));
onkeydown = e => { if (e.key == "o") window.open(); };
</script>'
serve
forget_engine_sites
log="$out/windows.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_DRIVE=1 BROWSER_URL="$page" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* count 1$' || fail "the counting page didn't draw"
await '^browser: window opened [0-9]' || fail "the app didn't say which window opened"
first=$(grep -m1 '^browser: window opened ' "$log" | cut -d' ' -f4)
a=$(today)
count() {
  grep "^browser: title $a count " "$log" | tail -1 | cut -d' ' -f5
}
counting() {
  from=$(count)
  await "^browser: title $a count $((from + 3))\$" || fail "$1: the page stopped counting at $from"
  [ "$(grep -c "^browser: loaded $a " "$log")" = 1 ] || fail "$1: the page loaded again"
}
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: windows. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
send type o
expect "^browser: today $a [0-9][0-9]*\$" "o in the page didn't open a tab under it"
b=$(today | cut -d' ' -f2)
expect "^browser: window $first shows $b\$" "the tab the page opened didn't show"
send click $(row 0)
expect "^browser: window $first shows $a\$" "a click on the counting page's row didn't show it"

empties=$(grep -c '^browser: empty card shown$' "$log" || true)
send key n cmd
expect '^browser: command new-window via ' "⌘N didn't run New Window"
expect '^browser: window opened [0-9]' "⌘N didn't open a window"
second=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
[ "$second" != "$first" ] || fail "⌘N's window has the first one's id"
expect "^browser: window $second shows 0\$" "the new window showed a page"
none_since "^browser: window $first shows" || fail "⌘N changed what the first window shows"
shown_first=$(grep -c "^browser: window $first shows" "$log")
new_window_bar "$out/new-window-bar.png"
send window 2
../tools/window-screenshot.sh "$pid" "$out/windows-new.png" all || fail "no window to capture"
for _ in $(seq 100); do
  [ "$(grep -c '^browser: empty card shown$' "$log")" -gt "$empties" ] && break
  sleep 0.1
done
[ "$(grep -c '^browser: empty card shown$' "$log")" -gt "$empties" ] ||
  fail "the new window's empty card didn't show its line"
../tools/window-screenshot.sh "$pid" "$out/empty-window.png" all || fail "no window to capture"
send click 100 148
new_tab_at=$step
expect '^browser: command new-tab via sidebar$' "a click on \"+ New Tab\" in the new window didn't run New Tab"
expect '^browser: resting field has the keyboard$' "a click on \"+ New Tab\" didn't give the new window's resting bar the caret"
send click 600 600
send window 2
since "$new_tab_at" | grep -q '^browser: \(command bar shown\|new tab plate 1\)$' &&
  fail "\"+ New Tab\" or a click on the card opened the floating bar over the new window's resting bar"

send key , cmd
expect '^browser: settings shown ' "⌘, in the second window didn't show Settings"
settings_drew
settings_close
post clickkey $close
expect '^browser: settings hidden$' "the close button didn't hide Settings"
send front
grep '^browser: front ' "$log" | tail -1 | grep -q ' key driven,' ||
  fail "after Settings closed, the second window isn't key: $(grep '^browser: front ' "$log" | tail -1)"

send menu New Space…
expect '^browser: command new-space via ui$' "New Space in the menu didn't run in the new window"
expect "^browser: window $second shows 0\$" "the new Space showed a page"
expect '^browser: field Space name has the keyboard$' "New Space's name didn't have the keyboard in the new window"
send type reading
send key return
expect '^browser: create space [0-9]* reading$' "return didn't name the new window's Space"
send key 1 ctrl
expect "^browser: window $second shows $b\$" \
  "back in the first Space, the new window didn't show the tab no window shows"
none_since "^browser: window $second shows $a\$" || fail "the new window took the first one's page"
[ "$(grep -c "^browser: window $first shows" "$log")" = "$shown_first" ] ||
  fail "the new window's Space switches changed what the first window shows"
counting "with two windows"

send window 1
send fullscreen
event_within 10 ui shell.fullscreen "$first" state=in ||
  fail "the first window didn't go full screen: $event_missed"
send key t cmd
event_within 10 ui overlay.shown command-bar ||
  fail "⌘T didn't open the command bar in full screen: $event_missed"
send key escape
event_within 10 ui overlay.hidden command-bar ||
  fail "escape didn't close the command bar in full screen: $event_missed"
in_front() {
  for _ in $(seq 50); do
    send front
    grep '^browser: front ' "$log" | tail -1 | grep -q '^browser: front driven,' && return 0
    sleep 0.1
  done
  return 1
}
send window 2
forward=$step
in_front || true
expect '^browser: front driven, main driven, key driven, ax focused driven, ax main driven$' \
  "with the first window in full screen, other apps take the wrong window: $(grep '^browser: front ' "$log" | tail -1)"
send window 1
if [ "$(uname)" = Darwin ]; then
  expect '^browser: desktop space changed$' "the first window's full-screen Space didn't come forward"
else
  echo "skip: the full-screen window's Space coming forward, and the desktop's coming back: elsewhere full screen is no Space of its own."
fi
if [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
  (step=$forward && event_within 10 ui shell.fullscreen "$first" state=out) ||
    fail "the first window stayed full screen under sway as the second came forward"
else
  send fullscreen
  left=$step
  event_within 10 ui shell.fullscreen "$first" state=out ||
    fail "the first window didn't leave full screen: $event_missed"
fi
if [ "$(uname)" = Darwin ]; then
  expect '^browser: desktop space changed$' \
    "the desktop's Space didn't come back after full screen" "$left"
fi
send window 2
in_front ||
  fail "after full screen, the second window didn't come forward: $(grep '^browser: front ' "$log" | tail -1)"

send click $(row 0)
expect "^browser: window $second shows $a\$" \
  "a click on the page's row didn't show it in the new window"
counting "in the new window"
[ "$(today)" = "$a $b" ] || fail "the move changed Today to \"$(today)\""
../tools/window-screenshot.sh "$pid" "$out/windows-moved.png" all || fail "no window to capture"

expect "^browser: window $first page elsewhere $a\$" "the first window wasn't told its page went"
expect "^browser: window $first pictures tab $a\$" "the first window got no picture of its page"
expect "^browser: window $first picture rests\$" "the first window's picture didn't step back"
send window 1
expect "^browser: window $first pictures tab $a\$" "the first window took no new picture as it came forward"
../tools/window-screenshot.sh "$pid" "$out/windows-pictured.png" || fail "no window to capture"

send click $page_point
expect '^browser: command select via picture$' "a click on the picture didn't take the page"
expect "^browser: window $first shows $a\$" "a click on the picture didn't show the page"
counting "back in the first window from its picture"
expect "^browser: window $second pictures tab $a\$" "the new window got no picture of the page"
expect "^browser: window $second picture rests\$" "the new window's picture didn't step back"
send window 2
expect "^browser: window $second pictures tab $a\$" "the new window took no new picture as it came forward"
../tools/window-screenshot.sh "$pid" "$out/windows-pictured-back.png" || fail "no window to capture"

send click $(row 0)
expect "^browser: window $second shows $a\$" "a click on the row didn't take the page from its picture"
counting "in the new window again"

keyed=$(grep -c "^browser: key window $first\$" "$log" || true)
send click $(row 1)
expect "^browser: window $second shows $b\$" "a click on the other tab's row didn't show it"
expect "^browser: window $first shows $a\$" \
  "the page the new window left didn't go to the first, which had its picture"
expect "^browser: window $first page elsewhere 0\$" \
  "the first window wasn't told it shows its page again"
counting "back in the first window after the new one left it"
send front
front=$(grep '^browser: front ' "$log" | tail -1)
echo "$front" | grep -q ' key driven,' || fail "the page going back took the keyboard: $front"
[ "$focus" = RenderWidgetHostViewCocoa ] ||
  fail "the page going back moved the new window's keyboard from its page to $focus"
[ "$(grep -c "^browser: key window $first\$" "$log")" = "$keyed" ] ||
  fail "the page going back made the first window key"
../tools/window-screenshot.sh "$pid" "$out/windows-handed-back.png" all || fail "no window to capture"

send click $(row 0)
expect "^browser: window $second shows $a\$" "a click on the row didn't take the page back"
expect "^browser: window $first page elsewhere $a\$" \
  "the first window wasn't told its page went again"
counting "in the new window once more"

send key w cmd shift
expect '^browser: command close-window via ' "⇧⌘W didn't run Close Window"
expect "^browser: window closed $second\$" "⇧⌘W didn't close the window"
expect "^browser: window $first shows $a\$" "the first window didn't get its page back"
expect "^browser: window $first page elsewhere 0\$" \
  "the first window wasn't told it shows its page again after the other closed"
counting "back in the first window"
grep -q '^browser: tab [0-9]* closed$' "$log" && fail "closing a window closed a tab"
[ "$(today)" = "$a $b" ] || fail "closing the window changed Today to \"$(today)\""
send window 1
check_layout "back in the first window"
../tools/window-screenshot.sh "$pid" "$out/windows-closed.png" || fail "no window to capture"

send key t cmd
expect '^browser: command bar shown$' "⌘T didn't open the command bar"
send type "http://localhost:$port/one.html"
send key return shift
expect "^browser: command bar window http://localhost:$port/one.html" "⇧↩ didn't open one.html in a window"
expect '^browser: window opened [0-9]' "⇧↩ didn't open a window"
third=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
expect "^browser: window $third shows [1-9][0-9]*\$" "⇧↩'s window didn't show a tab"
c=$(grep "^browser: window $third shows [1-9]" "$log" | tail -1 | cut -d' ' -f5)
expect "^browser: loaded $c http://localhost:$port/one.html\$" "one.html didn't load in ⇧↩'s window"
none_since "^browser: window $first shows" || fail "⇧↩ changed what the first window shows"
../tools/window-screenshot.sh "$pid" "$out/windows-shift-return.png" all ||
  fail "no window to capture"

send window 1
send key t cmd
expect '^browser: command bar shown$' "⌘T in the first window didn't open the command bar"
send type localh
suggested="^browser: command bar suggestions \"localh\" in .* ms: .*http://localhost:$port/one.html tab $c"
expect "$suggested" "the command bar didn't suggest the tab ⇧↩'s window shows"
for _ in 1 2 3 4 5 6 7 8; do
  send key down
  grep '^browser: command bar selected' "$log" | tail -1 | grep -q " http://localhost:$port/one.html\$" && break
done
send key return
expect "^browser: command bar switch to tab $c in window $third\$" \
  "↩ on the tab's row didn't go to the window that shows it"
expect "^browser: key window $third\$" "Switch to Tab didn't make the window showing the tab key"
none_since "^browser: window $first shows" ||
  fail "Switch to Tab changed what the first window shows"
counting "after Switch to Tab"
../tools/window-screenshot.sh "$pid" "$out/windows-switch.png" all || fail "no window to capture"

send window 3
send key t cmd
expect '^browser: command bar shown$' "⌘T in ⇧↩'s window didn't open the command bar"
send key w cmd shift
expect "^browser: window closed $third\$" "⇧⌘W with the command bar up didn't close ⇧↩'s window"
expect '^browser: command bar hidden$' "the command bar didn't hide with its window"
send window 1
send key t cmd
expect '^browser: command bar shown$' "⌘T after its window closed under it didn't open the command bar"
send key escape
expect '^browser: command bar hidden$' "escape didn't close the command bar"

webkit_moved=
if [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 14 ]; then
  before=$(today)
  send key t cmd
  expect '^browser: command bar shown$' "⌘T didn't open the command bar for the drm page"
  send type "127.0.0.1:$port/drm.html"
  send key return
  expect "^browser: today [0-9][0-9]* $before\$" "the drm page's tab didn't open at the top of Today"
  d=$(today | cut -d' ' -f1)
  expect "^browser: page $d needs com.widevine.alpha\$" "the drm page didn't ask for Widevine"
  bar_command site-controls "Site Controls" "site controls"
  expect "^browser: site controls http://127.0.0.1:$port: .*; Safari's engine off\$" \
    "the Site Controls didn't offer Safari's engine for the drm page: $(grep '^browser: site controls http' "$log" | tail -1)"
  expect '^browser: site controls settled$' "the Site Controls didn't open at the drm page"
  click_placed post "switch Safari's engine"
  expect "^browser: menu shown On, Off (checked)\$" "Safari's engine's switch didn't offer On"
  engine_from=$(date '+%Y-%m-%d %H:%M:%S')
  send choose On
  expect "^browser: site controls set Safari's engine On\$" "On in the menu didn't run"
  expect "^browser: system engine $d on\$" "On didn't show the drm page in Safari's engine"
  expect "^browser: loaded $d http://127.0.0.1:$port/drm.html\$" "Safari's engine didn't load the drm page"
  expect_late "^browser: title $d drm asked\$" "Safari's engine didn't answer the drm page's request"
  if engine_has ../core/platform/mac/system_page.mm; then
    looked=$(log show --start "$engine_from" --style compact --info --predicate \
      "processID == $pid AND (subsystem == \"com.apple.Safari.SafeBrowsing\" OR eventMessage CONTAINS \"beginSafeBrowsingCheck\")" |
      grep -e 'SafeBrowsing' | head -3)
    [ -z "$looked" ] || fail "Safari's engine's page asked the site-safety service: $looked"
  fi
  if none_since '^browser: site controls hidden$'; then
    send key escape
    expect '^browser: site controls hidden$' "escape didn't close the Site Controls"
  fi
  send key n cmd
  expect '^browser: window opened [0-9]' "⌘N didn't open a window for Safari's engine's page"
  fourth=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
  expect "^browser: window $fourth shows 0\$" "the window for Safari's engine's page showed a page"
  new_window_bar
  send window 4
  send click $(row 0)
  expect "^browser: window $fourth shows $d\$" \
    "a click on Safari's engine's page's row didn't show it in the new window"
  expect "^browser: window $first page elsewhere $d\$" \
    "the first window wasn't told Safari's engine's page went"
  expect "^browser: tab $d pictured [0-9]*: [1-9][0-9]*x[1-9][0-9]*\$" \
    "Safari's engine gave no picture of its page: $(grep "^browser: tab $d pictured" "$log" | tail -1)"
  expect "^browser: window $first pictures tab $d\$" \
    "the first window got no picture of Safari's engine's page"
  expect "^browser: window $first picture rests\$" \
    "the first window's picture of Safari's engine's page didn't step back"
  ! grep -q 'panicked' "$log" || fail "the move of Safari's engine's page panicked"
  ../tools/window-screenshot.sh "$pid" "$out/windows-webkit-pictured.png" all ||
    fail "no window to capture"
  send key w cmd shift
  expect "^browser: window closed $fourth\$" "⇧⌘W didn't close the window with Safari's engine's page"
  expect "^browser: window $first shows $d\$" "the first window didn't get Safari's engine's page back"
  expect "^browser: window $first page elsewhere 0\$" \
    "the first window wasn't told it shows Safari's engine's page again"
  send window 1
  go_from_bar "localhost:$port/index.html"
  expect "^browser: tab $d back to Chromium for http://localhost:$port/index.html\$" \
    "another site didn't take the drm page's tab back to Chromium"
  expect "^browser: favicon $d [1-9][0-9]* bytes\$" "the page back in Chromium didn't show its favicon"
  go_from_bar "127.0.0.1:$port/engine.html"
  expect "^browser: title $d engine safari\$" "the site kept for Safari's engine opened in Chromium"
  expect "^browser: favicon $d 0 bytes\$" \
    "the page in Safari's engine kept the favicon of the page before: $(grep "^browser: favicon $d " "$log" | tail -1)"
  go_from_bar "127.0.0.1:$port/icon.html"
  expect "^browser: title $d icon safari\$" "the icon page left Safari's engine"
  expect "^browser: favicon $d [1-9][0-9]* bytes\$" "the page in Safari's engine didn't show its own icon"
  expect "^browser: tab $d icon kept\$" "the profile didn't keep the icon of the page in Safari's engine"
  go_from_bar "127.0.0.1:$port/icon.html"
  expect "^browser: title $d icon safari\$" "the icon page left Safari's engine"
  expect "^browser: favicon $d [1-9][0-9]* bytes\$" "the icon kept for the site didn't show at the commit"
  expect "^browser: tab $d icon already kept\$" "the page's icon wasn't found kept"
  none_since "^browser: tab $d icon kept\$" || fail "the icon kept for the page was written again"
  webkit_moved=", a page in Safari's engine, turned on in the Site Controls, moves to another window and back, and the window it left draws WebKit's picture of it, and its tab's favicon is its page's in either engine, none where the page and the profile know none, its own from WebKit, which the profile keeps once for the page"
fi

serve
open_site() {
  send key t cmd
  expect '^browser: command bar shown$' "⌘T didn't open the command bar for $1"
  send insert "$site$1"
  send key return
  expect "^browser: loaded [0-9]* $site$1\$" "$1 didn't load"
  tab=$(sed -n "s|^browser: loaded \([0-9]*\) $site$1\$|\1|p" "$log" | tail -1)
  expect "^browser: window $first shows $tab\$" "the first window didn't show $1"
}
open_site grid.html
heavy=$tab
expect "^browser: title $heavy grid\$" "the heavy page didn't draw"
open_site welcome.html
light=$tab
row_of() {
  index=0
  for each in $(today); do
    [ "$each" = "$1" ] && row $index && return
    index=$((index + 1))
  done
}
mark() {
  marked_at=$(wc -l < "$log")
}
record_handover() {
  tail -n +$((marked_at + 1)) "$log" |
    sed -n 's/^browser: handover \(.*\) +\([0-9.]*\) ms (\(.*\))$/\1|\2|\3/p' |
    awk -F'|' -v way="$1" -v tab="$2" '
      $3 ~ /tab [0-9]+/ && $3 !~ ("tab " tab "([,)]|$)") { next }
      !seen[$1]++ { print way "|" $1 "|" $2 }' >> "$out/handover.txt"
}
drew() {
  for _ in $(seq 30); do
    sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q "^browser: handover taker's page drew a frame .*tab $1," &&
      return 0
    sleep 0.1
  done
  echo "note: $2: no first-frame mark"
}
moves() {
  send window $driven_fourth
  mark
  send click $(row_of $1)
  expect "^browser: window $fourth shows $1\$" "$2: a click on its row in the second window didn't take it"
  drew "$1" "$2: the page didn't draw in the second window"
  expect "^browser: window $first picture rests\$" "$2: the first window's picture of the page didn't come"
  expect "^browser: window $first pictures tab $1\$" "$2: the first window's fresh picture didn't come"
  record_handover "$2, row, no picture" "$1"
  send window 1
  expect "^browser: window $first pictures tab $1\$" "$2: the first window took no new picture as it came forward"
  mark
  send click $page_point
  expect "^browser: window $first shows $1\$" "$2: a click on the picture didn't take the page back"
  drew "$1" "$2: the page didn't draw back in the first window"
  expect "^browser: window $fourth picture rests\$" "$2: the second window's picture of the page didn't come"
  expect "^browser: window $fourth pictures tab $1\$" "$2: the second window's fresh picture didn't come"
  record_handover "$2, picture" "$1"
  send window $driven_fourth
  expect "^browser: window $fourth pictures tab $1\$" "$2: the second window took no new picture as it came forward"
  mark
  send click $(row_of $1)
  expect "^browser: window $fourth shows $1\$" "$2: a click on its row with its picture didn't take it"
  drew "$1" "$2: the page didn't draw in the second window again"
  expect "^browser: window $first picture rests\$" "$2: the first window's picture of the page didn't come again"
  expect "^browser: window $first pictures tab $1\$" "$2: the first window's fresh picture didn't come"
  record_handover "$2, row" "$1"
  mark
  send click $(row_of $b)
  expect "^browser: window $fourth shows $b\$" "$2: a click on another row didn't show its tab"
  expect "^browser: window $first shows $1\$" "$2: the page didn't go back to the first window"
  drew "$1" "$2: the page didn't draw back in the first window"
  record_handover "$2, let go" "$1"
}
send layout
first_size=$(grep '^browser: layout content ' "$log" | tail -1 | sed 's/^browser: layout content \([0-9]*\)x\([0-9]*\).*/\1 \2/')
send key n cmd
expect '^browser: window opened [0-9]' "⌘N didn't open a window for the moves"
fourth=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
new_window_bar
driven_fourth=$(grep -c '^browser: window opened ' "$log")
rm -f "$out/handover.txt"
send window $driven_fourth
send resize 1000 700
for round in 1 2; do
  send window 1
  send click $(row_of $heavy)
  expect "^browser: window $first shows $heavy\$" "the first window didn't show the heavy page"
  moves "$heavy" "heavy, other size"
  send window 1
  send click $(row_of $light)
  expect "^browser: window $first shows $light\$" "the first window didn't show the light page"
  moves "$light" "light, other size"
done
send window $driven_fourth
send resize $first_size
for round in 1 2; do
  send window 1
  send click $(row_of $heavy)
  expect "^browser: window $first shows $heavy\$" "the first window didn't show the heavy page"
  moves "$heavy" "heavy, same size"
  send window 1
  send click $(row_of $light)
  expect "^browser: window $first shows $light\$" "the first window didn't show the light page"
  moves "$light" "light, same size"
done
awk -F'|' '
  { key = $1 "|" $2; if (!(key in n)) order[++keys] = key; v[key, ++n[key]] = $3 }
  END {
    for (k = 1; k <= keys; k++) {
      key = order[k]; m = n[key]
      for (i = 1; i <= m; i++) s[i] = v[key, i]
      for (i = 2; i <= m; i++) for (j = i; j > 1 && s[j - 1] > s[j]; j--) { t = s[j]; s[j] = s[j - 1]; s[j - 1] = t }
      split(key, part, "|")
      printf "%s: %s, median %.1f ms of %d\n", part[1], part[2], s[int((m + 1) / 2)], m
    }
  }' "$out/handover.txt" > "$out/handover-summary.txt"
cat "$out/handover-summary.txt"

if [ -n "${WAYLAND_DISPLAY:-}" ]; then
  echo "skip: Stay On Top: Wayland gives a window no way to stay on top"
else
  send window 1
  if [ "$(uname)" = Darwin ]; then
    shadow_levels() {
      send levels
      levels=$(grep '^browser: levels ' "$log" | tail -1)
      panel=$(echo "$levels" | sed -n 's/.*GPUIPanel \([0-9-]*\).*/\1/p')
      shadows=$(echo "$levels" | grep -o 'HostShadowWindow [0-9-]*' | cut -d' ' -f2 | sort -u)
      [ -n "$shadows" ] || fail "the command bar has no shadow over the window $1: $levels"
      [ "$shadows" = "$panel" ] ||
        fail "the command bar's shadow isn't at the bar's level over the window $1: $levels"
    }
    send key l cmd
    expect '^browser: command bar shown$' "⌘L didn't open the command bar for Stay On Top"
    send menu "Stay On Top"
    expect '^browser: stays on top 1$' "Window › Stay On Top didn't keep the window on top"
    shadow_levels "on top"
    ../tools/window-screenshot.sh "$pid" "$out/stay-on-top-shadow.png" all || fail "no window to capture"
    send menu "Stay On Top"
    expect '^browser: stays on top 0$' "Window › Stay On Top didn't let the window go back"
    shadow_levels "let go"
    send key escape
    expect '^browser: command bar hidden$' "escape didn't close the command bar after Stay On Top"
  fi
  bar_command stay-on-top "Stay On Top" "stay on top"
  expect '^browser: stays on top 1$' "Stay On Top didn't keep the window on top"
  send window $driven_fourth
  send order
  expect "^browser: order window 1 window $driven_fourth" \
    "the fourth window in front came over the one on top: $(grep '^browser: order' "$log" | tail -1)"
  send window 1
  send key l cmd
  expect '^browser: command bar shown$' "⌘L didn't open the command bar over the window on top"
  ../tools/window-screenshot.sh "$pid" "$out/stay-on-top.png" all || fail "no window to capture"
  send key escape
  expect '^browser: command bar hidden$' "escape didn't close the command bar over the window on top"
  if windows; then
    send key s cmd
    expect '^browser: sidebar hidden$' "⌘S didn't hide the sidebar of the window on top"
    send move 600 400
    send move 0 300
    send move 0 306
    expect '^browser: reveal shown$' "the pointer at the edge of the window on top didn't bring its sidebar out"
    expect '^browser: reveal window shown$' "the sidebar out of the window on top didn't come on screen"
    send stack
    stack=$(grep '^browser: stack ' "$log" | tail -1 | cut -c16-)
    case $stack in
      reveal*driven*) ;;
      *) fail "the sidebar out isn't in front of the window on top, with no other window between, front first: $stack" ;;
    esac
    ../tools/window-screenshot.sh "$pid" "$out/stay-on-top-reveal.png" all || fail "no window to capture"
    send move 600 400
    expect '^browser: reveal hidden$' "the pointer leaving the sidebar out of the window on top left it out"
    send key s cmd
    expect '^browser: sidebar shown$' "⌘S didn't bring back the sidebar of the window on top"
  fi
  bar_command stay-on-top "Don't Stay On Top" "stay on top"
  expect '^browser: stays on top 0$' "Don't Stay On Top didn't let the window go back"
  send window $driven_fourth
  send order
  expect "^browser: order window $driven_fourth window 1" \
    "the fourth window in front didn't come over the one no longer on top: $(grep '^browser: order' "$log" | tail -1)"
fi
send window $driven_fourth
send key w cmd shift
expect "^browser: window closed $fourth\$" "⇧⌘W didn't close the window the pages moved to"
send window 1

if windows && engine_has ../core/main_delegate.cc; then
  await '^browser: jump list set$' || fail "ilo didn't set the jump list's New window and New private window"
fi
if [ "$(uname)" = Linux ] || { windows && engine_has ../core/main_delegate.cc; }; then
  for launch in "--new-window window new-window 0" "--incognito private\ window new-private-window 1"; do
    eval "set -- $launch"
    ("$browser" "$1" < /dev/null) >> "$out/new-window-launch.log" 2>&1 ||
      fail "the second launch with $1 failed: $(tail -1 "$out/new-window-launch.log")"
    expect_late "^browser: launched again for a new window, private $4\$" \
      "the running browser didn't hear the launch with $1 ask for a window"
    expect_late "^browser: command $3 via launch\$" "the launch with $1 didn't run $3"
    expect_late "^browser: $2 opened [0-9]" "the launch with $1 opened no $2"
    launched=$(sed -n "s/^browser: $2 opened \([0-9]*\).*/\1/p" "$log" | tail -1)
    for _ in $(seq 30); do
      logged '^browser: command bar shown$' && { send key escape; break; }
      sleep 0.1
    done
    send window "$(grep -c '^browser: window opened ' "$log")"
    send key w cmd shift
    expect "^browser: window closed $launched\$" "⇧⌘W didn't close the window the launch with $1 opened"
    send window 1
  done
else
  echo "skip: a launch asking for a new window: the Mac's Dock has the items, which little checks, and on Windows the engine isn't built with this core/main_delegate.cc."
fi

send window 1
send fullscreen
event_within 10 ui shell.fullscreen "$first" state=in ||
  fail "the first window didn't go full screen for ⌘N: $event_missed"
send key n cmd
new_in=$step
expect '^browser: window opened [0-9]' "⌘N in full screen didn't open a window"
full_new=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
expect_late '^browser: new window went full screen$' \
  "⌘N's window from full screen didn't go full screen: $(grep "^browser: window $full_new asked for full screen" "$log" | tail -1)"
new_window_bar "$out/new-window-full-screen.png"
send window "$(grep -c '^browser: window opened ' "$log")"
send key w cmd shift
expect "^browser: window closed $full_new\$" "⇧⌘W didn't close ⌘N's full-screen window"
send window 1
if [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
  (step=$new_in && event_within 10 ui shell.fullscreen "$first" state=out) ||
    fail "the first window stayed full screen under sway as ⌘N's went full screen"
else
  send fullscreen
  event_within 10 ui shell.fullscreen "$first" state=out ||
    fail "the first window didn't leave full screen after ⌘N's: $event_missed"
fi

x11() { [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ]; }
if [ "$(uname)" = Darwin ] || windows || x11; then
  case $(uname) in
  Linux) left=10 right=640 wide=620 ;;
  *) left=20 right=960 wide=900 ;;
  esac
  send key n cmd
  expect '^browser: window opened [0-9]' "⌘N didn't open a window for the tab's drag"
  sixth=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
  new_window_bar
  driven_sixth=$(grep -c '^browser: window opened ' "$log")
  send window $driven_sixth
  send place $right 40 $wide 700
  send window 1
  send place $left 40 $wide 700
  send key t cmd
  expect '^browser: command bar shown$' "⌘T didn't open the command bar for the tab to drag"
  send insert "$(echo "$site" | sed 's/127\.0\.0\.1/localhost/')autofocus.html"
  send key return
  expect '^browser: title [0-9]* ready$' "the page to drag didn't draw"
  c=$(grep '^browser: title [0-9]* ready$' "$log" | tail -1 | cut -d' ' -f3)
  expect "^browser: window $first shows $c\$" "the page to drag didn't show in the first window"
  send click 380 28
  send type kept
  expect "^browser: title $c value kept\$" "the page to drag didn't take what was typed"
  kept() {
    [ "$(grep -c "^browser: loaded $c " "$log")" = 1 ] || fail "$1: the page loaded again"
    send click 380 28
    send type x
    expect "^browser: title $c value kept\(x*\)x\$" "$1: the page's field lost what was typed"
  }
  send window $driven_sixth
  set -- $(row 0)
  send dragover $1 $(($2 - 17)) tab $c
  send dragdrop $1 $(($2 - 17))
  expect '^browser: drag dropped$' "the second window's list didn't take the tab dragged from the first"
  expect "^browser: tab $c dropped from window $first in today 0\$" \
    "the second window's list didn't put the tab where its line was"
  expect "^browser: window $sixth shows $c\$" "the tab dropped on the second window's list didn't show there"
  ../tools/window-screenshot.sh "$pid" "$out/windows-dragged-to.png" all || fail "no window to capture"
  kept "dropped on the other window's list"
  send click 100 600
  send key z cmd
  expect "^browser: window $first shows $c\$" "⌘Z didn't send the tab dropped on the list back to the first window"
  send key z cmd shift
  expect "^browser: window $sixth shows $c\$" "⇧⌘Z didn't bring the tab back to the second window's list"
  if windows; then
    set -- $(row_of $c)
    send tabpicture 0 $(($2 - 17)) 228 34 "$(cygpath -aw "$out/windows-tab-picture.bmp")"
    expect '^browser: tab picture [1-9][0-9]*x[1-9][0-9]*$' "the host made no picture of the tab's row"
    picture=$(grep '^browser: tab picture ' "$log" | tail -1 | cut -d' ' -f4)
    echo "$picture" | awk -Fx '{ exit !($1 >= 228 && $2 >= 34 && $1 / $2 > 6.6 && $1 / $2 < 6.8) }' ||
      fail "the picture of the tab's row is $picture, not the row's 228 by 34 at the window's scale"
  fi
  set -- $(row_of $c)
  send press $1 $2
  send dragto $1 $(($2 + 10))
  send dragto $1 705
  expect "^browser: tab $c window drag\$" "the row dragged past the window's edge didn't leave it"
  if [ "$(uname)" = Linux ]; then
    expect "^browser: tab $c drag picture [1-9][0-9]*x[1-9][0-9]*\$" "the tab's drag showed no picture of its row"
    ../tools/window-screenshot.sh "$pid" "$out/windows-drag-picture.png" all || fail "no window to capture"
  fi
  over=$((wide - 100))
  post dragto $over 400
  send release $over 400
  expect "^browser: tab $c window drag to a new window\$" "let go where nothing took it, the tab's drag opened no window"
  expect "^browser: window [0-9]* took $c from window $sixth\$" "no window took the tab let go where nothing took it"
  seventh=$(grep "^browser: window [0-9]* took $c from window $sixth\$" "$log" | tail -1 | cut -d' ' -f3)
  expect "^browser: window $seventh shows $c\$" "the window opened for the tab didn't show it"
  driven_seventh=$(grep -c '^browser: window opened ' "$log")
  send order
  order=$(grep '^browser: order ' "$log" | tail -1)
  case "$order" in
    "browser: order window $driven_seventh "*) ;;
    *) fail "the window opened for the tab isn't in front of the one it left: ${order#browser: }" ;;
  esac
  frame=$(grep "^browser: frame window $driven_seventh " "$log" | tail -1 | cut -d' ' -f5-)
  echo "$frame" | awk -v x=$((right + over)) '{ exit !($1 <= x && x <= $1 + $3 && $2 <= 440 && 440 <= $2 + $4) }' ||
    fail "the window opened for the tab isn't under the pointer: $frame"
  ../tools/window-screenshot.sh "$pid" "$out/windows-dragged-out.png" all || fail "no window to capture"
  send window $driven_seventh
  kept "let go where nothing took it"
  send click 100 600
  send key z cmd
  expect "^browser: window closed $seventh\$" "⌘Z didn't close the window the tab's drag opened"
  expect "^browser: window $sixth shows $c\$" "⌘Z didn't send the tab back to the window it came from"
  send window $driven_sixth
  send key w cmd shift
  expect "^browser: window closed $sixth\$" "⇧⌘W didn't close the window the tab was dragged to"
  send window 1
  dragged_out=", a tab's row dragged out of its window moves its page live to the other window's list, or let go where nothing takes it to a window of its own under the pointer, which ⌘Z closes, sending it back"
elif [ -n "${WAYLAND_DISPLAY:-}" ]; then
  echo "skip: a tab's row dragged out of its window: under Wayland the tab-drag run checks it."
else
  echo "skip: a tab's row dragged out of its window: this system has no drag of a tab (#1798)."
fi

send key n cmd
expect '^browser: window opened [0-9]' "⌘N didn't open a window for the closes in a row"
closing=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
new_window_bar
if [ "$(uname)" = Darwin ]; then
  send alive mark
  open_marked=$(sed -n 's/^browser: alive marked //p' "$log" | tail -1)
fi
for round in 1 2 3 4; do
  send key w cmd shift
  expect '^browser: window closed [0-9]' "⇧⌘W closed no window in round $round"
  closed=$(since | sed -n 's/^browser: window closed //p' | head -1)
  [ "$closed" = "$closing" ] ||
    fail "⇧⌘W after ⌘N closed window $closed, not ⌘N's $closing, in round $round (#2648)"
  [ "$round" = 4 ] && break
  send key n cmd
  expect '^browser: window opened [0-9]' "⌘N right after ⇧⌘W didn't open a window in round $round"
  closing=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
  new_window_bar
done
closes_in_a_row=", ⌘N right after ⇧⌘W and ⇧⌘W close ⌘N's window"
if [ "$(uname)" = Darwin ]; then
  send alive $((open_marked - 1))
  alive=$(sed -n 's/^browser: alive \([0-9]*\) of [0-9]*$/\1/p' "$log" | tail -1)
  [ "$alive" = $((open_marked - 1)) ] ||
    fail "a closed window is still in memory: $alive of the $open_marked open before the closes are, with $((open_marked - 1)) still open"
  closes_in_a_row="$closes_in_a_row, and each closed window is freed"
fi

post key w cmd shift
if [ "$(uname)" = Darwin ]; then
  # A Mac app stays running with no window: the Dock icon brings one back on the
  # Spaces as they were, and ⌘Q quits. Reopening the Spaces needs the engine
  # with the session kept in memory (#4406); the close itself does not.
  await "^browser: window closed $first\$" || fail "⇧⌘W didn't close the last window"
  await '^browser: the last window closed, and the app keeps running without one$' ||
    fail "closing the last window didn't leave the app running"
  sleep 1 # a quit after the close would show by now
  kill -0 "$pid" 2>/dev/null || fail "closing the last window quit the app (#4406)"
  post reopen
  await '^browser: no window left, so the Dock icon opens one' || fail "a click on the Dock icon opened no window"
  await '^browser: window [0-9]* reopened with the Spaces as they were$' ||
    fail "the window the Dock icon opened didn't bring the Spaces back"
  post key q cmd
  for _ in $(seq 50); do
    kill -0 "$pid" 2>/dev/null || break
    if grep -q '^browser: dialog settled$' "$log"; then
      post key return
      break
    fi
    sleep 0.1
  done
  exited
  closes_in_a_row="$closes_in_a_row, and on a Mac the last window's close leaves the app running, the Dock icon opens one with the Spaces, and ⌘Q quits"
else
  exec 3>&-
  await "^browser: window closed $first\$" || fail "⇧⌘W didn't close the last window"
  exited
fi
forget_engine_sites
echo "ok: ⌘N opens a window on the same Spaces with no page, whose card shows its one line, and "+ New Tab" there gives its resting bar the caret with no bar over it, which never takes another window's page on a Space switch, is the one other apps take for the window in front with the first in full screen, the Spaces menu acts on it, a click on a row moves its page there live and the window it left draws a picture of the page, a click on which takes the page back, a window switching away from the page gives it back to the one with its picture and keeps the keyboard, ⇧⌘W gives the closed window's tabs back to the other, live, and quits from the last (on a Mac, leaves the app running), ⇧↩ in the command bar opens a new window, and Switch to Tab brings forward the window showing the tab${webkit_moved:-}${dragged_out:-}${closes_in_a_row}. Each stage of a page's move between windows: $out/handover-summary.txt. Windows: $out/windows-new.png, $out/empty-window.png, $out/windows-moved.png, $out/windows-pictured.png, $out/windows-pictured-back.png, $out/windows-handed-back.png, $out/windows-closed.png, $out/windows-shift-return.png, $out/windows-switch.png${webkit_moved:+, $out/windows-webkit-pictured.png}"
