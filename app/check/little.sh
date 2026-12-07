# check.sh runs this at 240.

serve
printf '%s' '<title>loading</title>
<textarea id=field style="position:absolute;inset:0;width:100%;height:100%;font:16px system-ui"></textarea>
<script>
const rate = 8000, n = rate * 10, wav = new DataView(new ArrayBuffer(44 + n));
const text = (at, s) => [...s].forEach((c, i) => wav.setUint8(at + i, c.charCodeAt(0)));
text(0, "RIFF"); wav.setUint32(4, 36 + n, true); text(8, "WAVEfmt ");
wav.setUint32(16, 16, true); wav.setUint16(20, 1, true); wav.setUint16(22, 1, true);
wav.setUint32(24, rate, true); wav.setUint32(28, rate, true); wav.setUint16(32, 1, true);
wav.setUint16(34, 8, true); text(36, "data"); wav.setUint32(40, n, true);
for (let i = 0; i < n; i++) wav.setUint8(44 + i, 128);
const music = new Audio(URL.createObjectURL(new Blob([wav], {type: "audio/wav"})));
music.loop = true;
let played = 0, last = 0;
const say = () => document.title =
  `live ${field.value} ${music.paused ? "paused" : "playing"} ${Math.floor(played)}`;
music.ontimeupdate = () => {
  const now = music.currentTime, before = Math.floor(played);
  played += now >= last ? now - last : now;
  last = now;
  Math.floor(played) == before || say();
};
music.onplaying = music.onpause = field.oninput = say;
field.addEventListener("keydown", () => music.play(), {once: true});
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
</script>' > "$out/site/little-live.html"
log="$out/little.log"
step=0
rm -f "$saved" "$launch_frame" "$(dirname "$saved")/little-size" "$(dirname "$saved")/little-in-menu-bar"
motion=
[ "$(uname)" = Darwin ] && motion=full
BROWSER_DRIVE=1 BROWSER_MOTION=$motion BROWSER_URL="$site" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the test page didn't draw"
await '^browser: window opened [0-9]' || fail "the app didn't say which window opened"
main=$(grep -m1 '^browser: window opened ' "$log" | cut -d' ' -f4)
home=$(space)
a=$(today)
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: little. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi

opened() { grep '^browser: little window opened ' "$log" | tail -1 | cut -d' ' -f5; }
refocus() {
  [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ] || return 0
  send refocus
  expect '^browser: drive refocused the browser window$' "the driver didn't focus the browser window"
}
grew() {
  if [ "$(uname)" != Darwin ] || [ "$(last 'reduce motion')" = on ]; then
    none_since '^browser: little window grows from ' || fail "$1 grew in"
    return 0
  fi
  expect "^browser: little window grows from $2\$" \
    "$1 didn't grow in from $2: $(grep '^browser: little window grows' "$log" | tail -1)"
  expect '^browser: little window grown$' "$1 didn't finish growing in"
}

record little-open 2
send key n cmd alt
expect '^browser: command new-little-window via ' "⌥⌘N didn't run New Little Window"
expect "^browser: little window opened [0-9]* profile [0-9]* home $home\$" \
  "⌥⌘N didn't open a Little ilo window for Space $home"
little=$(opened)
expect "^browser: window opened $little\$" "the Little ilo window didn't open"
expect "^browser: window $little frame -\{0,1\}[0-9]* -\{0,1\}[0-9]* 900 640\$" \
  "the first Little ilo window didn't open 900 × 640: $(grep "^browser: window $little frame" "$log")"
middle=$(grep "^browser: window $little frame " "$log" | tail -1 | awk '{ print $7 / 2, $8 / 2 }')
grew "the Little ilo window ⌥⌘N opened" "$middle"
recorded
send window 2
send layout
content=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout content' |
  sed 's/^browser: layout content \([0-9]*x[0-9]*\).*/\1/')
