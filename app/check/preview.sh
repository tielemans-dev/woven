# check.sh runs this at 290.

serve
target="http://localhost:$port/preview-target.html"
printf '%s' "<title>loading</title>
<a href=\"$target\" style=\"position:fixed;left:0;top:0;width:100%;height:40%;font:24px system-ui\">
A link to another site</a>
<div id=press style=\"position:fixed;left:0;top:40%;width:100%;height:60%;font:24px system-ui\">
Presses count here</div>
<script>
// M makes the link a Google Meet call's, whose host the run maps to its own server, and M again
// the other site's: a pinned tab's address typed in opens a new tab, so the page changes it.
const link = document.querySelector(\"a\");
onkeydown = (event) => {
  if (event.key != \"m\") return;
  const meeting = link.href == \"$target\";
  link.href = meeting ? \"http://meet.google.com/ilo-check-call\" : \"$target\";
  document.title = meeting ? \"meeting link\" : \"site link\";
};
let presses = 0;
press.onmousedown = () => document.title = \"pressed \" + ++presses;
requestAnimationFrame(() => requestAnimationFrame(() => document.title = \"ready\"));
</script>" > "$out/site/preview.html"
printf '%s' '<title>target</title><p style="font:24px system-ui">Another site</p>' \
  > "$out/site/preview-target.html"
log="$out/preview.log"
step=0
rm -f "$saved"
BROWSER_DRIVE=1 BROWSER_URL="${site}preview.html" "$browser" \
  --host-resolver-rules="MAP meet.google.com 127.0.0.1:$port" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the preview test page didn't draw"
a=$(today)
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: link preview. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
send click $page_point
expect "^browser: title $a pressed [0-9]*\$" "a click on the test page's lower part didn't reach it"
link_point="600 200"
dim_point="240 600"
open_preview() {
  send click $link_point
  expect "^browser: link preview [1-9][0-9]* $target\$" "$1: a click on the link to another site didn't open the preview"
  p=$(grep "^browser: link preview [1-9][0-9]* $target\$" "$log" | tail -1 | cut -d' ' -f4)
  expect '^browser: link preview shown$' "$1: the preview's window didn't show"
  expect '^browser: link preview settled$' "$1: the preview didn't settle"
  expect "^browser: loaded $p $target\$" "$1: the preview's page didn't load"
}
in_order() {
  when=$1
  shift
  for line in "$@"; do
    last_line=$line
  done
  expect "$last_line" "$when: \"$last_line\" didn't come"
  at=0
  for line in "$@"; do
    n=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -n -m1 "$line" | cut -d: -f1)
    [ -n "$n" ] && [ "$n" -gt "$at" ] || fail "$when: \"$line\" didn't come after the line before it"
    at=$n
  done
}
still_home() {
  grep -q "^browser: loaded $a $target\$" "$log" && fail "$1: the link loaded in the pinned tab"
  [ "$(grep "^browser: loaded $a " "$log" | tail -1)" = "browser: loaded $a ${site}preview.html" ] ||
    fail "$1: the pinned tab isn't at its page"
}

tiles=0
home_row() {
  echo "100 $(($(pinned_row 0 | cut -d' ' -f2) + tiles))"
}

settings_at() {
  await "^browser: settings $1 at " || fail "Settings didn't draw its $1"
  grep "^browser: settings $1 at " "$log" | tail -1 | sed "s/^browser: settings $1 at //"
}

if windows || [ "$(uname)" = Linux ]; then
  in_tab='Open in new tab' in_peek='Peek link' in_split='Open in split view'
else
  in_tab='Open in New Tab' in_peek='Peek Link' in_split='Open in Split View'
fi
asked_preview() {
  expect "^browser: link preview asked from $a\$" "$1 didn't ask for the link in a preview"
  expect "^browser: link preview [1-9][0-9]* $target\$" "$1 didn't open the link in a preview"
  p=$(grep "^browser: link preview [1-9][0-9]* $target\$" "$log" | tail -1 | cut -d' ' -f4)
  expect '^browser: link preview shown$' "$1: the preview's window didn't show"
  expect '^browser: link preview settled$' "$1: the preview didn't settle"
  expect "^browser: loaded $p $target\$" "$1: the preview's page didn't load"
}
send click $link_point shift
asked_preview "⇧-click on the Today tab's link"
[ "$(today)" = "$a" ] || fail "⇧-click on the link opened a tab too: Today is \"$(today)\""
../tools/window-screenshot.sh "$pid" "$out/preview-shift-click.png" || fail "no window to capture"
send key escape
in_order "after Esc on the ⇧-click's preview" '^browser: link preview closing (escape)$' \
  "^browser: tab $p closed\$"
post rightclick $link_point
expect "^browser: menu shown $in_peek, $in_split, $in_tab, " \
  "a right-click on the link didn't show $in_peek before $in_split and $in_tab: \
$(grep '^browser: menu shown' "$log" | tail -1)"
../tools/window-screenshot.sh "$pid" "$out/preview-menu.png" || fail "no window to capture"
send choose "$in_peek"
asked_preview "$in_peek"
[ "$(today)" = "$a" ] || fail "$in_peek opened a tab too: Today is \"$(today)\""
../tools/window-screenshot.sh "$pid" "$out/preview-menu-chosen.png" || fail "no window to capture"
send key escape
in_order "after Esc on $in_peek's preview" '^browser: link preview closing (escape)$' \
  "^browser: tab $p closed\$"
still_home "after the previews asked for"

send key d cmd
expect '^browser: command toggle-pin via page$' "⌘D with the page focused didn't reach the UI"
expect "^browser: pinned $a\$" "⌘D didn't pin the test page's tab: the pinned tabs are \"$(pinned)\""
open_preview "from the pinned tab"
first_frame=$(grep -m1 '^browser: link preview first frame in ' "$log" | sed 's/.* in //')
[ -n "$first_frame" ] || fail "the preview didn't log its first frame"
../tools/window-screenshot.sh "$pid" "$out/preview-open.png" || fail "no window to capture"
peek_frame() {
  for _ in $(seq 10); do
    send peek
    expect '^browser: peek page ' "$1: the driver found no page"
    page=$(grep '^browser: peek page ' "$log" | tail -1 | cut -d' ' -f4-)
    card=$(grep '^browser: link preview page frame ' "$log" | tail -1 | cut -d' ' -f6-)
    echo "$card $page" | awk '{ for (i = 1; i <= 4; i++) { d = $i - $(i + 7); if (i > 2) d += $(i - 2) - $(i + 5); if (d > 3 || d < -3) exit 1 } }' &&
      break
    page=
    sleep 0.5
  done
  send dpis
  expect '^browser: dpis ' "$1: the driver named no DPIs"
  dpis=$(grep '^browser: dpis ' "$log" | tail -1 | cut -d' ' -f3-)
  page=${page:-$(grep '^browser: peek page ' "$log" | tail -1 | cut -d' ' -f4-)}
  echo "$1: the card holds the page at $card, and the page is at $page; DPIs: $dpis" >> "$out/preview-frames.txt"
  echo "$card $page" | awk '{ for (i = 1; i <= 4; i++) { d = $i - $(i + 7); if (i > 2) d += $(i - 2) - $(i + 5); if (d > 3 || d < -3) exit 1 } }' ||
    fail "$1: Peek's card holds its page at $card, in pixels, but the page is at $page (DPIs: $dpis)"
}
rm -f "$out/preview-frames.txt"
windows && peek_frame "at launch"

send key escape
in_order "after Esc" '^browser: link preview closing (escape)$' '^browser: link preview released$' \
  '^browser: link preview hidden$' "^browser: tab $p closed\$"
still_home "after Esc"

scaled="its display's scale stayed as it was"
if windows; then
  read -r scale_at scale_least scale_most << EOF
$(python3 -I check/scale.py get)
EOF
  content_not() {
    for _ in $(seq 20); do
      send layout
      content=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout' | cut -d' ' -f4 | tr -d ,)
      [ -n "$content" ] && [ "$content" != "$1" ] && return 0
      sleep 0.5
    done
    return 1
  }
  if [ -n "$scale_most" ] && [ "$scale_most" -gt "$scale_at" ]; then
    content_not none
    content_at=$content
    run_undo="python3 -I check/scale.py set $scale_at"
    python3 -I check/scale.py set $((scale_at + 1)) > /dev/null
    content_not "$content_at" || fail "the window's content stayed $content_at points at the display's next scale"
    open_preview "at the display's next scale"
    peek_frame "at the display's next scale"
    send key escape
    expect '^browser: link preview hidden$' "Esc didn't close the preview at the display's next scale"
    python3 -I check/scale.py set "$scale_at" > /dev/null
    run_undo=
    content_not "$content" || fail "the window's content stayed $content points back at the display's scale"
    open_preview "back at the display's scale"
    peek_frame "back at the display's scale"
    content_at=$content
    run_undo="python3 -I check/scale.py set $scale_at"
    python3 -I check/scale.py set $((scale_at + 1)) > /dev/null
    content_not "$content_at" || fail "the window's content stayed $content_at points at the display's next scale, the preview open"
    await '^browser: link preview page frame .* at scale [0-9.]*$' || true
    peek_frame "at the display's next scale, the preview open"
    send key escape
    expect '^browser: link preview hidden$' "Esc didn't close the preview at the display's next scale, opened at the one before"
    python3 -I check/scale.py set "$scale_at" > /dev/null
    run_undo=
    content_not "$content" || fail "the window's content stayed $content points back at the display's scale"
    scaled="it held as the display's scale went a step up and back with the preview hidden, and up with it open"
  fi
fi
if windows; then
  send dpis
  expect '^browser: dpis ' "the driver named no DPIs before the preview's window heard another scale"
  case "$(grep '^browser: dpis ' "$log" | tail -1)" in
    *", window 96,"*) told=125 ;;
    *) told=100 ;;
  esac
  send dpi "$told" link preview
  expect '^browser: dpi [0-9]* told link preview$' "the driver found no preview window to tell $told %"
  open_preview "its window told $told % while hidden"
  ../tools/window-screenshot.sh "$pid" "$out/preview-told.png" || fail "no window to capture"
  peek_frame "its window told $told % while hidden"
  send key escape
  expect '^browser: link preview hidden$' "Esc didn't close the preview whose window was told $told %"
  scaled="$scaled; and the preview's window, told $told % while hidden, drew it at the display's"
fi
if [ "$(uname)" = Linux ] && [ -n "${WAYLAND_DISPLAY:-}" ]; then
  read -r output width height scale_at << EOF
$(swaymsg -t get_outputs | jq -r '.[0] | "\(.name) \(.current_mode.width) \(.current_mode.height) \(.scale)"')
EOF
  scale_at=$(awk "BEGIN { print $scale_at + 0 }")
  scale_output() {
    echo "swaymsg output $output resolution $(awk "BEGIN { printf \"%dx%d\", $width / $scale_at * $1, $height / $scale_at * $1 }") scale $1"
  }
  give_scale() {
    $(scale_output "$1") > /dev/null 2>&1 || true
    for _ in $(seq 20); do
      now=$(swaymsg -t get_outputs 2> /dev/null | jq -r --arg name "$output" '.[] | select(.name == $name) | .scale')
      [ "$(awk "BEGIN { print ${now:-0} + 0 }")" = "$1" ] && return 0
      sleep 0.5
    done
    fail "sway didn't give $output the scale $1 within 10 s: it's ${now:-unread}"
  }
  window_scaled() {
    for _ in $(seq 20); do
      send scales
      scales=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: scales ')
      case "$scales" in "browser: scales window $1,"*) return 0 ;; esac
      sleep 0.5
    done
    fail "$2: the browser window's scale didn't become $1: ${scales:-the driver named none}"
  }
  for to in $(awk "BEGIN { print $scale_at + 1 }") "$scale_at"; do
    run_undo=$(scale_output "$scale_at")
    give_scale "$to"
    window_scaled "$to" "at the output's scale $to"
    open_preview "at the output's scale $to"
    window_scaled "$to" "with the preview open at the output's scale $to"
    for drawn in ${scales#*, overlays }; do
      [ "$drawn" = "$to" ] ||
        fail "at the output's scale $to, an overlay drew its first frame at $drawn: $scales"
    done
    send key escape
    expect '^browser: link preview hidden$' "Esc didn't close the preview at the output's scale $to"
  done
  run_undo=
  scaled="its first frame was at its browser window's scale as the output's went a step up and back with it hidden"
fi

peek_corners() {
  if [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ] && ! sway_xwayland; then
    echo "skip: Peek's corners in a $1 Space. Xvfb has no compositor to show the browser window under the preview's window."
    return
  fi
  expect '^browser: link preview page frame ' "$1: the preview didn't say where its page is"
  frame=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep '^browser: link preview page frame ' | tail -1)
  set -- "$1" "$2" $(echo "$frame" | cut -d' ' -f6-9) "$(echo "$frame" | cut -d' ' -f12)"
  read -r right bottom in << EOF
$(awk "BEGIN { print $3 + $5 - 1, $4 + $6 - 1, int(2 * $7) }")
EOF
  if windows; then
    to_bmp "$2" "$out/corners.bmp" || fail "PowerShell couldn't read $2"
  else
    magick "$2" BMP3:"$out/corners.bmp" || fail "ImageMagick couldn't read $2"
  fi
  printf '%s %s %s %s\n' \
    $(($3 + in)) $(($4 + in)) $(($3 - in - 1)) $(($4 + in)) \
    $((right - in)) $(($4 + in)) $((right + in + 1)) $(($4 + in)) \
    $(($3 + in)) $((bottom - in)) $(($3 - in - 1)) $((bottom - in)) \
    $((right - in)) $((bottom - in)) $((right + in + 1)) $((bottom - in)) |
    python3 -I -c '
import struct, sys
# Python on Windows ends a line with \r\n, which the shell would read into the last colour.
sys.stdout.reconfigure(newline="\n")
data = open(sys.argv[1], "rb").read()
offset, = struct.unpack_from("<I", data, 10)
width, height, _, bits = struct.unpack_from("<iiHH", data, 18)
stride = (bits * width + 31) // 32 * 4
def at(x, y):
    row = y if height < 0 else abs(height) - 1 - y
    b, g, r = data[offset + row * stride + x * bits // 8:][:3]
    return "%d,%d,%d" % (r, g, b)
for line in sys.stdin:
    x, y, dx, dy = map(int, line.split())
    print(x, y, at(x, y), dx, dy, at(dx, dy))
' "$out/corners.bmp" > "$out/preview-corners-$1.txt" || fail "$1: the capture's corners couldn't be read"
  while read -r x y corner dx dy dim; do
    [ "$corner" = "$dim" ] ||
      fail "$1: Peek's page frame corner at $x $y is $corner, not the dim's $dim at $dx $dy beside the card: the window's page shows there undimmed"
  done < "$out/preview-corners-$1.txt"
}

peek_look() {
  post rightclick 100 112
  expect "^browser: menu shown $(cased "Change Space Icon…, Rename Space…, $colors")" \
    "the Space's menu didn't offer its theme"
  send choose "$(cased 'Edit Theme Color…')"
  expect '^browser: theme picker shown$' "Edit Theme Color… didn't show the theme picker"
  expect '^browser: theme picker drawn$' "the theme picker didn't draw itself on screen"
  if [ -n "${2:-}" ]; then
    send clickkey $(panel_at palette 1)
    expect '^browser: colored space [0-9]* [0-9a-f]*$' "the first palette didn't colour the Space"
  fi
  send clickkey $(panel_at look "$1")
  expect "^browser: themed space [0-9]* .*appearance=$1" "the Space's theme didn't turn $1"
  send key escape
  expect '^browser: theme picker hidden$' "escape didn't close the theme picker"
  open_preview "in a $1 Space"
  ../tools/window-screenshot.sh "$pid" "$out/preview-$1.png" || fail "no window to capture"
  [ "$(uname)" = Darwin ] || peek_corners "$1" "$out/preview-$1.png"
  send key escape
  expect "^browser: tab $p closed\$" "Esc didn't close the preview in a $1 Space"
}
peek_look light palette
peek_look dark

open_preview "for the keep button's tooltip"
keep_at=$(grep '^browser: link preview keep button at ' "$log" | tail -1 | sed 's/.* at //')
[ -n "$keep_at" ] || fail "the preview didn't say where its keep button is"
send move $keep_at
keep_keys=⌘↩
[ "$(uname)" = Darwin ] || keep_keys=Ctrl+↩
expect "^browser: tooltip shown Open as Tab $keep_keys\$" \
  "resting on the keep button didn't show Open as Tab and $keep_keys"
expect '^browser: tooltip window shown$' "the keep button's tooltip didn't fade in"
../tools/window-screenshot.sh "$pid" "$out/preview-tooltip.png" || fail "no window to capture"
send move $dim_point
expect '^browser: tooltip hidden$' "the pointer leaving the keep button didn't hide its tooltip"
send key escape
expect "^browser: tab $p closed\$" "Esc didn't close the preview after its keep button's tooltip"

record preview-motion 3
open_preview "for ⌘↩"
kept=$p
send key c cmd shift
expect "^browser: copied $target\$" "⇧⌘C in the preview didn't copy its page's address"
send key return cmd
in_order "after ⌘↩" '^browser: link preview keeping (cmd-enter)$' "^browser: link preview kept $p\$"
expect "^browser: today $p\$" "⌘↩ didn't put the preview's tab at the top of Today: Today is \"$(today)\""
expect "^browser: selected $p\( in .*\)\{0,1\}\$" "⌘↩ didn't show the preview's tab"
expect '^browser: link preview hidden$' "⌘↩ didn't hide the preview"
recorded
check_layout "the kept tab"
../tools/window-screenshot.sh "$pid" "$out/preview-kept.png" || fail "no window to capture"
[ "$(grep -c "^browser: loaded $p " "$log")" = 1 ] || fail "the kept tab's page loaded again"
still_home "after ⌘↩"
away
send click $(home_row)
expect "^browser: selected $a\( in .*\)\{0,1\}\$" "a click on the pinned row didn't show its tab"

open_preview "for the dim"
send click $dim_point
in_order "after a click on the dim" '^browser: link preview closing (click outside)$' \
  "^browser: tab $p closed\$"
none_since "^browser: title $a pressed" || fail "the click on the dim reached the page behind"

open_preview "for Settings"
send menu Settings…
expect '^browser: settings shown Overview$' "Settings… didn't show Settings over the preview"
in_order "after Settings took the keyboard" '^browser: link preview released$' \
  '^browser: link preview closing (dismissed)$' "^browser: tab $p closed\$"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings, so it didn't keep the keyboard"
none_since '^browser: command close-tab' || fail "⌘W after Settings left the preview closed a tab"

open_preview "for ⌘W"
send key w cmd
in_order "after ⌘W" '^browser: link preview closing (cmd-w)$' "^browser: tab $p closed\$"
none_since '^browser: command close-tab' || fail "⌘W in the preview closed the tab behind"
none_since "^browser: page $a unloaded 1\$" || fail "⌘W in the preview unloaded the pinned tab"

if [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ] && ! sway_xwayland; then
  open_preview "for another app"
  rm -f "$out/other-in"
  mkfifo "$out/other-in"
  : > "$out/other-window.log"
  python3 -I check/other-window.py < "$out/other-in" > "$out/other-window.log" 2>&1 &
  other_app=$!
  exec 7> "$out/other-in"
  for _ in $(seq 50); do grep -q '^[0-9]' "$out/other-window.log" && break; sleep 0.1; done
  xdotool windowactivate --sync "$(head -1 "$out/other-window.log")" 2> /dev/null ||
    fail "another app's window didn't open and take the keyboard: $(cat "$out/other-window.log")"
  send state
  [ "$active" = 0 ] || fail "another app's window over the preview left ilo active"
  exec 7>&-
  wait "$other_app" 2> /dev/null || true
  send window 1
  [ "$active" = 1 ] || fail "ilo wasn't active again after another app's window went"
  send key w cmd
  in_order "after another app, ⌘W" '^browser: link preview closing (cmd-w)$' "^browser: tab $p closed\$"
  none_since '^browser: command close-tab' ||
    fail "⌘W once ilo was active again after another app went to the page under the preview (#2858)"
fi

reopened() {
  expect "^browser: link preview reopened over $a via $1\$" "$2 didn't reopen the closed preview"
  expect "^browser: link preview [1-9][0-9]* $target\$" "$2 didn't open the preview at its page"
  p=$(grep "^browser: link preview [1-9][0-9]* $target\$" "$log" | tail -1 | cut -d' ' -f4)
  expect '^browser: link preview shown$' "$2: the reopened preview's window didn't show"
  expect '^browser: link preview settled$' "$2: the reopened preview didn't settle"
  expect "^browser: loaded $p $target\$" "$2: the reopened preview's page didn't load"
}
send key z cmd
expect '^browser: command undo via page$' "⌘Z with the page focused didn't reach the UI"
reopened undo "⌘Z"
../tools/window-screenshot.sh "$pid" "$out/preview-reopened.png" || fail "no window to capture"
send key escape
in_order "after Esc on the reopened preview" '^browser: link preview closing (escape)$' \
  "^browser: tab $p closed\$"
send key t cmd shift
reopened reopen-closed-tab "⇧⌘T"
send key escape
expect "^browser: tab $p closed\$" "Esc didn't close the preview ⇧⌘T reopened"
still_home "after reopening the preview"

# A key pressed with the preview up is the main menu's, never the preview's page's and never the tab's
# under it: ⌘F is for a page and the preview has no find, so it does nothing; ⌘T does what New Tab…
# does, and the preview leaves for the command bar.
open_preview "for ⌘F and ⌘T"
send key f cmd
send key 0 cmd
send key t cmd
expect '^browser: command new-tab via page$' "⌘T with the preview up didn't do what New Tab… does"
none_since '^browser: command \(find\|actual-size\|zoom-in\|zoom-out\) via' ||
  fail "⌘F or ⌘0 from the preview acted on the tab under it"
expect "^browser: tab $p closed\$" "⌘T with the preview up didn't close it"
send key escape
still_home "after ⌘T over the preview"

away
post rightclick $(home_row)
expect "^browser: menu shown $(cased '.*Duplicate Tab')" "a right-click on the pinned row didn't show its menu"
send choose "$(cased 'Duplicate Tab')"
expect '^browser: command duplicate-tab via tab menu$' "Duplicate Tab didn't run"
expect "^browser: today [1-9][0-9]* $kept\$" "Duplicate Tab didn't put a copy at the top of Today"
b=$(today | cut -d' ' -f1)
expect "^browser: selected $b\( in .*\)\{0,1\}\$" "Duplicate Tab didn't show the copy"
expect "^browser: title $b ready\$" "the copy of the test page didn't draw"
send press 100 $((86 + 42 + 34 + 6 + 34 + 17))
send dragto 100 200
send dragto 114 112
expect '^browser: drag shape tile$' "the copy's row dragged onto the Space's name didn't turn into a tile"
send release 114 112
expect "^browser: favorites $b\$" "the copy's row didn't become a favorite: \"$(grep '^browser: favorites' "$log" | tail -1)\""
tiles=55
open_preview "from the favorite"
send key escape
expect "^browser: tab $p closed\$" "Esc didn't close the favorite's preview"
away
send click $(home_row)
expect "^browser: selected $a\( in .*\)\{0,1\}\$" "a click on the pinned row didn't show its tab"

link_to() {
  send click $page_point
  expect "^browser: title $a pressed [0-9]*\$" "a click on the test page's lower part didn't reach it"
  send key m
  expect "^browser: title $a $1 link\$" "M in the page didn't make its link the $1's"
}
link_to meeting
send click $link_point
expect "^browser: meeting link from $a opens as a tab\$" "a click on a Meet link didn't skip the preview"
expect '^browser: today [1-9]' "the Meet link didn't open at the top of Today: Today is \"$(today)\""
m=$(today | cut -d' ' -f1)
expect "^browser: selected $m\( in .*\)\{0,1\}\$" "the Meet link's tab didn't show"
none_since '^browser: link preview [1-9]' || fail "the Meet link opened in a preview"
../tools/window-screenshot.sh "$pid" "$out/preview-meeting.png" || fail "no window to capture"
grep -q "^browser: loaded $a http://meet.google.com" "$log" && fail "the Meet link loaded in the pinned tab"
away
send click $(home_row)
expect "^browser: selected $a\( in .*\)\{0,1\}\$" "a click on the pinned row didn't show its tab"
link_to site

send click $page_point
expect "^browser: title $a pressed [0-9]*\$" "a click on the test page's lower part didn't reach it"
send key , cmd
settings_on_general "⌘, didn't show Settings"
expect '^browser: settings drew General$' "Settings didn't draw General"
in_sight "switch link previews" '^browser: settings drew General$' ||
  fail "Settings didn't draw the link previews' switch"
send clickkey $at
expect '^browser: link previews off$' "a click on the link previews switch didn't turn them off"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
send click $link_point
expect "^browser: loaded $a $target\$" "with previews off, the link didn't load in the pinned tab"
none_since '^browser: link preview ' || fail "with previews off, the link opened in a preview"
send key left cmd
expect "^browser: command back via " "⌘← in the pinned tab didn't reach the UI"
expect "^browser: loaded $a ${site}preview.html\$" "⌘← didn't take the pinned tab back to its page"
post rightclick $link_point
expect "^browser: menu shown $in_split, $in_tab, " \
  "with previews off, the link's menu didn't go from $in_split to $in_tab: \
$(grep '^browser: menu shown' "$log" | tail -1)"
expect '^browser: menu window at ' "the menu's window didn't take the keyboard"
send key escape
expect '^browser: menu closed$' "Esc didn't close the link's menu"
send click $link_point shift
opened="^browser: loaded [1-9][0-9]* $target\$"
expect "$opened" "with previews off, ⇧-click on the link didn't open it in a tab"
o=$(grep "$opened" "$log" | tail -1 | cut -d' ' -f3)
[ "$o" != "$a" ] || fail "with previews off, ⇧-click on the link loaded it in the pinned tab"
none_since '^browser: link preview ' || fail "with previews off, ⇧-click opened the link in a preview"
expect "^browser: selected $o\( in .*\)\{0,1\}\$" "with previews off, ⇧-click's tab didn't show"
send key w cmd
expect "^browser: tab $o closed\$" "⌘W didn't close the tab ⇧-click opened"
expect "^browser: selected $a\( in .*\)\{0,1\}\$" "⌘W didn't show the pinned tab again"

first=$(space)
send menu New Space…
expect "^browser: spaces $first [0-9]*\$" "New Space didn't make a second Space"
second=$(grep '^browser: spaces' "$log" | tail -1 | cut -d' ' -f4)
expect '^browser: field Space name has the keyboard$' "New Space's name didn't have the keyboard"
send type work
send key return
expect "^browser: create space $second work\$" "return didn't name the second Space"
send key 1 ctrl
expect "^browser: space $first\( in .*\)\{0,1\}\$" "⌃1 didn't show the first Space again"
expect "^browser: selected $a\( in .*\)\{0,1\}\$" "the first Space didn't show the pinned tab again"
send key , cmd
expect '^browser: settings shown General$' "⌘, didn't show Settings on its General section"
expect '^browser: settings drew General$' "Settings didn't draw General"
in_sight "switch link previews" '^browser: settings drew General$' ||
  fail "Settings didn't draw the link previews' switch"
send clickkey $at
expect '^browser: link previews on$' "a click on the link previews switch didn't turn them on"
send clickkey $(settings_at "toolbar Links")
expect '^browser: settings tab Links$' "a click on Links didn't show its tab"
settings_drew Links
expect '^browser: link rules drawn ' "the Links tab didn't draw its rules"
send clickkey $(settings_at "link add")
expect '^browser: link rule 1 field has the keyboard$' "+ didn't give the new rule's field the keyboard"
send type preview-target
post clickkey $(settings_at "link space 1")
front=$(cased "The Space in Front")
expect "^browser: menu shown $front (checked), [^,]*, work, Little Window\$" \
  "the rule's Space pop-up didn't list the Space in front, the user's Spaces and Little ilo"
send choose work
expect '^browser: link rules drawn URL contains "meet.google.com" → [^,]*, URL contains "preview-target" → work; ' \
  "the rule's pop-up didn't set its Space"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
send click $link_point
expect "^browser: link rule 1 sends $target to space $second\$" "the rule didn't send the pinned tab's link"
routed="^browser: link from $a $target: tab [1-9][0-9]* in space $second of window [0-9]*\$"
expect "$routed" "the rule's link didn't open as a tab in its Space"
r=$(grep "$routed" "$log" | tail -1 | sed 's/.*: tab \([0-9]*\) .*/\1/')
expect "^browser: space $second\( in .*\)\{0,1\}\$" "the window didn't switch to the rule's Space"
expect "^browser: loaded $r $target\$" "the rule's link didn't load in its tab"
none_since '^browser: link preview ' || fail "the link a rule sent opened in a preview too"
none_since "^browser: loaded $a " || fail "the link a rule sent loaded in the pinned tab too"
../tools/window-screenshot.sh "$pid" "$out/preview-ruled.png" || fail "no window to capture"

exec 3>&-
quit
echo "ok: ⇧-click on a Today tab's link and $in_peek in its menu open it in a preview, with no tab opened. A link to another site in a pinned tab or a favorite opens in a preview over the window, which Esc, a click on the dim and ⌘W close, on X11 after another app was active too, with its page, leaving the tab and the page behind as they were, ⇧⌘C copies the address of, and ⌘↩ keeps as the top Today tab, shown, without loading it again. ⌘Z reopens a closed one over its tab, and so does ⇧⌘T. With the preview up, a key is the main menu's and never its page's or the tab's under it: ⌘T opens the command bar and closes the preview, and ⌘F and ⌘0, which it can't do, do nothing. A Google Meet link opens as a tab of the Space shown instead. With the Settings switch off, the link goes in the pinned tab, ⇧-click opens it in a new tab and its menu has no $in_peek, and back on, a link rule to another Space sends it there as a tab instead. Resting on its keep button shows Open as Tab and its key in a tooltip over it. Windows: $out/preview-shift-click.png, $out/preview-menu.png, $out/preview-menu-chosen.png, $out/preview-open.png, $out/preview-light.png, $out/preview-dark.png, $out/preview-tooltip.png, $out/preview-kept.png, $out/preview-reopened.png, $out/preview-meeting.png, $out/preview-ruled.png"
echo "  The first preview's first frame came $first_frame after the click reached the UI."
! windows || echo "  Its card held its page where the core showed it, and $scaled: $(tr '\n' ' ' < "$out/preview-frames.txt")"
[ "$(uname)" != Linux ] || [ -z "${WAYLAND_DISPLAY:-}" ] || echo "  Under Wayland, $scaled."
[ -z "$recording" ] || echo "  Its motion, opening and kept: $recording"
