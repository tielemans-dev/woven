# check.sh runs this at 40.

page=$(base64 << 'HTML' | tr -d '\n'
<!doctype html>
<title>loading</title>
<style>
  body { font: 16px/1.5 system-ui; margin: 0 auto; max-width: 720px; padding: 0 16px }
  .card { margin: 16px 0; padding: 16px; border-radius: 12px; box-shadow: 0 2px 8px rgb(0 0 0 / 15%) }
</style>
<script>
  const text = "The quick brown fox jumps over the lazy dog. ".repeat(12);
  for (let i = 0; i < 300; i++) {
    document.write(`<div class=card style="background: hsl(${(i * 37) % 360} 70% 92%)"><h2>Section ${i}</h2><p>${text}</p></div>`);
  }
  // requestAnimationFrame runs once per frame the page draws, so the gaps between its calls are
  // frame times. Frames count while scroll events arrive. A frame slower than 60 Hz shows as a
  // stutter on any display.
  const intervals = [];
  let last = 0, lastScroll = 0, measuring = false;
  addEventListener("scroll", () => {
    lastScroll = performance.now();
    if (!measuring) {
      measuring = true;
      requestAnimationFrame(frame);
    }
  }, { passive: true });
  function frame(time) {
    if (last && time - lastScroll < 20) intervals.push(time - last);
    last = time;
    if (performance.now() - lastScroll < 300) return requestAnimationFrame(frame);
    // A scroll after the pause, as when the session stalls mid-scroll, counts on from here.
    measuring = false;
    const sorted = [...intervals].sort((a, b) => a - b);
    const at = q => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))].toFixed(1);
    const fps = Math.round(1000 * intervals.length / intervals.reduce((a, b) => a + b, 0));
    const slow = intervals.filter(i => i > 1000 / 60).length;
    document.title = `frames ${intervals.length} fps ${fps} median ${at(0.5)} p99 ${at(0.99)} max ${at(1)} slow ${slow} scrolled ${Math.round(scrollY)}`;
  }
  // An f takes the page full screen, as the full-screen button of a video does, and an x leaves it,
  // as the same button does in full screen.
  addEventListener("keydown", e => {
    if (e.metaKey) return;
    if (e.key == "f") document.documentElement.requestFullscreen();
    if (e.key == "x" && document.fullscreenElement) document.exitFullscreen();
  });
  // The title says whether the document is full screen, each time that changes.
  document.addEventListener("fullscreenchange", () => {
    document.title = `fullscreen ${document.fullscreenElement ? 1 : 0}`;
  });
  // Each resize counts in the title, with the size it left the page at.
  let resizes = 0;
  addEventListener("resize", () => {
    document.title = `resized ${++resizes} times, to ${innerWidth}x${innerHeight}`;
  });
  // After an n, the page goes to another site, one.html on the check server, when its window loses
  // the keyboard, so a new page commits while the command bar is open.
  let leave = false;
  addEventListener("keydown", e => leave ||= e.key == "n");
  addEventListener("blur", () => leave && (location = location.hash.slice(1).replace(/wait$/, "one.html")));
  // A w opens the page the fragment names in a tab.
  addEventListener("keydown", e => e.key == "w" && window.open(location.hash.slice(1)));
  // A g opens gap.html from the check server in a tab.
  addEventListener("keydown", e => e.key == "g" && window.open(location.hash.slice(1).replace(/wait$/, "gap.html")));
  requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
</script>
HTML
)
log="$out/window.log"
step=0
rm -f "$saved" "$launch_frame"
serve
printf '%s' '<!doctype html><title>loading</title>
<style>html { background: rgb(224 90 0) } div { position: fixed; inset: 0 0 0 auto; width: 60px; background: rgb(0 90 224) }</style>
<div></div>
<script>
let armed = false;
addEventListener("resize", () => {
  if (!armed) return;
  armed = false;
  const start = performance.now();
  while (performance.now() - start < 6000);
  requestAnimationFrame(() => setTimeout(() => document.title = "gap drew"));
});
requestAnimationFrame(() => setTimeout(() => (armed = true, document.title = "gap ready")));
</script>' > "$out/site/gap.html"
url="data:text/html;base64,$page#${site}wait"
motion=
if [ "$(uname)" = Darwin ] || windows; then
  motion=full
fi
if ublock_selfie; then
  echo "window: the profile has uBlock Origin's selfie"
else
  selfie_launch "$url" "$out/window-selfie.log"
  echo "window: uBlock Origin wrote its selfie $selfie_at s into a launch before the run's"
fi
launched=$(date +%s)
BROWSER_DRIVE=1 BROWSER_MOTION=$motion BROWSER_URL="$url" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the scrolling page didn't draw"

check_buttons() {
  buttons=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout buttons' |
    cut -d' ' -f4-)
  expected="20.0,22.0 43.0,22.0 66.0,22.0"
  { [ "${2:-}" = hidden ] || windows; } && expected="hidden hidden hidden"
  [ "$buttons" = "$expected" ] || fail "$1: the window's buttons are at $buttons, not $expected"
}
capture() {
  wayland=
  [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ] && wayland=1 && start=$(date +%s%N)
  ../tools/window-screenshot.sh "$pid" "$1" || fail "no window to capture"
  tries=1
  redraw=
  [ -n "$wayland" ] || return 0
  while ! "$2" "$1" && [ $tries -lt 100 ]; do
    ../tools/window-screenshot.sh "$pid" "$1" || fail "no window to capture"
    tries=$((tries + 1))
  done
  redraw="$(( ($(date +%s%N) - start) / 1000000 )) ms, capture $tries"
}
full_screen_done() {
  steps="did laid drawn"
  [ "$(uname)" = Darwin ] || steps="laid drawn"
  for each in $steps; do
    expect "^browser: full screen $1 $each " "a page's full screen $1 had no \"$each\" step"
  done
}
full_screen_times() {
  steps=$(sed -n "$1,${2}p" "$log" | awk -v way="$3" '
    function between(name, from, to) {
      if ((from in t) && (to in t)) print name, t[to] - t[from]
    }
    function flush() {
      between("report", "asked", "told")
      between("toggle", "told", "will")
      between("placed", "will", "laid")
      between("drawn", "will", "drawn")
      between("transition", "will", "did")
      between("to-drawn", "asked", "drawn")
      between("total", "asked", "did")
      delete t
    }
    $1 == "browser:" && $2 == "full" && $3 == "screen" && $4 == way {
      if ($5 == "asked") flush()
      if (!($5 in t)) t[$5] = $(NF - 1)
    }
    END { flush() }')
  for each in report toggle placed drawn transition to-drawn total; do
    echo "$steps" | awk -v name="$each" '$1 == name { print $2 }' | sort -n |
      awk -v name="$each" '{ v[NR] = $1 } END { if (NR) printf "%s %.1f, ", name, v[int((NR + 1) / 2)] }'
  done
}
page_resizes() {
  count=$(grep '^browser: title [0-9]* resized ' "$log" | tail -1 | cut -d' ' -f5)
  echo "${count:-0}"
}
resized_once() {
  line="resized $((resizes + 1)) times, to $2"
  await "^browser: title [0-9]* $line\$" || true
  last=$(grep '^browser: title [0-9]* resized ' "$log" | tail -1 | cut -d' ' -f4-)
  [ "$last" = "$line" ] || fail "$1: after $resizes resizes the page was $last, not once to $2"
}
check_layout "at launch"
check_buttons "at launch"

if windows; then
  page_rect() {
    send layout
    rect=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout' | sed -n \
      's/^browser: layout content \([0-9]*\)x\([0-9]*\),.*WebContentsViewCocoa \(-*[0-9]*\),\(-*[0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4 \5 \6/p')
  }
  page_rect
  at_100=$rect
  [ -n "$at_100" ] || fail "the layout named no page at launch"
  for percent in 150 100 125 100; do
    send dpi "$percent"
    page_rect
    python3 -I - "$percent" $at_100 $rect << 'PY' ||
import math, sys
s = int(sys.argv[1]) / 100
cw, ch, x, y, w, h = map(int, sys.argv[2:8])
cw2, ch2, x2, y2, w2, h2 = map(int, sys.argv[8:14])
# The insets at 100%, in DIPs: the layout's y counts from the content's bottom.
left, bottom, right, top = x, y, cw - x - w, ch - y - h
# The core's layout: the content in DIPs at the scale, floored, inset, and scaled to pixels.
fw = math.floor(cw2 / s) - left - right
fh = math.floor(ch2 / s) - top - bottom
px_left, px_top = math.floor(left * s), math.floor(top * s)
px_right, px_bottom = math.ceil((left + fw) * s), math.ceil((top + fh) * s)
want = (px_left, ch2 - px_bottom, px_right - px_left, px_bottom - px_top)
got = (x2, y2, w2, h2)
if any(abs(a - b) > 1 for a, b in zip(want, got)):
    sys.exit(f"at {sys.argv[1]}% the page is {got[0]},{got[1]} {got[2]}x{got[3]} in {cw2}x{ch2}, "
             f"not {want[0]},{want[1]} {want[2]}x{want[3]}")
PY
      fail "the page didn't fill the content area at the new display's scale"
  done
fi

if windows; then
  read -r scale_at scale_least scale_most << EOF
$(python3 -I check/scale.py get)
EOF
  if [ -z "$scale_most" ] || [ "$scale_most" -le "$scale_at" ]; then
    echo "SKIP: the display's scale is at its largest ($scale_at of $scale_least to $scale_most)"
  else
    run_undo="python3 -I check/scale.py set $scale_at"
    insets() {
      set -- $rect
      echo "$3 $4 $(($1 - $3 - $5)) $(($2 - $4 - $6))"
    }
    same_insets() {
      echo "$1 $2" | awk '{ for (i = 1; i <= 4; i++) if ((d = $i - $(i + 4)) > 1 || d < -1) exit 1 }'
    }
    bar_now() {
      send overlays
      bar=$(grep '^browser: overlays shown ' "$log" | tail -1 | cut -d' ' -f4- |
        sed 's/ at [0-9-]*,[0-9-]*//g')
    }
    page_inset() {
      for _ in $(seq 20); do
        page_rect
        set -- "$1" "$2" $rect
        [ "$3x$4" != "$2" ] && same_insets "$1" "$(insets)" && return 0
        sleep 0.5
      done
      return 1
    }
    send key l cmd
    expect '^browser: command bar shown$' "⌘L didn't open the command bar before the scale changed"
    page_rect
    rect_before=$rect insets_before=$(insets)
    set -- $rect
    content_before="$1x$2"
    bar_now
    bar_before=$bar
    python3 -I check/scale.py set $((scale_at + 1)) > /dev/null
    page_inset "$insets_before" "$content_before" ||
      fail "a step up the display's scale left the page at $rect in the content, not inset by $insets_before"
    ../tools/window-screenshot.sh "$pid" "$out/display-scaled.png" || fail "no window to capture"
    bar_now
    [ "$bar" = "$bar_before" ] ||
      fail "the command bar's window was $bar at the display's new scale, not $bar_before"
    python3 -I check/scale.py set "$scale_at" > /dev/null
    run_undo=
    for _ in $(seq 20); do
      page_rect
      [ "$rect" = "$rect_before" ] && break
      sleep 0.5
    done
    [ "$rect" = "$rect_before" ] ||
      fail "back at the display's scale the page was at $rect in the content, not $rect_before"
    bar_now
    [ "$bar" = "$bar_before" ] ||
      fail "the command bar's window was $bar back at the display's scale, not $bar_before"
    send key escape
    expect '^browser: command bar hidden$' "escape didn't close the command bar"
  fi
fi

first=$(today)
unpainted() {
  set -- $1 $2
  case $4 in
  light) [ "$1" -ge 251 ] && [ "$2" -ge 251 ] && [ "$3" -ge 251 ] ;;
  *) [ "$1" -le 4 ] && [ "$2" -le 4 ] && [ "$3" -le 4 ] ;;
  esac
}
unpainted_seen=
for scheme in light dark; do
  item=Light hex=ffffff
  [ $scheme = light ] || item=Dark hex=000000
  send menu "Appearance › $item"
  expect "^browser: appearance $scheme\$" "View › Appearance › $item didn't change the appearance"
  send click $page_point
  send key w
  expect "^browser: tab [0-9]* opened by $first in the foreground\$" "the page didn't open a tab"
  tab=$(grep '^browser: tab [0-9]* opened by' "$log" | tail -1 | cut -d' ' -f3)
  expect "^browser: page $tab back 0 forward 0 loading 1 \(${site}wait\)*\$" \
    "a tab opened to a page that hasn't come doesn't say it's loading"
  for _ in $(seq 20); do
    ../tools/window-screenshot.sh "$pid" "$out/before-paint-$scheme.png" ||
      fail "no window to capture"
    seen=$(pixel "$out/before-paint-$scheme.png" 0.6 0.5)
    unpainted "$seen" $scheme && break
  done
  unpainted "$seen" $scheme ||
    fail "with View › Appearance › $item, a page that hasn't drawn shows $seen, not #$hex"
  [ "$(grep '^browser: page color ' "$log" | tail -1)" = "browser: page color $hex" ] ||
    fail "with View › Appearance › $item, the core wasn't given #$hex for a page not yet drawn"
  unpainted_seen="$unpainted_seen $scheme $seen,"
  send key w cmd
  expect_tabs "$first" "$first" "after closing the tab of the page that hasn't come"
done
send menu "Appearance › Automatic"
expect '^browser: appearance automatic$' \
  "View › Appearance › Automatic didn't give back the system's appearance"
send click $page_point

if [ "$(uname)" = Linux ]; then
  for to in 600 1200 1800 2400 3000; do
    send scroll $page_point 1 5
    await "^browser: title [0-9]* frames .* scrolled $to\$" || break
  done
else
  send scroll $page_point 10 300
fi
expect '^browser: title [0-9]* frames' "scrolling didn't move the page"
await '^browser: title [0-9]* frames .* scrolled 3000$' || true
timing=$(grep '^browser: title [0-9]* frames' "$log" | tail -1 | sed 's/^browser: title [0-9]* //')
echo "$timing" | grep -q ' scrolled 3000$' || fail "the page didn't scroll by exactly 3000 points: $timing"
frames=$(echo "$timing" | sed 's/^frames \([0-9]*\) .*/\1/')
slow=$(echo "$timing" | sed 's/.* slow \([0-9]*\) .*/\1/')
if [ "$(uname)" = Linux ]; then
  timing="$timing, in a headless session, not judged"
elif windows; then
  timing="$timing, on Windows, which runs the check in a VM, not judged"
elif [ "$(sysctl -n kern.hv_vmm_present)" = 1 ]; then
  timing="$timing, in a VM, not judged"
elif [ $((slow * 100)) -gt "$frames" ]; then
  fail "more than 1% of frames took longer than 1/60 s: $timing"
fi

send resize 1000 700
check_layout "after a resize"
check_buttons "after a resize"
send key g
expect "^browser: tab [0-9]* opened by $first in the foreground\$" "the page didn't open gap.html"
tab=$(grep '^browser: tab [0-9]* opened by' "$log" | tail -1 | cut -d' ' -f3)
await "^browser: title $tab gap ready\$" || fail "gap.html didn't draw"
send resize 1200 700
expect '^browser: drawn at 1200x700$' "the window didn't draw widened over gap.html"
widened() { [ "$(pixel "$1" 0.97 0.5)" != "63 63 63" ]; }
capture "$out/resize-gap.png" widened
grep -q "^browser: title $tab gap drew\$" "$log" && fail "gap.html drew at the new size before the capture"
set -- $(pixel "$out/resize-gap.png" 0.97 0.5)
[ "$tries" = 1 ] || set -- "$@" "in capture $tries"
if [ "$1" -ge 170 ] && [ "$2" -ge 50 ] && [ "$2" -le 130 ] && [ "$3" -le 60 ]; then
  gap="the space gap.html hadn't drawn yet showed its orange, $*"
elif [ "$3" -ge 170 ] && [ "$1" -le 60 ]; then
  gap="gap.html's frame filled the wider page view, $*, leaving no gap"
else
  fail "widened, the space gap.html hadn't drawn yet showed $*, not the page's orange"
fi
await "^browser: title $tab gap drew\$" || fail "gap.html didn't draw at the new size"
send key w cmd
expect_tabs "$first" "$first" "after closing gap.html"
send resize 1000 700
check_layout "after narrowing the window back"
send click $page_point
if [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
  edge="on Wayland the window's border is the compositor's, which the driver can't reach"
else
  send drag 1002 350 1102 350
  check_layout "after a drag at the window's edge"
  case "$width" in
    1100)
      edge="a drag 2 outside the window's right edge widened it by 100"
      check_buttons "after a drag at the window's edge"
      ../tools/window-screenshot.sh "$pid" "$out/edge-resized.png" || fail "no window to capture"
      send resize 1000 700
      check_layout "after the edge's resize"
      ;;
    1000) edge="the window didn't take a posted drag 2 outside its right edge, so no run can drag it" ;;
    *) fail "a drag at the window's edge left it $width wide, neither 1000 nor 1100" ;;
  esac
