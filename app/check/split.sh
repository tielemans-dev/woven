# check.sh runs this at 150.

serve
log="$out/split.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_DRIVE=1 BROWSER_URL="$site" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the split view test page didn't draw"
a=$(today)
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: split view. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
splits() {
  grep '^browser: splits' "$log" | tail -1 | sed 's/^browser: splits *//'
}
read_pages() {
  send layout
  pages=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout' |
    grep -o '\(WebContentsViewCocoa\|BrowserCoreFocusRing\) [0-9,]* [0-9x]*' | tr '\n' ' ' |
    sed 's/ $//')
}
read_toast() {
  send layout
  toast=$(sed -n "/^browser: drive $step: /,\$p" "$log" |
    grep -m1 '^browser: layout child [0-9-]*,[0-9-]* [0-9]*x114$' |
    sed 's/^browser: layout child \([0-9-]*\),[0-9-]* \([0-9]*\)x114$/\1 + \2/')
  [ -z "$toast" ] || toast=$(($toast))
}
read_keyboard() {
  send layout
  keyboard=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout keyboard' |
    sed 's/^browser: layout keyboard //')
}
read_pages
whole=$pages
frame=${whole#WebContentsViewCocoa }
x=${frame%%,*}
y=${frame#*,}
y=${y%% *}
w=${frame#* }
h=${w#*x}
w=${w%x*}
half=$(((w + 10) / 2))
left="$x,$y $((half - 10))x$h"
right="$((x + half)),$y $((w - half))x$h"
send menu Add Split View
expect '^browser: command add-split via ui$' "Add Split View didn't run"
expect '^browser: command bar shown$' "Add Split View didn't open the command bar"
read_pages
[ "$pages" = "WebContentsViewCocoa $left" ] ||
  fail "while a pane is added, the page isn't at $left but at $pages"
send key escape
expect '^browser: command bar hidden$' "escape didn't close the command bar"
read_pages
[ "$pages" = "$whole" ] || fail "escape didn't give the page its frame back: $pages"
bar_command add-split "Add Split View" "add split"
expect '^browser: command bar at ' "Add Split View from the command bar didn't open the bar there"
over_pane=$(grep '^browser: command bar at ' "$log" | tail -1 | cut -d' ' -f5-)
read_pages
[ "$pages" = "WebContentsViewCocoa $left" ] ||
  fail "Add Split View from the command bar didn't narrow the page to $left but to $pages"
send key escape
expect '^browser: command bar hidden$' "escape didn't close the command bar"
send click 100 148 alt
expect '^browser: command add-split via sidebar$' \
  "⌥-click on \"+ New Tab\" didn't run Add Split View"
expect '^browser: command bar shown$' "⌥-click on \"+ New Tab\" didn't open the command bar"
read_pages
[ "$pages" = "WebContentsViewCocoa $left" ] ||
  fail "⌥-click on \"+ New Tab\" didn't narrow the page to $left but to $pages"
send key escape
expect '^browser: command bar hidden$' "escape didn't close the command bar"
send click $page_point
post rightclick $(row 0)
expect "^browser: menu shown .*$(cased 'Add Split View')" \
  "a right-click on the page's row didn't show Add Split View: $(grep '^browser: menu shown' "$log" | tail -1)"
send choose "$(cased 'Add Split View')"
expect "^browser: menu chose $(cased 'Add Split View')\$" "the tab menu didn't choose Add Split View"
expect '^browser: command bar shown$' "the tab menu's Add Split View didn't open the command bar"
read_pages
[ "$pages" = "WebContentsViewCocoa $left" ] ||
  fail "the tab menu's Add Split View didn't narrow the page to $left but to $pages"
bar=$(grep '^browser: command bar at ' "$log" | tail -1 | cut -d' ' -f5-)
[ "$bar" = "$over_pane" ] ||
  fail "the tab menu's command bar opened at $bar, not over the pane at $over_pane as the bar's own does"
send type exa
expect '^browser: command bar drew "exa[^"]*"$' "the tab menu's command bar didn't take typing"
../tools/window-screenshot.sh "$pid" "$out/split-tab-menu.png" || fail "no window to capture"
send key escape
expect '^browser: command bar hidden$' "escape didn't close the tab menu's command bar"
read_pages
[ "$pages" = "$whole" ] || fail "escape after the tab menu's Add Split View left the page at $pages"
send click $page_point
send click $((x + 20)) $((y + 20)) alt
expect "^browser: splits $a+[0-9][0-9]*\$" \
  "a click on a link with ⌥ didn't open it beside the page: \"$(splits)\""
n=$(splits | cut -d+ -f2)
expect "^browser: selected $n\( in .*\)\{0,1\}\$" "the link's pane isn't focused"
expect "^browser: panes $a $n\$" "the window doesn't show the link beside the page"
expect "^browser: loaded $n ${site}notes.txt\$" "the link didn't load in its pane"
read_keyboard
[ "$keyboard" = "$right" ] ||
  fail "the link's pane didn't get the keyboard at once: ${keyboard:-none} has it"
send key w cmd
expect "^browser: tab $n closed\$" "⌘W didn't close the link's pane"
expect "^browser: panes $a\$" "⌘W on the link's pane didn't leave the page alone"
send click $page_point
if [ "$(uname)" = Linux ]; then
  send click $((x + 20)) $((y + 20)) shift alt
  expect "^browser: splits $a+[0-9][0-9]*\$" \
    "a click on a link with Shift+Alt didn't open it beside the page: \"$(splits)\""
  n=$(splits | cut -d+ -f2)
  expect "^browser: panes $a $n\$" "the window doesn't show the Shift+Alt-clicked link beside the page"
  expect "^browser: loaded $n ${site}notes.txt\$" "the Shift+Alt-clicked link didn't load in its pane"
  send key w cmd
  expect "^browser: tab $n closed\$" "⌘W didn't close the Shift+Alt-clicked link's pane"
  expect "^browser: panes $a\$" "⌘W on the Shift+Alt-clicked link's pane didn't leave the page alone"
  send click $page_point
  send click $((x + 20)) $((y + 20)) shift
  expect "^browser: link preview [1-9][0-9]* ${site}notes.txt\$" "⇧-click on the link didn't open Peek"
  expect '^browser: link preview shown$' "Peek's window didn't show"
  send key escape
  expect '^browser: link preview hidden$' "Esc didn't close Peek"
  send click $page_point
fi
right_target="$((x + w - 100)) $((y + h / 2))"
send dragover $((x + 40)) $((y + 30)) url "${site}notes.txt"
send dragover $((x + 60)) $((y + 40))
await "^browser: drop targets for $a\$" || fail "a link dragged over the page didn't bring the targets"
send dragover $right_target
expect '^browser: drop target shown right$' "the target nearest the link isn't the one shown"
expect '^browser: drop target right$' "the right target isn't under the dragged link"
expect '^browser: drag over [A-Za-z]* taken$' "the page's view didn't take the link on the target"
../tools/window-screenshot.sh "$pid" "$out/split-link-targets.png" || fail "no window to capture"
send dragdrop $right_target
expect '^browser: link dropped right$' "the link let go on the right target didn't open"
expect '^browser: drag dropped$' "the page's view didn't take the link let go on the target"
expect "^browser: splits $a+[0-9][0-9]*\$" "the dropped link isn't beside the page: \"$(splits)\""
n=$(splits | cut -d+ -f2)
expect "^browser: loaded $n ${site}notes.txt\$" "the dropped link didn't load in its pane"
send key w cmd
expect "^browser: panes $a\$" "⌘W on the dropped link's pane didn't leave the page alone"
send click $page_point
if windows || [ "$(uname)" = Linux ]; then
  in_window='Open link in new window' in_private='Open link in private window'
  in_split='Open in split view'
  link_items="Peek link, $in_split, Open in new tab, Copy link address, $in_window, $in_private, "
  link_items="${link_items}Save link as…"
else
  in_window='Open Link in New Window' in_private='Open Link in Private Window'
  in_split='Open in Split View'
  link_items="Peek Link, $in_split, Open in New Tab, Copy Link Address, $in_window, $in_private, "
  link_items="${link_items}Save Link As…"
fi
link_menu() {
  post rightclick $((x + 20)) $((y + 20))
  expect "^browser: menu shown $link_items\(, .*\)\{0,1\}\$" \
    "a right-click on the page's link didn't show Arc's link items in order: \
$(grep '^browser: menu shown' "$log" | tail -1)"
}
link_tab() {
  sed -n "s|^browser: loaded \([0-9]*\) ${site}notes.txt\$|\1|p" "$log" | tail -1
}
link_menu
send choose $in_window
expect '^browser: window opened [0-9]' "Open Link in New Window didn't open a window"
link_window=$(grep '^browser: window opened ' "$log" | tail -1 | cut -d' ' -f4)
expect "^browser: loaded [0-9]* ${site}notes.txt\$" "the link didn't load in its window"
n=$(link_tab)
expect "^browser: window $link_window shows $n\$" "the link's window didn't show it"
send window 2
send key w cmd
expect "^browser: tab $n closed\$" "⌘W didn't close the link's tab in its window"
send key w cmd shift
expect "^browser: window closed $link_window\$" "⇧⌘W didn't close the link's window"
send window 1
send click $page_point
link_menu
send choose $in_private
expect '^browser: private window opened [0-9]* profile [0-9]*$' \
  "Open Link in Private Window didn't open a private window"
link_window=$(grep '^browser: private window opened ' "$log" | tail -1 | cut -d' ' -f5)
expect "^browser: loaded [0-9]* ${site}notes.txt\$" "the link didn't load in the private window"
n=$(link_tab)
expect "^browser: window $link_window shows $n\$" "the private window didn't show the link"
send window 3
send key w cmd shift
expect "^browser: window closed $link_window\$" "⇧⌘W didn't close the private window"
expect '^browser: private session ended [0-9]*$' "closing the private window didn't end its session"
send window 1
send click $page_point
link_menu
send choose $in_split
expect "^browser: splits $a+[0-9][0-9]*\$" \
  "Open Link in Split View didn't open the link beside the page: \"$(splits)\""
n=$(splits | cut -d+ -f2)
expect "^browser: selected $n\( in .*\)\{0,1\}\$" "the link's pane isn't focused"
expect "^browser: loaded $n ${site}notes.txt\$" "the link didn't load in its pane"
send key w cmd
expect "^browser: panes $a\$" "⌘W on the link's pane didn't leave the page alone"
send click $page_point
send key + ctrl
expect '^browser: command add-split via page$' "⌃+ with the page focused didn't reach the UI"
expect '^browser: command bar shown$' "⌃+ didn't open the command bar"
send type "http://localhost:$port/two.html"
send key return
expect "^browser: splits $a+[0-9][0-9]*\$" "two.html didn't open beside the page: \"$(splits)\""
b=$(splits | cut -d+ -f2)
expect "^browser: selected $b\$" "the new pane isn't focused"
expect "^browser: panes $a $b\$" "the window doesn't show both panes"
expect "^browser: loaded $b http://localhost:$port/two.html\$" "two.html didn't load in the new pane"
read_keyboard
[ "$keyboard" = "$right" ] ||
  fail "the new pane's page doesn't have the keyboard: ${keyboard:-none} has it"
two="WebContentsViewCocoa $left WebContentsViewCocoa $right"
read_pages
[ "$pages" = "$two BrowserCoreFocusRing $right" ] ||
  fail "the panes aren't side by side with the ring on the right one: $pages"
../tools/window-screenshot.sh "$pid" "$out/split.png" || fail "no window to capture"
send click $((x + 100)) 400
expect "^browser: selected $a\$" "a click in the left pane didn't focus it"
expect "^browser: panes $a $b\$" "focusing a pane changed the panes shown"
[ "$focus" = RenderWidgetHostViewCocoa ] || fail "the left pane's page doesn't have the keyboard"
read_keyboard
[ "$keyboard" = "$left" ] ||
  fail "the click gave ${keyboard:-nothing} the keyboard, not the left pane"
read_pages
[ "$pages" = "$two BrowserCoreFocusRing $left" ] ||
  fail "the ring didn't go to the left pane: $pages"
../tools/window-screenshot.sh "$pid" "$out/split-left.png" || fail "no window to capture"
send key l cmd
expect '^browser: command bar shown$' "⌘L in the left pane didn't open the command bar"
send key escape
expect '^browser: command bar hidden$' "escape didn't close the command bar over the left pane"
read_keyboard
[ "$keyboard" = "$left" ] ||
  fail "the command bar closing gave ${keyboard:-nothing} the keyboard, not the focused left pane"
send key f6
expect '^browser: sidebar keyed ' "F6 from the left pane didn't ring the split's row"
send key tab
expect '^browser: ring gave the page its first control$' "Tab from the split's ring didn't go into the page"
read_keyboard
[ "$keyboard" = "$left" ] ||
  fail "Tab from the ring gave ${keyboard:-nothing} the keyboard, not the focused left pane"
send key l cmd
expect '^browser: command edit-url via page$' "⌘L with the left pane focused didn't reach the UI"
expect '^browser: command bar shown$' "⌘L didn't open the command bar"
send type "${site}notes.txt"
send key return
expect "^browser: loaded $a ${site}notes.txt\$" "the URL typed after ⌘L didn't load in the focused pane"
[ "$(grep '^browser: panes ' "$log" | tail -1)" = "browser: panes $a $b" ] ||
  fail "the URL typed after ⌘L changed the panes shown: $(grep '^browser: panes ' "$log" | tail -1)"
grep -q "^browser: loaded $b ${site}notes.txt\$" "$log" && fail "⌘L's URL loaded in the other pane"
send key left cmd
expect "^browser: page $a back 0 forward 1 loading 0 $site\$" "Back didn't take the left pane back to its page"
send click $((x + half + 100)) 400
expect "^browser: selected $b\$" "a click in the right pane didn't focus it"
send key c cmd shift
expect "$url_toast" "⇧⌘C in the right pane showed no toast"
expect '^browser: toast window shown$' "⇧⌘C's toast didn't come on screen"
read_toast
over_right=$toast
expect '^browser: toast hidden$' "⇧⌘C's toast stayed"
send click $((x + 100)) 400
expect "^browser: selected $a\$" "a click in the left pane didn't focus it again"
send key c cmd shift
expect "$url_toast" "⇧⌘C in the left pane showed no toast"
expect '^browser: toast window shown$' "⇧⌘C's toast over the left pane didn't come on screen"
read_toast
over_left=$toast
[ -n "$over_right" ] && [ -n "$over_left" ] &&
  [ "$((over_right - over_left))" = "$((w - half + 10))" ] ||
  fail "the toast went from ${over_right:-nowhere} to ${over_left:-nowhere}, not to the left pane's corner"
../tools/window-screenshot.sh "$pid" "$out/split-toast.png" all || fail "no window to capture"
open_from_bar "http://localhost:$port/three.html"
c=$tab
expect "^browser: today $c $a $b\$" "the new tab isn't above the split: Today is \"$(today)\""
send key 2 cmd
expect "^browser: selected $a\( in .*\)\{0,1\}\$" \
  "⌘2 didn't show the split with its pane focused last"
expect "^browser: panes $a $b\$" "⌘2 didn't show both panes"
if windows || { [ "$(uname)" = Linux ] && [ -z "${WAYLAND_DISPLAY:-}" ]; }; then
  send move 205 $(row 1 | cut -d' ' -f2)
  expect '^browser: hover tab [0-9]* close 1 ' \
    "resting on the split's row at 205 didn't show its ✕ (wanted a \"hover tab … close 1\" line): $(grep '^browser: hover ' "$log" | tail -3 | tr '\n' ';')"
  send click 170 $(row 1 | cut -d' ' -f2)
else
  send click 205 $(row 1 | cut -d' ' -f2)
fi
expect "^browser: selected $b\( in .*\)\{0,1\}\$" \
  "a click on the split's right segment didn't focus it"
read_keyboard
[ "$keyboard" = "$right" ] ||
  fail "the right segment's pane didn't get the keyboard: ${keyboard:-none} has it"
open_from_bar "http://localhost:$port/one.html"
send key w cmd
expect "^browser: today $c $a $b\$" "⌘W on ⌘T's tab didn't close it: Today is \"$(today)\""
expect "^browser: selected $b\( in .*\)\{0,1\}\$" \
  "closing ⌘T's tab didn't show the split it opened over with its right pane focused: $(grep '^browser: selected' "$log" | tail -1)"
expect "^browser: panes $a $b\$" "closing ⌘T's tab didn't show both of the split's panes"
gap=$((x + half - 5))
least=$(((w + 5) / 10))
[ "$least" -lt 50 ] && least=50
[ "$least" -gt 200 ] && least=200
wider="WebContentsViewCocoa $x,$y $((half + 90))x$h"
narrower="$((x + half + 100)),$y $((w - half - 100))x$h"
send drag $gap 400 $((gap + 100)) 400
read_pages
[ "$pages" = "$wider WebContentsViewCocoa $narrower BrowserCoreFocusRing $narrower" ] ||
  fail "dragging the gap 100 right didn't widen the left pane by 100: $pages"
../tools/window-screenshot.sh "$pid" "$out/split-resized.png" || fail "no window to capture"
send drag $((gap + 100)) 400 $((x + w - 20)) 400
most="WebContentsViewCocoa $x,$y $((w - least - 10))x$h"
fewest="$((x + w - least)),$y ${least}x$h"
read_pages
[ "$pages" = "$most WebContentsViewCocoa $fewest BrowserCoreFocusRing $fewest" ] ||
  fail "dragged far right, the right pane isn't $least wide: $pages"
send drag $((x + w - least - 5)) 400 $((gap + 8)) 400
read_pages
[ "$pages" = "$two BrowserCoreFocusRing $right" ] ||
  fail "dragged to 8 from even, the gap didn't snap there: $pages"
send drag $gap 400 $((gap + 100)) 400
read_pages
[ "$pages" = "$wider WebContentsViewCocoa $narrower BrowserCoreFocusRing $narrower" ] ||
  fail "dragging the gap 100 right again didn't widen the left pane: $pages"
send doubleclick $((gap + 100)) 400
read_pages
[ "$pages" = "$two BrowserCoreFocusRing $right" ] ||
  fail "a double-click on the gap didn't even the panes: $pages"
expanded="WebContentsViewCocoa $x,$y 220x$h WebContentsViewCocoa $((x + 230)),$y $((w - 230))x$h"
expanded="$expanded BrowserCoreFocusRing $((x + 230)),$y $((w - 230))x$h"
send menu Expand Current Split
expect '^browser: command expand-split via ui$' "Expand Current Split didn't run from the menu"
read_pages
[ "$pages" = "$expanded" ] || fail "Expand Current Split didn't leave the left pane 220 wide: $pages"
../tools/window-screenshot.sh "$pid" "$out/split-expanded.png" || fail "no window to capture"
send menu Expand Current Split
read_pages
[ "$pages" = "$expanded" ] || fail "Expand Current Split again changed the panes: $pages"
send layout
size=$(grep '^browser: layout content' "$log" | tail -1 |
  sed 's/^browser: layout content \([0-9]*\)x\([0-9]*\),.*/\1 \2/')
send resize 1000 700
expect '^browser: drawn at 1000x700$' "the window didn't draw at its new size"
read_pages
set -- $pages
[ "${3%x*}" = 220 ] && [ "${5%%,*}" = "$((x + 230))" ] && [ "${6%x*}" -lt "$((w - 230))" ] ||
  fail "resized, the left pane isn't 220 wide, with the right one beside it: $pages"
send resize $size
expect "^browser: drawn at ${size% *}x${size#* }\$" "the window didn't draw back at its size"
read_pages
[ "$pages" = "$expanded" ] || fail "back at its size the panes aren't as they were: $pages"
send doubleclick $((x + 225)) 400
read_pages
[ "$pages" = "$two BrowserCoreFocusRing $right" ] ||
  fail "a double-click on the expanded split's gap didn't even the panes: $pages"
tall=$(((h + 10) / 2))
top="$x,$((y + h - tall + 10)) ${w}x$((tall - 10))"
bottom="$x,$y ${w}x$((h - tall))"
stacked="WebContentsViewCocoa $top WebContentsViewCocoa $bottom"
bar_command change-orientation "Convert to Vertical Split View" "change orientation"
expect "^browser: splits $a/$b\$" \
  "Convert to Vertical Split View didn't stack the split: \"$(splits)\""
read_pages
[ "$pages" = "$stacked BrowserCoreFocusRing $bottom" ] ||
  fail "the panes aren't stacked with the ring on the bottom one: $pages"
send key f cmd
expect '^browser: find bar shown$' "⌘F in the bottom pane didn't show the find bar"
send layout
child=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout child' |
  sed 's/^browser: layout child //')
content=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout content' |
  sed 's/^browser: layout content \([0-9]*x[0-9]*\).*/\1/')
height=${content#*x}
content=${content%x*}
page_inset=$((content - x - w))
[ "$child" = "$((content - 300 - 2 * page_inset)),$((tall + 2 * page_inset)) 300x32" ] ||
  fail "the find bar is at ${child:-nowhere}, not at the bottom pane's corner"
../tools/window-screenshot.sh "$pid" "$out/split-stacked.png" || fail "no window to capture"
send key escape
expect '^browser: find bar hidden$' "escape didn't close the find bar"
gap=$((height - (y + h - tall + 5)))
taller="$x,$((y + h - tall - 40)) ${w}x$((tall + 40))"
shorter="$x,$y ${w}x$((h - tall - 50))"
resized="WebContentsViewCocoa $taller WebContentsViewCocoa $shorter BrowserCoreFocusRing $shorter"
send drag 600 $gap 600 $((gap + 50))
read_pages
[ "$pages" = "$resized" ] ||
  fail "dragging the stacked gap 50 down didn't make the top pane taller: $pages"
exec 3>&-
quit

log="$out/split-restored.log"
step=0
BROWSER_DRIVE=1 "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await '^browser: restored in ' || fail "the relaunch didn't restore the split"
await '^browser: splits [0-9][0-9]*/[0-9][0-9]*$' || fail "the split didn't come back stacked"
a=$(splits | cut -d/ -f1)
b=$(splits | cut -d/ -f2)
c=$(today | cut -d' ' -f1)
await "^browser: selected $b\$" || fail "the relaunch didn't focus the pane focused last"
await "^browser: panes $a $b\$" || fail "the relaunch didn't show both panes"
await "^browser: loaded $a $site\$" || fail "the split's top page didn't load"
await "^browser: loaded $b http://localhost:$port/two.html\$" || fail "the split's bottom page didn't load"
read_pages
[ "$pages" = "$resized" ] ||
  fail "the relaunch didn't show the panes stacked at the heights they were dragged to: $pages"
send doubleclick 600 $((gap + 50))
read_pages
[ "$pages" = "$stacked BrowserCoreFocusRing $bottom" ] ||
  fail "a double-click on the stacked gap didn't even the panes: $pages"
bar_command change-orientation "Convert to Horizontal Split View" "change orientation"
expect "^browser: splits $a+$b\$" \
  "Convert to Horizontal Split View didn't put the panes side by side again"
read_pages
[ "$pages" = "$two BrowserCoreFocusRing $right" ] ||
  fail "the panes aren't side by side again with the ring on the right one: $pages"
controls='Separate Page from Split View, Close this Split Pane'
side=$(cased "Convert to Vertical Split View, $controls")
stacked_menu=$(cased "Convert to Horizontal Split View, $controls")
post click $((x + (half - 10) / 2)) 5
expect "^browser: menu shown $side\$" \
  "a click on the left pane's split controls didn't show their menu"
send choose "$(cased 'Convert to Vertical Split View')"
expect '^browser: command change-orientation via split controls$' \
  "the split controls' Convert to Vertical Split View didn't run"
expect "^browser: splits $a/$b\$" "the split controls didn't stack the panes"
post click $((x + w / 2)) 5
expect "^browser: menu shown $stacked_menu\$" \
  "a click on the top pane's split controls didn't show their menu"
send choose "$(cased 'Convert to Horizontal Split View')"
expect "^browser: splits $a+$b\$" "the top pane's split controls didn't put the panes side by side"
send click $((x + w - 100)) 400
send menu Separate Page from Split View
expect '^browser: splits $' "Separate Page from Split View didn't end the split"
../tools/window-screenshot.sh "$pid" "$out/split-separated.png" || fail "no window to capture"
expect "^browser: panes $b\$" "the separated page isn't shown alone"
read_pages
[ "$pages" = "$whole" ] || fail "the separated page doesn't fill the card: $pages"
send key z cmd
expect '^browser: command undo via \(ui\|page\)$' "⌘Z didn't undo Separate Page from Split View"
expect "^browser: splits $a+$b\$" "⌘Z didn't put the page back in its split: \"$(splits)\""
send key z cmd shift
expect '^browser: command redo via \(ui\|page\)$' "⇧⌘Z didn't redo Separate Page from Split View"
expect '^browser: splits $' "⇧⌘Z didn't end the split again"
expect "^browser: panes $b\$" "⇧⌘Z didn't show the separated page alone"
beside=alt
! windows || beside=winalt
send key t cmd
expect '^browser: command bar shown$' "⌘T didn't open the command bar"
send type "http://localhost:$port/three.html"
send key return $beside
expect "^browser: splits $b+[0-9][0-9]*\$" \
  "⌥↩ didn't open three.html beside the page: \"$(splits)\""
d=$(splits | cut -d+ -f2)
expect "^browser: panes $b $d\$" "⌥↩ didn't show the page and its new pane"
expect "^browser: loaded $d http://localhost:$port/three.html\$" "three.html didn't load in the new pane"
send key w cmd
expect "^browser: tab $d closed\$" "⌘W didn't close the focused pane"
expect "^browser: panes $b\$" "⌘W on a pane didn't leave the page beside it alone"
expect '^browser: splits $' "the split outlived its pane"
read_pages
[ "$pages" = "$whole" ] || fail "the page left doesn't fill the card: $pages"
send key t cmd shift
expect "^browser: splits $b+[0-9][0-9]*\$" \
  "⇧⌘T didn't bring the pane back into its split: \"$(splits)\""
e=$(splits | cut -d+ -f2)
expect "^browser: selected $e\( in .*\)\{0,1\}\$" "the pane ⇧⌘T brought back isn't focused"
expect "^browser: panes $b $e\$" "the window doesn't show the pane ⇧⌘T brought back"
expect "^browser: loaded $e http://localhost:$port/three.html\$" "the pane ⇧⌘T brought back didn't load"
bar_command flip-split "Flip Split View" "flip split"
expect "^browser: splits $e+$b\$" "Flip Split View didn't swap the split's pages: \"$(splits)\""
expect "^browser: panes $e $b\$" "Flip Split View didn't swap the pages shown"
bar_command move-pane-right "Move Pane Right" "move pane right"
expect "^browser: splits $b+$e\$" "Move Pane Right didn't move the focused page: \"$(splits)\""
expect "^browser: panes $b $e\$" "Move Pane Right didn't move the page shown"
send click $((x + 100)) 400
expect "^browser: selected $b\( in .*\)\{0,1\}\$" "a click on the left pane didn't focus it"
send move 202 $(row 2 | cut -d' ' -f2)
expect '^browser: hover tab [0-9][0-9]* close 1 favicon none$' "the split's row didn't draw its ✕"
send click 202 $(row 2 | cut -d' ' -f2)
expect '^browser: command close-tab via sidebar$' "a click on the split's ✕ didn't run Close Tab"
expect "^browser: tab $b closed\$" "the split's ✕ didn't close its left pane"
expect "^browser: tab $e closed\$" "the split's ✕ didn't close its right pane"
expect "^browser: selected $a\( in .*\)\{0,1\}\$" "closing the split didn't show the tab above it"
send key t cmd shift
send key t cmd shift
expect "^browser: splits [0-9][0-9]*+[0-9][0-9]*\$" \
  "⇧⌘T twice didn't bring the split's panes back together: \"$(splits)\""
send click $((x + 100)) 400
send move 202 $(row 2 | cut -d' ' -f2)
expect '^browser: hover tab [0-9][0-9]* close 1 favicon none$' "the split's row didn't draw its ✕"
send click 202 $(row 2 | cut -d' ' -f2)
expect '^browser: command close-tab via sidebar$' "a click on the split's ✕ didn't run Close Tab"
expect "^browser: selected $a\( in .*\)\{0,1\}\$" "closing the split again didn't show $a"
send key z cmd
expect '^browser: command undo via \(ui\|page\)$' "⌘Z didn't undo closing the split"
expect "^browser: splits [0-9][0-9]*+[0-9][0-9]*\$" \
  "⌘Z didn't bring the split's panes back together: \"$(splits)\""
send click $((x + 100)) 400
send move 202 $(row 2 | cut -d' ' -f2)
expect '^browser: hover tab [0-9][0-9]* close 1 favicon none$' "the split's row didn't draw its ✕"
send click 202 $(row 2 | cut -d' ' -f2)
expect '^browser: command close-tab via sidebar$' "a click on the split's ✕ didn't run Close Tab"
expect "^browser: selected $a\( in .*\)\{0,1\}\$" "closing the split a third time didn't show $a"
target="$((x + 140)) $((y + h / 2))"
send press $(row 0)
send dragto 110 $(row 0 | cut -d' ' -f2)
send dragto $target
expect "^browser: drop targets for $a\$" "a row dragged onto the page didn't bring the targets"
expect '^browser: drop target shown left$' "the target shown isn't the left one, nearest the tab"
none_since '^browser: detent$' || fail "a row dragged onto the page clicked the trackpad"
expect "^browser: panes $a\$" "the page under the targets isn't $a's, which the tab would join"
expect '^browser: drop targets shown$' "the targets' window didn't show"
expect '^browser: drop target left$' "the left target isn't under the tab"
still=$(last 'reduce motion')
[ "$still" = on ] || expect '^browser: page scale 0.92$' "the pages didn't draw smaller under the tab"
../tools/window-screenshot.sh "$pid" "$out/split-targets.png" || fail "no window to capture"
content=$(grep '^browser: layout content' "$log" | tail -1 |
  sed 's/^browser: layout content \([0-9]*x[0-9]*\),.*/\1/')
seen_at() {
  pixel "$out/split-targets.png" "$(awk "BEGIN { print $1 / ${content%x*} }")" \
    "$(awk "BEGIN { print $2 / ${content#*x} }")"
}
low=$((y + h * 9 / 10))
alike() {
  set -- $1 $2
  for d in $(($1 - $4)) $(($2 - $5)) $(($3 - $6)); do
    [ "$d" -ge -8 ] && [ "$d" -le 8 ] || return 1
  done
}
drawn_smaller() {
  fill=$(seen_at $((x + 12)) $((y - 5)))
  edge=$(seen_at $((x + 12)) $low)
  page=$(seen_at $((x + w * 3 / 4)) $low)
  alike "$edge" "$fill" && ! alike "$page" "$fill"
}
if [ "$(uname)" = Linux ] && [ "${BROWSER_HEADLESS:-xvfb}" = xvfb ]; then
  echo "skip: the pages drawn smaller, in pixels: under Xvfb the capture is the targets' window alone"
elif windows; then
  echo "skip: the pages drawn smaller, in pixels: on Windows each page is a window of its own and keeps its size."
elif [ "$still" != on ]; then
  for _ in $(seq 20); do
    drawn_smaller && break
    sleep 0.1
    ../tools/window-screenshot.sh "$pid" "$out/split-targets.png" || fail "no window to capture"
  done
  drawn_smaller ||
    fail "the page didn't draw smaller under the tab: $edge at its edge, $fill above it, $page in it"
fi
send dragto 100 300
expect '^browser: drop targets gone$' "the targets stayed with the tab back over the sidebar"
[ "$still" = on ] ||
  expect '^browser: page scale 1$' "the pages didn't draw at their size again with the targets gone"
expect '^browser: drop targets hidden$' "the targets' window stayed"
expect "^browser: panes $c\$" "the tab pressed didn't show again with the targets gone"
send dragto $target
expect '^browser: drop target left$' "the left target isn't under the tab again"
expect "^browser: panes $a\$" "the page under the targets isn't $a's again"
send release $target
expect "^browser: splits $c+$a\$" "the tab let go on the left target didn't join the page: \"$(splits)\""
expect "^browser: selected $c\( in .*\)\{0,1\}\$" "the tab let go on a target isn't focused"
expect "^browser: panes $c $a\$" "the window doesn't show the tab let go left of the page"
bar_command separate-split "Separate All Tabs" "separate all"
expect '^browser: splits $' "Separate All Tabs didn't end the split: \"$(splits)\""
expect "^browser: panes $c\$" "Separate All Tabs didn't show the focused page alone"
expect "^browser: today.* $c $a\( \|\$\)" "Separate All Tabs lost the pages' order: $(today)"
send press $(row 0)
send dragto 110 $(row 0 | cut -d' ' -f2)
send dragto $((x + w / 2)) $((y + h / 2))
expect '^browser: drop targets shown$' "the targets didn't come for the tab over the page's middle"
send release $((x + w / 2)) $((y + h / 2))
expect '^browser: tab [0-9]* let go off the targets$' "the tab let go off the targets didn't leave"
off=$(grep '^browser: tab [0-9]* let go off the targets$' "$log" | tail -1 | cut -d' ' -f3)
expect "^browser: window [0-9]* took $off from window [0-9]*\$" "no window took the tab let go off the targets"
off_window=$(grep "^browser: window [0-9]* took $off from window " "$log" | tail -1 | cut -d' ' -f3)
expect "^browser: window $off_window shows $off\$" "the window opened for the tab didn't show it"
expect '^browser: drop targets hidden$' "the targets' window stayed after the tab left"
../tools/window-screenshot.sh "$pid" "$out/split-off-target.png" all || fail "no window to capture"
send window $(grep -c '^browser: \(private \)\{0,1\}window opened ' "$log")
send click 100 600
send key z cmd
expect "^browser: window closed $off_window\$" "⌘Z didn't close the window the tab let go off the targets opened"
expect "^browser: window [0-9]* shows $off\$" "⌘Z didn't send the tab back"
send window 1
top="$((x + w / 2)) $((y + 80))"
send press $(row 0)
send dragto 110 $(row 0 | cut -d' ' -f2)
send dragto $top
expect '^browser: drop target shown top$' "the target shown isn't the top one, nearest the tab"
expect '^browser: drop target top$' "the top target isn't under the tab"
../tools/window-screenshot.sh "$pid" "$out/split-targets-top.png" || fail "no window to capture"
send release $top
expect '^browser: splits [0-9][0-9]*/[0-9][0-9]*$' \
  "the tab let go on the top target didn't stack the split: \"$(splits)\""
row_of() {
  n=0
  seen=
  for id in $(today); do
    key=$id
    for each in $(splits); do
      case "+$(echo "$each" | tr / +)+" in *"+$id+"*) key=$each ;; esac
    done
    case " $seen " in
      *" $key "*) [ "$id" = "$1" ] && echo $((n - 1)) && return ;;
      *)
        [ "$id" = "$1" ] && echo $n && return
        seen="$seen $key"
        n=$((n + 1))
        ;;
    esac
  done
}
bar_command separate-split "Separate All Tabs" "separate all"
expect '^browser: splits $' "Separate All Tabs didn't end the stacked split: \"$(splits)\""
open_from_bar "http://localhost:$port/three.html"
f=$tab
onto=$(today | cut -d' ' -f2)
dragged=$(today | cut -d' ' -f3)
rows=$(today)
y1=$(row 1 | cut -d' ' -f2)
send press $(row 2)
send dragto 110 $(row 2 | cut -d' ' -f2)
send dragto 60 $y1
expect "^browser: drop onto $onto left\$" \
  "a tab rested on a row's left half didn't take it as the drop"
send dragto 170 $y1
expect "^browser: drop onto $onto right\$" \
  "the rested tab didn't follow the pointer to the row's right"
../tools/window-screenshot.sh "$pid" "$out/split-onto.png" || fail "no window to capture"
send release 170 $y1
expect "^browser: dragged $dragged onto $onto\$" "the tab let go on another's row didn't join it"
expect "^browser: splits $onto+$dragged\$" "the rested tab isn't on the right of a split: \"$(splits)\""
send key z cmd
expect '^browser: command undo via \(ui\|page\)$' "⌘Z didn't undo the split"
expect '^browser: splits $' "⌘Z didn't take the rested tab out of the split: \"$(splits)\""
expect "^browser: today $rows\$" "⌘Z didn't put the rested tab back in its row: \"$(today)\""
send key z cmd shift
expect '^browser: command redo via \(ui\|page\)$' "⇧⌘Z didn't redo the split"
expect "^browser: splits $onto+$dragged\$" "⇧⌘Z didn't join the tab again: \"$(splits)\""
onto_row=$(row_of "$onto")
other_row=$((onto_row == 0 ? 1 : 0))
other=
for id in $(today); do
  [ "$(row_of "$id")" = "$other_row" ] && other=$id && break
done
send move $(row "$other_row")
expect "^browser: hover tab $other " "the pointer on row $other_row didn't hover tab $other"
close="202 $(row "$onto_row" | cut -d' ' -f2)"
send move $close
expect "^browser: hover tab $onto close 1 " "the split's row under the pointer didn't draw its ✕"
send click $close alt
expect '^browser: command separate-split via sidebar$' "⌥-click on the split's ✕ didn't reach it"
expect '^browser: splits $' "⌥-click on the split row's ✕ didn't separate it: \"$(splits)\""
expect "^browser: today .*$onto $dragged" "⌥-click on the split row's ✕ lost a tab: \"$(today)\""
send key z cmd
expect "^browser: splits $onto+$dragged\$" "⌘Z didn't join what ⌥✕ separated: \"$(splits)\""
send click $(row "$(row_of "$onto")") alt
expect '^browser: command split via sidebar$' "⌥-click on the split's row didn't reach the sidebar"
expect '^browser: splits $' "⌥-click on the split's row didn't take its tab out: \"$(splits)\""
send click $(row "$(row_of "$f")")
expect "^browser: selected $f\( in .*\)\{0,1\}\$" "a click on $f's row didn't show it"
send click $(row "$(row_of "$dragged")") alt
expect "^browser: splits $f+$dragged\$" "⌥-click on a tab's row didn't join it to the page shown"
expect "^browser: panes $f $dragged\$" "⌥-click on a tab's row didn't show it beside the page"
post rightclick $(row "$(row_of "$f")")
own="$(cased 'Separate All Tabs'), $(cased 'Add Tab…'), $(cased 'Convert to Vertical Split View')"
own="$own, $(cased 'Tab Options') (header)"
mute=".* › $(cased Mute)[^,]*"
expect "^browser: menu shown $own, $mute, $mute, .*$(cased Duplicate)" \
  "a split's menu isn't Arc's, with Mute under each tab and Duplicate: \
$(grep '^browser: menu shown' "$log" | tail -1)"
../tools/window-screenshot.sh "$pid" "$out/split-menu.png" || fail "no window to capture"
send choose "$(cased 'Rename…')"
expect "^browser: rename split $f\$" "the split menu's Rename… didn't rename the split"
send type planning
send key return
expect "^browser: renamed split $f planning\$" "the split didn't take the name typed"
../tools/window-screenshot.sh "$pid" "$out/split-named.png" || fail "no window to capture"
post rightclick $(row "$(row_of "$f")")
expect "^browser: menu shown $own, .*$(cased Duplicate)" "the named split's menu isn't its own"
send choose "$(cased Duplicate)"
expect "^browser: splits \(.* \)\{0,1\}$f+$dragged\( .*\)\{0,1\}\$" "Duplicate lost the split"
expect '^browser: splits [0-9][0-9]*+[0-9][0-9]* [0-9][0-9]*+[0-9][0-9]*$' \
  "Duplicate on a split's menu didn't copy the whole split: \"$(splits)\""
expect "^browser: renamed split [0-9][0-9]* planning\$" "Duplicate didn't copy the split's name"
open_from_bar "http://localhost:$port/one.html"
c=$tab
rows=$(today)
y=$(row 2 | cut -d' ' -f2)
send press $(row 0) alt
send dragto 110 $(row 0 | cut -d' ' -f2) alt
send dragto 100 $((y - 13)) alt
send release 100 $((y - 13)) alt
expect "^browser: dragged $c copy [0-9][0-9]* to today 0 [0-9][0-9]*\$" \
  "a row let go with ⌥ held didn't drop a copy: $(grep '^browser: dragged' "$log" | tail -1)"
copy=$(grep "^browser: dragged $c copy " "$log" | tail -1 | cut -d' ' -f5)
expect "^browser: today $c .*$copy" "the ⌥-dragged row didn't stay, or its copy isn't under it: \
\"$(today)\""
expect "^browser: selected $copy\( in .*\)\{0,1\}\$" "the ⌥-dragged tab's copy wasn't shown"
../tools/window-screenshot.sh "$pid" "$out/alt-drag-copy.png" || fail "no window to capture"
send key z cmd
expect '^browser: command undo via \(ui\|page\)$' "⌘Z didn't undo the ⌥-drag"
expect "^browser: today $rows\$" "⌘Z didn't close the ⌥-dragged tab's copy: \"$(today)\""
expect '^browser: rows settled$' "Today's rows didn't settle after ⌘Z"
send click $(row 0)
expect "^browser: selected $c\( in .*\)\{0,1\}\$" "a click on $c's row didn't show it"
send click $(row 0) alt
expect '^browser: command split via sidebar$' \
  "⌥-click on the shown tab's row didn't reach the sidebar"
expect "^browser: splits \(.* \)\{0,1\}$c+[0-9][0-9]*\( .*\)\{0,1\}\$" \
  "⌥-click on the shown tab's row didn't split it with a copy: \"$(splits)\""
twin=$(splits | tr ' ' '\n' | grep "^$c+" | cut -d+ -f2)
case " $rows " in *" $twin "*) fail "⌥-click split $c with $twin, not a copy" ;; esac
expect "^browser: panes $c $twin\$" "⌥-click didn't show the copy beside the page"
../tools/window-screenshot.sh "$pid" "$out/alt-click-copy.png" || fail "no window to capture"
send key d cmd
expect '^browser: pinned [0-9]' "⌘D didn't pin the split"
case " $(pinned) " in *" $c "*) ;; *) fail "⌘D didn't pin the split's row: pinned \"$(pinned)\"" ;; esac
send key w cmd
expect "^browser: page $c unloaded 1\$" "⌘W in the pinned split didn't unload its page"
expect "^browser: page $twin unloaded 1\$" "⌘W in the pinned split didn't unload its other page"
case " $(splits) " in *" $c+$twin "*) ;; *) fail "⌘W in the pinned split didn't keep it: splits \"$(splits)\"" ;; esac
case " $(pinned) " in *" $c "*) ;; *) fail "⌘W in the pinned split took its row out: pinned \"$(pinned)\"" ;; esac
../tools/window-screenshot.sh "$pid" "$out/pinned-split-unloaded.png" || fail "no window to capture"
exec 3>&-
quit
echo "ok: Add Split View narrows the page at once for a pane on the right, with the command bar over it, which escape takes back, and ⌃+ from the page, ⌥-click on \"+ New Tab\" and the tab menu's, its bar taking typing, do it too. ⌥-click on a link and the link menu's Open Link in Split View open it in a pane on the right. The link menu is Arc's, and its Open Link in New Window and in Private Window open the link in a window and a private window. A link dragged onto the page's right target opens in a pane there. A URL there opens in the pane, focused. The panes share the card 10 apart, the focused one ringed, a click focuses a pane and gives its page the keyboard, ⌘L edits that pane's URL, and a toast shows at that pane's corner. The split is one row in the sidebar, which ⌘1–⌘9 count once and show with the pane focused last, and a click on a segment focuses that pane. A tab ⌘T opened over the split closes back to it with that pane focused. The gap between the panes drags their widths, or stacked their heights, down to Chrome's least and snapping to even, and a double-click evens them. Expand Current Split gives the focused pane the card and the other 220 wide, also as the window is resized, and again changes nothing. Convert to Vertical Split View stacks the panes, with the find bar at the focused one's corner, and the split comes back stacked after a quit with both pages at the heights they were dragged to, until Convert to Horizontal Split View puts them side by side again. Separate Page from Split View shows the page alone, ⌥↩ in the command bar opens a URL beside the page, ⌘W closes the focused pane, which ⇧⌘T puts back in its split, and the ✕ on a split's row closes all its panes, which ⇧⌘T brings back together. A row dragged onto the page brings one target, at the card's side nearest it, which goes when it's back over the sidebar, and let go on the left one the tab joins the page on its left. Flip Split View and Move Pane Right in the command bar reorder a split's pages, and Separate All Tabs ends it. A page alone has a target at the card's top too, where the tab joins it in a stacked split. A tab rested on another's row joins it in a split, which ⌘Z takes back to its row and ⇧⌘Z joins again, ⌥-click on a split's row takes its tab out and on another tab's row joins it to the page shown, each pane's split controls convert the split to vertical and back, and a split's menu is Arc's, mutes each of its tabs, renames the split, which then shows its name as one row, and duplicates the whole split with its name. A row let go with ⌥ held stays, and a copy of its tab goes where it was let go, which ⌘Z closes, and ⌥-click on the shown tab's own row splits it with a copy of itself. ⌘Z after Separate Page from Split View puts the page back in its split, and ⇧⌘Z takes it out again. Windows: $out/split-tab-menu.png, $out/split.png, $out/split-left.png, $out/split-toast.png, $out/split-resized.png, $out/split-expanded.png, $out/split-stacked.png, $out/split-targets.png, $out/split-separated.png, $out/split-targets-top.png, $out/split-link-targets.png, $out/split-menu.png, $out/split-named.png, $out/alt-drag-copy.png, $out/alt-click-copy.png, $out/pinned-split-unloaded.png"