ui_width=${content%x*}
ui_height=${content#*x}
[ -n "$ui_width" ] && [ -n "$ui_height" ] || fail "the driver didn't give the Little ilo window's size"
send key l cmd
expect '^browser: command bar shown$' "⌘L didn't open the command bar in the Little ilo window"
expect '^browser: command bar opens inside the window$' \
  "⌘L didn't open the command bar inside the Little ilo window"
refocus
set -- $(grep '^browser: command bar at ' "$log" | tail -1 | cut -d' ' -f5-)
bar_left=$(((ui_width - 500) / 2))
bar_top=$((ui_height / 3))
bar_top_most=$(((ui_height + 2) / 3))
[ "$1" = "$bar_left" ] && [ "${2%%.*}" -ge "$bar_top" ] && [ "${2%%.*}" -le "$bar_top_most" ] &&
  [ "$3" = 500 ] ||
  fail "⌘L's command bar in the Little ilo window is at $*, not at $bar_left $bar_top to $bar_top_most and 500 wide in its ${content} UI"
../tools/window-screenshot.sh "$pid" "$out/little-bar.png" all || fail "no window to capture"
send type x
refocus
send type y
expect '^browser: command bar lists "xy": ' \
  "the command bar didn't list xy: it closed as the browser window was focused again after a key in it"
send key backspace
send key backspace
send insert "${site}little-live.html"
send key return
expect "^browser: loaded [0-9]* ${site}little-live.html\$" \
  "the command bar's URL didn't load in the Little ilo window"
moved=$(sed -n "s|^browser: loaded \([0-9]*\) ${site}little-live.html\$|\1|p" "$log" | tail -1)
expect "^browser: window $little shows $moved\$" "the Little ilo window didn't show its page"
expect "^browser: title $moved ready\$" "the Little ilo window's page didn't draw"
send click 250 300
send type ada
expect "^browser: title $moved live ada playing [1-9][0-9]*\$" \
  "the Little ilo window's page didn't take the typing and play its music"
../tools/window-screenshot.sh "$pid" "$out/little.png" all || fail "no window to capture"

send click $((ui_width - 18)) 23
expect "^browser: command bar lists spaces $home\$" "the chevron didn't list the user's Space $home"
expect '^browser: command bar shown$' "the chevron didn't open the Spaces menu"
refocus
send key down
refocus
set -- $(grep '^browser: command bar at ' "$log" | tail -1 | cut -d' ' -f5-)
menu_left=$((ui_width - 248))
[ "$1" = "$menu_left" ] && [ "$3" = 240 ] && awk -v top="$2" 'BEGIN { exit !(top >= 43 && top <= 44) }' ||
  fail "the Spaces menu is at $*, not at $menu_left 43 to 44 and 240 wide in its ${content} UI"
../tools/window-screenshot.sh "$pid" "$out/little-spaces.png" all || fail "no window to capture"
send key escape
expect '^browser: command bar hidden$' "escape didn't close the Spaces menu"
none_since "^browser: little window $little put " || fail "escape in the Spaces menu moved the page"

bar_command toggle-developer-mode "Turn off Developer Mode for this site\$" "developer mode"
expect "^browser: page $moved developer mode 0\$" \
  "the command bar in the Little ilo window didn't turn Developer Mode off"
before=$(sed -n "s/^browser: title $moved live ada playing \([0-9]*\)\$/\1/p" "$log" | tail -1)
send key o cmd
expect '^browser: command open-in-main-window via ' "⌘O didn't run Open in Main Window"
expect "^browser: little window $little put $moved in window $main space $home\$" \
  "⌘O didn't move the page to the main window"
expect "^browser: window closed $little\$" "⌘O didn't close the Little ilo window"
expect "^browser: window $main shows $moved\$" "the main window doesn't show the page ⌘O moved"
expect "^browser: today $moved $a\$" "the moved page isn't at the top of Today: \"$(today)\""
for _ in $(seq 100); do
  now=$(sed -n "s/^browser: title $moved live ada playing \([0-9]*\)\$/\1/p" "$log" | tail -1)
  [ "${now:-0}" -ge $((before + 3)) ] && break
  sleep 0.1
done
[ "${now:-0}" -ge $((before + 3)) ] ||
  fail "the moved page's music didn't play on with its text kept: $(grep "^browser: title $moved " "$log" | tail -1)"
none_since "^browser: title $moved live ada paused " || fail "the move paused the page's music"
[ "$(grep -c "^browser: loaded $moved " "$log")" = 1 ] || fail "the move reloaded the page"
[ "$(grep '^browser: url field ' "$log" | tail -1)" = "browser: url field 127.0.0.1" ] ||
  fail "the moved page's URL field in the main window isn't the host, as out of Developer Mode: $(grep '^browser: url field ' "$log" | tail -1)"
none_since "^browser: page $moved developer mode 1\$" ||
  fail "the moved page went back into Developer Mode"
none_since "^browser: developer outline $moved at " || fail "the moved page's row has the Developer Mode outline"
send window 1
../tools/window-screenshot.sh "$pid" "$out/little-moved.png" || fail "no window to capture"
bar_command toggle-developer-mode "Turn on Developer Mode for this site\$" "developer mode"
expect "^browser: page $moved developer mode 1\$" "the command bar didn't turn Developer Mode on again"
send key w cmd
expect "^browser: tab $moved closed\$" "⌘W didn't close the moved page in the main window"

send layout
frame=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout' |
  grep -o 'WebContentsViewCocoa [0-9,]*' | head -1 | cut -d' ' -f2)
x=${frame%%,*}
y=${frame#*,}
rest_on_link() {
  send move $((x + 20)) $((y + 20))
  expect '^browser: link target window shown$' "the pointer resting on the page's link showed no bubble"
}
send click $page_point
rest_on_link
record little-click-open 2
send click $((x + 20)) $((y + 20)) alt cmd
expect "^browser: link ${site}notes.txt in little window [0-9]* from $main profile [0-9]*\$" \
  "⌥⌘-click on a link didn't open it in a Little ilo window"
little=$(opened)
grew "the Little ilo window a ⌥⌘-click opened" "-\{0,1\}[0-9.]* -\{0,1\}[0-9.]*"
recorded
expect "^browser: loaded [0-9]* ${site}notes.txt\$" "the link didn't load in the Little ilo window"
none_since "^browser: splits $a+" || fail "⌥⌘-click on a link opened it beside the page too"
send window 3
../tools/window-screenshot.sh "$pid" "$out/little-link.png" all || fail "no window to capture"
send resize 760 520
send order
closed_size=$(grep '^browser: frame window 3 ' "$log" | tail -1 | cut -d' ' -f7-)
[ -n "$closed_size" ] || fail "the driver didn't give the Little ilo window's frame"
send key w cmd
expect '^browser: command close-tab via ' "⌘W didn't run in the Little ilo window"
expect "^browser: window closed $little\$" "⌘W didn't close the Little ilo window"
send window 1 behind
for _ in $(seq 20); do
  send order
  case "$(grep '^browser: order ' "$log" | tail -1)" in *", key window 1") break ;; esac
  sleep 0.1
done
case "$(grep '^browser: order ' "$log" | tail -1)" in
  *", key window 1") ;;
  *) fail "closing the Little ilo window didn't give the main window behind it the keyboard: $(grep '^browser: order ' "$log" | tail -1)" ;;
esac
send window 1

send key n cmd alt
expect "^browser: little window opened [0-9]* profile [0-9]* home $home\$" \
  "⌥⌘N didn't open a second Little ilo window"
little=$(opened)
expect "^browser: window $little frame -\{0,1\}[0-9]* -\{0,1\}[0-9]* $closed_size\$" \
  "the Little ilo window didn't open at the last one's size: $(grep "^browser: window $little frame" "$log")"