fi
send fullscreen
expect '^browser: window entered full screen$' "the window didn't go full screen"
note='To exit full screen, press ⎋\.'
{ windows || [ "$(uname)" = Linux ]; } && note='Press Esc to exit full screen'
expect "^browser: toast shown $note\$" "full screen didn't say how to leave"
expect '^browser: toast settled$' "the note on leaving full screen didn't settle"
../tools/window-screenshot.sh "$pid" "$out/fullscreen-note.png" || fail "no window to capture"
check_layout "in full screen"
send key l cmd
expect '^browser: command bar shown$' "⌘L in full screen didn't open the command bar"
send state
[ "$key" = GPUIPanel ] || fail "the command bar in full screen didn't get the keyboard, $key did"
../tools/window-screenshot.sh "$pid" "$out/fullscreen.png" || fail "no window to capture"
send key escape
expect '^browser: command bar hidden$' "escape didn't close the command bar in full screen"
post click $(sed -n 's/^browser: space button in window [0-9]* at //p' "$log" | tail -1)
plus="New Space…, New Folder…, New Split View, New Board, New Note, $(plus_adds)"
expect "^browser: menu shown \(.*, \)\{0,1\}$(cased "$plus")\$" \
  "the Space button in full screen showed no menu"
expect '^browser: menu window at ' "the Space button's menu in full screen didn't open its window"
top=$(grep '^browser: menu window at' "$log" | tail -1 | cut -d' ' -f5 | cut -d, -f2)
[ "$top" -lt $((height - 65)) ] ||
  fail "the Space button's menu at the screen's bottom opened down, its window's top at $top, not up over the pointer"
../tools/window-screenshot.sh "$pid" "$out/fullscreen-menu.png" || fail "no window to capture"
send key escape
expect '^browser: menu closed$' "escape didn't close the Space button's menu in full screen"
send click $page_point
send state
in_browser RenderWidgetHostViewCocoa "after a click on the page under the closed Space button's menu"
send fullscreen
expect '^browser: window left full screen$' "the window didn't leave full screen"
check_layout "after full screen"
check_buttons "after full screen"

resizes=$(page_resizes)
send key f
asked=$step
expect '^browser: page entered full screen$' "the page didn't go full screen"
expect '^browser: window entered full screen$' "the window didn't go full screen with the page"
check_layout "with the page full screen" fills
logged "^browser: toast shown $note" "$asked" &&
  fail "a page's full screen showed the window's note on leaving it"
resized_once "going full screen" "$content"
../tools/window-screenshot.sh "$pid" "$out/page-fullscreen.png" || fail "no window to capture"
resizes=$(page_resizes)
send key escape
expect '^browser: page left full screen$' "escape didn't take the page out of full screen"
expect '^browser: window left full screen$' "the window didn't leave full screen with the page"
check_layout "after the page's full screen"
check_buttons "after the page's full screen"
resized_once "leaving full screen by escape" "${view#* }"
resizes=$(page_resizes)
send key f
expect '^browser: page entered full screen$' "the page didn't go full screen again"
expect '^browser: window entered full screen$' "the page didn't take the window full screen again"
check_layout "with the page full screen again" fills
resized_once "going full screen again" "$content"
resizes=$(page_resizes)
send key x
expect '^browser: page left full screen$' "exitFullscreen didn't take the page out of full screen"
expect '^browser: window left full screen$' "the window stayed full screen after the page left it"
left=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -c '^browser: page left full screen$')
[ "$left" = 1 ] || fail "the page leaving full screen itself was reported $left times"
check_layout "after the page left full screen itself"
resized_once "the page leaving full screen itself" "${view#* }"

windowed=$content
sidebar_at="$(awk -v w="$width" 'BEGIN { print 110 / w }') 0.6"
page_at="$(awk -v x="${view%%,*}" -v w="$width" 'BEGIN { print (x + 4) / w }') 0.6"
differ() {
  echo "$1 $2" | awk '{ for (i = 1; i <= 3; i++) if ($i - $(i + 3) > 8 || $(i + 3) - $i > 8) exit 0; exit 1 }'
}
windowed_shown() { differ "$(pixel "$1" $sidebar_at)" "$(pixel "$1" $page_at)"; }
capture "$out/before-green-button.png" windowed_shown
[ -z "$wayland" ] || windowed_shown "$out/before-green-button.png" ||
  fail "before the green button, with the window laid out windowed, the page still covers the sidebar after $redraw"
redraws=${redraw:+"before the green button $redraw"}
sidebar=$(pixel "$out/before-green-button.png" $sidebar_at)
sidebar_back() {
  sidebar_now=$(pixel "$1" $sidebar_at)
  ! differ "$sidebar_now" "$sidebar"
}
send key f
expect '^browser: page entered full screen$' "the page didn't go full screen before the green button"
expect '^browser: window entered full screen$' "the page didn't take the window full screen before the green button"
expect '^browser: title [0-9]* fullscreen 1$' "the page didn't say it's full screen before the green button"
check_layout "with the page full screen before the green button" fills
send fullscreen
expect '^browser: page left full screen$' "the green button took the window out and left the page full screen"
expect '^browser: title [0-9]* fullscreen 0$' "the page's document stayed full screen after the green button"
expect '^browser: window left full screen$' "the green button didn't take the window out of full screen"
check_layout "after the green button took the page's window out of full screen"
check_buttons "after the green button took the page's window out of full screen"
[ "$content" = "$windowed" ] ||
  fail "after the green button the window's content is $content, not $windowed as before"
