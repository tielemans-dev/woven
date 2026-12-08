# check.sh runs this at 320.

serve
log="$out/dialogs.log"
step=0
rm -f "$saved"
BROWSER_LOG=keys BROWSER_DRIVE=1 BROWSER_URL="${site}dialogs.html" "$browser" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the dialogs test page didn't draw"
page=$(grep '^browser: title [0-9]* ready$' "$log" | tail -1 | cut -d' ' -f3)
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: page dialogs. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
ask() {
  send key "$1"
  expect "^browser: page $page dialog $2 .* says\$" "\"$1\" in the page didn't ask with its $2"
  expect '^browser: dialog settled$' "the page's $2 didn't settle"
  ../tools/window-screenshot.sh "$pid" "$out/dialog-$3.png" || fail "no window to capture"
}
answer() {
  send key "$1"
  expect "^browser: page $page dialog answered $2\$" "$1 didn't answer the page's dialog $2"
  expect '^browser: dialog hidden$' "the page's dialog didn't leave once answered"
  expect "^browser: title $page $3\$" "the page didn't hear \"$3\" from its dialog"
}

ask a Alert alert
answer return accept alerted
ask c Confirm confirm
answer escape cancel "confirm false"
ask c Confirm confirm-again
for button in cancel confirm; do
  expect "^browser: dialog $button at " "the confirm's $button button didn't say where it's drawn"
done
button_at() {
  sed -n "/^browser: drive $step: /,\$p" "$log" | grep "^browser: dialog $1 at " | tail -1 |
    sed 's/.* at //'
}
cancel_at=$(button_at cancel)
confirm_at=$(button_at confirm)
send move $cancel_at
expect '^browser: dialog hover cancel$' "the pointer on Cancel didn't hover it"
../tools/window-screenshot.sh "$pid" "$out/dialog-cancel-hovered.png" || fail "no window to capture"
send move $confirm_at
expect '^browser: dialog hover confirm$' "the pointer on OK didn't hover it"
../tools/window-screenshot.sh "$pid" "$out/dialog-confirm-hovered.png" || fail "no window to capture"
send press $confirm_at
expect '^browser: dialog pressed confirm$' "pressing OK didn't draw it pressed"
../tools/window-screenshot.sh "$pid" "$out/dialog-confirm-pressed.png" || fail "no window to capture"
send dragto $page_point
expect '^browser: dialog hover none$' "the pointer leaving OK left it hovered"
send release $page_point
expect '^browser: dialog pressed none$' "letting go off OK left it pressed"
answer return accept "confirm true"
ask p Prompt prompt
send type grace
answer return accept "prompt grace"
ask p Prompt prompt-again
send type ada
answer return accept "prompt ada"

raised_over=
if [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ] && ! sway_xwayland; then
  heard() { grep '^browser: x11 hears ' "$log" | tail -1 | cut -d' ' -f4-; }
  ask a Alert alert-raised-over
  for _ in $(seq 50); do [ "$(heard)" = "button presses" ] && break; sleep 0.1; done
  [ "$(heard)" = "button presses" ] ||
    fail "the alert holding the input focus, ilo didn't hear the presses on the display: $(heard)"
  rm -f "$out/other-in"
  mkfifo "$out/other-in"
  : > "$out/other-window.log"
  python3 -I check/other-window.py < "$out/other-in" > "$out/other-window.log" 2>&1 &
  other_app=$!
  exec 7> "$out/other-in"
  for _ in $(seq 50); do grep -q '^[0-9]' "$out/other-window.log" && break; sleep 0.1; done
  cover=$(head -1 "$out/other-window.log")
  xdotool windowactivate --sync "$cover" 2> /dev/null ||
    fail "another app's window didn't open and take the keyboard: $(cat "$out/other-window.log")"
  under=
  for _ in $(seq 10); do
    stacking=$(python3 -I check/x11-stacking.py "$cover" "$pid" 2>&1) && under=1 && break
    sleep 0.1
  done
  [ -n "$under" ] || fail "the alert isn't under another app's window raised over ilo's: $stacking"
  for _ in $(seq 50); do [ "$(heard)" = "no button presses" ] && break; sleep 0.1; done
  [ "$(heard)" = "no button presses" ] ||
    fail "with another app active, ilo still hears every button press on the display: $(heard)"
  printf '%s\n' "$stacking" > "$out/alert-raised-over-stacking.json"
  exec 7>&-
  wait "$other_app" 2> /dev/null || true
  send window 1
  answer return accept alerted
  case $stacking in
    *'"beside"'*) raised_over="beside the other app's window a tiling manager put beside" ;;
    *) raised_over="under another app's window raised over" ;;
  esac
fi

send click $page_point
rm -f "$out/site/held.go"
send key l
expect "^browser: title $page waiting\$" "\"l\" in the page didn't start waiting for /held"
served "127.0.0.1:$port/held" "the page didn't ask for /held"
send key l cmd
bar_shown "⌘L didn't open the command bar"
send type wait
expect '^browser: command bar rows for "wait" in ' "what was typed didn't reach the command bar"
touch "$out/site/held.go"
expect "^browser: page $page dialog Alert .* says\$" "the page didn't alert once /held came"
expect "^browser: page $page dialog [0-9]* waits for the field\$" \
  "the page's alert didn't wait while the command bar had the keyboard"
waited=$step
send type ing
expect '^browser: command bar rows for "waiting" in ' "keys typed as the alert came didn't all reach the command bar"
sed -n "/^browser: drive $waited: /,\$p" "$log" | grep -q '^browser: dialog shown' &&
  fail "the page's alert showed while the command bar had the keyboard"
send key escape
bar_hidden "Esc didn't close the command bar"
expect '^browser: dialog shown .* says$' "the alert didn't show once the command bar closed"
expect '^browser: dialog settled$' "the alert that waited didn't settle"
answer return accept "alerted later"

send click $page_point
rm -f "$out/site/held.go"
send key h
expect "^browser: page $page dialog Alert .* says\$" "\"h\" in the page didn't alert"
expect '^browser: dialog settled$' "the page's alert from \"h\" didn't settle"
send key return
expect "^browser: page $page dialog answered accept\$" "↩ didn't answer the page's alert from \"h\""
expect '^browser: dialog hidden$' "the page's alert from \"h\" didn't leave once answered"
served "127.0.0.1:$port/held" "the page didn't ask for /held once its alert was answered"
send key l cmd
expect "^browser: \[keys\] [a-z]*-l before the page: page, holding the keys after it\$" \
  "⌘L with the page busy didn't go to the page first, holding the keys after it"