send window 4
send key l cmd
expect '^browser: command bar shown$' "⌘L didn't open the second Little ilo window's command bar"
send insert "$site"
send key return
expect "^browser: window $little shows [0-9]*\$" "the second Little ilo window didn't show its page"
page=$(sed -n "s|^browser: window $little shows \([0-9]*\)\$|\1|p" "$log" | tail -1)
expect "^browser: title $page ready\$" "the second Little ilo window's page didn't draw"
send layout
layout=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout')
content=$(echo "$layout" | grep -o 'content [0-9]*x[0-9]*' | cut -d' ' -f2)
frame=$(echo "$layout" | grep -o 'WebContentsViewCocoa [0-9,]* [0-9]*x[0-9]*' | head -1)
origin=$(echo "$frame" | cut -d' ' -f2)
size=$(echo "$frame" | cut -d' ' -f3)
x=${origin%%,*}
top=$((${content#*x} - ${origin#*,} - ${size#*x}))
send click $((x + 20)) $((top + 20)) cmd
expect "^browser: tab [0-9]* opened by $page in the background\$" \
  "a ⌘-click on the Little ilo window's link didn't open a tab"
behind=$(grep "^browser: tab [0-9]* opened by $page" "$log" | tail -1 | cut -d' ' -f3)
expect "^browser: little window $little put $behind in space $home\$" \
  "the tab the Little ilo window's page opened didn't go to its Space"
expect "^browser: today $behind $a\$" \
  "the tab opened behind isn't at the top of Today: \"$(today)\""
none_since "^browser: window $little shows $behind\$" ||
  fail "the Little ilo window showed the tab its page opened behind"
send click 450 340
send key escape
expect '^browser: little window closed by escape$' "an unused escape didn't close Little ilo"
expect "^browser: window closed $little\$" "the escape didn't close the Little ilo window"
none_since "^browser: tab $behind closed\$" ||
  fail "the tab the Little ilo window's page opened behind closed with the window"
send window 1

if [ "$(uname)" = Darwin ]; then
  send fullscreen
  expect '^browser: window entered full screen$' "the main window didn't go full screen"
  send key n cmd alt
  expect "^browser: little window opened [0-9]* profile [0-9]* home $home\$" \
    "⌥⌘N in full screen didn't open a Little ilo window"
  little=$(opened)
  expect '^browser: little window over full screen$' \
    "the Little ilo window didn't open over the full-screen window"
  send window 5
  ../tools/window-screenshot.sh "$pid" "$out/little-full-screen.png" all || fail "no window to capture"
  send key w cmd
  expect "^browser: window closed $little\$" "⌘W didn't close the Little ilo window over full screen"
  send window 1
  send fullscreen
  expect '^browser: window left full screen$' "the main window didn't leave full screen"
else
  echo "skip: ⌥⌘N over a window in full screen: only on the Mac is full screen a desktop of its own, which the Little ilo window has to open on."
fi

if [ "$(uname)" = Darwin ]; then
  dock_menu() { grep '^browser: dock menu ' "$log" | tail -1 | cut -d' ' -f4-; }
  dock_window() {
    send dock "$1"
    expect "^browser: command $2 via dock\$" "the Dock's $1 didn't run File's"
    expect "^browser: $3 opened [0-9]" "the Dock's $1 didn't open a window"
    docked=$(sed -n "s/^browser: $3 opened \([0-9]*\).*/\1/p" "$log" | tail -1)
    for _ in $(seq 30); do
      logged '^browser: command bar shown$' && { send key escape; break; }
      sleep 0.1
    done
    send window "$(grep -c '^browser: window opened ' "$log")"
    send key w cmd shift
    expect "^browser: window closed $docked\$" "⇧⌘W didn't close the window the Dock's $1 opened"
    send window 1
  }
  send dock
  expect '^browser: dock menu \(.*, \)\{0,1\}New Window, New Private Window, New Little Window\(, .*\)\{0,1\}$' \
    "the Dock menu doesn't have ilo's New Window, New Private Window and New Little Window: \"$(dock_menu)\""
  [ "$(dock_menu | grep -o 'New Window' | wc -l | tr -d ' ')" = 1 ] ||
    fail "the Dock menu kept the engine's New Window beside ilo's: \"$(dock_menu)\""
  dock_window "New Window" new-window "window"
  dock_window "New Private Window" new-private-window "private window"
  case "$(dock_menu)" in *"All Little "*) fail "the Dock menu offers Show or Hide All with none open" ;; esac
  send dock New Little Window
  expect '^browser: dock opened little window [0-9]*$' "the Dock's New Little Window didn't open one"
  little=$(opened)
  expect "^browser: little window opened $little profile [0-9]* home $home\$" \
    "the Dock's Little ilo window isn't for Space $home"
  send dock
  expect '^browser: dock menu .*New Little Window, Hide All Little Windows' \
    "the Dock menu doesn't offer Hide All with one open: \"$(dock_menu)\""
  send dock Hide All Little Windows
  expect "^browser: dock hid little windows $little\$" "Hide All Little Windows didn't hide it"
  send dock
  expect '^browser: dock menu .*New Little Window, Show All Little Windows' \
    "the Dock menu doesn't offer Show All with all hidden: \"$(dock_menu)\""
  send dock Show All Little Windows
  expect "^browser: dock showed little windows $little\$" "Show All Little Windows didn't show it"
  expect "^browser: key window $little\$" "Show All didn't put the Little ilo window in front"
  send window "$(grep -c '^browser: window opened ' "$log")"
  ../tools/window-screenshot.sh "$pid" "$out/little-dock.png" all || fail "no window to capture"
  little_window=$(grep -c '^browser: window opened ' "$log")
  desktop_shows() {
    for _ in $(seq 50); do
      send desktop
      shown="$(grep '^browser: desktop shown' "$log" | tail -1 | sed 's/^browser: desktop shown//') "
      missing=
      for each in $1; do case "$shown" in *" window $each "*) ;; *) missing=1 ;; esac; done
      for each in $2; do case "$shown" in *" window $each "*) missing=1 ;; esac; done
      [ -z "$missing" ] && return 0
      sleep 0.1
    done
    return 1
  }
  send window 1
  send fullscreen
  expect '^browser: window entered full screen$' "the main window didn't go full screen"
  desktop_shows 1 "$little_window" ||
    fail "the full-screen desktop didn't show the main window alone:$shown"
  send dock Hide All Little Windows
  expect "^browser: dock hid little windows $little\$" "Hide All didn't hide it over full screen"
  send dock Show All Little Windows
  expect "^browser: dock showed little windows $little\$" "Show All didn't show it over full screen"
  desktop_shows "1 $little_window" ||
    fail "Show All didn't bring the Little ilo window over the full-screen window:$shown"
  send window "$little_window"
  ../tools/window-screenshot.sh "$pid" "$out/little-brought-back.png" all || fail "no window to capture"
  send window 1
  send fullscreen
  expect '^browser: window left full screen$' "the main window didn't leave full screen"
  send window "$little_window"
  send key w cmd
  expect "^browser: window closed $little\$" "⌘W didn't close the Dock's Little ilo window"
  send window 1