capture "$out/green-button.png" sidebar_back
redraws=${redraws:+"$redraws, "}${redraw:+"after the green button $redraw"}
sidebar_back "$out/green-button.png" ||
  fail "after the green button the sidebar is $sidebar_now, not $sidebar: the page still covers it"
send key f
expect '^browser: page entered full screen$' "the page didn't go full screen after the green button"
expect '^browser: window entered full screen$' "the page didn't take the window full screen after the green button"
check_layout "with the page full screen after the green button" fills
send key escape
expect '^browser: page left full screen$' "escape didn't take the page out of full screen after the green button"
expect '^browser: window left full screen$' "the window didn't leave full screen with the page after the green button"
check_layout "after the page's full screen after the green button"
check_buttons "after the page's full screen after the green button"
capture "$out/green-button-again.png" sidebar_back
redraws=${redraws:+"$redraws, "}${redraw:+"after the page's next full screen $redraw"}
sidebar_back "$out/green-button-again.png" ||
  fail "after the page's next full screen the sidebar is $sidebar_now, not $sidebar: the page still covers it"
[ -z "${redraws:-}" ] || echo "window: under Wayland the windowed frame reached the capture $redraws"

second_display() {
  send display add 1280 800 main
  added=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: display ')
  case "$added" in
  "browser: display added at "*" 1280 800") set -- ${added#browser: display added at } ;;
  *) fail "no second display for the page's full screen: $added" ;;
  esac
  [ "$(uname)" != Darwin ] || [ "$1 $2" = "0 0" ] || fail "the second display isn't the main one: $added"
  send place $(($1 + 40)) $(($2 + 40)) 1000 700
  send key f
  expect '^browser: page entered full screen$' "the page didn't go full screen on the second display"
  expect '^browser: window entered full screen$' "the page didn't take the window full screen on the second display"
  check_layout "with the page full screen on the second display" fills
  [ "$content" = 1280x800 ] || fail "the page took the window full screen at $content, not on the second display"
}
expect_from() {
  for _ in $(seq ${3:-100}); do
    sed -n "/^browser: drive $from: /,\$p" "$log" | grep -q "$1" && return 0
    sleep 0.1
  done
  fail "$2"
}
together() {
  expect '^browser: display removed$' "the second display didn't go away $1"
  send layout
  if sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q '^browser: layout full screen 1$'; then
    check_layout "full screen on the other display, after the second went away $1" fills
    ! sed -n "/^browser: drive $from: /,\$p" "$log" | grep -q '^browser: title [0-9]* fullscreen 0$' ||
      fail "the window stayed full screen after the second display went away $1, and the page left"
    send key escape
    expect '^browser: page left full screen$' "escape didn't take the page out of full screen after its display went away $1"
    expect '^browser: window left full screen$' "the window didn't leave full screen with the page after its display went away $1"
  else
    expect_from '^browser: window left full screen$' "AppKit took the window out of full screen as its display went away $1, and the app never heard it was done"
    expect_from '^browser: page left full screen$' "the page stayed full screen as its window left it, its display gone $1"
    expect_from '^browser: title [0-9]* fullscreen 0$' "the page's document stayed full screen as its window left it, its display gone $1"
  fi
  [ -z "${WAYLAND_DISPLAY:-}" ] || send place $frame
  windowed_again "$1" "$2"
}
windowed_again() {
  check_layout "after the page's display went away $1"
  check_buttons "after the page's display went away $1"
  for _ in $(seq 30); do
    [ "$active" = 1 ] && break
    sleep 0.1
    send state
  done
  [ "$active" = 1 ] ||
    fail "Browser wasn't the active app again after the page's display went away $1, so its window isn't key"
  capture "$out/$2.png" sidebar_back
  [ -z "$redraw" ] || echo "window: under Wayland the windowed frame reached the capture after the page's display went away $1, $redraw"
  sidebar_back "$out/$2.png" ||
    fail "after the page's display went away $1 the sidebar is $sidebar_now, not $sidebar: the page still covers it"
  send key f
  expect '^browser: page entered full screen$' "the page didn't go full screen after its display went away $1"
  expect '^browser: window entered full screen$' "the page didn't take the window full screen after its display went away $1"
  check_layout "with the page full screen after its display went away $1" fills
  send key escape
  expect '^browser: page left full screen$' "escape didn't take the page out of full screen after its display went away $1"
  expect '^browser: window left full screen$' "the window didn't leave full screen with the page after its display went away $1"
  check_layout "after the page's full screen after its display went away $1"
  check_buttons "after the page's full screen after its display went away $1"
  capture "$out/$2-again.png" sidebar_back
  [ -z "$redraw" ] || echo "window: under Wayland the windowed frame reached the capture after the page's next full screen, its display gone $1, $redraw"
  sidebar_back "$out/$2-again.png" ||
    fail "after the page's next full screen the sidebar is $sidebar_now, not $sidebar: the page still covers it"
}
if [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
  send order
  frame=$(grep '^browser: frame window 1 ' "$log" | tail -1 | cut -d' ' -f5-)
  second_display
  send display remove
  from=$step
  together "in full screen" display-gone
  echo "skip: the second display going as the window leaves or enters full screen: sway does either in one step."
  displays="a full-screen window's display going away in full screen keeps the window and the page together"
  display_shots="$out/display-gone.png, $out/display-gone-again.png, "
elif [ "$(uname)" = Linux ]; then
  echo "skip: second display: the X11 driver can't add one yet."
elif windows; then
  echo "skip: second display: the Windows driver can't add one yet."
else
  displays="a full-screen window's display going away, in full screen and as it leaves, keeps the window and the page together, and going away as the page takes the window full screen leaves both windowed"
  display_shots="$out/display-gone.png, $out/display-gone-again.png, $out/display-gone-leaving.png, $out/display-gone-leaving-again.png, $out/display-gone-entering.png, $out/display-gone-entering-again.png, "
  send order
  frame=$(grep '^browser: frame window 1 ' "$log" | tail -1 | cut -d' ' -f5-)
  second_display
  send display remove
  from=$step
  together "in full screen" display-gone
  second_display
  post key escape
  from=$step
  expect '^browser: full screen exit will ' "escape didn't start taking the window out of full screen on the second display"
  send display remove
  together "as the window left full screen" display-gone-leaving
  send display add 1280 800 main
  added=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: display ')
  [ "$added" = "browser: display added at 0 0 1280 800" ] ||
    fail "no second display for the page's full screen to start on: $added"
  send place 40 40 1000 700
  post key f
  from=$step
  expect '^browser: full screen enter will ' "the page didn't start taking the window full screen on the second display"
  send display remove
  expect '^browser: display removed$' "the second display didn't go away as the window entered full screen"
  expect_from '^browser: title [0-9]* fullscreen 0$' "the page stayed full screen after its display went away as the window entered full screen" 300
  expect_from '^browser: page left full screen$' "the app kept the page full screen after its display went away as the window entered full screen" 100
  expect_from '^browser: window left full screen$' "the window stayed full screen after the page's display went away on the way in" 100
  windowed_again "as the window entered full screen" display-gone-entering
  send place $frame
fi

printf '%s' '<title>sized</title><style>body{margin:0;background:#3366cc}
@media (min-width:900px){body{background:#cc6633}}</style>' > "$out/site/sized.html"
drawn_as() {
  seen=$(pixel "$1" 0.6 0.5)
  set -- $seen $2
  [ $(($1 > $4 ? $1 - $4 : $4 - $1)) -le 16 ] && [ $(($2 > $5 ? $2 - $5 : $5 - $2)) -le 16 ] &&
    [ $(($3 > $6 ? $3 - $6 : $6 - $3)) -le 16 ]
}
await_drawn() {
  for _ in $(seq 20); do
    ../tools/window-screenshot.sh "$pid" "$out/$1.png" || fail "no window to capture"
    drawn_as "$out/$1.png" "$2" && return 0
    sleep 0.1
  done
  fail "$3: the page shows $seen, not $2"
}
blue="51 102 204" orange="204 102 51"
shown_before=$(grep '^browser: selected [0-9]' "$log" | tail -1 | cut -d' ' -f3)
send key t cmd
expect '^browser: command bar shown$' "⌘T didn't open the command bar for the sized page"
send insert "${site}sized.html"
send key return
expect "^browser: loaded [0-9]* ${site}sized.html\$" "the sized page didn't load"
send click $page_point
await_drawn sized-windowed "$blue" "the sized page in the window"
send fullscreen
expect '^browser: window entered full screen$' "the window didn't go full screen with the sized page"
check_layout "full screen with the sized page"
full=$content
await_drawn sized-full-screen "$orange" "the sized page in full screen"
if [ "$(uname)" = Darwin ] || [ -n "${WAYLAND_DISPLAY:-}" ]; then
  send display add 1280 800
  added=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: display ')
  case "$added" in "browser: display added at "*) ;; *) fail "no display to plug in: $added" ;; esac
  check_layout "full screen as a display was plugged in"
  [ "$content" = "$full" ] || fail "a display plugged in took the full-screen window from $full to $content"
  await_drawn display-plugged "$orange" "full screen as a display was plugged in"
  send display remove
  expect '^browser: display removed$' "the plugged-in display didn't go away"
  check_layout "full screen as the plugged-in display went away"
  [ "$content" = "$full" ] || fail "the plugged-in display going took the full-screen window from $full to $content"
  await_drawn display-unplugged "$orange" "full screen as the plugged-in display went away"
else
  driver=X11
  ! windows || driver=Windows
  echo "skip: a display plugged in while full screen: the $driver driver can't add one yet."
fi
send fullscreen
expect '^browser: window left full screen$' "the window didn't leave full screen with the sized page"
check_layout "after full screen with the sized page"
await_drawn sized-left "$blue" "after leaving full screen"
send key w cmd
expect "^browser: selected $shown_before\( in .*\)\{0,1\}\$" "closing the sized page didn't show the page before it"
[ -z "${frame:-}" ] || send place $frame
send click $page_point

page_heard() {
  expect "^browser: title [0-9]* fullscreen $1\$" "the page didn't hear its full screen $2"
}
timed_from=$(($(wc -l < "$log") + 1))
for _ in 1 2 3; do
  send key f
  expect '^browser: page entered full screen$' "the page didn't go full screen to be timed"
  full_screen_done enter
  page_heard 1 "begin, to be timed"
  send key x
  expect '^browser: page left full screen$' "exitFullscreen didn't take the page out of full screen to be timed"
  full_screen_done exit
  page_heard 0 "end, to be timed"
done
timed_escape=$(($(wc -l < "$log") + 1))
for _ in 1 2 3; do
  send key f
  expect '^browser: page entered full screen$' "the page didn't go full screen to be timed"
  full_screen_done enter
  page_heard 1 "begin, to be timed"
  send key escape
  expect '^browser: page left full screen$' "escape didn't take the page out of full screen to be timed"
  full_screen_done exit
  page_heard 0 "end, to be timed"
done
timed_to=$(($(wc -l < "$log")))
enter_ms=$(full_screen_times "$timed_from" "$timed_to" enter)
exit_ms=$(full_screen_times "$timed_from" "$((timed_escape - 1))" exit)
escape_ms=$(full_screen_times "$timed_escape" "$timed_to" exit)

send key n
send key l cmd
expect '^browser: command bar shown$' "⌘L didn't open the command bar"
expect "^browser: loaded [0-9]* ${site}one.html\$" "the page didn't leave when the command bar opened"
send state
[ "$key" = GPUIPanel ] || fail "a page that committed under the command bar took the keyboard, $key has it"
send key escape
expect '^browser: command bar hidden$' "escape didn't close the command bar after a page committed under it"
send state
in_browser RenderWidgetHostViewCocoa "after the command bar closed over a page that committed under it"

moves=0
drag() {
  send drag "$1" "$2" $(($1 + 5)) "$2"
  count=$(grep -c '^browser: window move$' "$log" || true)
  if [ "$3" = moves ]; then
    [ "$count" -gt "$moves" ] || fail "a drag on $4 didn't move the window"
  else
    [ "$count" = "$moves" ] || fail "a drag on $4 moved the window"
  fi
  moves=$count
}
drag 115 24 moves "the header"
drag 158 24 stays "the back button"
drag 110 64 stays "the URL field"
drag 110 112 stays "the Space's name"
drag 110 195 stays "a tab's row"
drag 110 400 moves "the empty sidebar"
if windows; then
  drag 600 5 stays "the frame's top edge, which resizes"
else
  drag 600 6 moves "the card's top margin"
fi
send drag $((width - 4)) 300 $((width - 4)) 305
count=$(grep -c '^browser: window move$' "$log" || true)
[ "$count" -gt "$moves" ] || fail "a drag on the card's right margin didn't move the window"
moves=$count
action=$(defaults read -g AppleActionOnDoubleClick 2>/dev/null || echo Maximize)
if [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
  zoom="isn't checked, since sway maximizes no window"
  echo "skip: a double-click on the header's zoom: sway maximizes no window."
elif [ "$action" = Maximize ]; then
  send doubleclick 115 24
  expect '^browser: window zoomed 1$' "a double-click on the header didn't zoom the window"
  ! windows || expect '^browser: drawn at ' "the UI didn't draw the zoomed window"
  # A click on the same spot within the double-click time (500 ms by default) goes on counting, so
  # the second pair would be a third and fourth click, which no title bar takes for a double-click.
  # The zoomed window can draw sooner than that.
  sleep 0.6
  send doubleclick 115 24
  expect '^browser: window zoomed 0$' "a second double-click on the header didn't zoom it back"
  zoom="zooms it"
else
  zoom="isn't checked, since a title bar's double-click is set to $action here"
fi
send doubleclick 110 400
expect '^browser: command new-tab via sidebar$' "a double-click on the empty sidebar didn't open a new tab"
expect '^browser: command bar shown$' "a double-click on the empty sidebar didn't open the command bar"
send key escape
expect '^browser: command bar hidden$' "escape didn't close the command bar"

toggle() {
  expect "^browser: command toggle-sidebar via $1\$" "$3 didn't reach the UI"
  expect "^browser: sidebar $2\$" "$3 didn't leave the sidebar $2"
  if [ "$2" = hidden ]; then
    check_layout "after $3" inset
    check_buttons "after $3" hidden
  else
    check_layout "after $3"
    check_buttons "after $3"
  fi
  [ -z "$one_step" ] || one_step_rested
}
one_step=
moved() {
  motion_from=${view#* }
  motion_at=$step
  expect "^browser: \(page moving 1\|sidebar $2\)\$" "$1 didn't move the sidebar"
  if since "$motion_at" | sed "/^browser: sidebar $2\$/q" | grep -q '^browser: page moving 1$'; then
    expect '^browser: page moving 0$' "$1 didn't tell the core the page is still"
  else
    one_step=$1
  fi
}
one_step_rested() {
  motion_rest=${view#* }
  expect "^browser: title [0-9]* resized [0-9]* times, to $motion_rest\$" \
    "$one_step: its motion was over by its first frame, and the page didn't come to $motion_rest" \
    "$motion_at"
  motion_between=$(since "$motion_at" | sed -n 's/^browser: title [0-9]* resized [0-9]* times, to //p' |
    grep -v -e "^$motion_rest\$" -e "^$motion_from\$" || true)
  [ -z "$motion_between" ] ||
    fail "$one_step didn't tell the core the page moves, and it was $(echo $motion_between) on its way"
  echo "window: $one_step was over by its first frame: the page went from $motion_from to $motion_rest"
  one_step=
}
send click $page_point
check_layout "before ⌘S"
send key s cmd
expect '^browser: \(page moving 1\|sidebar hidden\)$' "⌘S with the page focused didn't move the sidebar"
../tools/window-screenshot.sh "$pid" "$out/sidebar-moving.png" || fail "no window to capture"
moved "⌘S with the page focused" hidden
toggle page hidden "⌘S with the page focused"
../tools/window-screenshot.sh "$pid" "$out/sidebar-hidden.png" || fail "no window to capture"
if [ "$(uname)" = Darwin ]; then
  send click 1 400
  send state
  in_browser RenderWidgetHostViewCocoa "a press in the strip at the hidden sidebar's edge"
fi
send key s cmd
moved "⌘S again with the page focused" shown
toggle page shown "⌘S again with the page focused"
send click 110 400
send key s cmd
moved "⌘S with the UI focused" hidden
toggle ui hidden "⌘S with the UI focused"
send key s cmd
moved "⌘S again with the UI focused" shown
toggle ui shown "⌘S again with the UI focused"
send click 93 24
toggle sidebar hidden "a click on the sidebar button"
send key s cmd
toggle ui shown "⌘S after the sidebar button"
send resize 900 600
send key s cmd
toggle ui hidden "⌘S in a smaller window"
send resize 1000 700
check_layout "after a resize with the sidebar hidden" inset
send key s cmd
toggle ui shown "⌘S after a resize"

check_reveal() {
  for _ in $(seq 10); do
    send layout
    child=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout child' |
      cut -d' ' -f4-)
    height=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout content' |
      sed 's/^browser: layout content [0-9]*x\([0-9]*\),.*/\1/')
    expected=
    [ "${2:-}" = shown ] && expected="0,0 $((5 + ${3:-228}))x$height"
    [ "$child" = "$expected" ] && return
  done
  fail "$1: the reveal's window is at ${child:-none}, not ${expected:-none}"
}
reveal_at_edge() {
  local from=${2:-$((step + 1))}
  send move 0 300
  send move 0 306
  expect '^browser: reveal shown$' "$1" "$from"
}
if [ "$(uname)" = Linux ]; then
  cursor_crop() {
    send warp "$1" "$2"
    POINTER=1 ../tools/window-screenshot.sh "$pid" "$out/$3.png" || fail "no window to capture"
    scale=$(magick identify -format '%w' "$out/$3.png" | awk -v width="$width" '{ print $1 / width }')
    magick "$out/$3.png" -crop "$(echo "$1 $2 $scale" |
      awk '{ printf "24x24+%d+%d", $1 * $3, ($2 - 4) * $3 }')" +repage "$out/$3-crop.png" ||
      fail "ImageMagick couldn't crop $3.png"
  }
  cursor_crop 1 300 band-cursor
  cursor_crop 21 300 sidebar-cursor
  send warp
  differ=$(magick compare -metric AE -fuzz 15% "$out/band-cursor-crop.png" \
    "$out/sidebar-cursor-crop.png" null: 2>&1 | cut -d' ' -f1)
  [ "${differ%.*}" -gt 20 ] 2> /dev/null ||
    fail "the cursor in the band at the window's left edge is the arrow ($differ pixels apart, band-cursor.png)"
fi
send key s cmd
toggle ui hidden "⌘S before the reveal"
overshoot() {
  send layout
  sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout content' |
    grep -q ', WebContentsViewCocoa [0-9]*,' ||
    fail "the layout named no page with the sidebar hidden"
  strip_x=$(token shell edge-strip)
  record overshoot 3
  send move 400 300
  send move $((strip_x - 1)) 300
  send move $((strip_x / 2)) 300
  from=$((step + 1))
  send move -20 300
  expect '^browser: reveal left across the edge$' \
    "the pointer out across the window's edge from the strip wasn't heard leaving across it" "$from"
  from=$((step + 1))
  send move 0 300
  expect '^browser: reveal shown$' \
    "the pointer back at the window's edge after overshooting it didn't bring the sidebar out" "$from"
  recorded
  send move 200 300
  send move 250 300
  [ "$(uname)" = Linux ] || send move 600 300
  expect '^browser: reveal hidden$' "the pointer past the sidebar out after an overshoot didn't send it away"
  send move 400 300
  from=$((step + 1))
  send move $((strip_x - 1)) 300
  send move $((strip_x / 2)) 300
  send move -20 300
  sleep 1.2 # past the second a return counts in
  send move 0 300
  sleep 0.3 # past the reveal's 100 ms wait
  none_since '^browser: reveal waits$' "$from" ||
    fail "the pointer back at the window's edge 1.2 s after passing out across it brought the sidebar out"
}
if [ "$(uname)" = Linux ]; then
  sized() {
    send order
    was=$(grep '^browser: frame window 1 ' "$log" | tail -1 | cut -d' ' -f5-)
    send hold press 1 300
    send hold dragto $((1 + $1 / 4)) 300
    send hold dragto $((1 + $1)) 300
    send hold release $((1 + $1)) 300
    now=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: held at ' | cut -d' ' -f4-)
    echo "$was $now" | awk -v dx="$1" '{ exit !($5 >= $1 + dx - 2 && $5 <= $1 + dx + 2 &&
      $6 == $2 && $7 >= $3 - dx - 2 && $7 <= $3 - dx + 2 && $8 == $4) }' ||
      fail "$2 didn't size the window from its left edge: $was, then ${now:-no frame}"
  }
  from=$((step + 1))
  sized 40 "a drag in from the band at the window's left edge"
  none_since '^browser: reveal waits$' "$from" ||
    fail "a press and drag in the band at the window's left edge brought the sidebar out"
  overshoot
  from=$((step + 1))
  sized -40 "a drag out from the band at the window's left edge"
  none_since '^browser: reveal waits$' "$from" ||
    fail "a press and drag in the band at the window's left edge brought the sidebar out"