touch "$out/site/held.go"
expect "^browser: title $page held back\$" "the page's \"h\" handler didn't end"
expect "^browser: \[keys\] a character the page didn't keep: " \
  "the page's \"h\" didn't come back to the app once its handler returned"
bar_shown "⌘L didn't open the command bar once the page answered it"
send type x
expect '^browser: command bar rows for "x" in ' \
  "the page's \"h\" reached the command bar, or what was typed didn't"
send key escape
bar_hidden "Esc didn't close the command bar"

open_from_bar "http://localhost:$port/one.html"
other=$tab
send click $(row 1)
expect "^browser: selected $page\( in .*\)\{0,1\}\$" "a click on the dialogs page's row didn't show it"
send click $page_point
ask a Alert alert-back
send click $(row 0)
expect "^browser: selected $other\( in .*\)\{0,1\}\$" "a click on another tab's row didn't show it"
expect '^browser: dialog withdrawn$' "the alert stayed up over another tab"
send click $(row 1)
expect "^browser: selected $page\( in .*\)\{0,1\}\$" "a click on the dialogs page's row didn't show it"
expect '^browser: dialog shown .* says$' "the alert didn't come back with its tab"
expect '^browser: dialog settled$' "the alert didn't settle again"
send key return
expect "^browser: page $page dialog answered accept\$" "↩ didn't answer the alert that came back"
expect '^browser: dialog hidden$' "the alert that came back didn't leave once answered"