else
  echo "skip: the Dock's menu: the Dock is the Mac's."
fi

if [ "$(uname)" = Darwin ] || windows; then
  place="menu bar"
  ! windows || place="notification area"
  send statusitem
  expect '^browser: status item none$' "the menu bar has Little ilo's button before it was turned on"
  send menu Settings…
  expect '^browser: settings shown ' "Settings… didn't show Settings"
  settings_drew
  if ! grep -E '^browser: settings (shown|tab) ' "$log" | tail -1 | grep -q ' General$'; then
    send clickkey $(drawn "toolbar General")
    expect '^browser: settings tab General$' "a click on General didn't show its section"
    settings_drew General
  fi
  in_sight "switch little in the menu bar" '^browser: settings drew General$' ||
    fail "Settings didn't draw Show in the $place's switch"
  send clickkey $at
  expect '^browser: little in the menu bar on$' "a click on the menu bar switch didn't turn it on"
  send statusitem
  expect '^browser: status item shown$' "turning the switch on didn't put the button in the $place"
  if [ "$(uname)" = Darwin ]; then
    send statusitem capture "$out/little-menu-bar.png"
    expect '^browser: status item captured ' "the menu bar's button didn't draw itself to capture"
  elif [ -n "${GITHUB_ACTIONS:-}" ]; then
    tries=0
    until send statusitem place
      placed=$(grep '^browser: status item ' "$log" | tail -1)
      [ "${placed#browser: status item at }" != "$placed" ] || [ $tries -ge 50 ]; do
      tries=$((tries + 1))
    done
    set -- $(echo "${placed#browser: status item at }" | sed 's/[^-0-9 ]//g')
    [ "${placed#browser: status item at }" != "$placed" ] && [ $# = 8 ] ||
      fail "Explorer didn't place the notification area's icon: $placed"
    { [ "$1" -ge "$5" ] && [ "$2" -ge "$6" ] && [ "$3" -le "$7" ] && [ "$4" -le "$8" ]; } ||
      fail "Explorer drew the icon outside the notification area, in its overflow: $placed"
    screen_png "$5" "$6" "$7" "$8" "$out/little-notification-area.png" ||
      fail "PowerShell didn't copy the notification area off the screen"
  fi
  send statusitem click
  expect "^browser: $place opened little window [0-9]*\$" "the $place's button didn't open a Little ilo window"
  little=$(opened)
  expect "^browser: little window opened $little profile [0-9]* home $home\$" \
    "the $place's Little ilo window isn't for Space $home"
  send key w cmd
  expect "^browser: window closed $little\$" "the $place's Little ilo window didn't come to the front: ⌘W didn't close it"
  send menu Settings…
  expect '^browser: settings shown General$' "Settings… didn't show General again"
  settings_drew General
  in_sight "switch little in the menu bar" '^browser: settings drew General$' ||
    fail "Settings didn't draw Show in the $place's switch again"
  send clickkey $at
  expect '^browser: little in the menu bar off$' "a click on the menu bar switch didn't turn it off"
  send statusitem
  expect '^browser: status item none$' "turning the switch off left the button in the $place"
  settings_close
  post clickkey $close
  expect '^browser: settings hidden$' "the close button didn't hide Settings"
  send window 1
else
  echo "skip: Little ilo's button in the menu bar or the notification area: Linux's host makes none yet."
fi

if windows; then
  await '^browser: jump list task New Little [^ ]* Window: --new-little-window$' ||
    fail "the jump list didn't get New Little Window: $(grep '^browser: jump list' "$log" | tail -1)"
  if engine_has ../core/main_delegate.cc; then
    send window 1
    ("$browser" --new-little-window < /dev/null) >> "$out/little-launch.log" 2>&1 ||
      fail "the jump list's command didn't reach the browser"
    expect_late '^browser: command line opened little window [0-9]*$' \
      "the jump list's command didn't open a Little ilo window"
    little=$(opened)
    expect "^browser: little window opened $little profile [0-9]* home $home\$" \
      "the jump list's Little ilo window isn't for Space $home"
    send window "$(grep -c '^browser: window opened ' "$log")"
    send key w cmd
    expect "^browser: window closed $little\$" "⌘W didn't close the jump list's Little ilo window"
    send window 1
  else
    echo "skip: the jump list's command opening Little ilo: the engine's core predates the switch (core/main_delegate.cc), until an engine is built with it."
  fi
fi

send window 1
send click $(row 0)
expect '^browser: selected [0-9][0-9]*' "a click on the first Today row didn't show its tab"
shown=$(grep '^browser: selected ' "$log" | tail -1 | cut -d' ' -f3)
await "^browser: loaded $shown " || fail "the first Today tab's page, opened behind, didn't load"
send click $(row 0) alt cmd
expect '^browser: command little via sidebar [0-9][0-9]*$' "⌥⌘-click on a Today tab's row didn't reach the sidebar"
taken=$(grep '^browser: command little via sidebar ' "$log" | tail -1 | cut -d' ' -f6)
expect "^browser: little window opened [0-9]* profile [0-9]* home $home\$" \
  "⌥⌘-click on a Today tab's row didn't open a Little ilo window for Space $home"
little=$(opened)
expect "^browser: little window $little took $taken from window $main\$" \
  "the Little ilo window didn't take the tab: $(grep "^browser: little window $little " "$log" | tail -1)"
expect "^browser: window $little shows $taken\$" "the Little ilo window doesn't show the tab's page"
none_since "^browser: loaded $taken " || fail "the tab's page loaded again instead of moving live"
none_since "^browser: splits [0-9]" || fail "⌥⌘-click on a Today tab's row opened a split view too"

send key w cmd
expect "^browser: window closed $little\$" "the Little ilo window holding the tab didn't come to the front: ⌘W didn't close it"
expect '^browser: archive [1-9][0-9]* tabs$' "closing the Little ilo window didn't archive its tab"
send window 1
send key t cmd shift
expect "^browser: little window opened [0-9]* profile [0-9]* home $home\$" \
  "⇧⌘T didn't open a Little ilo window for Space $home"
little=$(opened)
expect "^browser: little window $little reopened [0-9]* as [0-9]*\$" \
  "⇧⌘T didn't reopen the Little ilo window's tab in it: $(grep "^browser: little window $little " "$log" | tail -1)"
send key w cmd
expect "^browser: window closed $little\$" "the reopened Little ilo window didn't come to the front: ⌘W didn't close it"
send window 1

send key l cmd shift
expect '^browser: library shown$' "⇧⌘L didn't open the Library"
post click 613 26
expect "^browser: menu shown $(cased 'All (checked), Closed Tabs, Little Window, Visited')\$" \
  "a click on the archive's Filter didn't show its menu"
send choose "$(cased 'Little Window')"
expect '^browser: archive filter little$' "choosing Little ilo didn't filter the archive"
../tools/window-screenshot.sh "$pid" "$out/little-archive.png" || fail "no window to capture"
send key l cmd shift
expect '^browser: library hidden$' "⇧⌘L didn't close the Library"

send window 1
send key n cmd alt
expect "^browser: little window opened [0-9]* profile [0-9]* home $home\$" \
  "⌥⌘N didn't open a Little ilo window for Space $home"
look=$(opened)
expect "^browser: window opened $look\$" "the Little ilo window didn't open"
look_window=$(grep -c '^browser: window opened ' "$log")
send window "$look_window"
send key l cmd
expect '^browser: command bar shown$' "⌘L didn't open the command bar in the Little ilo window"
send insert "${site}autofocus.html"
send key return
expect "^browser: title [0-9]* ready\$" "the autofocus page didn't draw in the Little ilo window"
long="a title as long as this one, which runs on past the end of the bar however wide the window is, ends in an ellipsis rather than in the middle of a word"
send click 40 70
send insert "$long"
expect "^browser: title [0-9]* value $long\$" "the autofocus page didn't take the typed title"
look_theme() {
  send window 1
  post rightclick 100 112
  expect "^browser: menu shown $(cased "Change Space Icon…, Rename Space…, $colors")" \
    "the Space's menu didn't offer its theme"
  send choose "$(cased 'Edit Theme Color…')"
  expect '^browser: theme picker shown$' "Edit Theme Color… didn't show the theme picker"
  expect '^browser: theme picker drawn$' "the theme picker didn't draw itself on screen"
  refocus
}
look_theme
send clickkey $(panel_at palette 2)
expect '^browser: colored space [0-9]* [0-9a-f]*$' "the blue palette didn't colour the Space"
refocus
send clickkey $(panel_at look light)
expect "^browser: little window for $home looks .*appearance=light" \
  "the Little ilo window didn't take its Space's light theme"
send key escape
expect '^browser: theme picker hidden$' "escape didn't close the theme picker"
send window "$look_window"
../tools/window-screenshot.sh "$pid" "$out/little-light.png" all || fail "no window to capture"
look_theme
send clickkey $(panel_at look dark)
expect "^browser: little window for $home looks .*appearance=dark" \
  "the Little ilo window didn't take its Space's dark theme"
send key escape
expect '^browser: theme picker hidden$' "escape didn't close the theme picker"
send window "$look_window"
../tools/window-screenshot.sh "$pid" "$out/little-dark.png" all || fail "no window to capture"

send window 1
send order
main_frame=$(grep '^browser: frame window 1 ' "$log" | tail -1 | cut -d' ' -f5-)
if [ "$(uname)" = Darwin ]; then
  clang -fobjc-arc -framework Cocoa -o "$out/cover" check/cover.m 2> "$out/cover-build.log" ||
    fail "check/cover.m didn't build: $(cat "$out/cover-build.log")"
fi
stack() { grep '^browser: stack ' "$log" | tail -1 | cut -c16-; }
covered() {
  send window 1 behind
  send stack
  case "$(stack)" in "other "*cover*) return 0 ;; esac
  return 1
}
await_cover() {
  for _ in $(seq 50); do
    send window 1 behind
    send stack
    case "$(stack)" in *"other cover"*) return 0 ;; esac
    sleep 0.1
  done
  fail "$1: $(stack)"
}
await_active() {
  for _ in $(seq 50); do
    send state
    [ "$active" = "$1" ] && return 0
    sleep 0.1
  done
  fail "$2"
}
cover_main() {
  rm -f "$out/cover-front"
  case "$(uname)" in
    Darwin)
      # shellcheck disable=SC2086
      "$out/cover" "$pid" $main_frame < /dev/null > "$out/cover.log" 2>&1 &
      helper=$!
      ;;
    Linux)
      # shellcheck disable=SC2086
      set -- $main_frame
      DISPLAY=${DISPLAY:-${BROWSER_XWAYLAND:-}} \
        display -title cover -geometry "$3x$4+$1+$2" -size "$3x$4" xc:'#406080' \
        > "$out/cover.log" 2>&1 &
      helper=$!
      ;;
    *)
      python3 -I -u check/app-windows.py cover "$(cat "/proc/$pid/winpid")" behind \
        "$out/cover-front" > "$out/cover.log" 2>&1 &
      helper=$!
      ;;
  esac
}
uncover() {
  case "$(uname)" in
    Darwin | Linux) kill "$helper" 2> /dev/null || true ;;
    *) touch "$out/cover-front" ;;
  esac
  for _ in $(seq 50); do
    kill -0 "$helper" 2> /dev/null || break
    sleep 0.1
  done
  kill -9 "$helper" 2> /dev/null || true
  wait "$helper" 2> /dev/null || true
  helper=
  await_active 1 "ilo didn't become the active app again once the other app's window went"
  send window 1
}
give_way() {
  send key n cmd alt
  expect "^browser: little window opened [0-9]* profile [0-9]* home $home\$" \
    "⌥⌘N didn't open a Little ilo window over the other app's ($1)"
  little=$(opened)
  expect "^browser: window opened $little\$" "the Little ilo window didn't open ($1)"
  number=$(grep -c '^browser: window opened ' "$log")
  send window "$number"
  if [ "$2" = escape ]; then
    send key l cmd
    expect '^browser: command bar shown$' "⌘L didn't open the Little ilo window's command bar ($1)"
    send insert "$site"
    send key return
    expect "^browser: window $little shows [0-9]*\$" "the Little ilo window didn't show its page ($1)"
    page=$(sed -n "s|^browser: window $little shows \([0-9]*\)\$|\1|p" "$log" | tail -1)
    expect "^browser: title $page ready\$" "the Little ilo window's page didn't draw ($1)"
  fi
  cover_main
  await_cover "the other app's window didn't open in front of the main window ($1)"
  case "$(uname)" in Darwin | Linux) send window "$number" ;; esac
  send window "$number" behind
  send stack
  [ "$(stack)" = driven ] ||
    fail "the Little ilo window isn't in front of the other app's ($1): $(stack)"
  send window 1 behind
  send stack
  case "$(stack)" in
    "window $number, other "*cover*) ;;
    *) fail "the other app's window isn't between the Little ilo window and the main window ($1): $(stack)" ;;
  esac
  send window "$number" behind
  ../tools/window-screenshot.sh "$pid" "$out/little-over-other-app.png" all ||
    fail "no window to capture"
  if [ "$2" = escape ]; then
    send click 450 340
    send key escape
    expect '^browser: little window closed by escape$' "an unused escape didn't close Little ilo over the other app's window"
  else
    send key w cmd
  fi
  expect "^browser: window closed $little\$" "$1 didn't close the Little ilo window over the other app's"
  [ "$(uname)" = Linux ] || expect '^browser: little window gave way to cover$' \
    "the Little ilo window didn't give way to the other app's window behind it ($1)"
  covered || fail "closing the Little ilo window by $1 put a window of ilo's in front of the other app's: $(stack)"
  await_active 0 "closing the Little ilo window by $1 left ilo the active app, not the other app"
  ../tools/window-screenshot.sh "$pid" "$out/little-gave-way-$2.png" all || fail "no window to capture"
  uncover
}
give_way ⌘W w
give_way escape escape