elif windows; then
  send order
  frame=$(grep '^browser: frame window 1 ' "$log" | tail -1 | cut -d' ' -f5-)
  send place $(echo "$frame" | awk '{ print $1 + 40, $2, $3 - 40, $4 }')
  overshoot
  send place $frame
else
  overshoot
fi
send move 400 300
send move 0 300
none_while '^browser: reveal waits$' || fail "the pointer jumping to the window's edge brought the sidebar out"
step=$((step + 1))
passed=$step
echo "move 0 306" >&3
send move 400 300
reveal_at_edge "the pointer at the window's edge didn't bring the sidebar out"
[ "$(sed -n "/^browser: drive $passed: /,\$p" "$log" | grep -c '^browser: reveal shown$')" = 1 ] ||
  fail "the pointer passing the window's edge brought the sidebar out"
check_reveal "with the sidebar out" shown
check_layout "with the sidebar out" inset
check_buttons "with the sidebar out" hidden
../tools/window-screenshot.sh "$pid" "$out/sidebar-reveal.png" || fail "no window to capture"
send press 228 300
send dragto 278 300
send dragto 328 300
../tools/window-screenshot.sh "$pid" "$out/reveal-edge-drag.png" || fail "no window to capture"
send release 328 300
expect '^browser: sidebar width 328$' "dragging the edge of the sidebar out didn't widen it to 328"
check_reveal "with the edge of the sidebar out dragged to 328" shown 328
check_layout "with the edge of the sidebar out dragged" inset
send press 328 300
send dragto 278 300
send dragto 228 300
send release 228 300
expect '^browser: sidebar width 228$' "dragging the edge of the sidebar out back didn't put it at 228"
check_reveal "with the edge of the sidebar out put back" shown
send move 200 300
send move 250 300
if [ "$(uname)" = Linux ]; then
  expect '^browser: reveal hidden$' "the pointer leaving the sidebar out didn't send it away"
