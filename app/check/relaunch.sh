# check.sh runs this at 110.

page='data:text/html,<title>relaunch</title>'
launch_at() {
  grep -m1 "^browser: $1 at " "$log" | sed 's/.* at \([0-9.]*\) ms$/\1/'
}
frame_of() {
  grep "^browser: window $1 frame " "$log" | tail -1 | cut -d' ' -f5-
}
wayland=
[ "$(uname)" != Linux ] || [ -z "${WAYLAND_DISPLAY:-}" ] || wayland=1
same_frame() {
  if [ -n "$wayland" ]; then
    [ "$(echo "$1" | cut -d' ' -f3-)" = "$(echo "$2" | cut -d' ' -f3-)" ]
  else
    [ "$1" = "$2" ]
  fi
}
space_of() {
  grep "^browser: window $1 in space " "$log" | tail -1 | cut -d' ' -f6-
}
at() {
  echo "$(($1 + screen_x)) $(($2 + screen_y)) $3 $4"
}
placement() {
  grep '^browser: placement ' "$log" | tail -1 | cut -d' ' -f3-
}
expect_placement() {
  send window "${2:-1}"
  send placement
  [ "$(placement)" = "$1" ] || fail "$3: Windows has the window $(placement), not $1"
}
await_placement() {
  wanted=${4:-$1}
  [ "$(uname)" = Linux ] && [ "$1" = maximized ] && wanted=maximized
  for _ in $(seq 50); do
    send window "$2" behind
    send placement
    case "$(placement)" in "$wanted" | "$wanted "*) return 0 ;; esac
    sleep 0.1
  done
  fail "$3: the window's placement is $(placement), not $wanted"
}
windows_opened() {
  grep '^browser: window opened ' "$log" | cut -d' ' -f4
}
launch_logged() {
  log="$1"
  step=0
  if [ -n "${2:-}" ]; then
    BROWSER_DRIVE=1 BROWSER_URL="$2" "$browser" < "$out/drive" > "$log" 2>&1 &
  else
    BROWSER_DRIVE=1 "$browser" < "$out/drive" > "$log" 2>&1 &
  fi
  pid=$!
  exec 3> "$out/drive"
}

if [ -n "${BROWSER_MUTTER:-}" ]; then
  rm -f "$saved" "$launch_frame"
  launch_logged "$out/relaunch-a.log" "$page"
  await '^browser: first frame at ' || fail "the first launch didn't draw under mutter"
  await '^browser: window opened [0-9]' || fail "the first window didn't open under mutter"
  quit_app
  exited
  [ -s "$saved" ] || fail "the first launch saved no session"
  for state in maximized fullscreen; do
    python3 -I -c '
import json, sys
with open(sys.argv[2], encoding="utf-8") as f:
    session = json.load(f)
for window in session["windows"]:
    window.pop("maximized", None)
    window.pop("fullscreen", None)
    window[sys.argv[1]] = True
with open(sys.argv[2], "w", encoding="utf-8") as f:
    json.dump(session, f)
' "$state" "$saved" || fail "the saved window couldn't be made $state"
    launch_logged "$out/relaunch-$state.log"
    await '^browser: restored in ' || fail "the relaunch with a window saved $state didn't restore the Spaces under mutter"
    await '^browser: first frame at ' || fail "the window saved $state didn't draw under mutter (#3456)"
    await '^browser: window opened [0-9]' || fail "the window saved $state didn't open under mutter (#3456)"
    [ "$state" != maximized ] || await '^browser: window maximized true$' ||
      fail "the window saved maximized came back unmaximized under mutter, which maximizes it (#3464)"
    kill -0 "$pid" 2>/dev/null || fail "the browser ended after the window saved $state drew under mutter (#3456)"
    quit_app
    exited
  done
  echo "ok: under mutter, a window saved maximized comes back maximized, and one saved full screen comes back, each reaching its first frame with the browser still running (#3464)."
  exit 0
fi