exec 3>&-
quit

log="$out/little-unused.log"
step=0
BROWSER_DRIVE=1 BROWSER_URL="$site" "$browser" --archive-little-after=4 < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: window opened [0-9]' || fail "the app didn't say which window opened"
send key n cmd alt
expect "^browser: little window opened [0-9]* profile [0-9]* home [0-9]*\$" \
  "⌥⌘N didn't open a Little ilo window"
unused=$(opened)
expect "^browser: window opened $unused\$" "the Little ilo window didn't open"
send window 2
if [ "$active" = 1 ]; then
  send key l cmd
  expect '^browser: command bar shown$' "⌘L didn't open the command bar in the Little ilo window"
  send insert "${site}notes.txt"
  send key return
  expect "^browser: loaded [0-9]* ${site}notes.txt\$" \
    "the command bar's URL didn't load in the Little ilo window"
  archived=$(grep -c '^browser: archive [0-9]* tabs$' "$log")
  # Past its time while it's the active window, it stays.
  sleep 5
  grep -q "^browser: window closed $unused\$" "$log" &&
    fail "the Little ilo window closed while it was the active window"
  send window 1
  left=$(date +%s)
  await "^browser: window closed $unused\$" ||
    fail "the Little ilo window, unused for its 4 s, didn't close"
  [ $(($(date +%s) - left)) -ge 3 ] ||
    fail "the Little ilo window closed sooner than 4 s after the main window took over"
  for _ in $(seq 100); do
    [ "$(grep -c '^browser: archive [0-9]* tabs$' "$log")" -gt "$archived" ] && break
    sleep 0.1
  done
  [ "$(grep -c '^browser: archive [0-9]* tabs$' "$log")" -gt "$archived" ] ||
    fail "the Little ilo window that closed unused didn't archive its tab"