else
  check_reveal "with the pointer in the hold zone past the sidebar out" shown
  send move 400 300
  expect '^browser: reveal hidden$' "the pointer past the sidebar out didn't send it away"
fi
check_reveal "after the sidebar went away"
reveal_at_edge "the pointer at the edge didn't bring the sidebar back out"
send click 93 24
toggle sidebar shown "a click on the sidebar button of the sidebar out"
check_reveal "with the sidebar docked from its sidebar button"
send key s cmd
toggle ui hidden "⌘S after docking the sidebar out"
reveal_at_edge "the pointer at the edge didn't bring the sidebar out again"
send key s cmd
toggle ui shown "⌘S with the sidebar out"
check_reveal "with the sidebar docked by ⌘S"
send menu Settings…
expect '^browser: settings shown ' "Settings… didn't show Settings"
settings_drew
send clickkey $(drawn "toolbar General")
../tools/window-screenshot.sh "$pid" "$out/settings-general.png" || fail "no window to capture"
send clickkey $(drawn "toolbar About")
settings_drew About
../tools/window-screenshot.sh "$pid" "$out/settings-about.png" || fail "no window to capture"
send clickkey $(drawn "toolbar Tabs & Spaces")
settings_drew "Tabs & Spaces"
../tools/window-screenshot.sh "$pid" "$out/settings-tabs.png" || fail "no window to capture"
in_sight "switch edge reveals sidebar" || fail "Settings didn't draw the edge's switch"
send clickkey $at
expect '^browser: edge reveals sidebar off$' "a click on the edge's switch didn't turn it off"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
send key s cmd
toggle ui hidden "⌘S with the edge off"
send move 400 300
from=$((step + 1))
send move 0 300
send move 0 306
send move 0 312
# Past the wait the edge would have before the sidebar came out.
sleep 1
! sed -n "/^browser: drive $from: /,\$p" "$log" | grep -q '^browser: reveal \(waits\|shown\)$' ||
  fail "the pointer at the edge brought the sidebar out with the edge off"
send key s cmd
toggle ui shown "⌘S with the edge off"
send menu Settings…
expect '^browser: settings shown Tabs & Spaces$' "Settings… didn't show Tabs & Spaces again"
settings_drew "Tabs & Spaces"
in_sight "switch edge reveals sidebar" || fail "Settings didn't draw the edge's switch"
send clickkey $at
expect '^browser: edge reveals sidebar on$' "a click on the edge's switch didn't turn it on again"
send clickkey $(drawn "toolbar Window")
expect '^browser: settings tab Window$' "a click on Window didn't show its section"
settings_drew Window
in_sight "sidebar position option Right" || fail "Settings didn't draw Right's drawing"
send clickkey $at
expect '^browser: sidebar on the right$' "a click on Right's drawing didn't move the sidebar"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
send layout
right=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout content' |
  sed 's/^browser: layout content \([0-9]*\)x.*/\1/')
send key s cmd
expect '^browser: sidebar hidden$' "⌘S didn't hide the sidebar on the right"
send move $((right - 400)) 300
send move $((right - 1)) 300
send move $((right - 1)) 306
expect '^browser: reveal shown$' "the pointer at the window's right edge didn't bring the sidebar out"
../tools/window-screenshot.sh "$pid" "$out/sidebar-reveal-right.png" || fail "no window to capture"
send key s cmd
expect '^browser: sidebar shown$' "⌘S with the sidebar out on the right didn't dock it"
send menu Settings…
expect '^browser: settings shown Window$' "Settings… didn't show Window again"
settings_drew Window
in_sight "sidebar position option Left" || fail "Settings didn't draw Left's drawing"
send clickkey $at
expect '^browser: sidebar on the left$' "a click on Left's drawing didn't move the sidebar back"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
alone=alt
after_key() { send key left alt; }
if windows; then
  alone=winalt
  after_key() { send flags winalt shift; }
fi
docked=$((step + 1))
send flags $alone
send flags
send key s cmd
toggle ui hidden "⌘S before ⌥"
send move 600 300
send flags $alone
send flags
expect '^browser: reveal by option$' "⌥ pressed alone didn't bring the hidden sidebar out"
[ "$(since "$docked" | grep -c '^browser: reveal by option$')" = 1 ] ||
  fail "⌥ with the sidebar docked brought it out"
expect '^browser: reveal shown$' "⌥ didn't bring the sidebar's panel out"
check_reveal "with the sidebar out for ⌥" shown
../tools/window-screenshot.sh "$pid" "$out/sidebar-option.png" || fail "no window to capture"
send move 650 320
send flags $alone
send flags
expect '^browser: reveal away by option$' \
  "the pointer over the page, or a second ⌥, sent the sidebar away"
expect '^browser: reveal hidden$' "a second ⌥ didn't take the sidebar's panel away"
not_alone=$((step + 1))
send flags $alone
send flags $alone cmd
send flags
if windows; then
  send flags cmd
  send flags cmd winalt
  send flags
fi
send flags $alone
after_key
send flags
send click $page_point
in_browser RenderWidgetHostViewCocoa "after a click on the page with the sidebar hidden"
send flags $alone
send flags
expect '^browser: reveal by option$' \
  "⌥ pressed alone with the page focused didn't bring the hidden sidebar out"
[ "$(since "$not_alone" | grep -c '^browser: reveal by option$')" = 1 ] ||
  fail "⌥ held with ⌘, let go after a key, or as AltGr brought the sidebar out"
expect '^browser: reveal shown$' "⌥ with the page focused didn't bring the sidebar's panel out"
send flags $alone
send flags
expect '^browser: reveal away by option$' "a second ⌥ with the page focused didn't send it away"
expect '^browser: reveal hidden$' "a second ⌥ with the page focused didn't take the panel away"
after_page_key=$((step + 1))
send flags $alone
after_key
send flags
send key s cmd
toggle page shown "⌘S from the page after ⌥"
none_since '^browser: reveal by option$' "$after_page_key" ||
  fail "⌥ let go after a key with the page focused brought the sidebar out"
hover_out() {
  send move $(row 0)
  expect '^browser: hover tab [0-9]* ' "$1 didn't draw the hover of the row under the pointer"
}
drawing_procs() {
  local leave=--extension-process
  [ "${1:-}" != extensions ] || leave=--not-a-flag-of-chromiums
  if windows; then
    powershell.exe -NoProfile -NonInteractive -Command "Get-CimInstance Win32_Process \
      -Filter \"Name = 'chrome.exe'\" | Where-Object { \$_.ExecutablePath -like '*\\build\\Browser\\*' -and \
      \$_.CommandLine -notlike '*$leave*' } | ForEach-Object {
      ('{0:F2}' -f ((\$_.UserModeTime + \$_.KernelModeTime) / 1e7)) + [char]9 + \$_.CommandLine + [char]9 + \$_.ProcessId }" | tr -d '\r'
  elif [ -d /proc ]; then
    for p in $(pgrep -f -- "$procs"); do
      line=$(tr '\0' ' ' < "/proc/$p/cmdline" 2> /dev/null)
      case $line in *"$leave"*) continue ;; esac
      for t in /proc/$p/task/*; do
        case $(cat "$t/comm" 2> /dev/null) in ThreadPool* | Chrome_IOThread | Chrome_ChildIOT) continue ;; esac
        sed 's/^.*) //' "$t/stat" 2> /dev/null
      done | awk -v hz="$(getconf CLK_TCK)" -v line="$line" -v p="$p" '{ t += $12 + $13 } END { printf "%.2f\t%s\t%s\n", t / hz, line, p }'
    done
  else
    ps -Ao pid=,time=,args= | grep -F -e "$procs" | grep -v -e 'grep -F' -e "$leave" | awk '{
      p = $1; s = 0; k = split($2, part, ":"); for (i = 1; i <= k; i++) s = s * 60 + part[i]
      $1 = ""; $2 = ""; sub(/^ +/, ""); printf "%.2f\t%s\t%s\n", s, $0, p }'
  fi
}
renderer_cpu() {
  drawing_procs extensions | awk -F '\t' 'index($2, "--type=renderer") {
    print $3, $1, (index($2, "--extension-process") ? "extension" : "other") }'
}
drawing_cpu() {
  drawing_procs | awk -F '\t' '{
    kind = "browser"
    if (match($2, /--type=[^ ]*/)) kind = substr($2, RSTART + 7, RLENGTH - 7)
    else if (index($2, "crashpad")) kind = "other"
    if (kind == "gpu-process") kind = "gpu"
    else if (kind == "utility" && index($2, "NetworkService")) kind = "network"
    else if (kind != "browser" && kind != "renderer" && kind != "utility") kind = "other"
    n++; t += $1; by[kind] += $1 }
    END { printf "%.2f %d", t, n; for (k in by) printf " %s=%.2f", k, by[k]; print "" }'
}
rest_cpu() {
  send move 100 600
  sleep 1 # the hover's fade out, before the window measured
  local from to sampler= renderers_from renderers_to samplers= each busiest
  renderers_from=$(renderer_cpu)
  if [ -n "${1:-}" ] && [ "$(uname)" = Darwin ]; then
    rm -f "$out/window-rest-$1-renderer-"*
    sample "$pid" 4 10 -file "$out/window-rest-$1-sample.txt" \
      > "$out/window-rest-$1-sample.log" 2>&1 &
    sampler=$!
    for each in $(echo "$renderers_from" | awk '$3 != "extension" { print $1 }'); do
      sample "$each" 4 10 -file "$out/window-rest-$1-renderer-$each.txt" > /dev/null 2>&1 &
      samplers="$samplers $!"
    done
  fi
  from=$(drawing_cpu)
  sleep 4 # the window measured
  to=$(drawing_cpu)
  renderers_to=$(renderer_cpu)
  [ -z "$sampler" ] || wait "$sampler" ||
    echo "window: the $1 rest's sample failed: $(tail -1 "$out/window-rest-$1-sample.log")"
  for each in $samplers; do
    wait "$each" || true
  done
  rest_renderers=$(printf '%s\n--\n%s\n' "$renderers_from" "$renderers_to" | awk '
    $1 == "--" { after = 1; next }
    !after { if (NF) from[$1] = $2; next }
    NF {
      seen[$1] = 1
      what = $3 == "extension" ? "an extension\047s, outside the sum" : \
        ($1 in from ? "a page\047s or the spare" : "started in the rest, the spare")
      printf "%s%s %.2f s (%s)", (said++ ? ", " : ""), $1, $2 - ($1 in from ? from[$1] : 0), what }
    END {
      for (p in from) if (!(p in seen)) printf "%s%s gone in the rest", (said++ ? ", " : ""), p
      if (!said) printf "none" }')
  busiest=$(printf '%s\n--\n%s\n' "$renderers_from" "$renderers_to" | awk '
    $1 == "--" { after = 1; next }
    !after { if (NF && $3 != "extension") from[$1] = $2; next }
    ($1 in from) && (best == "" || $2 - from[$1] > most) { best = $1; most = $2 - from[$1] }
    END { print best }')
  for each in "$out/window-rest-${1:-}-renderer-"*.txt; do
    [ -e "$each" ] || continue
    case $each in
    */window-rest-${1:-}-renderer-$busiest.txt) mv "$each" "$out/window-rest-$1-renderer-sample.txt" ;;
    *) rm -f "$each" ;;
    esac
  done
  [ -z "$sampler" ] || [ -z "$busiest" ] || [ -s "$out/window-rest-$1-renderer-sample.txt" ] ||
    echo "window: the $1 rest's busiest renderer, $busiest, wasn't sampled"
  rest=$(printf '%s\n%s\n' "$from" "$to" | awk 'NR == 1 { from = $1 } NR == 2 { printf "%.2f", $1 - from }')
  rest_procs=$(echo "$to" | cut -d' ' -f2)
  rest_kinds=$(printf '%s\n%s\n' "$from" "$to" | awk '{
    for (i = 3; i <= NF; i++) { split($i, kv, "="); if (NR == 1) from[kv[1]] = kv[2]; else to[kv[1]] = kv[2] } }
    END {
      n = split("browser gpu network renderer utility other", kinds, " ")
      split("browser,GPU,network,renderers,other utilities,other", names, ",")
      for (i = 1; i <= n; i++) if (kinds[i] in to)
        printf "%s%s %.2f s", (said++ ? ", " : ""), names[i], to[kinds[i]] - from[kinds[i]] }')
}
if [ -d "$app/ublock" ]; then
  ublock_bundle="$app/ublock"