rm -f "$saved" "$launch_frame"
launch_logged "$out/relaunch-a.log" "$page"
await_load
await '^browser: window opened [0-9]' || fail "the first window didn't open"
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: relaunch. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
screen_x=0
screen_y=0
if [ "$(uname)" = Darwin ]; then
  send screen
  screen=$(grep -m1 '^browser: screen at ' "$log" | cut -d' ' -f4-)
  screen_x=${screen%% *}
  screen=${screen#* }
  screen_y=${screen%% *}
fi
send place "$(at 60 80 1000 700)"
quit_by_key
exited

launch_logged "$out/relaunch-b.log"
await '^browser: restored in ' || fail "the relaunch didn't restore the Spaces"
await '^browser: first frame at ' || fail "the restored window didn't draw"
await '^browser: window opened [0-9]' || fail "the restored window didn't open"
first=$(windows_opened | head -1)
same_frame "$(frame_of "$first")" "$(at 60 80 1000 700)" ||
  fail "the window came back at $(frame_of "$first"), not where it was at $(at 60 80 1000 700)"
one="window on screen $(launch_at 'window on screen') ms, first frame $(launch_at 'first frame') ms"

if windows; then
  expect_placement "normal $(at 60 80 1000 700)" 1 "brought back at its frame"
  send maximize
  expect_placement "maximized $(at 60 80 1000 700)" 1 "maximized"
  quit_by_key
  exited
  launch_logged "$out/relaunch-maximized.log"
  await '^browser: restored in ' || fail "the relaunch after a maximized quit didn't restore the Spaces"
  await '^browser: first frame at ' || fail "the window quit maximized didn't draw"
  expect_placement "maximized $(at 60 80 1000 700)" 1 "quit maximized, it came back otherwise (#1422)"
  grep -q "^browser: launch window frame $(at 60 80 1000 700) maximized\$" "$log" ||
    fail "the launch window opened at $(grep '^browser: launch window frame ' "$log" | cut -d' ' -f5-), not maximized from $(at 60 80 1000 700)"
  send maximize
  expect_placement "normal $(at 60 80 1000 700)" 1 "un-maximized after the relaunch"
fi

send key n cmd
expect '^browser: command new-window via ' "⌘N didn't run New Window"
expect '^browser: window opened [0-9]' "⌘N didn't open a window"
new_window_bar
second=$(windows_opened | tail -1)
send window 2
send place "$(at 320 140 900 640)"
send menu New Space…
expect '^browser: command new-space via ui$' "New Space in the menu didn't run in the second window"
expect '^browser: field Space name has the keyboard$' "New Space's name didn't have the keyboard in the second window"
send type reading
send key return
expect '^browser: create space [0-9]* reading$' "return didn't name the second window's Space"
reading=$(grep '^browser: create space [0-9]* reading$' "$log" | tail -1 | cut -d' ' -f4)
expect "^browser: renamed space $reading reading\$" "the core didn't rename the second window's Space"
[ "$(space_of "$second")" = "$(grep "^browser: added space $reading " "$log" | tail -1 | cut -d' ' -f5-)" ] ||
  fail "the second window didn't show its Space"
send key n cmd
expect '^browser: window opened [0-9]' "⌘N didn't open a third window"
new_window_bar
third=$(windows_opened | tail -1)
send window 3
send key w cmd shift
expect "^browser: window closed $third\$" "⇧⌘W didn't close the third window"
send window 1
send key n cmd shift
expect '^browser: private window opened [0-9]' "⇧⌘N didn't open a private window"
new_window_bar
send window 2
send order
expect '^browser: order window 2 window 4 window 1, key window 2$' \
  "before the quit, the windows weren't the second, the private one and the first, front to back"
quit_by_key
exited

launch_logged "$out/relaunch-c.log"
await '^browser: restored in ' || fail "the relaunch with two windows didn't restore the Spaces"
await '^browser: first frame at ' || fail "the first restored window didn't draw"
await '^browser: window [0-9]* in space Space 1$' || fail "the window behind didn't come back"
[ "$(windows_opened | wc -l)" -eq 2 ] || fail "$(windows_opened | wc -l | tr -d ' ') windows came back, not 2"
grep -q '^browser: private window opened ' "$log" && fail "the private window came back"
front=$(windows_opened | head -1)
back=$(windows_opened | tail -1)
same_frame "$(frame_of "$front")" "$(at 320 140 900 640)" ||
  fail "the window in front came back at $(frame_of "$front"), not at $(at 320 140 900 640)"
same_frame "$(frame_of "$back")" "$(at 60 80 1000 700)" ||
  fail "the window behind came back at $(frame_of "$back"), not at $(at 60 80 1000 700)"
await "^browser: window $front in space reading\$" ||
  fail "the window in front came back in $(space_of "$front"), not reading"
await "^browser: window $back in space Space 1\$" ||
  fail "the window behind came back in $(space_of "$back"), not Space 1"
await "^browser: window $back shows [1-9][0-9]*\$" || fail "the window behind came back without its page"
if [ -n "$wayland" ]; then
  echo "skip: the windows' order after the relaunch: on Wayland the window behind comes back in front (#1550)."
else
  send order
  expect '^browser: order window 1 window 2, key window 1$' \
    "the windows came back out of order, or the one in front wasn't key"
fi
if windows; then
  expect_placement "normal $(at 320 140 900 640)" 1 "the window in front brought back"
  expect_placement "normal $(at 60 80 1000 700)" 2 "the window behind brought back"
fi
../tools/window-screenshot.sh "$pid" "$out/relaunch-two.png" all || fail "no window to capture"
two="window on screen $(launch_at 'window on screen') ms, first frame $(launch_at 'first frame') ms"

behind_maximized=
if [ -z "$wayland" ] && [ "$(uname)" != Darwin ]; then
  send window 2
  send maximize
  await_placement maximized 2 "the window behind didn't maximize"
  send window 1
  quit_by_key
  exited
  launch_logged "$out/relaunch-maximized-behind.log"
  await '^browser: restored in ' || fail "the relaunch with a window maximized behind didn't restore the Spaces"
  await '^browser: first frame at ' || fail "the window in front didn't draw after the relaunch"
  await '^browser: window [0-9]* in space Space 1$' || fail "the window maximized behind didn't come back"
  [ "$(windows_opened | wc -l)" -eq 2 ] || fail "$(windows_opened | wc -l | tr -d ' ') windows came back, not 2"
  front=$(windows_opened | head -1)
  back=$(windows_opened | tail -1)
  send order
  expect '^browser: order window 1 window 2, key window 1$' \
    "the window maximized behind came back out of order, or the one in front wasn't key"
  same_frame "$(frame_of "$front")" "$(at 320 140 900 640)" ||
    fail "the window in front came back at $(frame_of "$front"), not at $(at 320 140 900 640)"
  await_placement maximized 2 "the window maximized behind came back windowed (#1454)" \
    "maximized $(at 60 80 1000 700)"
  await_placement normal 1 "the window in front came back maximized" "normal $(at 320 140 900 640)"
  send window 2
  send maximize
  await_placement normal 2 "the window behind didn't un-maximize" "normal $(at 60 80 1000 700)"
  send window 1
  behind_maximized=" A window maximized behind the one in front comes back maximized behind it, and un-maximizes to the frame it had."
fi

send window 1
send key n cmd
expect '^browser: window opened [0-9]' "⌘N didn't open a window over the two brought back"
new_window_bar
cascaded=$(windows_opened | tail -1)
read -r x y width height <<EOF
$(frame_of "$cascaded")
EOF
[ "$width $height" = "900 640" ] && { [ -n "$wayland" ] ||
  { [ "${x:-0}" -gt $((screen_x + 320)) ] && [ "${y:-0}" -gt $((screen_y + 140)) ]; }; } ||
  fail "⌘N's window opened at $(frame_of "$cascaded"), not as big as the one in front at $(at 320 140 900 640) and down and to its right"

send key n cmd shift
expect '^browser: private window opened [0-9]' "⇧⌘N didn't open a private window"
new_window_bar
send window 4
send place "$(at 500 300 700 500)"
send window 2
send key w cmd shift
expect "^browser: window closed $back\$" "⇧⌘W didn't close the window behind"
send window 3
send key w cmd shift
expect "^browser: window closed $cascaded\$" "⇧⌘W didn't close ⌘N's window"
send window 1
send place "$(at 140 100 1040 680)"
post key w cmd shift
exec 3>&-
exited

launch_logged "$out/relaunch-d.log"
await '^browser: window opened [0-9]' || fail "no window opened after the last one closed"
same_frame "$(grep -m1 '^browser: launch window frame ' "$log" | cut -d' ' -f5-)" \
  "$(at 140 100 1040 680)" ||
  fail "the launch window opened at $(grep '^browser: launch window frame ' "$log" | cut -d' ' -f5-), not where the last window closed at $(at 140 100 1040 680)"
first=$(windows_opened | head -1)
same_frame "$(frame_of "$first")" "$(at 140 100 1040 680)" ||
  fail "the window opened at $(frame_of "$first"), not where the last window closed at $(at 140 100 1040 680)"

maximized=
if windows; then
  send maximize
  expect_placement "maximized $(at 140 100 1040 680)" 1 "maximized before it closes"
  post key w cmd shift
  exited
  launch_logged "$out/relaunch-e.log"
  await '^browser: first frame at ' || fail "no window drew after the last one closed maximized"
  grep -q "^browser: launch window frame $(at 140 100 1040 680) maximized\$" "$log" ||
    fail "the launch window opened at $(grep '^browser: launch window frame ' "$log" | cut -d' ' -f5-), not maximized from $(at 140 100 1040 680)"
  expect_placement "maximized $(at 140 100 1040 680)" 1 "closed maximized, the last window came back otherwise (#1422)"
  send maximize
  expect_placement "normal $(at 140 100 1040 680)" 1 "un-maximized after it came back"
  maximized=" On Windows, the window in front maximized as the app quits or as the last window closes comes back maximized, its launch window too, and un-maximizes to the frame it had."
fi

empty=$(windows_opened | head -1)
grep -q "^browser: window $empty shows [1-9]" "$log" &&
  fail "the window opened after the last one closed showed a page, so its quit has a page's tab to keep the session: $(grep "^browser: window $empty shows " "$log" | tail -1)"
send window 1
send place "$(at 100 60 960 620)"
quit_by_key
exited
launch_logged "$out/relaunch-no-page.log"
await '^browser: restored in ' || fail "the relaunch after a quit with no page shown didn't restore the Spaces"
await '^browser: window opened [0-9]' || fail "the window quit with no page shown didn't open"
empty=$(windows_opened | head -1)
same_frame "$(frame_of "$empty")" "$(at 100 60 960 620)" ||
  fail "the window that showed no page as the app quit came back at $(frame_of "$empty"), not where it was at $(at 100 60 960 620) (#3494)"
exec 3>&-
quit

serve
asks='data:text/html,<title>asks</title><script>onkeydown = () => { onbeforeunload = e => e.preventDefault(); document.title = "armed" }</script>'
asked_late() {
  logged "browser: \(late leave question from page $asking\|close of page $asking went on\)\$" "$quit_step"
}
went_on_unseen() {
  ! logged "^browser: page $asking dialog Leave " "$quit_step" ||
    fail "the page's question showed at the quit, yet the quit went on without its answer (#4131): $(since "$quit_step" | grep -e "^browser: page $asking dialog " -e "^browser: late leave question " -e "^browser: close " | tr '\n' ' ')"
}
in_time() {
  wait_begins
  for _ in $(seq 100); do
    asked_late && return 1
    logged "$1" && return 0
    if ! kill -0 "$pid" 2>/dev/null; then
      asked_late && return 1
      logged "$1" && return 0
      ran_out "$1" "$step" exited
      fail "the app exited: $2"
    fi
    sleep 0.1
  done
  ran_out "$1" "$step"
  fail "$2"
}
quit_asking() {
  post key q cmd
  expect "^browser: dialog shown Quit $product?\$" "$1"
  expect '^browser: dialog settled$' "the dialog asking to quit didn't settle${2:-}"
  post key return
  quit_step=$step
}
keeps_close=
! engine_has ../core/tab.cc ../core/leave_dialog.cc || keeps_close=1
stays() {
  post key escape
  in_time "^browser: page $asking dialog answered cancel\$" "Esc didn't answer the page's question at the quit" || return 1
  [ -z "$keeps_close" ] ||
    in_time "browser: close kept by page $asking\$" "Esc answered the page's question, but the quit went on"
}
asks_again() {
  open_from_bar "${site}welcome.html"
  kept=$tab
  kept_today=$(today)
  quit_asking "⌘Q didn't ask before quitting, after a quit the page stopped" ", after a quit the page stopped"
  in_time "^browser: page $asking dialog Leave " "the second quit didn't ask the page that asks before it's left" &&
    in_time '^browser: dialog settled$' "the page's question at the second quit didn't settle" &&
    post key return
}
saved_before_stopped=$out/relaunch-before-stopped.json
cp "$saved" "$saved_before_stopped"
late_quits=0
stopped_log=$out/relaunch-stopped.log
while :; do
  launch_logged "$stopped_log" "$asks"
  await '^browser: title [0-9]* asks$' || fail "the page that asks before it's left didn't load"
  asking=$(grep '^browser: title [0-9]* asks$' "$log" | tail -1 | cut -d' ' -f3)
  send click $page_point
  send key u
  expect "^browser: title $asking armed\$" "the page didn't ask to be asked before it's left"
  quit_asking "⌘Q didn't ask before quitting"
  if in_time "^browser: page $asking dialog Leave " "the quit didn't ask the page that asks before it's left" &&
    in_time '^browser: dialog settled$' "the page's question at the quit didn't settle" &&
    stays && asks_again; then
    exited
    break
  fi
  exited
  went_on_unseen
  late_quits=$((late_quits + 1))
  [ "$late_quits" -lt 3 ] ||
    fail "the page's question came after the quit had gone on in 3 launches running, so none checked both a quit it stopped and the quit after it (#4131)"
  cp "$saved_before_stopped" "$saved"
  stopped_log=$out/relaunch-stopped-after-late-$late_quits.log
done
launch_logged "$out/relaunch-after-stopped.log"
await '^browser: restored in ' || fail "the relaunch after a quit the page stopped didn't restore the Spaces"
await "^browser: page [0-9]* back [01] forward [01] loading [01] ${site}welcome.html\$" ||
  fail "the tab opened after a quit the page stopped (tab $kept) didn't come back, so the session wasn't kept at the quit that went ahead (#3494): $(grep -e '^browser: page [0-9]* back ' -e '^browser: today ' "$log" | tr '\n' ' ')"
welcome=$(grep "^browser: page [0-9]* back [01] forward [01] loading [01] ${site}welcome.html\$" "$log" | head -1 | cut -d' ' -f3)
placed=
for each in $kept_today; do
  if [ "$each" = "$kept" ]; then placed="$placed $welcome"; else placed="$placed [0-9][0-9]*"; fi
done
await "^browser: today$placed\$" ||
  fail "the tab opened after a quit the page stopped came back as tab $welcome, but not at its place in Today, which was \"$kept_today\" with it as $kept (#3494): $(grep '^browser: today ' "$log" | tail -3 | tr '\n' ' ')"

late_note=
[ "$late_quits" = 0 ] ||
  late_note=" The page's question came only after the quit had gone on $late_quits time(s), and those quits went on without showing it (#4131)."
states=
if [ -n "$wayland" ]; then
  quit_by_key
  exited
  python3 -I -c '
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    session = json.load(f)
for window in session["windows"]:
    window.pop("fullscreen", None)
    window["maximized"] = True
with open(sys.argv[1], "w", encoding="utf-8") as f:
    json.dump(session, f)
' "$saved" || fail "the saved window couldn't be made maximized"
  launch_logged "$out/relaunch-maximized.log"
  await '^browser: restored in ' || fail "the relaunch with a window saved maximized didn't restore the Spaces"
  await '^browser: first frame at ' || fail "the window saved maximized didn't draw"
  await '^browser: window opened [0-9]' || fail "the window saved maximized didn't open (#3456)"
  send window 1
  ../tools/window-screenshot.sh "$pid" "$out/relaunch-maximized.png" || fail "no window to capture"
  states=" On Wayland, a window saved maximized comes back and lives past its first frames."
fi
exec 3>&-
quit
for later in "$out"/relaunch-*.log; do
  [ "$later" = "$out/relaunch-a.log" ] && continue
  ! grep -q "^browser: system engine loaded for listing the profiles' stores\|^browser: old system stores swept\$" "$later" ||
    fail "$(basename "$later") swept old stores, which a data folder's first launch marks it as having none of"
done

echo "ok: after ⌘Q, every regular window comes back at its frame, in its Space, stacked as it was with the one in front key; a window closed before the quit and a private window don't.$behind_maximized ⌘N with windows open cascades from the one in front at its size, and after the last regular window closes the next launch opens at its frame, not a private window's.$maximized$states A window showing no page as the app quits comes back at its frame, and a quit a page stops leaves the session saving, so a tab opened after it comes back.$late_note A data folder's first launch, however short, marks it as having no old Safari's-engine stores, so no later launch sweeps them. Window: $out/relaunch-two.png"
echo "  Launch with one window: $one; with two: $two"