else
  echo "skip: the unused Little ilo window. Browser wasn't the active app."
fi
send window 1
send menu Settings…
expect '^browser: settings shown ' "Settings… didn't show Settings"
settings_drew
if ! grep -E '^browser: settings (shown|tab) ' "$log" | tail -1 | grep -q ' General$'; then
  send clickkey $(drawn "toolbar General")
  settings_drew General
fi
in_sight "switch little windows" '^browser: settings drew General$' ||
  fail "Settings didn't draw Little ilo's switch"
send clickkey $at
expect '^browser: little windows off$' "a click on Little ilo's switch didn't turn it off"
../tools/window-screenshot.sh "$pid" "$out/little-off.png" || fail "no window to capture"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
send key l cmd
expect '^browser: command bar shown$' "⌘L didn't open the command bar"
send insert "$site"
send key return
expect '^browser: title [0-9]* ready$' "the test page didn't draw again"
off_from=$((step + 1))
send key n cmd alt
send layout
frame=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout' |
  grep -o 'WebContentsViewCocoa [0-9,]*' | head -1 | cut -d' ' -f2)
x=${frame%%,*}
y=${frame#*,}
send click $page_point
rest_on_link
send click $((x + 20)) $((y + 20)) alt cmd
expect '^browser: tab [0-9]* opened by [0-9]* in the background$' \
  "with Little ilo off, ⌥⌘-click on a link didn't open it behind"
printf '%s' '<title>loading</title><script src="painted.js"></script>
<body style="margin:0;height:100vh">
<a id=l href="notes.txt" style="position:fixed;left:0;top:0;width:40px;height:40px"></a>
<script>
let entered = 0, rest;
l.addEventListener("mouseenter", () => {
  entered++;
  clearTimeout(rest);
  document.title = "on " + entered;
});
l.addEventListener("mouseleave", () => {
  clearTimeout(rest);
  rest = setTimeout(() => document.title = "rested " + entered, 600);
});
painted(() => document.title = "held ready");
</script>' > "$out/site/little-held.html"
send key l cmd
expect '^browser: command bar shown$' "⌘L didn't open the command bar for the held press's page"
send insert "${site}little-held.html"
send key return
expect '^browser: title [0-9]* held ready$' "the held press's page didn't draw"
send click $page_point
send move $((x + 20)) $((y + 20))
await '^browser: title [0-9]* on 1$' ||
  fail "the held press's page didn't say the pointer reached its link"
send move $page_point
await '^browser: title [0-9]* rested 1$' ||
  fail "the held press's page didn't say the pointer had left its link 600 ms before"
for try in 1 2 3 4 5 6 7 8; do
  send press $((x + 20)) $((y + 20)) alt cmd
  real=0
  logged '^browser: drive: real press' && real=1
  [ $real = 0 ] || expect '^browser: link target waits for the release$' \
    "press $try: the plate didn't come due while ⌥⌘ and the button were down on the link"
  send release $((x + 20)) $((y + 20)) alt cmd
  expect '^browser: tab [0-9]* opened by [0-9]* in the background$' \
    "press $try: ⌥⌘ and the press as the pointer came onto a link, held past the plate's delay, opened nothing behind"
  [ $real = 0 ] || expect '^browser: link target window shown$' \
    "press $try: the plate didn't show at the release with the pointer still on the link"
  send move $page_point
  await "^browser: title [0-9]* rested $((try + 1))\$" ||
    fail "press $try: the held press's page didn't say the pointer had left its link 600 ms before"
done
! sed -n "/^browser: drive $off_from: /,\$p" "$log" | grep -q '^browser: little window opened ' ||
  fail "with Little ilo off, ⌥⌘N or ⌥⌘-click opened a Little ilo window"
send menu Settings…
expect '^browser: settings shown General$' "Settings… didn't show General again"
settings_drew General
in_sight "switch little windows" '^browser: settings drew General$' ||
  fail "Settings didn't draw Little ilo's switch"
send clickkey $at
expect '^browser: little windows on$' "a click on Little ilo's switch didn't turn it on again"
send key w cmd
exec 3>&-
quit

log="$out/little-page.log"
step=0
BROWSER_DRIVE=1 BROWSER_URL="$site" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: window opened [0-9]' || fail "the app didn't say which window opened"

printf '<title>loading</title><p style="font:16px system-ui">A video</p>
<script>requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
addEventListener("keydown", e => e.key == "f" && document.documentElement.requestFullscreen());
document.addEventListener("fullscreenchange",
  () => document.title = "fullscreen " + (document.fullscreenElement ? 1 : 0));
</script>' > "$out/site/little-video.html"
printf '<title>loading</title><p style="font:16px system-ui">Continue with Example ID</p>
<script>requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
addEventListener("click", () => open("little-signin.html", "signin", "width=480,height=560"));
</script>' > "$out/site/little-opener.html"
printf '<title>loading</title>
<input id="email" autofocus style="position:absolute;inset:0;width:100%%;font:16px system-ui">
<script>requestAnimationFrame(() => setTimeout(() => document.title = "signin ready"));
email.addEventListener("input", () => document.title = "typed " + email.value);
email.addEventListener("keydown", e => e.key == "Enter" && setTimeout(() => close(), 300));
</script>' > "$out/site/little-signin.html"
if [ "$active" = 1 ]; then
  send window 1
  send key n cmd alt
  expect "^browser: little window opened [0-9]* profile [0-9]* home [0-9]*\$" \
    "⌥⌘N didn't open a Little ilo window for the video"
  video_window=$(opened)
  expect "^browser: window opened $video_window\$" "the video's Little ilo window didn't open"
  send window "$(grep -c '^browser: window opened ' "$log")"
  send key l cmd
  expect '^browser: command bar shown$' "⌘L didn't open the command bar in the Little ilo window"
  send insert "${site}little-video.html"
  send key return
  expect '^browser: title [0-9]* ready$' "the video's page didn't draw"
  video=$(grep '^browser: title [0-9]* ready$' "$log" | tail -1 | cut -d' ' -f3)
  send click $page_point
  send key f
  expect "^browser: title $video fullscreen 1\$" "the page in Little ilo didn't go full screen"
  expect '^browser: page entered full screen$' "the app didn't hear the page went full screen"
  expect '^browser: window entered full screen$' "the Little ilo window didn't take the page full screen"
  ../tools/window-screenshot.sh "$pid" "$out/little-page-fullscreen.png" all || fail "no window to capture"
  grep -q "^browser: little window $video_window put $video " "$log" &&
    fail "the page left its Little ilo window to go full screen"
  send key escape
  expect "^browser: title $video fullscreen 0\$" "escape didn't take the page out of full screen"
  expect '^browser: window left full screen$' "the Little ilo window didn't leave full screen"
  none_since "^browser: window closed $video_window\$" ||
    fail "the escape that left full screen closed the Little ilo window too"
  send key w cmd
  expect "^browser: window closed $video_window\$" "⌘W didn't close the video's Little ilo window"
  send window 1
  send key n cmd alt
  expect "^browser: little window opened [0-9]* profile [0-9]* home [0-9]*\$" \
    "⌥⌘N didn't open a Little ilo window for the sign-in"
  opener=$(opened)
  expect "^browser: window opened $opener\$" "the sign-in's Little ilo window didn't open"
  send window "$(grep -c '^browser: window opened ' "$log")"
  send key l cmd
  expect '^browser: command bar shown$' "⌘L didn't open the command bar in the Little ilo window"
  send insert "${site}little-opener.html"
  send key return
  expect '^browser: title [0-9]* ready$' "the sign-in's opener didn't draw"
  send click $page_point
  expect "^browser: tab [0-9]* popup of [0-9]* in window $opener asks 480 560\$" \
    "the opener's window.open() didn't tell the app of a pop-up of 480 by 560"
  popup_tab=$(sed -n 's/^browser: tab \([0-9]*\) popup of .*/\1/p' "$log" | tail -1)
  expect "^browser: little window $opener popup $popup_tab in window [0-9]* at " \
    "the pop-up didn't open in a window of its own: $(grep "^browser: little window $opener " "$log" | tail -1)"
  popped=$(sed -n "s/^browser: little window $opener popup $popup_tab in window \([0-9]*\) at \(.*\)\$/\1 \2/p" "$log" | tail -1)
  set -- $popped
  popup_window=$1
  inset=$(token shell card-inset)
  popup_size="$((480 + 2 * inset)) $((560 + $(token shell little-bar) + inset))"
  [ "$4 $5" = "$popup_size" ] ||
    fail "the pop-up's window is $4 by $5, not $popup_size: its page's 480 by 560 under its bar"
  expect "^browser: title $popup_tab signin ready\$" "the sign-in pop-up didn't draw"
  ../tools/window-screenshot.sh "$pid" "$out/little-popup.png" all || fail "no window to capture"
  send window "$(grep -c '^browser: window opened ' "$log")"
  send click 250 300
  send type ada
  expect "^browser: title $popup_tab typed ada\$" "the pop-up's field didn't take the typing"
  send key return
  expect "^browser: window closed $popup_window\$" "the pop-up's window didn't close with its page"
  expect "^browser: little window $opener has the keyboard back from $popup_window\$" \
    "the Little ilo window didn't get the keyboard back from its pop-up"
  expect "^browser: \(key window $opener\|window $opener main true\)\$" \
    "the Little ilo window isn't the key window again"
else
  echo "skip: a page's full screen in Little ilo and the Little ilo window's sign-in pop-up. Browser wasn't the active app."
fi
exec 3>&-
quit

if [ "$(uname)" = Linux ]; then
  entry=platform/linux/flatpak/app.woven.browser.desktop
  grep -q '^Actions=.*new-little-window;' "$entry" || fail "the desktop entry lists no new-little-window action"
  action=$(sed -n '/^\[Desktop Action new-little-window\]$/,/^\[/p' "$entry")
  echo "$action" | grep -qx 'Name=New Little Window' || fail "the action isn't called New Little Window"
  command=$(echo "$action" | sed -n 's/^Exec=//p')
  [ "${command%% *}" = "$(cat branding/product)" ] || fail "the action doesn't run $(cat branding/product): $command"
  arguments=${command#* }
  log="$out/little-action.log"
  step=0
  BROWSER_DRIVE=1 BROWSER_URL="$site" "$browser" $arguments < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await_load
  await '^browser: command line opened little window [0-9]*$' ||
    fail "the launcher's action, launching the browser, didn't open a Little ilo window"
  launched=$(sed -n 's/^browser: command line opened little window //p' "$log" | tail -1)
  await "^browser: little window opened $launched profile [0-9]* home [0-9]*\$" ||
    fail "the action's Little ilo window didn't open"
  if engine_has ../core/main_delegate.cc; then
    "$browser" $arguments >> "$out/little-launch.log" 2>&1 || fail "the action's command didn't reach the browser"
    for _ in $(seq 100); do
      [ "$(grep -c '^browser: command line opened little window ' "$log")" = 2 ] && break
      sleep 0.1
    done
    [ "$(grep -c '^browser: command line opened little window ' "$log")" = 2 ] ||
      fail "the launcher's action, with the browser running, didn't open a second Little ilo window"
  else
    echo "skip: the launcher's action handed to the browser running: the engine's core predates the switch (core/main_delegate.cc), until an engine is built with it."
  fi
  exec 3>&-
  quit
fi
echo "ok: ⌥⌘N opens a Little ilo window for the Space shown, ⌘L opens the command bar inside it and loads a URL in it, its chevron opens the Spaces menu under it, ⌘O moves its page to the main window live, its text, its music playing and its Developer Mode kept, and closes it, ⌥⌘-click on a link opens it in one and not beside the page, a tab a Little ilo window's page opens goes to its Space's Today and outlives it, ⌘W closes one, and so does an unused escape, each opens at the size the last closed at, the first 900 × 640, and on the Mac one grows in, from its middle for ⌥⌘N and from the pointer for a click, and opens over the main window in full screen, the Dock's menu opens one and hides and shows them all, Show All bringing one left on another desktop over the main window in full screen, and the menu bar's button opens one once Settings turns it on. ⌥⌘-click on a Today tab's row moves the tab into one, live. Closing one archives its tab, ⇧⌘T reopens it in a new one, and the Library's Filter lists Little ilo's alone. One left unused past its time, which the run makes 4 s, closes into the archive, and one that's the active window doesn't. One takes its Space's look as it changes, light and dark, and its bar ends a long title in an ellipsis. Closed by ⌘W or an unused escape over another app's window, one leaves that window in front and its app active, the main window behind it. A page in one goes full screen there, and its escape brings it back without closing the window. On Linux the desktop entry's New Little Window action opens one, launching the browser. Windows: $out/little-bar.png $out/little.png $out/little-spaces.png $out/little-moved.png $out/little-link.png $out/little-archive.png $out/little-light.png $out/little-dark.png $out/little-over-other-app.png $out/little-gave-way-w.png $out/little-gave-way-escape.png $out/little-page-fullscreen.png, on a Windows check VM $out/little-notification-area.png, and on the Mac $out/little-full-screen.png $out/little-dock.png $out/little-brought-back.png, recorded in $out/little-open.mp4 $out/little-click-open.mp4 A sign-in pop-up a page in one opens comes up as a Little ilo window of its own over it, at the size it asked, and gives the keyboard back as it closes."