else
  ublock_bundle="$(echo "$app"/Contents/Frameworks/*Framework.framework)/Resources/ublock"
fi
ublock_delay() {
  delay=$(grep -o "$1: [0-9]*" "$ublock_bundle/js/background.js" 2> /dev/null | head -1 | cut -d' ' -f2)
  [ -n "$delay" ] ||
    fail "the bundled uBlock Origin's js/background.js in $ublock_bundle no longer names $1, which the rests wait out (#4198)"
}
ublock_written() {
  ublock_written=$(ublock_stores_written) ||
    fail "uBlock Origin's stores in $profile_dir couldn't be read for when they were last written"
  [ "$ublock_written" != 0 ] ||
    fail "uBlock Origin has no stores in $profile_dir for the rests to wait on (#4198)"
}
ublock_stores_written() {
  local ublock=oghkpboejbohceocapipmnjifoklonij
  python3 -I -c 'import os, sys
print(int(max([os.path.getmtime(os.path.join(r, f)) for d in sys.argv[1:] for r, _, fs in os.walk(d) for f in fs] or [0])))' \
    "$profile_dir/Default/IndexedDB/chrome-extension_${ublock}_0.indexeddb.leveldb" \
    "$profile_dir/Default/Local Extension Settings/$ublock"
}
ublock_cpu() {
  renderer_cpu | awk '$3 == "extension" { t += $2 } END { printf "%.2f", t }'
}
ublock_settled() {
  local update selfie up quiet from to waited=0
  ublock_delay autoUpdateDelayAfterLaunch
  update=$delay
  ublock_delay selfieDelayInSeconds
  selfie=$((delay + 17))
  while :; do
    up=$(($(date +%s) - launched))
    ublock_written
    quiet=$(($(date +%s) - ublock_written))
    if [ "$up" -gt "$update" ] && [ "$quiet" -gt "$selfie" ]; then
      from=$(ublock_cpu)
      sleep 2
      to=$(ublock_cpu)
      awk -v from="$from" -v to="$to" 'BEGIN { exit !(to - from <= 0.02) }' && break
    fi
    waited=$((waited + 1))
    [ "$waited" -lt 300 ] ||
      fail "uBlock Origin didn't settle in 300 s for the rests: the browser up $up s, past its updater's start at $update s; its stores last written $quiet s ago, against its selfie's $selfie s; its process took $(ublock_cpu) s in all (#4198)"
    sleep 1
  done
  echo "window: uBlock Origin settled $up s into the launch, its stores unwritten for $quiet s and its process flat"
}
ublock_settled
rest_cpu docked
docked_cpu=$rest docked_kinds=$rest_kinds docked_renderers=$rest_renderers
send key s cmd
toggle page hidden "⌘S from the page before the sidebar out is hovered"
send move 400 300
reveal_at_edge "the pointer at the edge didn't bring the sidebar out after ⌘S from the page"
hover_out "the sidebar out by the edge"
../tools/window-screenshot.sh "$pid" "$out/sidebar-reveal-hover.png" || fail "no window to capture"
ublock_written
written_before=$ublock_written
rest_cpu out
out_cpu=$rest
ublock_written
echo "window: at rest for 4 s, the browser's $rest_procs processes took ${docked_cpu} s of CPU" \
  "with the sidebar docked ($docked_kinds) and ${out_cpu} s with it out ($rest_kinds)." \
  "Renderers docked: $docked_renderers; out: $rest_renderers"
if awk -v out="$out_cpu" -v docked="$docked_cpu" 'BEGIN { exit !(out > docked + 0.3) }'; then
  up=$(ps -o etime= -p "$pid" | tr -d ' ')
  sampled=
  [ "$ublock_written" = "$written_before" ] ||
    sampled=", uBlock Origin's stores written in the rest"
  [ ! -s "$out/window-rest-out-sample.txt" ] ||
    sampled="$sampled, the browser's stacks over the rest in window-rest-out-sample.txt"
  [ ! -s "$out/window-rest-out-renderer-sample.txt" ] ||
    sampled="$sampled, the busiest renderer's in window-rest-out-renderer-sample.txt"
  fail "the sidebar out at rest took ${out_cpu} s of CPU in 4 s ($rest_kinds; renderers $rest_renderers), against ${docked_cpu} s docked ($docked_kinds), the browser up $up$sampled"
fi
send move 600 300
expect '^browser: reveal hidden$' "the pointer past the sidebar out didn't send it away"
send key s cmd
toggle page shown "⌘S from the page with the sidebar in"
send key s cmd
toggle page hidden "⌘S from the page before ⌥ brings the sidebar out"
send flags $alone
send flags
expect '^browser: reveal by option$' "⌥ after ⌘S from the page didn't bring the hidden sidebar out"
expect '^browser: reveal shown$' "⌥ after ⌘S from the page didn't bring the sidebar's panel out"
hover_out "the sidebar out by ⌥"
../tools/window-screenshot.sh "$pid" "$out/sidebar-option-hover.png" || fail "no window to capture"
send key s cmd
expect '^browser: sidebar hovered 1$' "⌘S from the page didn't dock the sidebar out by ⌥ under the pointer"
toggle page shown "⌘S from the page with the sidebar out by ⌥"
send key s cmd
toggle page hidden "⌘S from the page before opening a tab"
record new-tab-toast 6
for site_name in two.html one.html; do
  before=$(today)
  send key t cmd
  expect '^browser: command bar shown$' "⌘T with the sidebar hidden didn't open the command bar"
  send type "http://localhost:$port/$site_name"
  send key return
  [ "$site_name" = two.html ] && toast_step=$step
  expect "^browser: today [0-9][0-9]* $before\$" \
    "the tab for $site_name didn't open at the top of Today"
  expect '^browser: toast shown New Tab Created \[show\]$' \
    "a tab opened with the sidebar hidden, for $site_name, had no toast"
  expect '^browser: toast settled$' "the new tab's toast, for $site_name, didn't settle"
done
if [ "$(last 'reduce motion')" = on ]; then
  none_since '^browser: toast bumped$' || fail "under Reduce Motion, the toast asked for again bumped"
else
  logged '^browser: toast bumped$' || fail "the toast asked for again while in place didn't bump"
fi
expect '^browser: toast plate [0-9]* [0-9]* [0-9]* [0-9]* in [0-9]* [0-9]*$' \
  "the new tab's toast didn't tell where its plate is" "$toast_step"
set -- $(grep '^browser: toast plate' "$log" | tail -1 | sed 's/^browser: toast plate //; s/ in / /')
send layout
content=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout content' |
  sed 's/^browser: layout content \([0-9]*\)x[0-9]*,.*/\1/')
show="$((content - $5 + $1 + $3 - 14 - 25)) $(($2 + $4 / 2))"
send move $show
first_move=$step
send move $show
expect '^browser: toast hovered true$' "the pointer at $show wasn't on the new tab's toast" "$first_move"
recorded
../tools/window-screenshot.sh "$pid" "$out/new-tab-toast.png" || fail "no window to capture"
send click $show
expect '^browser: toast button show$' "a click on the new tab's toast's Show at $show didn't take"
expect '^browser: sidebar shown$' "the new tab's toast's Show didn't bring the sidebar back"
check_layout "after a click on the new tab's toast"
if [ "$(uname)" = Linux ]; then
  cursor_crop 219 400 edge-cursor
  cursor_crop 208 400 rows-cursor
  send warp
  differ=$(magick compare -metric AE -fuzz 15% "$out/edge-cursor-crop.png" \
    "$out/rows-cursor-crop.png" null: 2>&1 | cut -d' ' -f1)
  [ "${differ%.*}" -gt 20 ] 2> /dev/null ||
    fail "the cursor 9 in from the sidebar's edge is the one over its rows ($differ pixels apart, edge-cursor.png)"