printf '%s' '<title>beside</title>
<input id=field style="position:fixed;inset:0;font-size:40px" oninput="document.title = `beside has ${field.value}`">
<script>
requestAnimationFrame(() => requestAnimationFrame(() => document.title = "beside ready"));
</script>' > "$out/site/beside.html"
read_panes() {
  for _ in $(seq 50); do
    send layout
    panes=$(since | grep -m1 '^browser: layout' | grep -o 'WebContentsViewCocoa [0-9,]* [0-9x]*' |
      sed 's/^WebContentsViewCocoa //')
    [ "$(echo "$panes" | wc -l)" -eq 2 ] && break
    sleep 0.1
  done
  [ "$(echo "$panes" | wc -l)" -eq 2 ] ||
    fail "the layout didn't show two pages beside each other: $(since | grep -m1 '^browser: layout')"
}
in_pane() {
  pane=$(echo "$panes" | sed -n "$1p")
  pane_y=${pane#*,}
  echo "$((${pane%%,*} + 100)) $((${pane_y%% *} + 100))"
}
confirm_since() {
  expect '^browser: dialog confirm at ' "the alert didn't say where it draws OK" "$1"
  grep '^browser: dialog confirm at ' "$log" | tail -1 | sed 's/.* at //'
}
stayed() {
  since "$2" | grep -q -e '^browser: dialog hidden$' -e '^browser: dialog withdrawn$' && fail "$1"
  true
}
tone() {
  local light=false
  [ "$1" = light ] && light=true
  if ! grep '^browser: window light ' "$log" | tail -1 | grep -q " $light\$"; then
    send menu "Appearance › $([ "$1" = light ] && echo Light || echo Dark)"
    toned=$step
    expect "^browser: window light $light\$" "View › Appearance didn't make the window $1"
    expect "^browser: dialog drawn light $light\$" "the alert didn't draw in the window's $1 tone" "$toned"
  fi
}
capture() {
  ../tools/window-screenshot.sh "$pid" "$out/dialog-$1.png" || fail "no window to capture"
}
ime="ime on"
japanese=
if windows; then
  powershell.exe -NoProfile -NonInteractive -Command "(Get-WinUserLanguageList).InputMethodTips" \
    2> /dev/null | grep -qi 03B5835F-F03C-411B-9CE2-AA23E1171E36 && japanese=1 && ime="ime ja"
fi
row_of() {
  n=0
  for id in $(today); do
    [ "$id" = "$1" ] && echo $n && return
    n=$((n + 1))
  done
}
split_rests() {
  shared=${3:-}
  if [ -z "$shared" ]; then
    send menu Add Split View
    expect '^browser: command add-split via ' "Add Split View didn't run ($2)"
    bar_shown "Add Split View didn't open the command bar ($2)"
    send type "$1"
    send key return
  else
    send resize 1180 760
    for _ in $(seq 50); do
      send layout
      alone=$(since | grep -m1 '^browser: layout' | grep -o 'WebContentsViewCocoa [0-9,]* [0-9x]*' |
        sed 's/^WebContentsViewCocoa //' | head -1)
      [ -n "$alone" ] && break
      sleep 0.1
    done
    [ -n "$alone" ] || fail "the layout didn't show the dialogs page ($2)"
    alone_y=${alone#*,}
    alone_size=${alone##* }
    send click $((${alone%%,*} + ${alone_size%%x*} / 2)) $((${alone_y%% *} + ${alone_size##*x} / 2))
    [ "$focus" = RenderWidgetHostViewCocoa ] ||
      fail "a click in the dialogs page didn't give it the keyboard ($2): $key, $focus"
    send key w
    expect "^browser: tab [0-9]* opened by $page in the foreground\$" "\"w\" in the dialogs page didn't open beside.html ($2)"
    beside=$(grep "^browser: tab [0-9]* opened by $page " "$log" | tail -1 | cut -d' ' -f3)
    expect "^browser: title $beside beside ready\$" "beside.html, opened by the dialogs page, didn't draw ($2)"
    send click $(row "$(row_of "$page")")
    expect "^browser: selected $page\( in .*\)\{0,1\}\$" "a click on the dialogs page's row didn't show it ($2)"
    send click $(row "$(row_of "$beside")") alt
  fi
  expect "^browser: splits .*$page+[0-9][0-9]*" \
    "beside.html didn't open beside the dialogs page ($2): $(grep '^browser: splits' "$log" | tail -1)"
  beside=$(grep '^browser: splits' "$log" | tail -1 | grep -o "$page+[0-9]*" | cut -d+ -f2)
  [ -n "$shared" ] || expect "^browser: title $beside beside ready\$" "beside.html didn't draw in the split ($2)"
  read_panes
  send click $(in_pane 1)
  expect "^browser: selected $page\( in .*\)\{0,1\}\$" \
    "a click on the dialogs page's pane didn't focus it ($2)"
  ask a Alert "alert-split-$2"
  send click $(in_pane 2)
  clicked=$step
  expect "^browser: selected $beside\( in .*\)\{0,1\}\$" \
    "a click on the page beside the alert, in a $2 split, didn't focus its pane: $(since "$clicked" | grep -e '^browser: drive' -e '^browser: selected' -e '^browser: dialog' | tail -6 | tr '\n' ' ')"
  [ "$(uname)" != Darwin ] ||
    expect '^browser: a press in the pane beside takes the keyboard from the dialog$' \
      "the click on the page beside the alert didn't take the keyboard from it ($2)" "$clicked"
  expect '^browser: dialog at rest$' "the alert didn't rest with its pane no longer focused ($2)"
  send key x
  send key y
  [ -n "$shared" ] ||
    expect "^browser: title $beside beside has xy\$" \
      "typing after a click on the page beside the alert, in a $2 split, didn't reach that page: the keyboard is in $key, on $focus: $(since "$clicked" | grep -e '^browser: drive' -e "^browser: title $beside " -e '^browser: dialog' | tail -6 | tr '\n' ' ')"
  for each in light dark; do
    tone $each
    capture "alert-split-$2-rest-$each"
  done
  typed=xy
  if [ -n "$shared" ]; then
    echo "skip: Japanese input in the page beside the resting alert ($2): that page shares the alert's renderer process, blocked while it asks, so nothing it's typed shows until then."
  elif [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
    echo "skip: Japanese input in the page beside the resting alert ($2): on X11 the Linux driver types plain keys in a page; check/ime.sh composes in pages with a real input method."
  elif windows && [ -z "$japanese" ]; then
    echo "skip: Japanese input in the page beside the resting alert ($2): the runner has no Japanese IME, and the Windows driver's own composes in the UI's fields alone."
  else
    send $ime
    send type nihongo
    send key space
    expect "^browser: title $beside beside has xy日本語\$" \
      "Japanese input in the page beside the resting alert didn't reach it ($2): marked $marked, the keyboard in $key, on $focus"
    send key return
    send ime off
    typed=xy日本語
  fi
  send resize 1100 720
  resized=$step
  read_panes
  [ -n "$shared" ] || {
    send key z
    expect "^browser: title $beside beside has ${typed}z\$" \
      "after a resize the page beside the resting alert lost the keys ($2): the keyboard is in $key, on $focus"
  }
  stayed "the alert left its pane at rest ($2)" "$clicked"
  confirm=$(confirm_since "$resized")
  pane=$(echo "$panes" | sed -n 1p)
  pane_w=${pane##* }
  send click $((${pane%%,*} + ${pane_w%%x*} / 2)) $((${confirm#* } - 50))
  body=$step
  expect "^browser: selected $page\( in .*\)\{0,1\}\$" \
    "a click on the resting alert's card didn't focus its pane ($2)"
  expect '^browser: dialog live$' "a click on the resting alert's card didn't bring it live ($2)"
  since "$body" | grep -q "^browser: page $page dialog answered" &&
    fail "a click on the resting alert's card answered it ($2)"
  send key 2 ctrl shift
  at=$step
  expect "^browser: selected $beside\( in .*\)\{0,1\}\$" "⌃⇧2 from the alert didn't focus the pane beside ($2)"
  expect '^browser: dialog at rest$' "⌃⇧2 from the alert didn't rest it ($2)"
  [ -n "$shared" ] || {
    send key q
    expect "^browser: title $beside beside has ${typed}zq\$" \
      "after ⌃⇧2 from the alert the page beside didn't have the keys ($2): the keyboard is in $key, on $focus"
  }
  send key t cmd
  bar_shown "⌘T from the page beside the resting alert didn't open the command bar ($2): $(since | grep -e '^browser: drive' -e '^browser: key' -e '^browser: dialog' | tail -6 | tr '\n' ' ')"
  send key escape
  bar_hidden "Escape didn't close the command bar opened beside the resting alert ($2)"
  none_since '^browser: dialog live$' "$at" ||
    fail "the command bar opened from the page beside brought the resting alert live ($2)"
  stayed "the alert left its pane while the command bar was open beside it ($2)" "$at"
  send key 1 ctrl shift
  expect "^browser: selected $page\( in .*\)\{0,1\}\$" \
    "⌃⇧1 from the page beside the resting alert didn't focus the alert's pane ($2): $(since | grep -e '^browser: drive' -e '^browser: key' -e '^browser: selected' | tail -6 | tr '\n' ' ')"
  expect '^browser: dialog live$' "⌃⇧1 from the page beside didn't bring the alert live ($2)"
  capture "alert-split-$2-live-dark"
  send key 2 ctrl shift
  at=$step
  expect '^browser: dialog at rest$' "⌃⇧2 from the alert didn't rest it again ($2)"
  tone light
  send key 1 ctrl shift
  expect '^browser: dialog live$' "⌃⇧1 from the page beside didn't bring the alert live again ($2)"
  capture "alert-split-$2-live-light"
  send key 2 ctrl shift
  rested=$step
  expect '^browser: dialog at rest$' "⌃⇧2 from the alert didn't rest it once more ($2)"
  send click $(confirm_since "$rested")
  expect "^browser: page $page dialog answered accept\$" "a click on the resting alert's OK didn't answer it ($2)"
  expect '^browser: dialog hidden$' "the alert answered at rest didn't leave ($2)"
  if [ -n "$shared" ] &&
    since "$clicked" | sed "/^browser: page $page dialog answered/q" | grep -q "^browser: title $beside beside has"; then
    fail "the page beside took keys while the alert asked, so it doesn't share the alert's renderer process ($2)"
  fi
  send click $(in_pane 1)
  ask a Alert "alert-split-$2-again"
  send click $(in_pane 2)
  closing=$step
  expect "^browser: selected $beside\( in .*\)\{0,1\}\$" "a click on the page beside didn't focus it ($2)"
  expect '^browser: dialog at rest$' "the alert asked again didn't rest with the page beside focused ($2)"
  send key w cmd
  closed=$step
  expect "^browser: tab $beside closed\$" \
    "⌘W from the page beside the resting alert didn't close that page ($2): $(since | grep -e '^browser: drive' -e '^browser: key' -e '^browser: tab' | tail -6 | tr '\n' ' ')"
  expect "^browser: selected $page\( in .*\)\{0,1\}\$" \
    "closing the page beside it didn't leave the dialogs page shown ($2): $(since | grep -e '^browser: selected' -e '^browser: splits' | tail -3 | tr '\n' ' ')"
  none_since "^browser: tab $page closed\$" "$closing" || fail "⌘W from the page beside closed the alert's tab too ($2)"
  none_since "^browser: page $page dialog answered" "$closing" || fail "⌘W from the page beside answered the alert ($2)"
  stayed "closing the page beside took the alert from its tab ($2)" "$closing"
  expect '^browser: dialog live$' "with the page beside closed, the alert didn't come live in its tab ($2)" "$closed"
  send key return
  expect "^browser: page $page dialog answered accept\$" "↩ didn't answer the alert left in its tab ($2)"
  expect '^browser: dialog hidden$' "the alert left in its tab didn't leave once answered ($2)"
}
split_rests "http://localhost:$port/beside.html" two-site

send click $page_point
send key o
expect "^browser: page $page dialog OpenApp Open .*?\$" "a link to Maps didn't ask to open it"
expect '^browser: dialog settled$' "Open Maps? didn't settle"
../tools/window-screenshot.sh "$pid" "$out/dialog-open-app.png" || fail "no window to capture"
send key return
expect "^browser: page $page dialog answered cancel\$" "↩ didn't cancel opening Maps"
expect '^browser: dialog hidden$' "Open Maps? didn't leave once answered"

send click $page_point
send key u
expect "^browser: title $page armed\$" "the page didn't ask to be asked before it's left"
leave() {
  go_from_bar "http://localhost:$port/two.html"
  expect "^browser: page $page dialog Leave Leave site?\$" "going from the page didn't ask first"
  expect '^browser: dialog settled$' "Leave site? didn't settle"
}
leave
../tools/window-screenshot.sh "$pid" "$out/dialog-leave.png" || fail "no window to capture"
send key escape
expect "^browser: page $page dialog answered cancel\$" "Esc didn't stay on the page"
if [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
  for _ in 1 2 3 4 5; do
    leave
    post key escape
    send keyonreturn l cmd
    expect "^browser: page $page dialog answered cancel\$" "Esc didn't stay on the page" $((step - 1))
    bar_shown "⌘L as the dialog closed reached no page (#1711)"
    send key escape
    bar_hidden "Esc didn't close the command bar"
  done
fi
leave
send key return
expect "^browser: page $page dialog answered accept\$" "↩ didn't leave the page"
expect "^browser: loaded $page http://localhost:$port/two.html\$" "the tab didn't go to two.html once left"

sign_in() {
  go_from_bar "${site}sign-in?$1"
  expect "^browser: page $page dialog SignIn Sign in\$" "the site's sign-in didn't ask"
  expect '^browser: dialog settled$' "the sign-in didn't settle"
}
sign_in cancel
../tools/window-screenshot.sh "$pid" "$out/dialog-sign-in.png" || fail "no window to capture"
send key escape
expect "^browser: page $page dialog answered cancel\$" "Esc didn't cancel the sign-in"
expect "^browser: title $page signed out\$" "a cancelled sign-in didn't show what the site sent"
sign_in again
send type ada
send key tab
send type zq7lovelace
send key return
expect "^browser: page $page dialog answered accept\$" "↩ didn't sign in"
expect "^browser: title $page signed in ada\$" "the site didn't take the username and password"
grep -v '^browser: drive ' "$log" | grep -q zq7lovelace && fail "the password reached the log"

go_from_bar "$site"
expect "^browser: title $page ready\$" "the served page didn't load for its link"
link_point="430 130"
for round in $(seq 20); do
  send move $link_point
  expect '^browser: link target window shown$' "round $round: the pointer on the link showed no plate"
  send move $page_point
  expect '^browser: link target hidden$' "round $round: the plate stayed after the pointer left"
  case $round in
  *5)
    send key t cmd
    bar_shown "round $round: ⌘T didn't open the command bar"
    send key escape
    bar_hidden "round $round: Esc didn't close the command bar"
    ;;
  *0)
    post rightclick $(row 0)
    expect '^browser: menu window at ' "round $round: a right-click on a row didn't open its menu"
    send dismiss
    expect '^browser: menu window hidden$' "round $round: the row's menu stayed up"
    ;;
  esac
done
kill -0 "$pid" 2>/dev/null || gone
! grep -q 'panicked' "$log" || fail "the app panicked as the link target, the bar or a menu showed"

covered=
no_caption() {
  local top below
  top=$(pixel "$1" "$2" 0.008)
  below=$(pixel "$1" "$2" 0.8)
  ! brighter "$top" "$below" ||
    fail "Windows' caption showed behind the window buttons $3, $top over the sidebar's $below: $1"
}
keys_on() {
  for _ in $(seq 50); do
    send onscreen
    grep '^browser: onscreen ' "$log" | tail -1 | grep -q "keyboard $1\$" && return 0
    sleep 0.1
  done
  return 1
}
stacked() {
  send stack
  stack=$(grep '^browser: stack ' "$log" | tail -1 | cut -c16-)
  case $stack in $1) ;; *) fail "$2: $stack" ;; esac
}
under_cover() {
  python3 -I -u check/app-windows.py cover "$(cat "/proc/$pid/winpid")" "$1" \
    > "$out/cover-$1.log" 2>&1 &
  helper=$!
  for _ in $(seq 100); do
    grep -q '^cover ' "$out/cover-$1.log" || ! kill -0 "$helper" 2>/dev/null && break
    sleep 0.1
  done
  grep -q '^cover ' "$out/cover-$1.log" ||
    fail "another app's window didn't open over ilo's: $(cat "$out/cover-$1.log")"
  local foreground
  foreground=$(sed -n 's/^cover .*, foreground //p' "$out/cover-$1.log")
  stacked "*other cover, *driven" "the other app's window isn't in front of ilo's ($1)"
  send move $link_point
  expect '^browser: link target window shown$' \
    "the pointer on the link showed no plate under the other app ($1)"
  ../tools/window-screenshot.sh "$pid" "$out/link-target-covered-$1.png" ||
    fail "no window to capture"
  stacked "*other cover, *link target, *driven" \
    "the link target isn't under the other app's window in front of ilo (foreground $foreground)"
  send move $page_point
  expect '^browser: link target hidden$' \
    "the plate under the other app stayed after the pointer left ($1)"
  send move $(row 0)
  expect '^browser: hover card window shown$' \
    "resting on the tab's row showed no card under the other app ($1)"
  stacked "*other cover, *hover card, *driven" \
    "the hover card isn't under the other app's window in front of ilo (foreground $foreground)"
  send move $page_point
  expect '^browser: hover card hidden$' "leaving the rows didn't hide the card under the other app"
  covered="$covered${covered:+, }the foreground in $foreground with ilo active $active"
  taskkill //F //PID "$(cat "/proc/$helper/winpid")" > /dev/null 2>&1 || true
  helper=
  for _ in $(seq 50); do
    send stack
    grep '^browser: stack ' "$log" | tail -1 | grep -q 'other cover' || break
    sleep 0.1
  done
}
if windows; then
  under_cover ilo
  under_cover away
  send move $link_point
  expect '^browser: link target window shown$' \
    "the pointer on the link showed no plate once the other app went"
  stacked "*link target, *driven" "the link target isn't over ilo's window once the other app went"
  case $stack in *"other cover"*) fail "the other app's window outlived its process: $stack" ;; esac
  ../tools/window-screenshot.sh "$pid" "$out/link-target-uncovered.png" ||
    fail "no window to capture"
  send move $page_point
  expect '^browser: link target hidden$' \
    "the plate stayed after the pointer left, the other app gone"
fi

background_dialog=
if windows; then
  go_from_bar "${site}dialogs.html"
  expect "^browser: title $page ready\$" "the dialogs page didn't load again"
  send click $page_point
  rm -f "$out/site/held.go" "$out/front"
  send key l
  expect "^browser: title $page waiting\$" "\"l\" in the page didn't start waiting for /held"
  served "127.0.0.1:$port/held" "the page didn't ask for /held"
  python3 -I -u check/app-windows.py cover "$(cat "/proc/$pid/winpid")" away "$out/front" \
    > "$out/cover-asking.log" 2>&1 &
  helper=$!
  for _ in $(seq 100); do
    grep -q '^cover ' "$out/cover-asking.log" || ! kill -0 "$helper" 2>/dev/null && break
    sleep 0.1
  done
  grep -q '^cover ' "$out/cover-asking.log" ||
    fail "another app's window didn't open over ilo's: $(cat "$out/cover-asking.log")"
  foreground=$(sed -n 's/^cover .*, foreground //p' "$out/cover-asking.log")
  touch "$out/site/held.go"
  expect "^browser: page $page dialog Alert .* says\$" "the page didn't alert once /held came"
  expect '^browser: dialog settled$' "the page's alert didn't settle with another app in front"
  ../tools/window-screenshot.sh "$pid" "$out/dialog-background.png" || fail "no window to capture"
  launch_picture=$(ls -t "$profile_dir"/launch-picture-*.png 2>/dev/null | head -1)
  [ -n "$launch_picture" ] || fail "going to the background, the app kept no launch picture"
  cp "$launch_picture" "$out/dialog-launch-picture.png"
  [ "$foreground" != away ] ||
    expect '^browser: dialog shown in the background, its window asking for attention$' \
      "the alert shown in the background didn't have its window ask for attention"
  stacked "*other cover, *dialog, *driven" \
    "the page's alert isn't under the other app's window in front of ilo (foreground $foreground)"
  if [ "$foreground" = away ]; then
    touch "$out/front"
    expect '^browser: dialog takes the keyboard back from its window$' \
      "the alert didn't take the keyboard as ilo's window came to the front"
    send state
    [ "$key" = GPUIPanel ] || fail "the alert hasn't the keyboard once ilo came to the front: $key"
    background_dialog="the foreground away"
  else
    background_dialog="the foreground in $foreground, so not in the background"
  fi
  winpid=$(cat "/proc/$helper/winpid" 2>/dev/null) && taskkill //F //PID "$winpid" > /dev/null 2>&1 ||
    true
  helper=
  answer return accept "alerted later"
fi

came_back=
if windows && [ "$background_dialog" = "the foreground away" ]; then
  send key l cmd shift
  expect '^browser: command view-library via ' "Ctrl+Shift+L didn't open the Library"
  expect '^browser: library shown$' "Ctrl+Shift+L didn't show the Library"
  send click 744 400
  [ "$focus" = RenderWidgetHostViewCocoa ] ||
    fail "a click on the page beside the Library didn't give it the keyboard: $focus"
  rm -f "$out/site/held.go" "$out/front"
  send key l
  expect "^browser: title $page waiting\$" "\"l\" in the page didn't start waiting for /held"
  served "127.0.0.1:$port/held" "the page didn't ask for /held"
  python3 -I -u check/app-windows.py cover "$(cat "/proc/$pid/winpid")" away "$out/front" \
    > "$out/cover-came-back.log" 2>&1 &
  helper=$!
  for _ in $(seq 100); do
    grep -q '^cover ' "$out/cover-came-back.log" || ! kill -0 "$helper" 2>/dev/null && break
    sleep 0.1
  done
  grep -q '^cover .*, foreground away$' "$out/cover-came-back.log" ||
    fail "another app didn't come in front of ilo's window with the foreground: $(cat "$out/cover-came-back.log")"
  touch "$out/front"
  for _ in $(seq 50); do
    send state
    [ "$active" = 1 ] && break
    sleep 0.1
  done
  [ "$active" = 1 ] || fail "ilo's window didn't come back to the front"
  [ "$focus" = RenderWidgetHostViewCocoa ] ||
    fail "the page didn't have the keyboard again with ilo back: $focus"
  winpid=$(cat "/proc/$helper/winpid" 2>/dev/null) && taskkill //F //PID "$winpid" > /dev/null 2>&1 ||
    true
  helper=
  touch "$out/site/held.go"
  expect "^browser: page $page dialog Alert .* says\$" "the page didn't alert once /held came"
  expect '^browser: dialog shown .* says$' \
    "the page's alert waited for the Library's search, which the page had the keyboard from: $(grep "^browser: page $page dialog [0-9]* waits" "$log" | tail -1)"
  none_since "^browser: page $page dialog [0-9]* waits for the field\$" ||
    fail "the page's alert waited for the Library's search, which the page had the keyboard from"
  expect '^browser: dialog settled$' "the alert didn't settle with ilo back"
  answer return accept "alerted later"
  send key l cmd shift
  expect '^browser: library hidden$' "Ctrl+Shift+L didn't close the Library"
  send click $page_point
  came_back=1
fi

closed_dialog=
if windows; then
  send key c
  expect "^browser: page $page dialog Confirm .* says\$" "\"c\" in the page didn't ask with its Confirm"
  expect '^browser: dialog settled$' "the page's Confirm didn't settle"
  post key f4 ctrl
  await "^browser: drive $step done" || fail "the driver didn't finish Alt+F4 in the dialog"
  expect "^browser: page $page dialog answered cancel\$" "Alt+F4 didn't cancel the page's dialog"
  expect '^browser: dialog hidden$' "the page's dialog didn't leave on Alt+F4"
  expect "^browser: title $page confirm false\$" "the page didn't hear Cancel from Alt+F4"
  ask c Confirm after-close
  no_caption "$out/dialog-after-close.png" 0.15 "once the dialog came back"
  [ -z "$background_dialog" ] || {
    no_caption "$out/dialog-background.png" 0.15 "with the alert in the background"
    no_caption "$out/dialog-launch-picture.png" 0.4 "in the launch picture"
  }
  answer return accept "confirm true"
  closed_dialog=1
fi

two_windows=
if windows || [ "$(uname)" = Darwin ] ||
  { [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ] && ! sway_xwayland; }; then
  first=$(grep -m1 '^browser: window opened ' "$log" | cut -d' ' -f4)
  send key n cmd
  expect '^browser: window opened [0-9]' "⌘N didn't open a second window"
  second=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
  new_window_bar
  driven_second=$(grep -c '^browser: window opened ' "$log")
  screen="0 0 1920 1080"
  [ "$(uname)" != Linux ] || screen="0 0 1280 800"
  if [ "$(uname)" = Darwin ]; then
    send screen
    screen=$(grep '^browser: screen at ' "$log" | tail -1 | cut -d' ' -f4-)
  fi
  read -r screen_x screen_y screen_width screen_height <<SCREEN
$screen
SCREEN
  wide=$(((screen_width - 60) / 2))
  [ "$wide" -le 900 ] || wide=900
  tall=$((screen_height - 120))
  [ "$tall" -le 700 ] || tall=700
  send window "$driven_second"
  send place $((screen_x + 40 + wide)) $((screen_y + 60)) $wide $tall
  send window 1
  expect "^browser: key window $first\$" "the first window didn't come in front of the second"
  send place $((screen_x + 20)) $((screen_y + 60)) $wide $tall
  children() {
    send layout
    children=$(sed -n "/^browser: drive $step: /,\$p" "$log" | awk '
      /^browser: layout content / { split($4, size, "[x,]"); width = size[1]; height = size[2] }
      /^browser: layout child / {
        split($4, at, ","); split($5, size, "x")
        if (linux == "" || (at[1] >= 0 && at[2] >= 0 && at[1] + size[1] <= width &&
          at[2] + size[2] <= height)) count++
      }
      END { print count + 0 }' linux="$([ "$(uname)" != Linux ] || echo 1)")
  }
  send window "$driven_second" behind
  windows || children
  before=${children:-0}
  send move $(row 0)
  expect '^browser: hover card window shown$' \
    "resting on a row of the second window, behind the first, showed no card"
  send order
  order=$(grep '^browser: order ' "$log" | tail -1 | cut -c16-)
  case $order in
  *"window 1 window $driven_second, key window 1") ;;
  *) fail "the second window didn't stay behind the first as its row showed a card: $order" ;;
  esac
  if windows; then
    stacked "*hover card, *driven" "the card for a row of the window behind isn't over that window"
  else
    children
    [ "$children" -gt "$before" ] ||
      fail "the card for a row of the window behind isn't a child window of that window"
  fi
  ../tools/window-screenshot.sh "$pid" "$out/hover-card-window-behind.png" all ||
    fail "no window to capture"
  send move $page_point
  expect '^browser: hover card hidden$' "leaving the second window's rows didn't hide its card"
  send window 1
  windows || children
  before=${children:-0}
  send move $(row 0)
  expect '^browser: hover card window shown$' "resting on a row of the first window showed no card"
  if windows; then
    stacked "*hover card, *driven" "the card for a row of the window in front isn't over it"
  else
    children
    [ "$children" -gt "$before" ] ||
      fail "the card for a row of the window in front isn't a child window of it"
  fi
  send move $page_point
  expect '^browser: hover card hidden$' "leaving the first window's rows didn't hide its card"
  two_windows=1
else
  echo "skip: the hover card over the window behind another, under Wayland or on sway's Xwayland: the compositor places the windows."
fi
send window 1
go_from_bar "${site}dialogs.html"
expect '^browser: title [0-9]* ready$' "the dialogs page didn't load again for the same-site split"
page=$(grep '^browser: title [0-9]* ready$' "$log" | tail -1 | cut -d' ' -f3)
split_rests "${site}beside.html" same-site shared
if sway_xwayland; then
  go_from_bar "${site}dialogs.html"
  expect '^browser: title [0-9]* ready$' "the dialogs page didn't load again for the prompt's step"
  page=$(grep '^browser: title [0-9]* ready$' "$log" | tail -1 | cut -d' ' -f3)
  send click $page_point
  ask p Prompt prompt-back
  swaymsg 'workspace 2' > /dev/null || fail "sway didn't go to another workspace"
  rm -f "$out/other-in"
  mkfifo "$out/other-in"
  : > "$out/other-window.log"
  python3 -I check/other-window.py < "$out/other-in" > "$out/other-window.log" 2>&1 &
  other=$!
  exec 5> "$out/other-in"
  keys_on none ||
    fail "another app's window on workspace 2 didn't take the keys from the prompt in 5 s: $(grep '^browser: onscreen ' "$log" | tail -1), $(cat "$out/other-window.log")"
  swaymsg 'workspace 1' > /dev/null || fail "sway didn't go back to the browser's workspace"
  keys_on overlay ||
    fail "back on the browser's workspace from another app's window, the prompt didn't take the keys back in 5 s, so typing would go to the page: $(grep '^browser: onscreen ' "$log" | tail -3 | tr '\n' ' ')"
  swaymsg '[title="^Other app$"] move container to workspace 1, focus' > /dev/null ||
    fail "sway didn't bring the other app's window to the browser's workspace"
  keys_on none ||
    fail "the other app's window on the browser's workspace didn't take the keys in 5 s: $(grep '^browser: onscreen ' "$log" | tail -1)"
  exec 5>&-
  wait "$other" || fail "another app's window didn't go once its stdin closed: $(cat "$out/other-window.log")"
  keys_on overlay ||
    fail "once another app's window beside the browser's went, the prompt didn't take the keys back in 5 s: $(grep '^browser: onscreen ' "$log" | tail -3 | tr '\n' ' ')"
  send type ada
  answer return accept "prompt ada"
fi
printf '%s' '<!doctype html><title>Alerts</title><script>
addEventListener("keydown", event => { if (event.key == "a") alert("closing") })</script>' \
  > "$out/site/alerts.html"
alert_up() {
  send click 400 300
  send key a
  expect "^browser: page $1 dialog Alert .* says\$" "the key a in $2's page didn't ask with its alert"
  expect '^browser: dialog settled$' "$2's alert didn't settle"
}
open_from_bar "${site}alerts.html"
held=$tab
send key d cmd
expect '^browser: command toggle-pin via page$' "⌘D with the page focused didn't reach the UI"
expect "^browser: pinned $held\$" "⌘D didn't pin the alerts page"
alert_up $held "the pinned tab"
send move $(pinned_close 0)
expect "^browser: hover tab $held close − " "the pinned tab's row didn't draw its − while its alert was up"
send click $(pinned_close 0)
expect '^browser: command close-tab via sidebar$' \
  "a click on the − of the pinned tab whose alert was up didn't run Close Tab"
expect "^browser: page $held unloaded 1\$" "the − didn't unload the pinned tab whose alert was up"
send click $(pinned_row 0)
expect "^browser: selected $held\( in .*\)\{0,1\}\$" "a click on the unloaded pinned tab didn't show it"
expect "^browser: page $held unloaded 0\$" "the unloaded pinned tab didn't load once shown"
expect "^browser: loaded $held ${site}alerts.html\$" "the pinned tab's page didn't load again once shown"
alert_up $held "the pinned tab loaded again"
send click 100 $(($(row 0 | cut -d' ' -f2) + 34))
expect '^browser: dialog withdrawn$' "the pinned tab's alert stayed up over another tab"
send middleclick $(pinned_row 0)
expect '^browser: command close-tab via sidebar$' \
  "a middle-click on the pinned tab whose alert another tab took down didn't run Close Tab"
expect "^browser: page $held unloaded 1\$" \
  "a middle-click didn't unload the pinned tab whose alert another tab took down"
open_from_bar "${site}alerts.html"
favorite=$tab
send key t cmd
bar_shown "⌘T didn't open the command bar"
send type favorite tab
expect '^browser: command bar commands "favorite tab": Favorite Tab' \
  "the command bar didn't find Favorite Tab"
send key return
expect '^browser: command add-to-favorites via command bar$' "Favorite Tab didn't run from the bar"
expect "^browser: favorites $favorite\$" "Favorite Tab didn't make the alerts page a favorite"
alert_up $favorite "the Favorite"
post rightclick 114 114
expect "^browser: menu shown .*$(cased 'Close Tab')\$" "a right-click on the tile didn't offer Close Tab"
expect '^browser: menu drawn ' "the tile's menu over the Favorite's alert didn't come on screen"
send key escape
expect '^browser: menu window hidden$' "Escape didn't close the tile's menu over the Favorite's alert"
if [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
  keys_on overlay ||
    fail "the Favorite's alert didn't take the keys back from its tile's menu, closed by Escape, in 5 s: $(grep '^browser: onscreen ' "$log" | tail -1)"
fi
post rightclick 114 114
expect "^browser: menu shown .*$(cased 'Close Tab')\$" "a right-click on the tile didn't offer Close Tab again"
expect '^browser: menu drawn ' "the tile's menu over the Favorite's alert didn't come on screen again"
send choose "$(cased 'Close Tab')"
expect '^browser: command close-tab via tab menu$' "Close Tab in the tile's menu didn't run"
expect "^browser: page $favorite unloaded 1\$" "Close Tab didn't unload the Favorite whose alert was up"
send move $page_point
printf '%s' '<!doctype html><title>Asks out of sight</title><script>
document.addEventListener("visibilitychange", () => {
  if (document.hidden) setTimeout(() => alert("out of sight"), 100)
})</script>' > "$out/site/asks-hidden.html"
open_from_bar "${site}asks-hidden.html"
asking=$tab
hidden=$((step + 1))
open_from_bar "${site}"
expect "browser: tab $asking dialog held\$" \
  "the page out of sight didn't ask with its alert, held for its tab" "$hidden"
send age 7200
aged=$step
open_from_bar "${site}"
expect 'browser: idle tabs checked$' "showing a tab didn't check for tabs unseen 2 hours"
since $aged | grep -q "browser: tab $asking without its page\$" ||
  fail "the idle check kept the page out of sight that asked with its alert"
expect "^browser: page $asking unloaded 1\$" "the row of the tab let go didn't show it without its page"
send move $page_point

printf '%s' '<!doctype html><title>asks</title><script>
onkeydown = e => { onbeforeunload = ev => ev.preventDefault(); document.title = "armed " + e.key }
</script>' > "$out/site/asks.html"
printf '%s' '<!doctype html><title>asks</title><script>
onkeydown = e => {
  onbeforeunload = ev => {
    for (const end = performance.now() + 750; performance.now() < end;) {}
    ev.preventDefault()
  }
  document.title = "armed " + e.key
}
</script>' > "$out/site/asks-slowly.html"
arm() {
  send click $page_point
  send key "$2"
  expect "^browser: title $1 armed $2\$" "the page didn't ask to be asked before it's left ($3)"
}
fixed=
! engine_has ../core/tab.cc ../core/leave_dialog.cc || fixed=1
open_from_bar "${site}asks.html"
one=$tab
arm "$one" u "to reload"
send key r cmd
expect "^browser: page $one dialog Leave Reload site?\$" "reloading the page that asks before it's left didn't ask first"
expect '^browser: dialog settled$' "Reload site? didn't settle"
send key escape
expect "^browser: page $one dialog answered cancel\$" "Esc didn't stay on the page it would reload"
arm "$one" v "after Reload site?"
slow_note=" This engine is from before #4131's late question, so a page whose handler runs past the close's timeout went unchecked."
if [ -n "$fixed" ]; then
  open_from_bar "${site}asks-slowly.html"
  slow=$tab
  arm "$slow" u "with a slow handler"
  send key w cmd
  closing=$step
  expect "^browser: tab $slow closed\$" "the slow page's tab didn't close"
  none_since "^browser: page $slow dialog " "$closing" ||
    fail "the slow page's question showed after its close had gone on, and its tab closed under it (#4131): $(since "$closing" | grep "^browser: page $slow dialog " | tr '\n' ' ')"
  expect "browser: close of page $slow went on\$" \
    "⌘W on the page whose handler runs 750 ms didn't go on without it after Chromium's 500 ms (#4131)"
  if since "$closing" | grep -q "browser: late leave question from page $slow\$"; then
    slow_note=" A page whose handler runs 750 ms, past the close's 500 ms, closes on ⌘W, and the question it asks then is dropped, never shown (#4131)."
  else
    slow_note=" A page whose handler runs 750 ms closed on ⌘W before it could ask, so its late question went unchecked here."
  fi
fi
quit_asking() {
  post key q cmd
  expect "^browser: dialog shown Quit $product?\$" "⌘Q didn't ask before quitting$1"
  expect '^browser: dialog settled$' "the dialog asking to quit didn't settle$1"
  post key return
  quit_step=$step
}
went_on() {
  since "$quit_step" | grep -q "browser: close of page $1 went on\$"
}
not_late() {
  ! since "$quit_step" | grep -q "browser: late leave question from page $1\$" || went_on "$1" ||
    fail "page $1's question at the quit was dropped as a late one, though its close hadn't gone on (#4131)"
}
reasked=
leave_all() {
  answered=$(since "$quit_step" | grep -c '^browser: dialog settled$' || true)
  for _ in $(seq 300); do
    kill -0 "$pid" 2>/dev/null || break
    if [ -n "${1:-}" ]; then
      not_late "$1"
      ! since "$quit_step" | grep -q "^browser: page $1 dialog Leave " || reasked=1
    fi
    settled=$(since "$quit_step" | grep -c '^browser: dialog settled$' || true)
    if [ "$settled" -gt "$answered" ]; then
      post key return
      answered=$settled
    fi
    sleep 0.1
  done
  exec 3>&-
  exited
}
asks_by() {
  wait_begins
  for _ in $(seq 100); do
    since "$quit_step" | grep -q "^browser: page $1 dialog Leave " && return 0
    not_late "$1"
    went_on "$1" && return 1
    kill -0 "$pid" 2>/dev/null || {
      ran_out "^browser: page $1 dialog Leave " "$quit_step" exited
      fail "the app exited: $2"
    }
    sleep 0.1
  done
  ran_out "^browser: page $1 dialog Leave " "$quit_step"
  fail "$2"
}
if [ -z "$fixed" ]; then
  reasked_note=" This engine is from before #4131's close generations, so a page that left at a quit another stopped wasn't asked again here."
  quit_asking ""
  leave_all
else
  reasked_note=" With two pages asking at a quit, one came only after its close had gone on, so a page that left at a quit another stopped wasn't asked again here."
  open_from_bar "${site}asks.html"
  two=$tab
  arm "$two" u "beside the one to reload"
  quit_asking ""
  leaving=
  wait_begins
  for _ in $(seq 100); do
    leaving=$(since "$quit_step" | grep -e "^browser: page $one dialog Leave " -e "^browser: page $two dialog Leave " |
      head -1 | cut -d' ' -f3)
    [ -z "$leaving" ] || break
    not_late "$one"
    not_late "$two"
    if went_on "$one" || went_on "$two" || ! kill -0 "$pid" 2>/dev/null; then
      break
    fi
    sleep 0.1
  done
  [ -n "$leaving" ] || went_on "$one" || went_on "$two" || fail "the quit asked neither page that asks before it's left"
  staying=$one
  [ "$leaving" != "$one" ] || staying=$two
  if [ -n "$leaving" ] && expect '^browser: dialog settled$' "the first page's question at the quit didn't settle" &&
    post key return &&
    expect "browser: close of page $leaving went on\$" "↩ on page $leaving's question didn't let its close go on" &&
    asks_by "$staying" "the quit didn't ask its second page"; then
    expect '^browser: dialog settled$' "the second page's question at the quit didn't settle"
    send key escape
    expect "^browser: page $staying dialog answered cancel\$" "Esc didn't answer the second page's question"
    expect "browser: close kept by page $staying\$" "Esc on page $staying's question didn't stop the quit"
    quit_asking ", after a quit one page left and another stopped"
    leave_all "$leaving"
    if [ -n "$reasked" ]; then
      reasked_note=" With two pages asking at a quit, the one that left asked again at the next quit, after the other stopped the first."
    elif ! went_on "$leaving"; then
      fail "page $leaving, which left at a quit page $staying stopped, didn't ask again at the next quit"
    fi
  else
    leave_all
  fi
fi
echo "ok: a page's alert, confirm and prompt ask over its card, answer with ↩ and Esc, and an alert"
echo "  comes back with its tab. In a split view it covers its own pane and rests there as the page"
echo "  beside takes a click or ⌃⇧2, the keys, Japanese input and a resize; a click on the resting"
echo "  card brings it live and one on its OK answers, the page beside on another site and the same:"
echo "  $out/dialog-alert-split-{two,same}-site-{rest,live}-{light,dark}.png. The confirm's Cancel and OK show the"
echo "  pointer on them. Leave site?"
echo "  stays with Esc and leaves with ↩. A site's sign-in cancels with Esc and signs in with ↩, and"
echo "  the password reaches no log. A link to Maps asks, and ↩ opens nothing. The link target shows"
echo "  and hides 20 times, between the command bar and a tab's menu, with no panic. A pinned tab"
echo "  closed from its row by its − or a middle-click, and a Favorite by its tile's Close Tab, while"
echo "  its page's alert is up, unloads, and ilo goes on. A page out of sight whose alert waits for its"
echo "  tab is let go by the idle check after 2 hours unseen, and ilo goes on (#3549)."
echo "  A reload asks Reload site?, and Esc stays.$slow_note$reasked_note"
[ -z "$covered" ] || echo "  Under another app's window in front of ilo's ($covered), the" \
  "link target and the hover card show under it, and the link target over ilo's window once it's" \
  "gone. Windows: $out/link-target-covered-ilo.png, $out/link-target-covered-away.png," \
  "$out/link-target-uncovered.png"
[ -z "$raised_over" ] || echo "  On X11 an alert stays $raised_over ilo's, in the window" \
  "manager's stacking, and has the keys again back in ilo's window."
[ -z "$background_dialog" ] || echo "  An alert that came with another app in front of ilo's" \
  "window ($background_dialog) went under that app's window and over ilo's, and took the keyboard" \
  "as ilo's window came to the front, with no caption of Windows' behind the window buttons there" \
  "or in the launch picture: $out/dialog-background.png $out/dialog-launch-picture.png"
[ -z "$came_back" ] || echo "  With the Library's search beside the page that had the keyboard," \
  "an alert that came once ilo was back from another app in front showed at once."
[ -z "$closed_dialog" ] || echo "  Alt+F4 in a page's dialog cancels it as Esc does, and the" \
  "dialog asks again, with no caption of Windows' behind the window buttons:" \
  "$out/dialog-after-close.png"
[ -z "$two_windows" ] || echo "  With two windows side by side, a row of the one behind shows its" \
  "card over that window, and a row of the one in front over the one in front:" \
  "$out/hover-card-window-behind.png"
