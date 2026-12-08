# check.sh runs this at 654.

page='data:text/html;charset=utf-8,<title>ready</title>
<body style="margin:0;height:100vh;background:linear-gradient(%23d9e2e6,%23f3f5f6)">'
shots=
for kind in selected float scrolls; do
  log="$out/mini-bar-$kind.log"
  rm -f "$saved" "$launch_frame"
  BROWSER_MINI_BAR=$kind BROWSER_URL="$page" "$browser" < /dev/null > "$log" 2>&1 &
  pid=$!
  await_load
  await '^browser: mini bar shown over [0-9]*$' || fail "the mini bar wasn't shown ($kind)"
  await '^browser: mini bar drawn over [0-9]*$' || fail "the mini bar didn't draw ($kind)"
  ../tools/window-screenshot.sh "$pid" "$out/mini-bar-$kind.png" || fail "no window to capture"
  shots="$shots $out/mini-bar-$kind.png"
  quit
done

serve
printf '%s' '<!doctype html><meta charset="utf-8"><title>-</title>
<style>
html { scrollbar-width: none }
body { margin: 0; min-height: 200vh; font: 16px sans-serif; background: rgb(243, 245, 246) }
section { position: absolute; background: rgb(217, 226, 230) }
#top { left: 30%; top: 0; width: 260px; height: 70px }
#bottom { left: 30%; bottom: 0; width: 260px; height: 70px }
#right { right: 0; top: 40%; width: 140px; height: 90px }
#outer { left: 10%; top: 140px; width: 380px; height: 220px; padding: 30px; box-sizing: border-box }
#inner { position: static; width: 100%; height: 100%; background: rgb(190, 205, 212) }
#field { position: absolute; left: 10%; top: 400px; width: 160px }
</style>
<section id="top" aria-label="Top"></section>
<section id="bottom" aria-label="Bottom"></section>
<section id="right" aria-label="Right"></section>
<section id="outer" aria-label="Outer"><section id="inner" aria-label="Inner"></section></section>
<input id="field" aria-label="Field" spellcheck="false" autocorrect="off">
<script>
let at = "-";
let key = "-";
addEventListener("keydown", (event) => { key = event.key; }, true);
let said;
addEventListener("mousedown", (event) => { at = Math.round(event.clientX) + "," + Math.round(event.clientY); });
setInterval(() => {
  const shows = getComputedStyle(inner).display == "none" ? "hidden" : "shown";
  const scheme = matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  const now = "scheme " + scheme + " view " + innerWidth + "x" + innerHeight + " inner " + shows + " key " + key + " field " + (field.value || "-") +
    " engine " + (/Chrome\//.test(navigator.userAgent) ? "chromium" : "safari") + " at " + at;
  if (now !== said) document.title = said = now;
}, 100);
</script>' > "$out/site/mini-bar.html"

host=${site#http://}
host=${host%%:*}
boosts="$profile_dir/Default/Boosts"
rm -rf "$boosts" "$profile_dir/Default/Boosts off" "$profile_dir/no-boosts"
mkdir -p "$boosts"
printf '%s\n' '/* The mini-bar run'"'"'s Boost. */' > "$boosts/$host.css"

log="$out/mini-bar-mode.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_LOG=keys BROWSER_DRIVE=1 BROWSER_URL="${site}mini-bar.html" "$browser" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await "^browser: boost shown $host " || fail "the app didn't give the core the site's Boost"
await '^browser: title [0-9]* scheme [a-z]* view [0-9]*x[0-9]* inner shown key - field - engine chromium at -$' || fail "the fixture page didn't draw"
tab=$(grep '^browser: title [0-9]* scheme ' "$log" | tail -1 | cut -d' ' -f3)
said() { grep "^browser: title $tab " "$log" | tail -1 | cut -d' ' -f4-; }
page_says() {
  for _ in $(seq 100); do
    said | grep -q "$1" && return 0
    sleep 0.1
  done
  fail "$2: the page says $(said)"
}

send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "ok: the mini bar showed and drew over a thing selected, with Hide and Put back, and the" \
    "pin either way. Windows:$shots"
  echo "skip: the mini bar in the mode. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
page_says ' at [0-9-]*,[0-9-]*$' "the page didn't say where the click landed"
landed=$(said | sed -n 's/.* at \([0-9-]*\),\([0-9-]*\)$/\1 \2/p')
left=$((${page_point% *} - ${landed% *}))
top=$((${page_point#* } - ${landed#* }))
page_at() { echo $(($1 + left)) $(($2 + top)); }
view() { said | sed -n 's/^scheme [a-z]* view \([0-9]*\)x\([0-9]*\) .*/\1 \2/p'; }
near() { [ $(($1 - $2)) -le 1 ] && [ $(($2 - $1)) -le 1 ]; }

if ! [ -e ../core/arrange.cc ] || ! engine_has ../core/arrange.cc ../core/api_page.cc; then
  exec 3>&-
  quit
  echo "ok: the mini bar showed and drew over a thing selected, with Hide and Put back, and the" \
    "pin either way. Windows:$shots"
  echo "skip: the mini bar in the mode. The engine has no Arrange core yet."
  exit 0
fi

arrange() {
  bar_command edit-boost "Edit Boost" "edit boost"
  expect "^browser: boost card $tab at " "$1: Edit Boost drew no card"
  send layout
  read -r bx by bw bh << EOF
$(grep "^browser: boost card $tab at " "$log" | tail -1 | cut -d' ' -f6-)
EOF
  send click $((bx + bw * 3 / 4)) $((by + bh - 26))
  expect "browser: tab $tab arrange on\$" "$1: the card's Arrange didn't turn the mode on"
}

bar_after() {
  for _ in $(seq 50); do
    placed=$(sed -n "$(($1 + 1)),\$p" "$log" | grep '^browser: mini bar at ' | tail -1 |
      sed 's/^browser: mini bar at //')
    [ -n "$placed" ] && return 0
    sleep 0.1
  done
  fail "$2: the UI asked for no mini bar after $3. Lines since: $(sed -n "$(($1 + 1)),\$p" "$log" | grep '^browser: \(arrange\|mini bar\)' | tail -8)"
}
bar_back() {
  for _ in $(seq 50); do
    placed=$(grep '^browser: mini bar at ' "$log" | tail -1 | sed 's/^browser: mini bar at //')
    [ "$placed" = "$inner_bar" ] && return 0
    sleep 0.1
  done
  fail "the mini bar didn't go back over Inner ($inner_bar) after $1, but stayed at $placed. Lines: $(grep '^browser: \(arrange\|mini bar\)' "$log" | tail -6)"
}
bar_is() {
  set -- "$1" "$2" $placed
  x=$3 y=$4 w=$5 h=$6 sx=$8 sy=$9 sw=${10} sh=${11} px=${13} py=${14} pw=${15} ph=${16}
  [ "$x" -ge $((px + 7)) ] && [ $((x + w)) -le $((px + pw - 7)) ] &&
    [ "$y" -ge $((py + 7)) ] && [ $((y + h)) -le $((py + ph - 7)) ] ||
    fail "$2: the mini bar ($x $y ${w}x$h) went past the page ($px $py ${pw}x$ph), 8 inside its edges"
  case $1 in
    over) [ $((y + h)) -le $((sy - 7)) ] && [ $((y + h)) -ge $((sy - 9)) ] ;;
    under) [ "$y" -ge $((sy + sh + 7)) ] && [ "$y" -le $((sy + sh + 9)) ] ;;
  esac || fail "$2: the mini bar ($x $y ${w}x$h) isn't 8 $1 the thing selected ($sx $sy ${sw}x$sh)"
  if near $((x + w)) $((sx + sw)); then
    :
  elif [ $((sx + sw)) -gt $((px + pw - 8)) ] && near $((x + w)) $((px + pw - 8)); then
    :
  else
    fail "$2: the mini bar's right end ($((x + w))) is neither at the thing's ($((sx + sw))) nor 8 inside the page's"
  fi
}
select_thing() {
  n=$(wc -l < "$log")
  send click $(page_at "$2" "$3")
  expect "^browser: arrange $tab Selected .* selected .* $1\$" "a click on $1 in Arrange didn't select it"
  bar_after "$n" "selecting $1" "the click on $1"
}
hide() {
  set -- $placed
  send move $(($1 + $3 / 2)) $(($2 + $4 / 2))
  send click $(($1 + $3 / 2)) $(($2 + $4 / 2))
  expect 'browser: tab [0-9]* arrange hid ' "the mini bar's Hide didn't hide the thing selected"
  page_says ' inner hidden ' "the mini bar's Hide didn't hide Inner"
}

foot_lines() { since | grep '^browser: \(arrange [0-9]* \)\?foot bar' | tail -6; }
float_inner() {
  set -- "$1" $(page_at $((vw2 / 10 + 190)) 250) $(page_at $((vw2 / 2)) $((vh2 / 2 + 60)))
  send press $2 $3 cmd
  send dragto $2 $(($3 + 6)) cmd
  expect "^browser: arrange $tab Carrying " "$1: a press on Inner and 6 pt didn't lift it"
  send dragto $4 $5 cmd
  send release $4 $5 cmd
  expect "^browser: arrange $tab Selected Floats selected" "$1: letting go with the free key held didn't float Inner"
  expect "^browser: arrange $tab foot bar: Inner .* | Undo on, Reset on\$" \
    "$1: the foot bar didn't say Inner floats and offer Undo and Reset. Its lines: $(foot_lines)"
  expect '^browser: foot bar drawn over [0-9]*$' "$1: the foot bar didn't draw"
  foot_bar_sized "$1"
}
foot_bar_sized() {
  sizes=$(grep '^browser: foot bar drew ' "$log" | sed 's/.* drew \([0-9]*\)x\([0-9]*\) in \([0-9]*\)x\([0-9]*\)$/\1 \2 \3 \4/')
  [ -n "$sizes" ] || fail "$1: the foot bar didn't say the size it drew at. Its lines: $(foot_lines)"
  while read -r w h ww wh; do
    near "$w" "$ww" && near "$h" "$wh" && continue
    fail "$1: the foot bar drew new words, ${w}x$h, in a window still ${ww}x$wh. Before it: $(grep -B6 "^browser: foot bar drew ${w}x$h in ${ww}x$wh\$" "$log" | grep 'foot bar' | head -6)"
  done <<EOF
$sizes
EOF
}
press_foot_bar() {
  set -- "$1" "$2" $(grep "^browser: foot bar $1 at " "$log" | tail -1 | cut -d' ' -f6-)
  [ -n "${6:-}" ] || fail "$2: the foot bar never drew its $1. Its lines: $(foot_lines)"
  send move $(($3 + $5 / 2)) $(($4 + $6 / 2))
  send click $(($3 + $5 / 2)) $(($4 + $6 / 2))
  expect "^browser: foot bar $1 pressed\$" "$2: a click on the foot bar's $1 at $3 $4 ${5}x$6 didn't press it"
}
foot_bar_steps() {
  float_inner "the float before the foot bar's Undo $1"
  ../tools/window-screenshot.sh "$pid" "$out/mini-bar-foot-$3.png" || fail "no window to capture"
  pinned="$pinned $out/mini-bar-foot-$3.png"
  $2
  press_foot_bar arrange-undo "Undo $1"
  expect "^browser: arrange $tab foot bar: [^|]*\$" "Undo $1 left the foot bar offering it. Its lines: $(foot_lines)"
  float_inner "the float before the foot bar's Reset $1"
  $2
  press_foot_bar arrange-reset "Reset $1"
  expect "browser: tab $tab arrange saved 0 changes\$" "Reset $1 didn't have the core take the float back"
  expect "^browser: arrange $tab foot bar: [^|]*\$" "Reset $1 left the foot bar offering it. Its lines: $(foot_lines)"
}
page_keeps_keys() {
  send key up
  expect 'browser: \[keys\] .* before the page: arrange$' "↑ after a press on the foot bar didn't go through the page"
}
ui_keys() { send click $sidebar_point; }

look=$(said | cut -d' ' -f2)
arrange "the Space's look"
read -r vw vh << EOF
$(view)
EOF
pinned=
for each in "Top $((vw * 3 / 10 + 130)) 35 under" "Bottom $((vw * 3 / 10 + 130)) $((vh - 63)) over" \
  "Right $((vw - 70)) $((vh * 4 / 10 + 45)) over" "Inner $((vw / 10 + 190)) 250 over"; do
  set -- $each
  select_thing "$1" "$2" "$3"
  bar_is "$4" "$1, at the page's $(echo "$1" | tr '[:upper:]' '[:lower:]')"
  ../tools/window-screenshot.sh "$pid" "$out/mini-bar-mode-$1.png" || fail "no window to capture"
  pinned="$pinned $out/mini-bar-mode-$1.png"
done

inner_bar=$placed
send key up
expect 'browser: \[keys\] .* before the page: arrange$' "↑ with the page focused went to the page"
expect "^browser: arrange $tab Selected .* Outer\$" "↑ with the page focused didn't select the box around Inner"
send key down
expect 'browser: \[keys\] .* before the page: arrange$' "↓ with the page focused went to the page"
expect "^browser: arrange $tab Selected .* Inner\$" "↓ with the page focused didn't select Inner again"
bar_back "↓ with the page focused"
hide
send key z cmd
expect 'browser: \[keys\] .* before the page: arrange$' "⌘Z with the page focused went to the page"
page_says ' inner shown ' "⌘Z with the page focused didn't bring back the Inner that Hide hid"

select_thing Inner $((vw / 10 + 190)) 250
send resize "$vw" $((vh + 40))
for _ in $(seq 50); do
  [ "$(view)" != "$vw $vh" ] && break
  sleep 0.1
done
read -r vw2 vh2 << EOF
$(view)
EOF
[ "$vw2" != "$vw" ] || fail "the resize didn't change the page's width ($vw)"
n=$(wc -l < "$log")
send move $(page_at $((vw2 / 10 + 190)) 200)
send move $(page_at $((vw2 / 10 + 200)) 210)
bar_after "$n" "the resize" "the resize and the pointer back over the page"
bar_is over "Inner, after the resize"
set -- $placed
near $(($6 - ${11})) $((vw2 / 10 + 30)) ||
  fail "after the resize the bar is over a thing $(($6 - ${11})) into the page, not Inner, now $((vw2 / 10 + 30)) in"
../tools/window-screenshot.sh "$pid" "$out/mini-bar-mode-resized.png" || fail "no window to capture"
pinned="$pinned $out/mini-bar-mode-resized.png"

stacked=
if [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ] && ! sway_xwayland; then
  inner_bar=$placed
  set -- $placed
  was_x=$6 was_y=$7
  n=$(wc -l < "$log")
  send scroll $(page_at $((vw2 / 2)) $((vh2 / 2))) 1 1
  for _ in $(seq 50); do
    bar_after "$n" "the scroll" "a notch of the wheel over the page"
    set -- $placed
    [ "$7" != "$was_y" ] && break
    sleep 0.1
  done
  for _ in $(seq 50); do
    since=$(sed -n "$((n + 1)),\$p" "$log" | grep '^browser: mini bar \(hidden\|shown\)$')
    hides=$(printf '%s\n' "$since" | grep -c 'hidden$')
    last=$(printf '%s\n' "$since" | tail -1)
    [ "$hides" -gt 0 ] && [ "$last" = 'browser: mini bar shown' ] && break
    sleep 0.1
  done
  [ "$hides" -gt 0 ] && [ "$last" = 'browser: mini bar shown' ] ||
    fail "the mini bar didn't hide as the page scrolled and show again once it rested. Lines since the scroll: $(sed -n "$((n + 1)),\$p" "$log" | grep '^browser: \(arrange\|mini bar\)' | tail -8)"
  bar_after "$n" "the scroll's rest" "the bar shown again"
  set -- $placed
  [ "$7" -lt "$was_y" ] && [ "$6" = "$was_x" ] ||
    fail "after a notch down the bar is over a thing at $6 $7, not Inner moved up from $was_x $was_y"
  if [ $(($2 + $4)) -le "$7" ]; then
    bar_is over "Inner, after the scroll"
  else
    bar_is under "Inner, after the scroll"
  fi
  ../tools/window-screenshot.sh "$pid" "$out/mini-bar-mode-scrolled.png" || fail "no window to capture"
  pinned="$pinned $out/mini-bar-mode-scrolled.png"
  set -- $placed
  bar_at="$(($1 + $3 / 2)) $(($2 + $4 / 2))"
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
  for _ in $(seq 10); do
    stacking=$(python3 -I check/x11-stacking.py "$cover" "$pid" $bar_at 2>&1) && stacked=1 && break
    sleep 0.1
  done
  [ -n "$stacked" ] ||
    fail "the mini bar isn't under another app's window raised over ilo's, at $bar_at: $stacking"
  printf '%s\n' "$stacking" > "$out/mini-bar-raised-over-stacking.json"
  exec 7>&-
  wait "$other_app" 2> /dev/null || true
  send window 1
  case $stacking in
    *'"beside"'*) stacked="beside another app's window a tiling manager put beside" ;;
    *) stacked="under another app's window raised over ilo's" ;;
  esac
  send scroll $(page_at $((vw2 / 2)) $((vh2 / 2))) -1 1
  bar_back "the scroll back up"
fi

send click $(page_at $((vw2 / 10 + 190)) 250)
foot_bar_steps "with the page focused" : "$look"
page_keeps_keys

send click $(page_at $((vw2 / 10 + 190)) 250)
send key escape
expect 'browser: \[keys\] .* before the page: zap or arrange$' "escape with the page focused went to the page"
expect "browser: tab $tab arrange off\$" "escape with the page focused didn't end Arrange"
expect '^browser: arrange foot bar none$' "the foot bar stayed after escape ended Arrange"

send click $sidebar_point
post rightclick 100 112
expect "^browser: menu shown $(cased "Change Space Icon…, Rename Space…, $colors, ")" "the Space's menu didn't offer its theme"
send choose "$(cased 'Edit Theme Color…')"
expect '^browser: theme picker drawn$' "the theme picker didn't draw itself on screen"
send clickkey $(panel_at palette 1)
expect '^browser: colored space [0-9]* [0-9a-f]*$' "the first palette didn't colour the Space"
other=dark
[ "$look" != dark ] || other=light
send clickkey $(panel_at look $other)
expect "^browser: themed space [0-9]* .*appearance=$other" "the theme picker didn't make the Space's theme $other"
send key escape
expect '^browser: theme picker hidden$' "escape didn't close the theme picker"
arrange "the other look"
select_thing Inner $((vw2 / 10 + 190)) 250
inner_bar=$placed
../tools/window-screenshot.sh "$pid" "$out/mini-bar-mode-$other.png" || fail "no window to capture"
pinned="$pinned $out/mini-bar-mode-$other.png"
send click $sidebar_point
send key up
expect "^browser: arrange $tab Selected .* Outer\$" "↑ with the UI focused didn't select the box around Inner"
none_since 'before the page: arrange$' || fail "↑ with the UI focused went through the page"
send key down
expect "^browser: arrange $tab Selected .* Inner\$" "↓ with the UI focused didn't select Inner again"
bar_back "↓ with the UI focused"
hide
send key z cmd
page_says ' inner shown ' "⌘Z with the UI focused didn't bring back the Inner that Hide hid"
send key escape
expect "browser: tab $tab arrange off\$" "escape with the UI focused didn't end Arrange"
arrange "the foot bar with the UI focused"
send click $(page_at $((vw2 / 10 + 190)) 250)
expect "^browser: arrange $tab Selected .* Inner\$" "a click on Inner didn't select it for the foot bar"
foot_bar_steps "with the UI focused" ui_keys "$other"
ui_keys
press_foot_bar arrange-done "Done with the UI focused"
expect "browser: tab $tab arrange off\$" "the foot bar's Done with the UI focused didn't end Arrange"
expect '^browser: arrange foot bar none$' "the foot bar stayed after its Done"
arrange "Done with the page focused"
send click $(page_at $((vw2 / 10 + 190)) 250)
expect "^browser: arrange $tab Selected .* Inner\$" "a click on Inner didn't select it for the foot bar's Done"
press_foot_bar arrange-done "Done with the page focused"
expect "browser: tab $tab arrange off\$" "the foot bar's Done with the page focused didn't end Arrange"
expect '^browser: arrange foot bar none$' "the foot bar stayed after its Done"
grep -q 'before the page: \(zap or \)\?arrange$' "$log" || fail "no key went through the page in the run"

composing=
if [ "$(uname)" = Darwin ]; then
  send click $(page_at $((vw2 / 10 + 80)) 412)
  arrange "Japanese input"
  send click $(page_at $((vw2 / 10 + 80)) 412)
  expect "^browser: arrange $tab Selected .* Field\$" "a click on the field in Arrange didn't select it"
  send state
  in_browser RenderWidgetHostViewCocoa "after the click on the field in Arrange"
  n=$(wc -l < "$log")
  send ime on
  send type nihongo
  page_says ' field nihongo ' "the field didn't show the composition with Arrange on"
  send key down
  send key escape
  page_says ' field - ' "escape in the composition didn't cancel it"
  sed -n "$((n + 1)),\$p" "$log" | grep -q -e "before the page: \(zap or \)\?arrange\$" \
    -e "^browser: arrange $tab Selected" -e "^browser: tab $tab arrange off\$" &&
    fail "Arrange took a key from the composition: $(sed -n "$((n + 1)),\$p" "$log" | grep 'arrange' | tail -4)"
  send type nihongo
  send key space
  page_says ' field 日本語 ' "space didn't convert the composition with Arrange on"
  send key return
  send ime off
  page_says ' field 日本語 ' "return didn't commit the composition with Arrange on"
  send key escape
  expect 'browser: \[keys\] .* before the page: zap or arrange$' "escape after the composition went to the page"
  expect "browser: tab $tab arrange off\$" "escape after the composition didn't end Arrange"
  composing=1
fi

exec 3>&-
quit

safari=
if [ "$(uname)" = Darwin ] && [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 14 ]; then
  forget_engine_sites
  log="$out/mini-bar-safari.log"
  step=0
  rm -f "$saved" "$launch_frame"
  BROWSER_LOG=keys BROWSER_DRIVE=1 BROWSER_STREAMING_TEST_HOST="$host" BROWSER_URL="${site}mini-bar.html" \
    "$browser" < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await_load
  await '^browser: title [0-9]* scheme [a-z]* view [0-9]*x[0-9]* inner shown key - field - engine [a-z]* at -$' ||
    fail "the fixture page didn't draw with the streaming host"
  grep -q ' engine chromium at -$' "$log" && fail "the streaming host's page opened in Chromium, not Safari's engine"
  tab=$(grep '^browser: title [0-9]* scheme ' "$log" | tail -1 | cut -d' ' -f3)
  send key l cmd
  bar_shown "⌘L didn't open the command bar"
  send type boost
  expect '^browser: command bar commands "boost": ' "the command bar found nothing for boost"
  offers=$(grep '^browser: command bar commands "boost": ' "$log" | tail -1)
  echo "$offers" | grep -q 'New Boost\|Edit Boost' &&
    fail "the command bar offered a Boost over Safari's engine's page: $offers"
  send key escape
  bar_hidden "escape didn't close the command bar"
  grep -q "^browser: boost card $tab opened\$" "$log" && fail "a Boost's card opened over Safari's engine's page"
  send click $page_point
  page_says ' at [0-9-]*,[0-9-]*$' "the click didn't reach Safari's engine's page"
  send state
  in_browser BrowserCoreWebView "after a click on Safari's engine's page"
  for each in "up ArrowUp" "down ArrowDown" "z,cmd z" "escape Escape"; do
    chord=${each% *} seen=${each#* }
    n=$(wc -l < "$log")
    send key ${chord%,*} $(echo "$chord" | grep -o 'cmd$')
    page_says " key $seen " "Safari's engine's page didn't see ${chord%,*}"
    sed -n "$((n + 1)),\$p" "$log" | grep 'before the page: ' | grep -qv 'before the page: page$' &&
      fail "${chord%,*} in Safari's engine's page went elsewhere: $(sed -n "$((n + 1)),\$p" "$log" | grep 'before the page' | tail -2)"
  done
  out_and_back() {
    send key $2
    expect "^browser: tab $tab focus left its page at the $3, kept by the app\$" \
      "$1 from the field didn't leave Safari's engine's page for the app"
    expect "^browser: sidebar keyed $tab\$" "$1 out of Safari's engine's page didn't ring the tab's row"
    expect "^browser: sidebar ring $tab at " "$1 out of Safari's engine's page didn't draw the row's ring"
    left=$step
    send state
    in_browser AccessKitSubclassOfGPUIView "after $1 out of Safari's engine's page"
    ../tools/window-screenshot.sh "$pid" "$out/mini-bar-safari-$3-row.png" || fail "no window to capture"
    send key $2
    expect "^browser: ring gave the page its $4 control\$" "$1 from the ring didn't go into Safari's engine's page"
    sed -n "/^browser: drive $left: /,/^browser: drive $step: /p" "$log" |
      grep -c '^browser: \(sidebar keyed\|strip keyed\|ring gave the page\) ' | grep -qx 1 ||
      fail "the ring moved on from the tab's row by itself after $1 out of Safari's engine's page"
    send type $5
    page_says " field $5 " "$1 from the ring didn't give Safari's engine's page its field, its text selected"
  }
  send click $page_point
  send key tab
  send type a
  page_says ' field a ' "Tab in Safari's engine's page didn't focus its field"
  out_and_back Tab tab end first b
  out_and_back ⇧Tab "tab shift" start last c
  send click $sidebar_point
  n=$(wc -l < "$log")
  for chord in up down "z cmd" escape; do
    send key $chord
  done
  sed -n "$((n + 1)),\$p" "$log" | grep -q 'before the page: ' &&
    fail "a key with the UI focused went through Safari's engine's page: $(sed -n "$((n + 1)),\$p" "$log" | grep 'before the page' | tail -2)"
  grep -q "^browser: tab $tab arrange \|^browser: arrange $tab " "$log" &&
    fail "Arrange ran over Safari's engine's page: $(grep 'arrange' "$log" | tail -3)"
  exec 3>&-
  quit
  forget_engine_sites
  safari=1
fi
echo "ok: the mini bar showed and drew over a thing selected, with Hide and Put back, and the pin" \
  "either way. Windows:$shots"
echo "ok: in the mode the bar sat over things at the page's top, bottom and right edges and in its" \
  "middle, inside the page, and followed Inner after a resize; ↑, ↓, the bar's Hide, ⌘Z and escape" \
  "worked with the page focused and with the UI, in $look and $other, and so did the foot bar's" \
  "Undo, Reset and Done. Windows:$pinned"
[ -z "$stacked" ] || echo "ok: on X11 the mini bar followed Inner through a scroll after the" \
  "resize, and stayed with ilo's window, $stacked, where the UI put it."
[ -z "$composing" ] || echo "ok: Japanese input in a field on the page kept ↓ and escape while it" \
  "composed with Arrange on, and the mode had escape again once it committed."
[ -z "$safari" ] || echo "ok: over Safari's engine's page the command bar offered no Boost of the" \
  "site, ↑, ↓, ⌘Z and escape went to the page with it focused and to the UI with the UI, and Tab" \
  "and ⇧Tab left the page for the tab's row and went back into its field from there."