elif windows && [ "${BROWSER_DRIVE_REAL:-}" = 1 ]; then
  cursor_shown() {
    send move "$(($1 + 1))" "$2"
    send move "$1" "$2"
    local tries=5
    while [ $tries -gt 0 ]; do
      tries=$((tries - 1))
      shown=$(timeout 60 powershell.exe -NoProfile -NonInteractive -Command "
        Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Drawing;
using System.Runtime.InteropServices;
public static class Shown {
  [StructLayout(LayoutKind.Sequential)] struct Point { public int X, Y; }
  [StructLayout(LayoutKind.Sequential)] struct Info { public int Size, Flags; public IntPtr Cursor; public Point At; }
  [StructLayout(LayoutKind.Sequential)] struct Icon { public bool IsIcon; public int X, Y; public IntPtr Mask, Color; }
  [DllImport(\"user32.dll\")] static extern bool GetCursorInfo(ref Info info);
  [DllImport(\"user32.dll\")] static extern bool GetIconInfo(IntPtr icon, out Icon info);
  [DllImport(\"user32.dll\")] static extern IntPtr LoadCursor(IntPtr instance, int name);
  [DllImport(\"user32.dll\")] static extern bool DrawIcon(IntPtr dc, int x, int y, IntPtr icon);
  [DllImport(\"user32.dll\")] static extern bool SetProcessDPIAware();
  public static string Read(string png) {
    SetProcessDPIAware();
    var info = new Info();
    info.Size = Marshal.SizeOf(info);
    if (!GetCursorInfo(ref info) || info.Cursor == IntPtr.Zero) return \"none\";
    Icon icon;
    GetIconInfo(info.Cursor, out icon);
    using (var picture = new Bitmap(48, 48))
    using (var g = Graphics.FromImage(picture)) {
      g.CopyFromScreen(info.At.X - 24, info.At.Y - 24, 0, 0, picture.Size);
      var dc = g.GetHdc();
      DrawIcon(dc, 24 - icon.X, 24 - icon.Y, info.Cursor);
      g.ReleaseHdc(dc);
      picture.Save(png);
    }
    if (info.Cursor == LoadCursor(IntPtr.Zero, 32644)) return \"sizewe\";
    if (info.Cursor == LoadCursor(IntPtr.Zero, 32512)) return \"arrow\";
    return \"other\";
  }
}
'@
        [Shown]::Read('$(cygpath -w "$out/$3.png")')" | tr -d '\r')
      [ "$shown" != "$4" ] || break
    done
  }
  cursor_shown 219 400 edge-cursor sizewe
  [ "$shown" = sizewe ] ||
    fail "the cursor 9 in from the sidebar's edge is $shown, not the left-right resize one (edge-cursor.png)"
  cursor_shown 208 400 rows-cursor arrow
  [ "$shown" != sizewe ] ||
    fail "the cursor 20 in from the sidebar's edge, over its rows, is the left-right resize one (rows-cursor.png)"
fi
send drag 219 400 319 400
expect '^browser: sidebar width 328$' "dragging the sidebar's edge didn't widen the sidebar"
check_layout "with the sidebar dragged wider" 328
send drag 325 400 700 400
expect '^browser: sidebar width 500$' "dragged far past its widest, the sidebar didn't stop at 500"
check_layout "with the sidebar at its widest" 500
../tools/window-screenshot.sh "$pid" "$out/sidebar-wide.png" || fail "no window to capture"
send drag 497 400 120 400
expect '^browser: sidebar width 164$' "dragged past its narrowest, the sidebar didn't stop at 164"
check_layout "with the sidebar at its narrowest" 164
../tools/window-screenshot.sh "$pid" "$out/sidebar-narrow.png" || fail "no window to capture"
send drag 161 400 50 400
expect '^browser: sidebar hidden$' "dragged on past its narrowest, the sidebar didn't hide"
none_since '^browser: sidebar width' || fail "the sidebar its edge hid changed its width"
check_layout "with the sidebar hidden by its edge" inset
check_buttons "with the sidebar hidden by its edge" hidden
send key s cmd
expect '^browser: sidebar shown$' "⌘S didn't bring back the sidebar its edge hid"
check_layout "with the sidebar its edge hid shown again" 164
send doubleclick 161 400
expect '^browser: sidebar width 228$' "a double-click on the sidebar's edge didn't put its width back"
none_since '^browser: command new-tab' || fail "a double-click on the sidebar's edge opened a tab"
check_layout "after a double-click on the sidebar's edge"

black_space() {
  post rightclick 100 112
  expect "^browser: menu shown $(cased 'Change Space Icon…')" "a right-click on the Space's name showed no menu"
  send choose "$(cased 'Edit Theme Color…')"
  expect '^browser: theme picker shown$' "Edit Theme Color… didn't show the theme picker"
  expect '^browser: theme picker drawn$' "the theme picker didn't draw itself on screen"
  send clickkey $(panel_at palette 1)
  expect '^browser: colored space [0-9]* [0-9a-f]*$' "the first palette didn't colour the Space"
  send clickkey $(panel_at value)
  send type 000000
  send key return
  expect '^browser: colored space [0-9]* 000000$' "000000 in the value field didn't colour the Space black"
  send key escape
  expect '^browser: theme picker hidden$' "escape didn't close the theme picker"
  send move $page_point
}
screen_shows() {
  for _ in $(seq 50); do
    ../tools/window-screenshot.sh "$pid" "$1" all || fail "no screen to capture"
    [ "$(pixel "$1" "$3" "$4")" = "$2" ] && return 0
    sleep 0.1
  done
  fail "the screen didn't show $2 at $3, $4: $(pixel "$1" "$3" "$4")"
}
see_through() {
  screen=$(swaymsg -t get_outputs | jq -r '.[0].rect | "\(.width) \(.height)"')
  # shellcheck disable=SC2086
  set -- $(swaymsg -t get_tree | jq -r --argjson pid "$pid" '[.. | select(.pid? == $pid and
    .visible? == true)] | max_by(.rect.width * .rect.height) |
    "\(.id) \(.rect.x) \(.rect.y) \(.rect.width) \(.rect.height)"')
  [ $# -eq 5 ] || fail "sway didn't list the window"
  sidebar=$(echo "$2 $3 $screen" | awk '{ print ($1 + 60) / $3, ($2 + 450) / $4 }')
  seen=
  for backdrop in "black 0 0 0" "white 255 255 255"; do
    name=${backdrop%% *}
    DISPLAY=${DISPLAY:-${BROWSER_XWAYLAND:-}} display -title backdrop \
      -geometry "${screen% *}x${screen#* }+0+0" -size "${screen% *}x${screen#* }" "xc:$name" \
      > "$out/backdrop.log" 2>&1 &
    backdrop_pid=$!
    screen_shows "$out/backdrop-$name-front.png" "${backdrop#* }" 0.5 0.5
    swaymsg "[con_id=$1] focus" > /dev/null || fail "sway couldn't bring the window in front"
    for _ in $(seq 50); do
      send state
      [ "$active" = 1 ] && break
      sleep 0.1
    done
    [ "$active" = 1 ] || fail "the window didn't take the keyboard back from the $name window"
    ../tools/window-screenshot.sh "$pid" "$out/see-through-$name.png" all ||
      fail "no screen to capture"
    seen="$seen$name $(pixel "$out/see-through-$name.png" $sidebar), "
    kill "$backdrop_pid" 2> /dev/null || true
    wait "$backdrop_pid" 2> /dev/null || true
  done
  echo "the sidebar over black and white: ${seen%, }"
  echo "$seen" | awk -F', ' '{ split($1, b, " "); split($2, w, " "); off = 0
    for (i = 2; i <= 4; i++) if (w[i] - b[i] > 2 || b[i] - w[i] > 2) off = 1
    exit off }' ||
    fail "the sidebar shows what's behind the window, which nothing blurs: ${seen%, }; $out/see-through-black.png, $out/see-through-white.png"
  material="opaque, the sidebar over black and white: ${seen%, }"
}
if [ "$(uname)" = Linux ] && [ "${BROWSER_HEADLESS:-xvfb}" != xvfb ]; then
  see_through
elif [ "$(uname)" = Linux ]; then
  material="none on Linux, whose window has no material under the UI"
elif windows; then
  material="none on Windows, whose window has no material under the UI"
elif [ "$(sysctl -n kern.hv_vmm_present)" != 1 ]; then
  material="not measured outside a check VM"
else
  black_space
  [ "$active" = 1 ] || fail "the app isn't active, so the window shows AppKit's inactive fill"
  srgb="/System/Library/ColorSync/Profiles/sRGB Profile.icc"
  material=
  off=
  opaque=
  for pass in "dark 0 20 60 255" "light 0 20 60 255"; do
    tone=${pass%% *}
    read_black=
    if [ "$tone" = light ]; then
      light_shots=", $out/light.png, $out/light-menu.png, $out/appearance-dark.png"
      switch_appearance false || fail "System Events didn't turn the Mac light"
      expect '^browser: window light true$' "the window didn't turn light with the Mac"
      ../tools/window-screenshot.sh "$pid" "$out/light.png" || fail "no window to capture"
      post rightclick 100 112
      expect "^browser: menu shown $(cased 'Change Space Icon…')" "a right-click on the Space's name showed no menu"
      ../tools/window-screenshot.sh "$pid" "$out/light-menu.png" || fail "no window to capture"
      expect '^browser: menu window at ' "the menu's window didn't take the keyboard"
      send key escape
      expect '^browser: menu closed$' "escape didn't close the Space's menu"
      send move $page_point
    fi
    for level in ${pass#* }; do
      send backdrop "$level"
      expect "^browser: backdrop $level drawn" "the backdrop in grey $level didn't draw"
      place=$(sed -n "/^browser: drive $step: /,\$p" "$log" |
        grep -m1 "^browser: backdrop $level drawn" | sed 's/.* at //; s/[,x]/ /g; s/ on / /')
      [ "$(echo "$place" | wc -w)" -eq 6 ] || fail "the backdrop didn't say where the window is"
      shot="$out/material-$tone-$level.png"
      screencapture -x "$shot" || fail "screencapture couldn't capture the screen"
      sips -m "$srgb" "$shot" > /dev/null || fail "sips couldn't match $shot to sRGB"
      sidebar=$(pixel "$shot" $(echo "$place" | awk '{ print ($1 + 60) / $5, ($2 + 450) / $6 }'))
      backdrop=$(pixel "$shot" $(echo "$place" |
        awk '{ x = $1 >= 50 ? $1 - 50 : $1 + $3 + 50; print x / $5, ($2 + 450) / $6 }'))
      reckons=$(sed -n 's/^browser: window reckons \([0-9]*\) \([0-9]*\) \([0-9]*\) lifted \([0-9]*\) at 60,450 in .*/\1 \2 \3 \4/p' "$log" | tail -1)
      [ "$(echo "$reckons" | wc -w)" -eq 4 ] || fail "the app didn't say what it reckons the window over grey"
      [ "$level" = 0 ] || [ -n "$read_black" ] || fail "the sidebar wasn't read over black first"
      line=$(echo "$reckons $place $sidebar $backdrop" | awk -v level="$level" -v black="${read_black:-0}" '{
        ours = ($11 + $12 + $13) / 3
        seen = ($14 + $15 + $16) / 3
        if (level <= 128) reckoned = $1 + ($2 - $1) * level / 128
        else reckoned = $2 + ($3 - $2) * (level - 128) / 127
        if (level == 0) {
          printf "%.0f (reckoned %.0f to %.0f), the backdrop read as %.0f", ours, $1, $4, seen
          if (ours < $1 - 3 || ours > $4 + 3) printf ", off"
        } else {
          printf "%.0f, rising %.0f over black (reckoned %.0f), the backdrop read as %.0f", ours, ours - black, reckoned - $1, seen
          if (ours - black - (reckoned - $1) > 3 || reckoned - $1 - (ours - black) > 3) printf ", off"
        }
        if (seen - level > 2 || level - seen > 2) printf ", capture off"
      }')
      [ "$level" != 0 ] || read_black=$(echo "$reckons $place $sidebar" | awk '{ printf "%.2f", ($11 + $12 + $13) / 3 }')
      echo "$tone material over $level: $line"
      case "$line" in *", off"* | *"capture off"*) off="$off $tone $level," ;; esac
      case $level in
      0) over_black=${line%%[ ,]*} ;;
      255) [ $((${line%%[ ,]*} - over_black)) -ge 10 ] || opaque="$opaque $tone," ;;
      esac
      material="$material$tone over $level $line; "
    done
  done
  send backdrop off
  send menu "Appearance › Dark"
  expect '^browser: window light false$' "View › Appearance › Dark didn't turn the window dark"
  ../tools/window-screenshot.sh "$pid" "$out/appearance-dark.png" || fail "no window to capture"
  send menu "Appearance › Automatic"
  expect '^browser: window light true$' "View › Appearance › Automatic didn't give back the Mac's light"
  switch_appearance true || fail "System Events didn't turn the Mac dark again"
  expect '^browser: window light false$' "the window didn't turn dark again with the Mac"
  [ -z "$opaque" ] ||
    fail "the sidebar read the same over black and white in${opaque%,}, so it's opaque: $material"
  if [ "${GITHUB_ACTIONS:-}" = true ]; then
    echo "skip: the sidebar against the window ilo reckons, as the hosted Mac's AppKit material isn't the one its tokens were measured over"
  else
    [ -z "$off" ] || fail "the sidebar isn't the window ilo reckons from its tokens over grey${off%,}: $material"
  fi
  material="over grey ${material%; }"
fi

printf '%s' '<title>keeps escape</title><p>Escape is mine</p><script>let n = 0;
onkeydown = e => { if (e.key == "Escape") { e.preventDefault(); document.title = "kept " + ++n; } };
</script>' > "$out/site/keeps-escape.html"
send key t cmd
expect '^browser: command bar shown$' "⌘T didn't open the command bar for the page that keeps Esc"
send insert "${site}keeps-escape.html"
send key return
expect "^browser: loaded [0-9]* ${site}keeps-escape.html\$" "the page that keeps Esc didn't load"
keeps=$(sed -n "s|^browser: loaded \([0-9]*\) ${site}keeps-escape.html\$|\1|p" "$log" | tail -1)
send click $page_point
send fullscreen
expect '^browser: window entered full screen$' "the window didn't go full screen for the page that keeps Esc"
send key escape
expect "^browser: title $keeps kept 1\$" "the page didn't get Esc first in full screen"
none_since '^browser: window left full screen$' || fail "one Esc the page kept took the window out of full screen"
# The pair goes back to back, the page's answer to its first read after, as a slow runner can take
# 500 ms between two steps (#2009). It waits out the second press's 1 s (SECOND_PRESS in
# shell/keys.rs) from the press above first, which would otherwise take the pair's first press
# out of full screen as a second press of a key the page kept.
sleep 1.1
send key escape
first=$step
send key escape
expect "^browser: title $keeps kept 2\$" "the page didn't get the first of two Escs" "$first"
expect '^browser: escape twice leaves full screen$' "a second Esc at once didn't leave full screen"
expect '^browser: window left full screen$' "Esc twice didn't take the window out of full screen"
none_since "^browser: title $keeps kept 3\$" || fail "the second Esc that left full screen reached the page too"
if [ "$(uname)" = Darwin ] || windows || [ -n "${WAYLAND_DISPLAY:-}" ]; then
  send click $page_point
  send fullscreen
  expect '^browser: window entered full screen$' "the window didn't go full screen again"
  expect "^browser: toast shown $note" "the window full screen again didn't say how to leave"
  send keydown escape
  held=$step
  expect "^browser: title $keeps kept [0-9]*\$" "the page didn't get the held Esc's press"
  sleep 0.7 # Esc held past the key repeat's delay
  send keydown escape repeat
  expect '^browser: escape held leaves full screen$' "Esc held 700 ms didn't leave full screen" "$held"
  expect '^browser: window left full screen$' "Esc held didn't take the window out of full screen" "$held"
  send keyup escape
else
  echo "skip: Esc held in full screen, as X11's host can't tell a held key's repeats from presses, which leave as twice."
fi

if [ "$(uname)" = Linux ] && { [ -n "${WAYLAND_DISPLAY:-}" ] || sway_xwayland; }; then
  echo "skip: the edge of a window behind another, under Wayland or on sway's Xwayland: the compositor places the windows."
else
  send click 110 400
  send key s cmd
  toggle ui hidden "⌘S before the window behind's edge"
  send key n cmd
  expect '^browser: window opened [0-9]' "⌘N didn't open a second window"
  second_window=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
  driven_second=$(grep -c '^browser: window opened ' "$log")
  expect_late '^browser: resting field has the keyboard$' "⌘N's window didn't give its resting bar the caret"
  if [ "$(uname)" = Linux ]; then
    send window "$driven_second"
    send place 640 60 600 680
  fi
  send window 1 behind
  behind=$step
  send move 400 300
  send move 0 300
  send move 0 306
  ../tools/window-screenshot.sh "$pid" "$out/reveal-behind.png" all || fail "no window to capture"
  send window 1
  sed -n "/^browser: drive $behind: /,/^browser: drive $step: /p" "$log" |
    grep -q '^browser: reveal \(waits\|shown\)$' &&
    fail "the pointer at the edge of the window behind brought its sidebar out"
  in_front=$((step + 1))
  { windows || [ "$(uname)" = Linux ]; } && in_front=$step
  reveal_at_edge "the pointer at the edge of the first window, in front, didn't bring its sidebar out" \
    "$in_front"
  check_reveal "with the first window's sidebar out in front of the second" shown
  send move 400 300
  expect '^browser: reveal hidden$' "the pointer past the first window's sidebar out didn't send it away"
  send window "$driven_second"
  send key w cmd shift
  expect "^browser: window closed $second_window\$" "⇧⌘W didn't close the second window"
  send window 1
  send key s cmd
  toggle ui shown "⌘S after the window behind's edge"
fi

{
  send click $page_point
  send fullscreen
  expect '^browser: window entered full screen$' "the window didn't go full screen for ⌘N"
  send key n cmd
  expect '^browser: command new-window via ' "⌘N in full screen with the page's keyboard didn't run New Window"
  expect '^browser: window opened [0-9]' "⌘N in full screen didn't open a window"
  full_new=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
  expect_late '^browser: new window first frame at [0-9.]* ms$' "⌘N's window in full screen drew no frame"
  expect_late '^browser: new window went full screen$' "⌘N's window from full screen didn't go full screen"
  expect_late '^browser: resting field has the keyboard$' "⌘N's full-screen window didn't give its resting bar the caret"
  expect_late '^browser: toast \(settled\|hidden\)$' "the new full-screen window's note didn't show"
  ../tools/window-screenshot.sh "$pid" "$out/new-window-full-screen.png" || fail "no window to capture"
  send insert "${site}notes.txt"
  send key return
  expect "^browser: window $full_new shows [1-9][0-9]*\$" "the URL typed in ⌘N's resting bar didn't show in its window"
  send key w cmd shift
  expect "^browser: window closed $full_new\$" "⇧⌘W didn't close ⌘N's full-screen window"
  send window 1
}
exec 3>&-
quit
text_size=
if ! windows; then
  text_size="Text size is Windows'"
elif [ "${RUNNER_ENVIRONMENT:-}" != github-hosted ]; then
  echo "skip: window at Windows' Text size 110 %, which changes the user's setting: on a hosted runner only"
  text_size="skipped off a hosted runner"
else
  window_text_size() {
    timeout 60 powershell.exe -NoProfile -NonInteractive -Command "
      \$key = 'HKCU:\Software\Microsoft\Accessibility'
      \$was = (Get-ItemProperty -Path \$key -Name TextScaleFactor -ErrorAction SilentlyContinue).TextScaleFactor
      if (\$was -eq \$null) { 'none' } else { \$was }
      if ('$1' -eq 'none') {
        Remove-ItemProperty -Path \$key -Name TextScaleFactor -ErrorAction SilentlyContinue
      } else {
        if (!(Test-Path \$key)) { New-Item -Path \$key | Out-Null }
        Set-ItemProperty -Path \$key -Name TextScaleFactor -Value $1 -Type DWord
      }
    " | tr -d '\r'
  }
  window_text_was=$(window_text_size 110)
  [ -n "$window_text_was" ] || fail "Windows' Text size didn't say what it was"
  window_text_back() { window_text_size "$window_text_was" > /dev/null; }
  run_undo=window_text_back
  trap 'exit 130' INT
  trap 'exit 143' TERM
  trap 'exit 129' HUP
  printf '%s' '<!doctype html><title>loading</title>
<script>
const say = () => document.title = `fit iw ${innerWidth} dpr ${devicePixelRatio}`;
addEventListener("resize", say);
requestAnimationFrame(() => setTimeout(say));
</script>' > "$out/site/text-size.html"
  log="$out/window-text-size.log"
  step=0
  rm -f "$saved" "$launch_frame"
  BROWSER_DRIVE=1 BROWSER_URL="${site}text-size.html" "$browser" < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await_load
  check_layout "at Windows' Text size 110 %"
  view_width=${view#* }
  view_width=${view_width%x*}
  widths=$(awk -v w="$view_width" 'BEGIN { for (i = int(w / 1.1) - 1; i <= int(w / 1.1) + 2; i++) printf "%s\\|", i }')
  await "^browser: title [0-9]* fit iw \\(${widths%\\|}\\) " ||
    fail "at Windows' Text size 110 % the page isn't its $view_width-point view's width over 1.1: $(grep '^browser: title [0-9]* fit ' "$log" | tail -1)"
  ../tools/window-screenshot.sh "$pid" "$out/text-size.png" || fail "no window to capture"
  exec 3>&-
  quit
  window_text_back
  run_undo=
  trap - INT TERM HUP
  text_size="at Windows' Text size 110 % the page view keeps its margins, its page ${view_width} points wide over 1.1 ($out/text-size.png)"
fi
echo "edge: $edge"
echo "ok: the page view keeps its margins and the window's buttons stay at Arc's through a resize and full screen, widened, $gap, full screen says how to leave and a page's doesn't, a full-screen page takes the window with it and escape or the page leaving brings both back, the page resized once each way, the green button takes a full-screen page out with the window and brings back the sidebar and the card, from where the page's full screen takes the window again, ${displays:+$displays, }the command bar opens in full screen and keeps the keyboard when a page commits under it, then gives it to the new page. Drags on the window's background move it and drags on its controls don't. A double-click on the header $zoom, and one on the empty sidebar opens a new tab. ⌘S from the page and the UI, and the sidebar button, hide the sidebar and the window's buttons, the card takes its place through a resize, and ⌘S brings them back. The pointer kept at the window's edge brings the hidden sidebar out over the page, one passing it doesn't, and the pointer past it sends it away, and the sidebar button and ⌘S dock it from there. With the sidebar put on the right in Settings, the pointer at the window's last column brings it out there. ⌥ pressed alone, with the UI or the page focused, brings the hidden sidebar out and sends it away again, and ⌥ held with ⌘ or a key doesn't. A tab opened with the sidebar hidden says so in a toast, a second one bumps it, and a click on it brings the sidebar back. The sidebar's edge drags its width between 164 and 500, hides it dragged on past the narrowest, and a double-click puts it back. A page that hasn't drawn shows black or white as websites are told the appearance is:${unpainted_seen%,}. Page full screen, ms from the page's request, median of 6 going in, 3 leaving by the page, 3 by escape: going in ${enter_ms}leaving ${exit_ms}by escape ${escape_ms%, }. Scrolling: $timing. Material: $material. Windows: $out/fullscreen-note.png, $out/fullscreen.png, $out/page-fullscreen.png, $out/green-button.png, $out/green-button-again.png, ${display_shots:-}$out/sidebar-hidden.png, $out/sidebar-reveal.png, $out/sidebar-reveal-right.png, $out/sidebar-option.png, $out/new-tab-toast.png, $out/sidebar-wide.png, $out/sidebar-narrow.png, $out/before-paint-light.png, $out/before-paint-dark.png, $out/resize-gap.png${light_shots:-}. Text size: $text_size."
