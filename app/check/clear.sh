# check.sh runs this at 140.

serve
forget_engine_sites
if [ "$(uname)" = Darwin ]; then
  python3 -I -c '
import json, os, sys
path = sys.argv[1]
prefs = {}
if os.path.exists(path):
    with open(path, encoding="utf-8") as f:
        prefs = json.load(f)
prefs.setdefault("browser", {}).setdefault("clear_data", {})["time_period"] = 4
os.makedirs(os.path.dirname(path), exist_ok=True)
with open(path, "w", encoding="utf-8") as f:
    json.dump(prefs, f)
' "$profile_dir/Default/Preferences" ||
    fail "the profile's range for Clear browsing data couldn't be set"
fi

log="$out/clear.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_DRIVE=1 BROWSER_URL="$site" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the Clear test page didn't draw"
a=$(today)
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: Clear. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
link_point="430 130"
send move $link_point
expect "^browser: link target http://127.0.0.1:$port/notes.txt\$" \
  "the pointer on the link reported no address"
expect '^browser: link target plate ' "the link's address didn't show in a plate"
expect '^browser: link target window shown$' "the plate's window didn't come on screen"
../tools/window-screenshot.sh "$pid" "$out/link-target.png" || fail "no window to capture"
send move $page_point
expect '^browser: link target none$' "the pointer leaving the link didn't report it"
expect '^browser: link target hidden$' "the plate stayed after the pointer left the link"
send key k
expect "^browser: title $a cookie [^ ]* cache 1\$" "k in the served page didn't open the cookie page"
send key c
expect "^browser: title $a cookie set\$" "c in the cookie page didn't set a cookie"
send key r cmd
expect "^browser: title $a cookie c cache 1\$" \
  "⌘R lost the cookie or fetched the cached script again: $(grep '^browser: title' "$log" | tail -1)"
confirm_site_cleanup() {
  expect '^browser: dialog confirm at ' "Clear didn't offer a confirmation"
  expect '^browser: dialog takes input$' "the site data dialog didn't take input"
  clear_point=$(sed -n 's/^browser: dialog confirm at //p' "$log" | tail -1)
  send click $clear_point
  expect '^browser: dialog confirmed$' "the site data dialog didn't accept Clear"
}
send menu Clear Cache and Refresh
expect '^browser: command clear-cache-and-refresh via ui$' "Clear Cache and Refresh didn't run"
confirm_site_cleanup
expect "^browser: title $a cookie c cache 2\$" \
  "Clear Cache and Refresh didn't fetch the script again, or lost the cookie: $(grep '^browser: title' "$log" | tail -1)"
send key l cmd
bar_shown "⌘L didn't open the command bar"
send type clear cookies
expect '^browser: command bar commands "clear cookies": Clear Cookies and Refresh$' \
  "the command bar didn't find Clear Cookies and Refresh"
send key return
expect '^browser: command clear-cookies-and-refresh via command bar$' \
  "Clear Cookies and Refresh didn't run from the command bar"
confirm_site_cleanup
expect "^browser: title $a cookie none cache 2\$" \
  "Clear Cookies and Refresh didn't delete the cookie, or fetched the script again: $(grep '^browser: title' "$log" | tail -1)"
../tools/window-screenshot.sh "$pid" "$out/clear-site.png" || fail "no window to capture"
send key left cmd
expect "^browser: page $a back 0 forward 1 loading 0 $site\$" "⌘← didn't go back to the served page"
clear_point="200 185"
devtools_point="150 64"
copy_point="178 64"
site_controls_point="206 64"
send layout
drawn_height=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout' |
  sed 's/^browser: layout content [0-9]*x\([0-9]*\),.*/\1/')
case "$drawn_height" in
  [0-9]*) field_point="600 $((drawn_height - 40))" ;;
  *) fail "the driver didn't say how tall the window is: $drawn_height" ;;
esac
open_from_bar "${site}clear-one.html"
b=$tab
open_from_bar "${site}clear-two.html"
c=$tab
switch "3 cmd" "$a"
send key d cmd
expect_lists "$a" "$c $b" "after pinning the served page's tab"
switch "2 cmd" "$c"

share_from_url_toast() {
  [ "$(uname)" != Linux ] || return 0
  local what=$1 then=${2:-} share first_move
  expect '^browser: toast plate [0-9]* [0-9]* [0-9]* [0-9]* in [0-9]* [0-9]*$' \
    "⇧⌘C's toast, $what, didn't tell where its plate is"
  set -- $(grep '^browser: toast plate' "$log" | tail -1 | sed 's/^browser: toast plate //; s/ in / /')
  share="$((228 + $1 + $3 - 29)) $((10 + $2 + $4 / 2))"
  send move $share
  first_move=$step
  send move $share
  expect '^browser: toast hovered true$' "the pointer at $share wasn't on ⇧⌘C's toast, $what" \
    "$first_move"
  [ -z "$then" ] || $then
  send click $share
  expect '^browser: toast button share$' "a click on Share at $share on ⇧⌘C's toast, $what, didn't take"
  expect "^browser: share ${site}clear-two.html\$" "Share on ⇧⌘C's toast, $what, didn't share the page"
}
url_toast_capture() {
  ../tools/window-screenshot.sh "$pid" "$out/url-toast.png" || fail "no window to capture"
}

send key c cmd shift
expect '^browser: command copy-url via page$' "⇧⌘C with the page focused didn't reach the UI"
expect "^browser: copied ${site}clear-two.html\$" "⇧⌘C didn't copy the tab's URL"
clipboard_holds "${site}clear-two.html" ||
  fail "⇧⌘C left the clipboard holding \"$(WAYLAND_DISPLAY="$BROWSER_HEADLESS" wl-paste -n)\""
expect "$url_toast" "⇧⌘C's toast didn't say it copied the URL, with Share where there's a share sheet"
expect '^browser: toast settled$' "⇧⌘C's toast didn't settle"
if [ "$(uname)" = Linux ]; then
  url_toast_capture
else
  share_from_url_toast "from the page" url_toast_capture
  expect '^browser: toast hidden$' "⇧⌘C's toast stayed after its Share"
fi
send click $sidebar_point
send key c cmd shift alt
expect '^browser: command copy-markdown-link via ui$' "⌥⇧⌘C with the UI focused didn't run"
expect "^browser: copied \\[Clear two](${site}clear-two.html)\$" \
  "⌥⇧⌘C didn't copy a Markdown link to the tab"
expect '^browser: toast shown Copied URL as Markdown' "⌥⇧⌘C showed no toast"
expect '^browser: toast settled$' "⌥⇧⌘C's toast didn't settle"
none_since '^browser: toast hovered true$' ||
  fail "⌥⇧⌘C's toast, where ⇧⌘C's went from under the pointer, took the pointer on the sidebar as on it"
clipboard_holds "[Clear two](${site}clear-two.html)" ||
  fail "⌥⇧⌘C left the clipboard holding \"$(WAYLAND_DISPLAY="$BROWSER_HEADLESS" wl-paste -n)\""

rows=$(today)
send key v cmd alt
expect '^browser: command paste-url-as-tab via ui$' "⌥⌘V with the UI focused didn't reach the UI"
expect '^browser: pasted no URL$' "⌥⌘V with a Markdown link copied didn't open nothing"
none_since '^browser: loaded ' || fail "⌥⌘V opened a page for a Markdown link"
send key c cmd shift
expect '^browser: command copy-url via ui$' "⇧⌘C with the UI focused didn't reach the UI"
expect "^browser: copied ${site}clear-two.html\$" "⇧⌘C from the UI didn't copy the tab's URL"
expect "$url_toast" "⇧⌘C from the UI showed no toast"
share_from_url_toast "from the UI"
bar_command paste-url-as-tab "Paste URL as New Tab" "paste url"
expect "^browser: today [0-9][0-9]* $rows\$" \
  "Paste URL as New Tab didn't open a tab at the top of Today: \"$(today)\""
p=$(today | cut -d' ' -f1)
expect "^browser: loaded $p ${site}clear-two.html\$" \
  "Paste URL as New Tab didn't open the link copied"
send click $page_point
send key v cmd alt
expect '^browser: command paste-url-as-tab via page$' \
  "⌥⌘V with the page focused didn't reach the UI"
expect "^browser: today [0-9][0-9]* $p $rows\$" \
  "⌥⌘V didn't open a tab at the top of Today: \"$(today)\""
q=$(today | cut -d' ' -f1)
expect "^browser: loaded $q ${site}clear-two.html\$" "⌥⌘V didn't open the link copied"
../tools/window-screenshot.sh "$pid" "$out/pasted-url.png" || fail "no window to capture"
expect '^browser: rows settled$' "Today's rows didn't settle after ⌥⌘V"
send click $(row 3)
expect "^browser: selected $c\( in .*\)\{0,1\}\$" "a click on $c's row didn't show it"
send middleclick $(row 2)
expect "^browser: tab $p closed\$" "a middle-click didn't close the tab Paste URL as New Tab opened"
send middleclick $(row 1)
expect "^browser: tab $q closed\$" "a middle-click didn't close the tab ⌥⌘V opened"
expect "^browser: today $rows\$" "the pasted tabs didn't go: \"$(today)\""

away
send move $sidebar_point
expect '^browser: sidebar hovered 1$' "the sidebar didn't see the pointer come over it"
expect '^browser: sidebar tools shown$' "the URL field's button didn't fade in"
../tools/window-screenshot.sh "$pid" "$out/sidebar-hovered.png" || fail "no window to capture"
send click $copy_point
expect '^browser: command copy-url via sidebar$' \
  "a click on the URL field's button didn't run Copy URL"
expect "^browser: copied ${site}clear-two.html\$" "the URL field's button didn't copy the tab's URL"
none_since '^browser: command edit-url' ||
  fail "a click on the URL field's button opened the command bar"
expect "$url_toast" "the URL field's button showed no toast"
expect '^browser: copy url draws check$' "the URL field's button didn't start drawing a checkmark"
expect '^browser: copy url shows check$' "the URL field's checkmark didn't finish drawing"
../tools/window-screenshot.sh "$pid" "$out/url-copied.png" || fail "no window to capture"
expect '^browser: copy url brings back link$' "the URL field's button kept its checkmark"
expect '^browser: copy url shows link$' "the URL field's link didn't come all the way back"
send move $(row 1)
expect '^browser: hover tab [0-9]* close ' "the pointer on the top tab's row didn't hover it"
../tools/window-screenshot.sh "$pid" "$out/row-hovered.png" || fail "no window to capture"
send move $page_point
expect '^browser: sidebar hovered 0$' "the sidebar didn't see the pointer leave"
expect '^browser: sidebar tools hidden$' "the URL field's button didn't fade out"
../tools/window-screenshot.sh "$pid" "$out/sidebar-away.png" || fail "no window to capture"

open_from_bar "${site}clear-three.html"
x=$tab
switch "3 cmd" "$c"
send click $page_point
send key k cmd shift
expect '^browser: command clear via page$' "⇧⌘K with the page focused didn't reach the UI"
expect '^browser: cleared 2$' "Clear didn't close the two tabs not shown"
expect "^browser: tab $b closed\$" "Clear didn't close the bottom tab"
expect "^browser: tab $x closed\$" "Clear didn't close the top tab"
expect_lists "$a" "$c" "after Clear"
none_since '^browser: selected' || fail "Clear showed another tab"
none_since '^browser: loaded' || fail "Clear loaded a page"
none_since '^browser: toast' || fail "Clear showed a toast"
../tools/window-screenshot.sh "$pid" "$out/clear.png" || fail "no window to capture"

send key z cmd
expect '^browser: command undo via page$' "⌘Z with the page focused didn't undo Clear"
expect "^browser: today [0-9][0-9]* $c [0-9][0-9]*\$" \
  "Undo didn't put the tabs back around the one shown: Today is \"$(today)\""
b=$(today | cut -d' ' -f3)
expect "^browser: page $b back 0 forward 0 loading 0 ${site}clear-one.html\$" \
  "the bottom tab didn't come back at its page"
expect "^browser: page $b unloaded 1\$" "the tab Undo brought back came back loaded"
none_since '^browser: selected' || fail "Undo showed another tab"
none_since '^browser: loaded' || fail "Undo loaded a page"
send key z cmd shift
expect '^browser: command redo via page$' "⇧⌘Z with the page focused didn't redo Clear"
expect_lists "$a" "$c" "after redoing Clear"
none_since '^browser: toast' || fail "redoing Clear showed a toast"
send key z cmd
expect '^browser: command undo via page$' "⌘Z after redoing Clear didn't run"
expect "^browser: today [0-9][0-9]* $c [0-9][0-9]*\$" \
  "Undo after redoing Clear didn't put the tabs back around the one shown: Today is \"$(today)\""
b=$(today | cut -d' ' -f3)
expect "^browser: page $b unloaded 1\$" "the tab Undo brought back the second time came back loaded"

send move $clear_point
expect '^browser: sidebar hovered 1$' "the sidebar didn't see the pointer come over Clear"
expect '^browser: sidebar tools shown$' "Clear didn't fade in under the pointer"
send click $clear_point
expect '^browser: command clear via sidebar$' "a click on Clear didn't run it"
expect '^browser: cleared 2$' "Clear on the divider didn't close the two tabs not shown"
expect_lists "$a" "$c" "after Clear on the divider"

switch "1 cmd" "$a"
send click $field_point
send type ab
expect '^browser: title [0-9]* value ab$' "typing didn't reach the served page's text field"
send key z cmd
expect '^browser: title [0-9]* value a$' "⌘Z in the page's text field didn't undo typing there"
none_since '^browser: command undo' || fail "⌘Z in the page's text field undid Clear"

send click $sidebar_point
send key k cmd shift
expect '^browser: command clear via ui$' "⇧⌘K with the UI focused didn't run"
expect '^browser: cleared 1$' "⇧⌘K with the pinned tab shown didn't close the Today tab"
expect "^browser: tab $c closed\$" "⇧⌘K with the UI focused didn't close the Today tab"
expect_lists "$a" " *" "after Clear with the pinned tab shown"
send key k cmd shift
expect '^browser: command clear via ui$' "⇧⌘K without Today tabs didn't run"
none_since '^browser: cleared' || fail "Clear without Today tabs closed some"

send key t cmd shift
expect '^browser: command reopen-closed-tab via ui$' "⇧⌘T with the UI focused didn't reach the UI"
expect "^browser: today [0-9][0-9]*\$" "⇧⌘T didn't reopen the tab Clear closed: Today is \"$(today)\""
d=$(today)
expect "^browser: selected $d\$" "⇧⌘T didn't show the tab it reopened"
expect "^browser: loaded $d ${site}clear-two.html\$" "the reopened tab didn't load its page"

send move $clear_point
expect '^browser: clear hovered 1$' "Clear didn't see the pointer come over it"
../tools/window-screenshot.sh "$pid" "$out/clear-last.png" || fail "no window to capture"
send click $clear_point
expect '^browser: command clear via sidebar$' "a click on Clear with one Today tab didn't run it"
expect '^browser: cleared 1$' "Clear didn't close the last Today tab"
expect "^browser: tab $d closed\$" "Clear didn't close the tab shown, Today's last"
expect_lists "$a" " *" "after clearing the last Today tab"
expect "^browser: selected $a\$" "clearing the last Today tab didn't show the pinned tab"
send key z cmd
expect '^browser: command undo via ui$' "⌘Z after clearing the last Today tab didn't run"
expect "^browser: today [0-9][0-9]*\$" "⌘Z didn't bring back the last Today tab: Today is \"$(today)\""
d=$(today)
expect "^browser: selected $d\$" "⌘Z didn't show the last Today tab again"
expect "^browser: loaded $d ${site}clear-two.html\$" "the last Today tab didn't load once shown"
../tools/window-screenshot.sh "$pid" "$out/clear-last-undone.png" || fail "no window to capture"

open_from_bar "${site}clear-three.html"
e=$tab
go_from_bar "${site}clear-two.html"
expect_page "${site}clear-two.html" 1 0 "after going on from clear-three.html"
open_from_bar "${site}clear-one.html"
f=$tab
switch "3 cmd" "$e"
bar_command toggle-mute "Mute/Unmute Tab" mute
expect "^browser: page $e audible 0 muted 1\$" "Mute/Unmute Tab didn't mute the middle tab"
post rightclick $(row 2)
expect "^browser: menu shown $(cased '.*, Change Icon…, Rename…, ')" \
  "a right-click on the middle Today row didn't offer Change Icon…"
send choose "$(cased 'Change Icon…')"
expect "^browser: icon picker for tab $e on emoji\$" \
  "Change Icon… didn't open the icon picker for the middle tab"
expect '^browser: icon picker shown$' "Change Icon… didn't show the icon picker under the middle tab"
expect '^browser: icon picker drawn$' "the icon picker didn't draw itself on screen"
send insert glowing star
send key return
expect "^browser: page $e icon 🌟\$" "the picker's pick didn't become the middle tab's icon"
expect '^browser: icon picker hidden$' "picking an emoji didn't close the icon picker"
send click $page_point
send key w cmd
expect "^browser: tab $e closed\$" "⌘W didn't close the middle Today tab"
expect_lists "$a" "$f $d" "after closing the middle Today tab"
send click $page_point
send key t cmd shift
expect '^browser: command reopen-closed-tab via page$' "⇧⌘T with the page focused didn't reach the UI"
expect_lists "$a" "$f [0-9][0-9]* $d" "after ⇧⌘T, the tab isn't back between the two it was between"
e=$(today | cut -d' ' -f2)
tab=$e
expect "^browser: selected $e\$" "⇧⌘T didn't show the tab it reopened"
expect "^browser: page $e audible 0 muted 1\$" "⇧⌘T didn't keep the tab muted"
expect "^browser: page $e icon 🌟\$" "⇧⌘T didn't keep the tab's icon"
expect_page "${site}clear-two.html" 1 0 "after ⇧⌘T"
../tools/window-screenshot.sh "$pid" "$out/reopen.png" || fail "no window to capture"

send click $page_point
send key k cmd shift
expect '^browser: command clear via page$' "⇧⌘K with the page focused didn't reach the UI"
expect '^browser: cleared 2$' "Clear didn't close the two tabs not shown"
expect_lists "$a" "$e" "after clearing around the tab shown"
send click $sidebar_point
send key t cmd shift
expect '^browser: command reopen-closed-tab via ui$' "⇧⌘T after Clear didn't reach the UI"
expect "^browser: today [0-9][0-9]* $e\$" \
  "⇧⌘T after Clear didn't reopen the top tab: Today is \"$(today)\""
t=$(today | cut -d' ' -f1)
send key z cmd
expect '^browser: command undo via ui$' "⌘Z with the UI focused didn't run"
expect "^browser: today $t $e [0-9][0-9]*\$" \
  "Undo after ⇧⌘T didn't bring back just the bottom tab: Today is \"$(today)\""
none_since "^browser: selected" || fail "Undo after ⇧⌘T showed another tab"

d=$(today | cut -d' ' -f3)
t=$(today | cut -d' ' -f1)
post rightclick $(row 2)
expect "^browser: menu shown $(cased "Copy Link$share, Change Icon…, Remove Icon, Rename…, Unmute, New Boost…, Add Split View, Duplicate, Add to Folder › New Folder, Move to › [^,]* (checked), Move to › New Space…, Archive Tab, Archive Tabs Below")\$" "a right-click on a Today row didn't show Arc's tab menu"
../tools/window-screenshot.sh "$pid" "$out/tab-menu.png" || fail "no window to capture"
send choose Duplicate
expect '^browser: command duplicate-tab via tab menu$' "Duplicate didn't run"
expect_lists "$a" "$t $e [0-9][0-9]* $d" "after Duplicate"
tab=$(today | cut -d' ' -f3)
expect "^browser: selected $tab\$" "Duplicate didn't show the copy"
expect "^browser: page $tab icon 🌟\$" "Duplicate didn't copy the tab's icon"
expect_page "${site}clear-two.html" 1 0 "the copy Duplicate made"
send title
expect '^browser: key window titled Clear two$' "the window isn't titled by the tab shown"
maybe='\( (disabled)\)\{0,1\}'
send menubar Edit
delete=""
if [ "$(uname)" = Darwin ]; then
  delete="Delete$maybe, "
fi
expect "^browser: menu bar Edit: .*, Paste$maybe, Paste and Match Style$maybe, Paste URL as New Tab$maybe, ${delete}Select All" \
  "the Edit menu has no Paste and Match Style and Paste URL as New Tab after Paste"
send menubar View
expect "^browser: menu bar View: .*, Tab Layout › Vertical Tabs (checked)$maybe, .*, Hide Sidebar$maybe, " "View doesn't name ⌘S Hide Sidebar"
send menubar Tabs
expect "^browser: menu bar Tabs: .*, Pin Tab$maybe, .*, Reveal Tab in Sidebar$maybe, Focus Sidebar, Clear Today" \
  "Tabs doesn't name ⌘D Pin Tab for a Today tab, or lacks Reveal Tab in Sidebar, Focus Sidebar or Clear Today"
send menubar File
expect "^browser: menu bar File: .*, Open Command Bar$maybe, New Profile…, Close Window" \
  "File has no New Profile after Open Command Bar"
send menubar Spaces
expect "^browser: menu bar Spaces: New Space…$maybe, Rename Space$maybe, Change Profile › Default (checked)$maybe, Change Profile › New Profile, Change Profile › Delete Profile…$maybe, Next Space" \
  "Spaces has no Change Profile after Rename Space, with the Space's profile checked"
send menubar Profiles
expect "^browser: menu bar Profiles: Default (checked), Edit Profiles…, Add Profile…" "Profiles has no active profile and management commands"
send menubar History
expect "^browser: menu bar History: Home, .*, Recently Closed › View Archive…$maybe, .*, Recently Visited, Show Full History, " "History is missing a visit or archive route"
send menubar Window
expect "^browser: menu bar Window: .*, View Downloads…$maybe, View Media…" \
  "Window has no Downloads or Media command"
send menubar Help
expect "^browser: menu bar Help: Welcome to [^,]*, Help Center$maybe, What's New$maybe, Essential Keyboard Shortcuts$maybe, Report a Problem…$maybe, \(Restore Earlier Sidebar.*, \)\?Troubleshooting › Diagnostics…$maybe, Troubleshooting › Copy Build Info$maybe, Troubleshooting › Open Task Manager" \
  "Help lacks Help Center, What's New, the shortcuts, Report a Problem… or Troubleshooting"
help_menu=
if [ "$(uname)" = Darwin ]; then
  post openmenu Help
  expect '^browser: menu tracked Welcome to ' "the Help menu didn't open"
  ../tools/window-screenshot.sh "$pid" "$out/help-menu.png" || fail "no window to capture"
  post dismiss
  help_menu=", $out/help-menu.png"
else
  echo "skip: the Help menu open on screen: off the Mac there's no menu bar to open it from."
fi
send menu "Troubleshooting › Copy Build Info"
expect '^browser: command copy-build-info via ui$' "Copy Build Info didn't run"
expect '^browser: copied [^ ]* [0-9][0-9.]*' "Copy Build Info didn't copy the version"
info=$(since | sed -n '/^browser: copied [^ ]* [0-9][0-9.]*/,$p' | sed '1s/^browser: copied //' |
  awk 'NR > 1 && /^(browser|\[)/ { exit } { print }')
copied_line() {
  echo "$info" | grep -qxF -- "$1" || fail "Copy Build Info has no line \"$1\": $info"
}
if [ "$(uname)" = Darwin ]; then
  echo "$info" | grep -q '^macOS [0-9][0-9]*\.[0-9]' ||
    fail "Copy Build Info has no macOS version: $info"
  echo "$info" | grep -q '^Apple ' || fail "Copy Build Info has no chip: $info"
elif windows; then
  version='HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
  build=$(powershell -NoProfile -Command "(Get-ItemProperty '$version').CurrentBuildNumber" |
    tr -d '\r ')
  echo "$info" | grep -q "^Windows .* (build $build)\$" ||
    fail "Copy Build Info has no Windows version with build $build: $info"
  processor='HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0'
  copied_line "$(powershell -NoProfile -Command "(Get-ItemProperty '$processor').ProcessorNameString" |
    tr -d '\r' | sed 's/^ *//; s/ *$//')"
  copied_line "built from source"
else
  copied_line "$(. /etc/os-release && echo "$PRETTY_NAME")"
  copied_line "$(grep -m1 '^model name' /proc/cpuinfo | cut -d: -f2- | sed 's/^ *//; s/ *$//')"
  session=X11
  [ -z "${WAYLAND_DISPLAY:-}" ] || session=Wayland
  echo "$info" | grep -q "^built from source, $session\(, .*\)\{0,1\}\$" ||
    fail "Copy Build Info doesn't say it's built from source, under $session: $info"
fi
echo "ok: Help lists Help Center, What's New, the shortcuts, Report a Problem… and" \
  "Troubleshooting$help_menu. Copy Build Info copied: $(echo "$info" | tr '\n' ';')"
post rightclick $(row 1)
expect "^browser: menu shown $(cased "Copy Link$share, Change Icon…, Rename…, Mute (disabled), New Boost…, Add Split View, Duplicate, Add to Folder › New Folder, Move to › [^,]* (checked), Move to › New Space…, Archive Tab, Archive Tabs Below")\$" "a right-click on the top Today row didn't show Arc's tab menu"
send choose "$(cased 'Archive Tabs Below')"
expect '^browser: command close-tabs-below via tab menu$' "Archive Tabs Below didn't run"
expect_lists "$a" "$t" "after Archive Tabs Below"
expect "^browser: tab $e closed\$" "Archive Tabs Below didn't close the tab under the one right-clicked"
expect "^browser: tab $d closed\$" "Archive Tabs Below didn't close the bottom tab"
expect "^browser: selected $t\$" "Archive Tabs Below didn't show the tab right-clicked"
[ "$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -c '^browser: selected ')" = 1 ] ||
  fail "Archive Tabs Below showed a tab on the way out"
expect '^browser: toast shown Tabs closed \[undo\]$' "Archive Tabs Below didn't offer Undo"
send key z cmd
expect '^browser: command undo via \(ui\|page\)$' "⌘Z didn't undo Archive Tabs Below"
expect "^browser: today $t [0-9][0-9]* [0-9][0-9]* [0-9][0-9]*\$" \
  "⌘Z didn't bring back the three tabs under the one right-clicked: Today is \"$(today)\""
copy=$(today | cut -d' ' -f3)
expect "^browser: selected $copy\( in .*\)\{0,1\}\$" \
  "⌘Z after Archive Tabs Below didn't show the copy that was shown when they closed"
[ "$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -c '^browser: selected ')" = 1 ] ||
  fail "⌘Z after Archive Tabs Below showed the tabs it brought back on the way"
send key z cmd shift
expect '^browser: command redo via \(ui\|page\)$' "⇧⌘Z didn't redo Archive Tabs Below"
expect_lists "$a" "$t" "after redoing Archive Tabs Below"
send key t cmd shift
expect "^browser: today $t [0-9][0-9]*\$" "⇧⌘T after Archive Tabs Below didn't reopen the tab under the one right-clicked: Today is \"$(today)\""
post rightclick $(pinned_row 0)
expect "^browser: menu shown $(cased 'Unpin Tab, Add to Favorites, Back to Pinned URL (disabled), Pinned URL › Replace Pinned URL with Current (disabled), Pinned URL › Edit…, Rename Tab, Change Icon…, Duplicate Tab, Add to Folder › New Folder, Move to Space (disabled), Close Tab')\$" "a right-click on a pinned row didn't show its tab's menu"
send choose "$(cased 'Unpin Tab')"
expect '^browser: command toggle-pin via tab menu$' "Unpin Tab didn't run"
expect "^browser: today $a $t [0-9][0-9]*\$" "Unpin Tab didn't move the tab to the top of Today: Today is \"$(today)\""

shown=$(grep '^browser: selected' "$log" | tail -1 | cut -d' ' -f3)
history=$(grep "^browser: page $shown back " "$log" | tail -1 | sed 's/^browser: page [0-9]* //')
url=${history##* }
send click $sidebar_point
send key w cmd
expect "^browser: tab $shown closed\$" "⌘W didn't close the tab shown"
expect '^browser: archive [1-9][0-9]* tabs$' "⌘W didn't archive the tab"
expect "^browser: today [0-9 ]*\$" "⌘W didn't take the tab out of Today"
left=$(today)
send layout
layout=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout')
content=$(echo "$layout" | sed 's/^browser: layout content \([0-9]*x[0-9]*\),.*/\1/')
docked=$(echo "$layout" | sed -n 's/.*WebContentsViewCocoa \([0-9,]* [0-9x]*\).*/\1/p')
width=${content%x*}
height=${content#*x}
send key l cmd shift
expect '^browser: command view-library via ui$' "⇧⌘L with the UI focused didn't reach the UI"
expect '^browser: library shown$' "⇧⌘L didn't open the Library"
send layout
view=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout' |
  sed -n 's/.*WebContentsViewCocoa \([0-9,]* [0-9x]*\).*/\1/p')
[ "$view" = "644,8 ${docked#* }" ] ||
  fail "the Library didn't push the page to 644 at its width: it's at $view, docked at $docked"
../tools/window-screenshot.sh "$pid" "$out/library.png" || fail "no window to capture"
history_top() {
  local at=
  for _ in $(seq 100); do
    at=$(awk -v kind="$1" '/^browser: library section / { listed = 0; split("", at) }
      /^browser: history listed [0-9]+$/ { listed = 1; split("", at) }
      listed && $3 == "library" && $4 == kind && $6 == "at" { at[$5] = $7 " " $8 }
      END {
        for (row in at) {
          split(at[row], p, " ")
          if (top == "" || p[2] + 0 < top + 0) { top = p[2]; x = p[1] }
        }
        if (top == "") exit 1
        print x " " top
      }' "$log") && break
    sleep 0.1
  done
  echo "$at"
}
send move 300 111
expect '^browser: history pointed closed [0-9][0-9]*$' \
  "the pointer on History's first row, the tab ⌘W closed, didn't point at it"
../tools/window-screenshot.sh "$pid" "$out/history-hover-closed.png" || fail "no window to capture"
visited_at=$(history_top visited)
[ -n "$visited_at" ] || fail "the Library drew no visited page's row once History had answered"
# shellcheck disable=SC2086
send move $visited_at
expect '^browser: history pointed visited [0-9][0-9]*$' \
  "the pointer on History's first visited page's row, drawn at $visited_at, didn't point at it"
../tools/window-screenshot.sh "$pid" "$out/history-hover-visited.png" || fail "no window to capture"
# shellcheck disable=SC2086
send click $visited_at
expect '^browser: history page in preview$' "a click on a visited page's row didn't open it in Peek"
none_since '^browser: history open$' || fail "a click on a visited page's row opened it at once"
expect '^browser: link preview [1-9][0-9]* https\{0,1\}://' "Peek of the visited page didn't open at a page"
peek=$(grep '^browser: link preview [1-9][0-9]* http' "$log" | tail -1 | cut -d' ' -f4)
expect '^browser: link preview settled$' "Peek of the visited page didn't settle"
../tools/window-screenshot.sh "$pid" "$out/history-peek-visited.png" || fail "no window to capture"
send key escape
expect '^browser: link preview closing (' "Esc didn't close Peek of the visited page"
expect "^browser: tab $peek closed\$" "Esc didn't close the page Peek showed"
none_since '^browser: library hidden$' || fail "closing Peek of a visited page closed the Library"
post rightclick 300 111
expect "^browser: menu shown $(cased 'Reopen Tab, Copy URL, Delete from Archive')\$" \
  "a right-click on the archived tab didn't show its menu"
../tools/window-screenshot.sh "$pid" "$out/archived-menu.png" || fail "no window to capture"
send choose Copy URL
expect "^browser: copied $url\$" "Copy URL in the archived tab's menu didn't copy its URL"
send click 300 111 cmd
expect '^browser: restore archived [0-9][0-9]*$' "a ⌘-click on the archived tab didn't restore it"
expect "^browser: today [0-9][0-9]* $left\$" \
  "the archived tab didn't come back at the top of Today: Today is \"$(today)\""
r=$(today | cut -d' ' -f1)
expect "^browser: selected $r\$" "the tab from the archive isn't shown"
expect "^browser: loaded $r $url\$" "the tab from the archive didn't load its page"
expect "^browser: page $r $history\$" "the tab from the archive came back without its history"
expect '^browser: library hidden$' "reopening a tab didn't close the Library"
send layout
view=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout' |
  sed -n 's/.*WebContentsViewCocoa \([0-9,]* [0-9x]*\).*/\1/p')
[ "$view" = "$docked" ] || fail "the page is at $view after the Library, not back at $docked"
send menu Open Library…
expect '^browser: command view-library via ui$' "Open Library… didn't run"
expect '^browser: library shown$' "Open Library… didn't open the Library"
archived=$(grep '^browser: archive [0-9]* tabs$' "$log" | tail -1 | cut -d' ' -f3)
closed_at=$(history_top archived)
[ -n "$closed_at" ] || fail "the Library drew no closed tab's row once History had answered"
# shellcheck disable=SC2086
post rightclick $closed_at
expect "^browser: menu shown $(cased 'Reopen Tab, Copy URL, Delete from Archive')\$" \
  "a right-click on an archived tab didn't show its menu"
send choose "$(cased 'Delete from Archive')"
expect '^browser: remove archived [0-9][0-9]*$' "Delete from Archive didn't run"
expect "^browser: archive $((archived - 1)) tabs\$" "Delete from Archive didn't take the tab out"
none_since '^browser: library hidden$' || fail "Delete from Archive closed the Library"
read -r bx by bw bh << EOF
$(grep '^browser: library button archive at ' "$log" | tail -1 | cut -d' ' -f6-)
EOF
[ -n "$bh" ] || fail "the Library's column said nothing of where it drew the Archived Tabs button"
archive_section="$((bx + bw / 2)) $((by + bh / 2))"
post rightclick $archive_section
expect "^browser: menu shown $(cased 'Clear Archive, Clear History…')\$" \
  "a right-click on the Archived Tabs section didn't offer Clear Archive and Clear History…"
../tools/window-screenshot.sh "$pid" "$out/archive-section-menu.png" || fail "no window to capture"
send choose "$(cased 'Clear Archive')"
expect '^browser: command clear-archive via library$' "Clear Archive from the section didn't run"
expect '^browser: archive 0 tabs$' "Clear Archive from the section didn't empty the archive"
send key z cmd
expect "^browser: archive $((archived - 1)) tabs\$" "⌘Z didn't bring back the tabs Clear Archive took"
send menu Clear Archive
expect '^browser: archive 0 tabs$' "Clear Archive didn't empty the archive"
none_since '^browser: dialog shown' || fail "Clear Archive asked first, which ⌘Z brings back"
../tools/window-screenshot.sh "$pid" "$out/library-empty.png" || fail "no window to capture"
post rightclick $archive_section
expect "^browser: menu shown $(cased 'Clear Archive (disabled), Clear History…')\$" \
  "the section's Clear Archive wasn't dimmed with the archive empty"
send dismiss
send click 24 $((height - 24))
expect '^browser: command view-library via library$' "the Library's back button didn't run"
expect '^browser: library hidden$' "the back button didn't close the Library"
send click 24 $((height - 25))
expect '^browser: command view-library via sidebar$' "the footer's Library button didn't run"
expect '^browser: library shown$' "the footer's Library button didn't open the Library"
send key l cmd shift
expect '^browser: library hidden$' "⇧⌘L didn't close the Library"
go_from_bar "${site#http://}?utm_source=check&id=1&mc_cid=2"
expect "^browser: loaded $r ${site}.utm_source=check&id=1&mc_cid=2\$" \
  "the tab didn't go to the URL with tracking parameters"
send key c cmd shift
expect "^browser: copied ${site}.id=1\$" \
  "⇧⌘C copied the URL with its tracking parameters: $(grep '^browser: copied' "$log" | tail -1)"

asks() {
  expect "^browser: page $r asks $1 to Manage windows on all your displays\$" "$2"
  expect "^browser: question $r at " "the page's question wasn't drawn"
  expect "^browser: question $r takes input\$" "the page's question never took input"
  send layout
  read -r qx qy qw qh <<EOF
$(grep "^browser: question $r at " "$log" | tail -1 | cut -d' ' -f5-)
EOF
}
send click $page_point
send key a
asks "${site%/}" "the page's question didn't come"
../tools/window-screenshot.sh "$pid" "$out/question.png" || fail "no window to capture"
open_from_bar "${site}clear-three.html"
expect "^browser: page $r asks nothing\$" "showing another tab didn't take the page's question down"
switch "$(($(pinned | wc -w) + 2)) cmd" "$r"
asks "${site%/}" "showing the asking tab again didn't bring its question back"
send click $((qx + qw - 18)) $((qy + 18))
expect "^browser: page $r asks nothing\$" "× didn't take the question down"
expect "^browser: title $r refused NotAllowedError\$" "× didn't refuse the page"
send key s cmd
expect '^browser: sidebar hidden$' "⌘S didn't hide the sidebar"
send click $page_point
send key a
expect '^browser: reveal shown$' "the page's question didn't bring the hidden sidebar out"
asks "${site%/}" "the site couldn't ask again after ×"
away=$((step + 1))
send move 600 400
../tools/window-screenshot.sh "$pid" "$out/question-reveal.png" || fail "no window to capture"
send move $((qx + qw / 4)) $((qy + qh - 26))
send click $((qx + qw / 4)) $((qy + qh - 26))
expect "^browser: page $r asks nothing\$" "Block didn't take the question down"
expect "^browser: title $r refused NotAllowedError\$" "Block didn't refuse the page"
none_since '^browser: reveal hidden$' "$away" || fail "the pointer leaving sent the question away"
send move 600 400
expect '^browser: reveal hidden$' "the pointer leaving didn't send the sidebar away once answered"
send flags
in_browser RenderWidgetHostViewCocoa "the hidden sidebar's panel kept the keyboard"
send key s cmd
expect '^browser: sidebar shown$' "⌘S didn't bring the sidebar back"
send click $page_point
send key a
expect "^browser: title $r refused NotAllowedError\$" "the blocked site's next ask wasn't refused"
none_since "^browser: page $r asks http" || fail "the blocked site asked again"
go_from_bar "localhost:$port/index.html"
expect "^browser: loaded $r http://localhost:$port/index.html\$" "localhost didn't load in the tab"
send click $page_point
send key a
asks "http://localhost:$port" "another site's question didn't come"
away
send click $((qx + qw * 3 / 4)) $((qy + qh - 26))
expect "^browser: page $r asks nothing\$" "Allow didn't take the question down"
expect "^browser: title $r granted\$" "Allow didn't grant the page"
expect '^browser: sidebar tools shown$' \
  "Clear and the URL field's buttons didn't fade in under the pointer once the question closed"

controls="^browser: site controls http://localhost:$port: "
listed() {
  grep "$controls" "$log" | tail -1 | sed 's/^[^;]*; //' | tr ',' '\n' | sed 's/^ //'
}
send move $page_point
expect '^browser: sidebar tools hidden$' "Clear and the URL field's buttons didn't fade out"
send move $sidebar_point
expect '^browser: sidebar tools shown$' "the URL field's buttons didn't fade in"
send click $site_controls_point
expect '^browser: command site-controls via sidebar$' "a click on Site Controls didn't run it"
expect "${controls}[^;]*; .*Window management Allow" \
  "the Site Controls didn't list Window management as allowed"
expect '^browser: site controls shown$' "the Site Controls didn't show"
expect '^browser: site controls settled$' "the Site Controls didn't finish opening"
none_since '^browser: command edit-url' || fail "a click on Site Controls opened the command bar"
../tools/window-screenshot.sh "$pid" "$out/site-controls.png" || fail "no window to capture"
click_placed post "line Window management"
expect '^browser: menu shown Allow (checked), Block, Ask$' \
  "the value of Window management didn't offer Allow, Block and Ask"
send choose Block
expect '^browser: site controls set Window management Block$' "Block in the menu didn't run"
expect "${controls}[^;]*; .*Window management Block" \
  "the Site Controls didn't show Window management as blocked"
listed | grep -qx 'Developer Mode On' ||
  fail "the Site Controls didn't list localhost in Developer Mode"
grep -q "^browser: page $r developer mode 1\$" "$log" ||
  fail "the localhost tab wasn't in Developer Mode"
click_placed send "switch Developer Mode"
expect '^browser: site controls set developer mode off$' \
  "a click on Developer Mode didn't turn it off"
expect "${controls}[^;]*; .*Developer Mode Off" "the Site Controls didn't show Developer Mode off"
expect "^browser: page $r developer mode 0\$" "the tab didn't leave Developer Mode"
expect '^browser: site controls more at ' "the Site Controls didn't move their footer up"
click_placed send more
expect "^browser: menu shown .*, $(cased 'Turn On Developer Mode'), " \
  "out of Developer Mode the … menu didn't offer to turn it on"
send choose "$(cased 'Turn On Developer Mode')"
expect "^browser: site controls run $(cased 'Turn On Developer Mode')\$" \
  "Turn On Developer Mode didn't run"
expect "^browser: page $r developer mode 1\$" "the tab didn't go back to Developer Mode"
expect '^browser: site controls hidden$' "the Site Controls didn't close for Turn On Developer Mode"
away
send move $sidebar_point
expect '^browser: sidebar tools shown$' "the URL field's buttons didn't fade in"
send click $site_controls_point
expect '^browser: site controls settled$' "the Site Controls didn't open again in Developer Mode"
logged '^browser: site controls switch Developer Mode at ' ||
  fail "back in Developer Mode the Site Controls didn't show its switch"
lock=$((step + 1))
click_placed send lock
if [ "$(uname)" = Darwin ]; then
  click_placed send "tile share"
  expect '^browser: site controls run share$' "a click on Share didn't run it"
  expect "^browser: share http://localhost:$port/index.html\$" "Share didn't share the page"
  expect '^browser: site controls hidden$' "the Site Controls didn't leave for Share"
else
  send key escape
  expect '^browser: site controls hidden$' "escape didn't close the Site Controls"
fi
none_since '^browser: site controls run certificate' "$lock" || fail "the lock ran without a certificate"
if [ "$(uname)" = Darwin ] || windows; then
  send menu 'Share…'
  expect "^browser: share http://localhost:$port/index.html\$" "File › Share… didn't share the page"
else
  echo "skip: File › Share…: Linux has no share sheet."
fi
away
send move $site_controls_point
expect '^browser: sidebar tools shown$' "the URL field's buttons didn't show under the pointer again"
send click $site_controls_point
expect '^browser: site controls settled$' "the Site Controls didn't open after Share"
send click $site_controls_point
expect '^browser: site controls closing (toggle)$' "Site Controls' second click didn't close them"
expect '^browser: site controls hidden$' "the Site Controls didn't leave"
bar_command toggle-developer-mode "Turn off Developer Mode for this site\$" "developer mode"
expect "^browser: page $r developer mode 0\$" "the command bar didn't turn Developer Mode off"
expect '^browser: url field localhost$' "out of Developer Mode the URL field didn't say the host"
expect '^browser: developer outline none$' "out of Developer Mode the tab kept its outline"
bar_command toggle-developer-mode "Turn on Developer Mode for this site\$" "developer mode"
expect "^browser: page $r developer mode 1\$" "the command bar didn't turn Developer Mode on"
expect "^browser: url field http://localhost:$port/index.html\$" \
  "in Developer Mode the URL field didn't say the whole URL"
expect "^browser: developer outline $r at " "in Developer Mode the tab drew no outline"
case "$(uname)" in
  Darwin | Linux) ;;
  *) echo "skip: where DevTools' button docks DevTools: Windows' driver can't see aura windows." ;;
esac
page_views() {
  case "$(uname)" in Darwin | Linux) ;; *) return 0 ;; esac
  for _ in $(seq 50); do
    send layout
    views=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout content' |
      grep -o 'WebContentsViewCocoa' | wc -l | tr -d ' ')
    [ "$views" -eq "$1" ] && return 0
  done
  fail "$2: the window shows $views page views, not $1"
}
away
send move $devtools_point
expect '^browser: sidebar tools shown$' "the URL field's buttons didn't fade in in Developer Mode"
send click $devtools_point
expect '^browser: command devtools via sidebar$' "a click on DevTools' button didn't run DevTools"
page_views 2 "after a click on DevTools' button"
../tools/window-screenshot.sh "$pid" "$out/developer-devtools.png" || fail "no window to capture"
send click $devtools_point
expect '^browser: command devtools via sidebar$' "a second click on DevTools' button didn't run"
page_views 1 "after a second click on DevTools' button"
developer="Developer › JavaScript Console$maybe, Developer › Turn"
send menubar View
expect "^browser: menu bar View: .*, $developer off Developer Mode for this site$maybe, " \
  "View › Developer doesn't end with Turn off Developer Mode for this site"
send menu Developer › Turn off Developer Mode for this site
expect '^browser: command toggle-developer-mode via ui$' "View's Turn off Developer Mode didn't run"
expect "^browser: page $r developer mode 0\$" "View › Developer didn't turn Developer Mode off"
send menubar View
expect "^browser: menu bar View: .*, $developer on Developer Mode for this site$maybe, " \
  "View › Developer didn't name Turn on Developer Mode for this site once it was off"
send menu Developer › Turn on Developer Mode for this site
expect "^browser: page $r developer mode 1\$" "View › Developer didn't turn Developer Mode on"
if [ "$(uname)" != Darwin ]; then
  echo "skip: ⌃D for Developer Mode and forward delete: off the Mac it's Alt+D, the address bar's."
else
  send click $field_point
  send key a cmd
  send type ab
  expect "^browser: title $r value ab\$" "typing didn't reach the localhost page's text field"
  send key left
  send key d ctrl
  expect "^browser: title $r value a\$" "⌃D in the page's text field didn't delete forward"
  none_since '^browser: command toggle-developer-mode ' ||
    fail "⌃D in the page's text field toggled Developer Mode"
  send click $page_point
  send key d ctrl
  expect '^browser: command toggle-developer-mode via page$' \
    "⌃D with the page focused didn't reach the UI"
  expect "^browser: page $r developer mode 0\$" "⌃D from the page didn't turn Developer Mode off"
  send key l cmd
  bar_shown "⌘L didn't open the command bar"
  send type developer
  expect '^browser: command bar commands "developer": ' "the command bar didn't find developer"
  send key left
  send key d ctrl
  expect '^browser: command bar commands "develope": ' "⌃D in the command bar didn't delete forward"
  none_since '^browser: command toggle-developer-mode ' ||
    fail "⌃D in the command bar's field toggled Developer Mode"
  send key space
  send type mode
  expect '^browser: command bar commands "develope mode": ' "typing didn't reach the command bar"
  send key left alt
  send key delete alt
  expect '^browser: command bar commands "develope ": ' \
    "⌥← and ⌥⌦ in the command bar didn't delete the word before the caret"
  send key escape
  bar_hidden "escape didn't close the command bar"
  send click 120 650
  send key d ctrl
  expect '^browser: command toggle-developer-mode via ui$' "⌃D with the UI focused didn't run"
  expect "^browser: page $r developer mode 1\$" "⌃D from the UI didn't turn Developer Mode on"
fi
send click $page_point
send key a
expect "^browser: title $r refused NotAllowedError\$" \
  "the site blocked in Site Controls wasn't refused"
none_since "^browser: page $r asks http" || fail "the site blocked in Site Controls asked"
send key l cmd
bar_shown "⌘L didn't open the command bar"
send type site controls
expect '^browser: command bar commands "site controls": Site Controls$' \
  "the command bar didn't find Site Controls"
send key return
expect '^browser: command site-controls via command bar$' "Site Controls didn't run from the bar"
expect "${controls}[^;]*; .*Window management Block" "the Site Controls didn't keep Block"
expect '^browser: site controls settled$' "the Site Controls didn't open from the command bar"
../tools/window-screenshot.sh "$pid" "$out/site-controls-blocked.png" ||
  fail "no window to capture"
send key escape
expect '^browser: site controls closing (escape)$' "escape didn't close the Site Controls"
expect '^browser: site controls hidden$' "the Site Controls didn't leave after escape"
none_since '^browser: site controls takes the keyboard back from its window$' ||
  fail "the Site Controls took the keyboard back from the browser window as they closed"
away
send move $sidebar_point
expect '^browser: sidebar tools shown$' "the URL field's buttons didn't fade in"
send click $site_controls_point
expect '^browser: site controls settled$' "the Site Controls didn't open again"
click_placed send "line Reset [a-z]*"
expect '^browser: site controls reset$' "Reset permissions didn't run"
expect "${controls}" "the Site Controls didn't list the permissions again after the reset"
send click $page_point
expect '^browser: site controls closing (dismissed)$' \
  "a click outside didn't close the Site Controls"
expect '^browser: site controls hidden$' "the Site Controls didn't leave after a click outside"
send key a
asks "http://localhost:$port" "the site reset in Site Controls didn't ask again"
send click $((qx + qw * 3 / 4)) $((qy + qh - 26))
expect "^browser: title $r granted\$" "Allow didn't grant the page after the reset"
away
send move $sidebar_point
expect '^browser: sidebar tools shown$' "the URL field's buttons didn't fade in"
send click $site_controls_point
expect '^browser: site controls settled$' "the Site Controls didn't open for their … menu"
click_placed send more
more_menu=$(cased 'Clear Cache, Clear Cookies, Sensitive Site, New Boost…, View Boosts…, Manage Extensions…, Add Extension…, All Site Settings…')
expect "^browser: menu shown $more_menu\$" "the … menu didn't list Arc's items"
send choose "$(cased 'All Site Settings…')"
expect "^browser: site controls run $(cased 'All Site Settings…')\$" "All Site Settings… didn't run"
site_settings="chrome://settings/content/siteDetails?site=http%3A%2F%2Flocalhost%3A$port"
expect "^browser: loaded [0-9]* $site_settings\$" "All Site Settings… didn't open them"

tab=$(grep '^browser: selected ' "$log" | tail -1 | cut -d' ' -f3)
go_from_bar "127.0.0.1:$port/clearkey.html"
expect "^browser: loaded $tab http://127.0.0.1:$port/clearkey.html\$" "the ClearKey page didn't load"
expect "^browser: title $tab clearkey asked\$" "the ClearKey page's request wasn't answered"
send layout
grep -q "^browser: page $tab needs " "$log" && fail "a page asking for ClearKey brought the note"
go_from_bar "127.0.0.1:$port/session?set"
expect "^browser: title $tab session chromium sees n item\$" \
  "the session page didn't store its cookie and item in Chromium"
go_from_bar "127.0.0.1:$port/drm.html"
expect "^browser: loaded $tab http://127.0.0.1:$port/drm.html\$" "the Widevine page didn't load"
expect "^browser: page $tab needs com.widevine.alpha\$" "the page asking for Widevine brought no note"
expect "^browser: drm note $tab at " "the note wasn't drawn"
send layout
read -r nx ny nw nh <<EOF
$(grep "^browser: drm note $tab at " "$log" | tail -1 | cut -d' ' -f6-)
EOF
../tools/window-screenshot.sh "$pid" "$out/drm-note.png" || fail "no window to capture"
none_after() { ! tail -n "+$(($1 + 1))" "$log" | grep -q "$2"; }
go_from_bar "localhost:$port/drm.html"
expect "^browser: page $tab needs com.widevine.alpha\$" \
  "localhost's page asking for Widevine brought no note"
note_drawn() {
  send layout
  for _ in $(seq 20); do
    grep -E "^browser: drm note ($tab at |hidden\$)" "$log" | tail -1 | grep -q ' at ' && return 0
    sleep 0.1
  done
  return 1
}
note_drawn || fail "localhost's note wasn't drawn"
read -r nx ny nw nh <<EOF
$(grep "^browser: drm note $tab at " "$log" | tail -1 | cut -d' ' -f6-)
EOF
send move $((nx + nw / 2)) $((ny + nh / 2))
send click $((nx + nw - 18)) $((ny + 18))
expect "^browser: drm note $tab closed\$" "× didn't close the note"
expect '^browser: drm note hidden$' "the note stayed after ×"
asked() {
  expect "^browser: loaded $tab http://localhost:$port/drm.html\$" "localhost's page didn't load $1"
  expect "^browser: title $tab drm asked\$" "localhost's page didn't ask for Widevine $1"
  send layout
  none_after "$mark" "^browser: page $tab needs com" || fail "the closed note was reported again $1"
  none_after "$mark" "^browser: drm note $tab at " || fail "the closed note was drawn again $1"
}
mark=$(wc -l < "$log")
go_from_bar "localhost:$port/drm.html"
asked "on a reload"
closed=$tab
send key t cmd
bar_shown "⌘T didn't open the command bar"
mark=$(wc -l < "$log")
send type "localhost:$port/drm.html"
send key return
expect '^browser: selected [1-9]' "⌘T's page showed no tab"
tab=$(grep '^browser: selected ' "$log" | tail -1 | cut -d' ' -f3)
[ "$tab" != "$closed" ] || fail "⌘T's page opened in the tab it was typed over"
asked "in another tab"
go_from_bar "127.0.0.1:$port/index.html"
expect "^browser: loaded $tab http://127.0.0.1:$port/index.html\$" "another site didn't load"
mark=$(wc -l < "$log")
go_from_bar "localhost:$port/drm.html"
asked "after another site and back"
go_from_bar "127.0.0.1:$port/drm.html"
expect "^browser: page $tab needs com.widevine.alpha\$" "closing localhost's note closed 127.0.0.1's"
expect "^browser: drm note $tab at " "127.0.0.1's note wasn't drawn"
send layout
read -r nx ny nw nh <<EOF
$(grep "^browser: drm note $tab at " "$log" | tail -1 | cut -d' ' -f6-)
EOF
early=$(grep '^browser: system engine loaded for ' "$log" | grep -v ' for clearing a site' || true)
[ "$(uname)" = Linux ] || send click $((nx + nw / 2)) $((ny + nh - 26))
if [ "$(uname)" = Linux ]; then
  drm_done="nothing, as on Linux it offers Google's Widevine module, the widevine run's"
  echo "skip: the note's button: on Linux it downloads Google's Widevine module (the widevine run)."
elif windows; then
  drm_done="the default browser"
  expect "^browser: open in default browser http://127.0.0.1:$port/drm.html\$" \
    "the note's button didn't open the page in the default browser"
  none_since "^browser: page $tab needs nothing\$" || fail "the button took the note away"
elif [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 14 ]; then
  drm_done="Safari's engine"
  [ -z "$early" ] || fail "WebKit loaded before its first page: $early"
  expect "^browser: system engine $tab on\$" "the note's button didn't show the page in Safari's engine"
  expect "^browser: page $tab needs nothing\$" "the note stayed in Safari's engine"
  grep -q '^browser: system engine loaded for ' "$log" || fail "Safari's engine's page didn't say WebKit loaded"
  expect "^browser: loaded $tab http://127.0.0.1:$port/drm.html\$" "Safari's engine didn't load the page"
  expect_late "^browser: title $tab drm asked\$" "Safari's engine didn't report the page's title"
  copied="^browser: copied [0-9]* cookies and [0-9]* storage items for 127.0.0.1 into the system's engine\$"
  expect "$copied" "the switch didn't copy the site's session into Safari's engine"
  cookies=$(grep "$copied" "$log" | tail -1 | cut -d' ' -f3)
  items=$(grep "$copied" "$log" | tail -1 | cut -d' ' -f6)
  [ "$cookies" -ge 2 ] && [ "$items" -ge 1 ] ||
    fail "the switch copied $cookies cookies and $items storage items, not the session page's"
  served "^GET safari 127.0.0.1:$port/drm.html cookie .*h=$port;.* n=$port" \
    "Safari's engine's first request didn't carry the site's cookies from Chromium" "^GET safari "
  served "^GET safari 127.0.0.1:$port/seen?item=chromium " \
    "Safari's engine's page didn't find the item from Chromium as its script ran"
  grep -q "^.*browser: tab $tab page gone" "$log" && fail "the switch to Safari's engine read as the page gone"
  ../tools/window-screenshot.sh "$pid" "$out/drm-engine.png" || fail "no window to capture"
  go_from_bar "127.0.0.1:$port/engine.html"
  expect "^browser: title $tab engine safari\$" "the site's next page left Safari's engine"
  go_from_bar "localhost:$port/engine.html"
  expect "^browser: tab $tab back to Chromium for http://localhost:$port/engine.html\$" \
    "another site didn't take the tab back to Chromium"
  expect "^browser: title $tab engine chromium\$" "another site stayed in Safari's engine"
  go_from_bar "127.0.0.1:$port/engine.html"
  expect "^browser: title $tab engine safari\$" "the site kept for Safari's engine opened in Chromium"
  go_from_bar "127.0.0.1:$port/hop.html"
  expect "^browser: title $tab hop safari\$" "the site's hop page left Safari's engine"
  send click $page_point
  expect "^browser: title $tab engine safari\$" \
    "a link's redirects through another site didn't come back in Safari's engine"
  none_since "^browser: tab $tab back to Chromium" ||
    fail "a link's redirects through another site took the tab back to Chromium"
  served "^GET safari localhost:$port/bounce" "the redirects didn't pass through the other site in Safari's engine"
  go_from_bar "127.0.0.1:$port/hop.html?away"
  expect "^browser: title $tab hop safari\$" "the site's hop page left Safari's engine"
  painted=$(grep -c "^GET chromium localhost:$port/painted " "$out/site.log" || true)
  send click $page_point
  expect "^browser: tab $tab back to Chromium for http://localhost:$port/engine.html\$" \
    "a link whose redirects ended at another site didn't take the tab back to Chromium"
  expect "^browser: title $tab engine chromium\$" "a link's redirects to another site stayed in Safari's engine"
  expect "^browser: loaded $tab http://localhost:$port/engine.html\$" "Chromium didn't load the handed-back page"
  for _ in $(seq 100); do
    [ "$(grep -c "^GET chromium localhost:$port/painted " "$out/site.log")" -gt "$painted" ] && break
    sleep 0.1
  done
  [ "$(grep -c "^GET chromium localhost:$port/painted " "$out/site.log")" -gt "$painted" ] ||
    fail "Chromium's handed-back page didn't say it had painted: $(grep "^GET chromium localhost:$port/" "$out/site.log" | tail -2 | tr '\n' ' ')"
  send click $page_point
  expect "^browser: title $tab pressed 1\$" "a click didn't reach Chromium's page"
  send key l cmd
  bar_shown "⌘L over Chromium's page didn't open the command bar"
  send click $page_point
  bar_hidden "a click on Chromium's page didn't close the command bar"
  expect "^browser: title $tab pressed 2\$" \
    "the click that closed the bar didn't reach Chromium's page: $(grep "^browser: title $tab " "$log" | tail -1)"
  in_browser RenderWidgetHostViewCocoa "after a click on Chromium's page closed the command bar"
  send click $page_point
  expect "^browser: title $tab pressed 3\$" \
    "the click after the bar closed didn't reach Chromium's page: $(grep "^browser: title $tab " "$log" | tail -1)"
  go_from_bar "127.0.0.1:$port/engine.html"
  expect "^browser: title $tab engine safari\$" "the site kept for Safari's engine opened in Chromium"
  send click $page_point
  expect "^browser: title $tab pressed 1\$" "a click didn't reach Safari's engine's page"
  send state
  in_browser BrowserCoreWebView "after a click on Safari's engine's page"
  for shortcut in "t new-tab" "l edit-url"; do
    page_shortcut $shortcut
    bar_shown "$shortcut over Safari's engine didn't open the command bar"
    send key escape
    bar_hidden "escape didn't close the command bar over Safari's engine"
    in_browser BrowserCoreWebView "after the command bar over Safari's engine closed"
  done
  send key l cmd
  bar_shown "⌘L over Safari's engine didn't open the command bar"
  send click $page_point
  bar_hidden "a click on Safari's engine's page didn't close the command bar"
  expect "^browser: title $tab pressed 2\$" \
    "the click that closed the bar didn't reach Safari's engine's page: $(grep "^browser: title $tab " "$log" | tail -1)"
  in_browser BrowserCoreWebView "after a click on Safari's engine's page closed the command bar"
  send click $page_point
  expect "^browser: title $tab pressed 3\$" \
    "the click after the bar closed didn't reach Safari's engine's page: $(grep "^browser: title $tab " "$log" | tail -1)"
  send type abc
  expect "^browser: title $tab value abc\$" "typing didn't reach the text field in Safari's engine"
  for shortcut in "a select" "c copy"; do
    letter=${shortcut% *} did=${shortcut#* }
    send key "$letter" cmd
    expect "^browser: title $tab $did abc\$" \
      "⌘$(echo "$letter" | tr a-z A-Z) in Safari's engine's text field didn't $did its text"
    none_since '^browser: command [a-z-]* via page$' ||
      fail "⌘$(echo "$letter" | tr a-z A-Z) in Safari's engine's text field reached the UI"
  done
  send ime on
  send type nihongo
  send key space
  send key return
  expect "^browser: title $tab committed 日本語\$" \
    "a Japanese composition didn't commit into Safari's engine's text field"
  send ime off
  send type x
  expect "^browser: title $tab value 日本語x\$" \
    "return in Safari's engine's text field did more than commit: $(grep "^browser: title $tab " "$log" | tail -1)"
  ../tools/window-screenshot.sh "$pid" "$out/engine-ime.png" || fail "no window to capture"
  if engine_has ../core/platform/mac/system_page.mm; then
    send fullscreen
    expect '^browser: window entered full screen$' "the window didn't go full screen over Safari's engine"
    expect '^browser: toast shown To exit full screen, press ⎋\.' \
      "the window full screen over Safari's engine didn't say how to leave"
    send state
    in_browser BrowserCoreWebView "with the window full screen over Safari's engine"
    send key escape
    first=$step
    send key escape
    expect "^browser: title $tab escape 1\$" \
      "Safari's engine's page didn't get the first of two escapes in full screen" "$first"
    expect '^browser: escape twice leaves full screen$' \
      "a second escape at once over Safari's engine didn't leave full screen: $(since "$first" | grep -e '^browser: \[keys\]' -e "^browser: title $tab " | tr '\n' ' ')" "$first"
    expect '^browser: window left full screen$' "escape twice over Safari's engine didn't take the window out of full screen"
    none_since "^browser: title $tab escape 2\$" "$first" ||
      fail "the second escape that left full screen reached Safari's engine's page too"
  else
    echo "skip: escape twice in full screen over Safari's engine: the engine linked was built without core/platform/mac/system_page.mm as it is here."
  fi
  page_shortcut w close-tab
  expect '^browser: selected [1-9]' "⌘W over Safari's engine showed no tab"
  closed=$tab
  tab=$(grep '^browser: selected ' "$log" | tail -1 | cut -d' ' -f3)
  [ "$tab" != "$closed" ] || fail "⌘W over Safari's engine left its tab shown"
  go_from_bar "127.0.0.1:$port/engine.html"
  expect "^browser: title $tab engine safari\$" "the site kept for Safari's engine opened in Chromium in another tab"
  go_from_bar "127.0.0.1:$port/session?webkit"
  expect "^browser: title $tab session safari sees.* n w item back\$" \
    "Safari's engine's session page didn't see Chromium's cookie and item, or keep its own"
  grep "^browser: title $tab session safari sees " "$log" | tail -1 | grep -qwE "h|hw" &&
    fail "an HttpOnly cookie reached the script in Safari's engine"
  go_from_bar "127.0.0.1:$port/session"
  expect "^browser: loaded $tab http://127.0.0.1:$port/session\$" "the plain session page didn't load"
  expect "^browser: title $tab session safari sees.* n w item back\$" \
    "Safari's engine's plain session page didn't see what the one before stored"
  reader=$tab
  send key t cmd
  bar_shown "⌘T didn't open the command bar"
  send insert "127.0.0.1:$port/engine.html"
  send key return
  expect "^browser: loaded [0-9]* http://127.0.0.1:$port/engine.html\$" "⌘T to the site kept for Safari's engine loaded nothing"
  opened=$(sed -n "s|^browser: loaded \([0-9]*\) http://127.0.0.1:$port/engine.html\$|\1|p" "$log" | tail -1)
  [ "$opened" != "$tab" ] || fail "⌘T to the site loaded it in the tab shown"
  expect "^browser: title $opened engine safari\$" \
    "⌘T to the site kept for Safari's engine opened it in Chromium: $(grep "^browser: title $opened " "$log" | tail -1)"
  expect "$copied" "the new tab didn't take the site's session into Safari's engine"
  tab=$opened
  private_session_page() {
    resting_key t "private window"
    send insert "127.0.0.1:$port/session$1"
    send key return
    expect "^browser: loaded [0-9]* http://127.0.0.1:$port/session$1\$" \
      "the private window didn't load the session page"
    private_tab=$(sed -n "s|^browser: loaded \([0-9]*\) http://127.0.0.1:$port/session$1\$|\1|p" \
      "$log" | tail -1)
    expect "^browser: window $2 shows $private_tab\$" "the private window didn't show the session page"
  }
  send key n cmd shift
  expect '^browser: private window opened [0-9]* profile [0-9]*$' "⇧⌘N didn't open a private window"
  private=$(grep '^browser: private window opened ' "$log" | tail -1 | cut -d' ' -f5)
  new_window_bar
  send window 2
  private_session_page "?private" "$private"
  expect "^browser: copied 0 cookies and 0 storage items for 127.0.0.1 into the system's engine\$" \
    "the private tab didn't start Safari's engine from the private session, which has none of the site's"
  expect "^browser: title $private_tab session safari sees p mine\$" \
    "the private window's page didn't store its cookie and item in Safari's engine: $(grep "^browser: title $private_tab " "$log" | tail -1)"
  send window 1
  go_from_bar "127.0.0.1:$port/session"
  expect "^browser: title $tab session safari sees " "the regular window's session page didn't load in Safari's engine"
  grep "^browser: title $tab session safari sees " "$log" | tail -1 | grep -qwE "p|mine" &&
    fail "the regular window's Safari's engine saw what the private window's page stored"
  send window 2
  send key w cmd shift
  expect "^browser: window closed $private\$" "⇧⌘W didn't close the private window"
  await '^browser: private session ended [0-9]*$' ||
    fail "the private window's closing didn't end its session"
  send window 1
  send key n cmd shift
  expect '^browser: private window opened [0-9]* profile [0-9]*$' "⇧⌘N didn't open a private window again"
  private=$(grep '^browser: private window opened ' "$log" | tail -1 | cut -d' ' -f5)
  new_window_bar
  send window 3
  private_session_page "" "$private"
  expect "^browser: title $private_tab session safari sees none\$" \
    "the next private window's Safari's engine saw the ended session's values, or the regular window's: $(grep "^browser: title $private_tab " "$log" | tail -1)"
  send key w cmd shift
  expect "^browser: window closed $private\$" "⇧⌘W didn't close the next private window"
  send window 1
  go_from_bar "127.0.0.1:$port/engine.html"
  expect "^browser: title $tab engine safari\$" "the site's engine page left Safari's engine"
  away
  send move $sidebar_point
  expect '^browser: sidebar tools shown$' "the URL field's buttons didn't fade in"
  send click $site_controls_point
  expect "^browser: site controls http://127.0.0.1:$port: .*; Safari's engine on\$" \
    "the Site Controls didn't list Safari's engine"
  expect '^browser: site controls settled$' "the Site Controls didn't open in Safari's engine"
  ../tools/window-screenshot.sh "$pid" "$out/site-controls-engine.png" || fail "no window to capture"
  click_placed post "switch Safari's engine"
  expect "^browser: menu shown On (checked), Off\$" "Safari's engine's switch didn't offer On and Off"
  send choose Off
  expect "^browser: site controls set Safari's engine Off\$" "Off in the menu didn't run"
  expect "^browser: copied [0-9]* cookies and [0-9]* storage items for 127.0.0.1 back to Chromium\$" \
    "Off didn't copy the site's session back to Chromium"
  expect "^browser: copied [1-9][0-9]* cookies and [1-9][0-9]* storage items for 127.0.0.1 back to Chromium\$" \
    "Off copied none of the site's cookies or items back to Chromium: $(grep '^browser: system store has ' "$log" | tail -1)"
  expect "^browser: title $reader session chromium sees.* w item back\$" \
    "Chromium didn't get the cookie and the item Safari's engine's page stored: $(grep "^browser: title $reader " "$log" | tail -1)"
  served "^GET chromium 127.0.0.1:$port/session cookie .*hw=$port.*w=$port" \
    "Chromium's request didn't carry the HttpOnly cookie Safari's engine's server set"
  expect "^browser: title $tab engine chromium\$" "Off didn't show the page in Chromium"
  if none_since '^browser: site controls hidden$'; then
    send key escape
    expect '^browser: site controls hidden$' "escape didn't close the Site Controls"
  fi
  go_from_bar "127.0.0.1:$port/engine.html"
  expect "^browser: title $tab engine chromium\$" "the site turned off went to Safari's engine again"
  go_from_bar "127.0.0.1:$port/session"
  expect "^browser: title $tab session chromium sees.* w item back\$" \
    "Chromium didn't get the cookie and the item Safari's engine's page stored"
  grep "^browser: title $tab session chromium sees " "$log" | tail -1 | grep -qwE "h|hw" &&
    fail "an HttpOnly cookie reached the script in Chromium"
  served "^GET chromium 127.0.0.1:$port/session cookie .*hw=$port.*w=$port" \
    "Chromium's request didn't carry the HttpOnly cookie Safari's engine's server set"
  grep -q "^GET chromium 127.0.0.1:$port/session?webkit " "$out/site.log" &&
    fail "Chromium loaded the page that sets Safari's engine's session, so the copy back went untested"
  go_from_bar "127.0.0.1:$port/engine.html"
  expect "^browser: title $tab engine chromium\$" "the site turned off went to Safari's engine again"
  away
  send move $sidebar_point
  expect '^browser: sidebar tools shown$' "the URL field's buttons didn't fade in"
  send click $site_controls_point
  expect "^browser: site controls http://127.0.0.1:$port: .*; Safari's engine off\$" \
    "the Site Controls didn't offer Safari's engine for the site turned off"
  expect '^browser: site controls settled$' "the Site Controls didn't open at the site turned off"
  click_placed post "switch Safari's engine"
  expect "^browser: menu shown On, Off (checked)\$" "Safari's engine's switch didn't offer On after Off"
  send choose On
  expect "^browser: site controls set Safari's engine On\$" "On in the menu didn't run"
  expect "^browser: system engine $tab on\$" "On didn't turn Safari's engine on for the site turned off"
  expect "^browser: title $tab engine safari\$" "On didn't show the site turned off in Safari's engine"
  if none_since '^browser: site controls hidden$'; then
    send key escape
    expect '^browser: site controls hidden$' "escape didn't close the Site Controls"
  fi
  go_from_bar "localhost:$port/index.html"
  expect "^browser: loaded $tab http://localhost:$port/index.html\$" "localhost didn't load again"
else
  drm_done="Safari"
  expect "^browser: open in safari http://127.0.0.1:$port/drm.html\$" \
    "the note's button didn't open the page in Safari"
  none_since "^browser: page $tab needs nothing\$" || fail "the button took the note away"
  go_from_bar "localhost:$port/index.html"
  expect "^browser: loaded $tab http://localhost:$port/index.html\$" "localhost didn't load again"
  expect "^browser: page $tab needs nothing\$" "the note stayed at another site"
fi
mark=$(wc -l < "$log")
go_from_bar "localhost:$port/drm.html"
asked "after Safari's engine's steps"
away
send move $sidebar_point
expect '^browser: sidebar tools shown$' "the URL field's buttons didn't fade in"
send click $site_controls_point
expect "$controls" "the Site Controls didn't list the closed site"
expect '^browser: site controls settled$' "the Site Controls didn't open at the closed site"
if [ "$drm_done" = "Safari's engine" ]; then
  grep "$controls" "$log" | tail -1 | grep -q "; Safari's engine off\$" ||
    fail "the Site Controls didn't offer Safari's engine for the closed site: $(grep "$controls" "$log" | tail -1)"
  ../tools/window-screenshot.sh "$pid" "$out/site-controls-offered.png" || fail "no window to capture"
  click_placed post "switch Safari's engine"
  expect "^browser: menu shown On, Off (checked)\$" "Safari's engine's switch didn't offer On"
  send choose On
  expect "^browser: site controls set Safari's engine On\$" "On in the menu didn't run"
  expect "^browser: system engine $tab on\$" "On didn't show the page in Safari's engine"
  expect_late "^browser: title $tab drm asked\$" "Safari's engine didn't load the closed site's page"
else
  grep "$controls" "$log" | tail -1 | grep -q "Safari's engine" &&
    fail "the Site Controls offered Safari's engine where the note's button opens Safari"
fi
if none_since '^browser: site controls hidden$'; then
  send key escape
  expect '^browser: site controls hidden$' "escape didn't close the Site Controls"
fi
long_path="notes.txt?$(printf 'a%.0s' $(seq 110))"
printf '%s' "<title>long link</title><a href=\"${site}$long_path\" style=\"position:fixed;left:100px;top:100px;width:200px;height:40px\"></a>" \
  > "$out/site/long-link.html"
send key t cmd
bar_shown "⌘T didn't open the command bar"
long_file=$(native_path "$PWD/$out/site/long-link.html" | sed 's|\\|/|g')
case "$long_file" in /*) ;; *) long_file="/$long_file" ;; esac
send type "file://$long_file"
send key return
bar_hidden "going to the long link's page didn't close the command bar"
expect '^browser: title [0-9]* long link$' "the page with the long link didn't load"
send move $link_point
expect "^browser: link target ${site}$long_path\$" "the pointer on the long link reported no address"
expect '^browser: link target plate ' "the long link's address didn't show in a plate"
cut=$(sed -n 's/^browser: link target plate //p' "$log" | tail -1)
case "$cut" in *…*) ;; *) fail "the long link's first plate wasn't cut: $cut" ;; esac
expect '^browser: link target whole ' "resting on the long link didn't show its whole address"
whole=$(sed -n 's/^browser: link target whole //p' "$log" | tail -1)
[ "${whole% *}" = "${site}$long_path" ] || fail "the whole address shown was ${whole% *}"
../tools/window-screenshot.sh "$pid" "$out/link-target-whole.png" || fail "no window to capture"
send move $page_point
expect '^browser: link target hidden$' "the whole address stayed after the pointer left the link"
exec 3>&-
quit
log="$out/clear-delete.log"
cdp_log="$out/clear-cdp.log"
step=0
scratch=$(mktemp -d)
start_with_cdp "$site" "$profile_dir" ""
await_load
visited="localhost:$port/drm"
history_suggested() {
  send key t cmd
  bar_shown "⌘T didn't open the command bar"
  send type "$visited"
  expect_late "^browser: command bar suggestions \"$visited\" in " \
    "the command bar suggested nothing for $visited"
  suggested=$(grep "^browser: command bar suggestions \"$visited\" in " "$log" | tail -1)
  send key escape
  bar_hidden "escape didn't close the command bar"
  echo "$suggested" | grep -q "localhost:$port/drm.html[^,]* removable"
}
history_suggested || fail "the command bar didn't suggest $visited from history: $suggested"
focused() {
  if ! kill -0 "$helper" 2>/dev/null; then
    echo "no DevTools client, as it exited: $(tail -1 "$cdp_log")"
    return
  fi
  asked=$(grep -c '^cdp: focus ' "$cdp_log" || true)
  echo "focus chrome://settings/" >&5
  for _ in $(seq 50); do
    [ "$(grep -c '^cdp: focus ' "$cdp_log" || true)" -gt "$asked" ] && break
    sleep 0.1
  done
  if [ "$(grep -c '^cdp: focus ' "$cdp_log" || true)" -le "$asked" ]; then
    echo "no answer from the DevTools client in 5 s: $(tail -1 "$cdp_log")"
    return
  fi
  grep '^cdp: focus ' "$cdp_log" | tail -1 | cut -d' ' -f3-
}
open_clear_browsing_data() {
  bar_command clear-browsing-data "Clear Browsing Data" "clear browsing"
  expect_late '^browser: loaded [0-9]* chrome://settings/clearBrowserData$' \
    "Clear Browsing Data didn't open Clear browsing data: $(grep '^browser: loaded' "$log" | tail -1)"
  for _ in $(seq 100); do
    [ "$(focused)" = Cancel ] && break
    sleep 0.1
  done
  if [ "$(focused)" != Cancel ]; then
    send front
    fail "Clear browsing data's dialog didn't give its Cancel the keyboard: $(focused); active $active, $(grep '^browser: front ' "$log" | tail -1), $(grep '^browser: switch let the page it left go ' "$log" | tail -1)"
  fi
}
open_clear_browsing_data
send key space
history_suggested ||
  fail "after Cancel in Clear browsing data, the command bar didn't suggest $visited: $suggested"
open_clear_browsing_data
send key tab
send key space
for _ in $(seq 20); do
  history_suggested || break
done
history_suggested && fail "Delete in Clear browsing data left $visited in the history: $suggested"
../tools/window-screenshot.sh "$pid" "$out/clear-browsing-data-deleted.png" || fail "no window to capture"
if [ "$(uname)" = Darwin ] && [ "$(sw_vers -productVersion | cut -d. -f1)" -ge 14 ]; then
  tab=$(grep '^browser: loaded [0-9]* chrome://settings/clearBrowserData$' "$log" | tail -1 | cut -d' ' -f3)
  go_from_bar "localhost:$port/drm.html"
  expect "^browser: page $tab needs com.widevine.alpha\$" \
    "after Delete for all time, localhost's page asking for Widevine brought no note"
  expect "^browser: drm note $tab at " "Delete for all time left localhost's note closed"
  go_from_bar "127.0.0.1:$port/drm.html"
  expect "^browser: page $tab needs com.widevine.alpha\$" \
    "after Delete for all time, 127.0.0.1 opened in Safari's engine: $(engine_sites)"
  note_drawn || fail "127.0.0.1's note wasn't drawn after Delete"
  read -r nx ny nw nh <<EOF
$(grep "^browser: drm note $tab at " "$log" | tail -1 | cut -d' ' -f6-)
EOF
  send click $((nx + nw / 2)) $((ny + nh - 26))
  expect "^browser: system engine $tab on\$" "the note's button didn't show the page in Safari's engine after Delete"
  go_from_bar "127.0.0.1:$port/session"
  expect "^browser: title $tab session safari sees none\$" \
    "Delete for all time left 127.0.0.1's session in Safari's engine: $(grep "^browser: title $tab session " "$log" | tail -1)"
  served "^GET safari 127.0.0.1:$port/session cookie none\$" \
    "Safari's engine's request after Delete for all time carried a cookie" "^GET safari 127.0.0.1:$port/session "
fi
send key w cmd
quit
exec 5>&-
rm -rf "$scratch"
if [ "$drm_done" = "Safari's engine" ]; then
  forget_engine_sites
  log="$out/clear-press.log"
  step=0
  rm -f "$saved"
  BROWSER_DRIVE=1 BROWSER_URL="http://localhost:$port/drm-press.html" "$browser" < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await_load
  await '^browser: title [0-9]* press ready$' || fail "the page whose button asks for Widevine didn't say it had painted"
  tab=$(sed -n 's/^browser: title \([0-9]*\) press ready$/\1/p' "$log" | head -1)
  grep -q "^browser: page $tab needs com" "$log" && fail "the page whose button asks for Widevine asked before the click"
  send click $page_point
  expect_late "^browser: tab $tab moved to the system's engine on the user's press\$" \
    "a click on the button that asks for Widevine didn't move its tab to Safari's engine"
  expect "^browser: copied [0-9]* cookies and [0-9]* storage items for localhost into the system's engine\$" \
    "the tab moved on the click isn't in Safari's engine"
  expect "^browser: page $tab needs moved" "the note didn't say the tab moved to Safari's engine"
  expect "^browser: title $tab press ready\$" "the page moved to Safari's engine didn't say it had painted there"
  ../tools/window-screenshot.sh "$pid" "$out/drm-moved.png" || fail "no window to capture"
  exec 3>&-
  quit
fi
listed_prefs="$profile_dir/Default/Preferences"
forget_engine_sites
listed_launch() {
  log="$out/clear-listed-$1.log"
  step=0
  rm -f "$saved"
  BROWSER_DRIVE=1 BROWSER_STREAMING_TEST_HOST=127.0.0.1 BROWSER_URL="http://127.0.0.1:$port/engine.html" \
    "$browser" < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await_load
  await '^browser: title [0-9]* engine ' || fail "the listed host's page didn't load $2"
  tab=$(sed -n 's/^browser: title \([0-9]*\) engine .*/\1/p' "$log" | head -1)
}
listed_controls() {
  away
  send move $sidebar_point
  expect '^browser: sidebar tools shown$' "the URL field's buttons didn't fade in"
  send click $site_controls_point
  expect "^browser: site controls http://127.0.0.1:$port: .*; Safari's engine $1\$" \
    "the Site Controls didn't list the listed host's Safari's engine $1: $(grep '^browser: site controls http' "$log" | tail -1)"
  expect '^browser: site controls settled$' "the Site Controls didn't open at the listed host"
  ../tools/window-screenshot.sh "$pid" "$out/site-controls-listed-$1.png" || fail "no window to capture"
  click_placed post "switch Safari's engine"
  expect "^browser: menu shown $3\$" "Safari's engine's switch didn't offer On and Off"
  send choose "$2"
  expect "^browser: site controls set Safari's engine $2\$" "$2 in the menu didn't run"
}
listed_closed() {
  if none_since '^browser: site controls hidden$'; then
    send key escape
    expect '^browser: site controls hidden$' "escape didn't close the Site Controls"
  fi
}
if [ "$drm_done" = "Safari's engine" ]; then
  listed_launch on "on its first load"
  grep -q '^browser: title [0-9]* engine chromium$' "$log" &&
    fail "the listed host's first page loaded in Chromium before Safari's engine"
  await "^browser: title $tab engine safari\$" ||
    fail "the listed host's first page didn't open in Safari's engine: $(grep "^browser: title $tab " "$log" | tail -1)"
  grep -q '^browser: system engine loaded for ' "$log" || fail "Safari's engine's page didn't say WebKit loaded"
  ../tools/window-screenshot.sh "$pid" "$out/listed.png" || fail "no window to capture"
  send key n cmd shift
  expect '^browser: private window opened [0-9]* profile [0-9]*$' "⇧⌘N didn't open a private window"
  private=$(grep '^browser: private window opened ' "$log" | tail -1 | cut -d' ' -f5)
  new_window_bar
  send window 2
  resting_key t "private window"
  send insert "127.0.0.1:$port/engine.html?private"
  send key return
  expect "^browser: loaded [0-9]* http://127.0.0.1:$port/engine.html?private\$" \
    "the private window didn't load the listed host's page"
  private_tab=$(sed -n "s|^browser: loaded \([0-9]*\) http://127.0.0.1:$port/engine.html?private\$|\1|p" \
    "$log" | tail -1)
  expect "^browser: title $private_tab engine safari\$" \
    "the listed host opened in Chromium in a private window: $(grep "^browser: title $private_tab " "$log" | tail -1)"
  send key w cmd shift
  expect "^browser: window closed $private\$" "⇧⌘W didn't close the private window"
  send window 1
  listed_controls on Off "On (checked), Off"
  expect "^browser: title $tab engine chromium\$" "Off didn't show the listed host's page in Chromium"
  listed_closed
  send key r cmd
  expect "^browser: loaded $tab http://127.0.0.1:$port/engine.html\$" "⌘R didn't reload the listed host's page"
  expect "^browser: title $tab engine chromium\$" "the listed host turned off went to Safari's engine on a reload"
  send key t cmd
  bar_shown "⌘T didn't open the command bar"
  send insert "127.0.0.1:$port/engine.html?new"
  send key return
  expect "^browser: loaded [0-9]* http://127.0.0.1:$port/engine.html?new\$" "⌘T to the listed host loaded nothing"
  opened=$(sed -n "s|^browser: loaded \([0-9]*\) http://127.0.0.1:$port/engine.html?new\$|\1|p" "$log" | tail -1)
  [ "$opened" != "$tab" ] || fail "⌘T to the listed host loaded it in the tab shown"
  expect "^browser: title $opened engine chromium\$" "the listed host turned off went to Safari's engine in a new tab"
  tab=$opened
  go_from_bar "localhost:$port/index.html"
  expect "^browser: loaded $tab http://localhost:$port/index.html\$" "localhost didn't load"
  go_from_bar "127.0.0.1:$port/engine.html"
  expect "^browser: title $tab engine chromium\$" \
    "the listed host turned off went to Safari's engine after another site and back"
  exec 3>&-
  quit
  listed_launch off "after a relaunch"
  await "^browser: title $tab engine chromium\$" ||
    fail "the listed host turned off went to Safari's engine after a relaunch"
  listed_controls off On "On, Off (checked)"
  expect "^browser: system engine $tab on\$" "On didn't show the listed host's page in Safari's engine"
  expect "^browser: title $tab engine safari\$" "On didn't load the listed host's page in Safari's engine"
  listed_closed
  go_from_bar "127.0.0.1:$port/engine.html?again"
  expect "^browser: title $tab engine safari\$" "the listed host turned on again left Safari's engine"
  exec 3>&-
  quit
  python3 -I -c '
import json, sys
engine = json.load(open(sys.argv[1], encoding="utf-8")).get("browser_core", {}).get("system_engine", {})
for kind in ("sites", "listed_off"):
    if "127.0.0.1" in engine.get(kind, []):
        sys.exit(f"the profile has the listed host in its {kind}")
' "$listed_prefs" || fail "On didn't leave the listed host as listed"
  store_dir="$PWD/$out/clear-store"
  rm -rf "$store_dir"
  mkdir -p "$store_dir/Default"
  store_launch() {
    rm -f "$store_dir/Spaces.json"
    log="$out/clear-store-$2.log"
    step=0
    BROWSER_DRIVE=1 BROWSER_PROFILE_DIR="$store_dir" BROWSER_STREAMING_TEST_HOST=127.0.0.1 \
      BROWSER_URL="http://${3:-127.0.0.1}:$port/session$1" "$browser" < "$out/drive" > "$log" 2>&1 &
    pid=$!
    exec 3> "$out/drive"
    await_load
  }
  store_launch '?webkit' before
  await '^browser: title [0-9]* session safari sees w back$' ||
    fail "the session page didn't keep its cookie and item in Safari's engine: $(grep '^browser: title [0-9]* session' "$log" | tail -1)"
  exec 3>&-
  quit
  rm -rf "$store_dir/Default"
  store_launch '?after' after
  await '^browser: title [0-9]* session safari sees none$' ||
    fail "a profile made where one was removed by hand saw its Safari's engine session: $(grep '^browser: title [0-9]* session' "$log" | tail -1)"
  served "^GET safari 127.0.0.1:$port/session?after cookie none\$" \
    "a profile made where one was removed by hand sent its Safari's engine cookies" \
    "^GET safari 127.0.0.1:$port/session?after "
  await '^browser: system store deleted$' ||
    fail "the launch after a profile's folder was removed by hand didn't delete its store: $(grep '^browser: system store' "$log" | tail -1)"
  exec 3>&-
  quit
  rm -rf "$store_dir"
  store_dir="$(cd "$out" && pwd -P)/clear-old-store"
  rm -rf "$store_dir"
  mkdir -p "$store_dir/Default"
  old_id() {
    python3 -I -c '
import hashlib, sys, uuid
digest = bytearray(hashlib.sha1(b"ilo system store " + sys.argv[1].encode()).digest())
digest[6] = (digest[6] & 0x0f) | 0x50
digest[8] = (digest[8] & 0x3f) | 0x80
print(uuid.UUID(bytes=bytes(digest[:16])))
' "$store_dir/$1"
  }
  old_store_prefs() {
    python3 -I -c '
import json, os, sys
folder, store, unswept = sys.argv[1], sys.argv[2], sys.argv[3] == "unswept"
def edit(path, change):
    prefs = json.load(open(path, encoding="utf-8")) if os.path.exists(path) else {}
    change(prefs)
    json.dump(prefs, open(path, "w", encoding="utf-8"))
def named(prefs):
    engine = prefs.setdefault("browser_core", {}).setdefault("system_engine", {})
    if store:
        engine["store"] = store
    else:
        engine.pop("store", None)
def listed(state):
    engine = state.setdefault("browser_core", {}).setdefault("system_engine", {})
    engine.pop("given_stores", None)
    if unswept:
        engine.pop("old_stores_swept", None)
        state.setdefault("profile", {})["profiles_created"] = 2
edit(os.path.join(folder, "Default", "Preferences"), named)
if os.path.exists(os.path.join(folder, "Local State")):
    edit(os.path.join(folder, "Local State"), listed)
' "$store_dir" "$1" "${2:-}"
  }
  old_stores_marked() {
    python3 -I -c '
import json, sys
state = json.load(open(sys.argv[1], encoding="utf-8"))
sys.exit(0 if state.get("browser_core", {}).get("system_engine", {}).get("old_stores_swept") else 1)
' "$store_dir/Local State"
  }
  gone_store=$(old_id "Profile 1")
  kept_store=$(old_id Default)
  old_store_prefs "$gone_store"
  store_launch '?webkit' old-first
  await '^browser: title [0-9]* session safari sees w back$' ||
    fail "the session page didn't keep its cookie and item in the store of Profile 1's path: $(grep '^browser: title [0-9]* session' "$log" | tail -1)"
  exec 3>&-
  quit
  ! grep -q '^browser: old system stores swept$' "$log" ||
    fail "a data folder's first launch swept old stores, which a folder set aside and put back would lose"
  old_stores_marked || fail "a data folder's first launch didn't mark it as having no old stores"
  old_store_prefs "$kept_store"
  store_launch '?webkit' old-kept
  await '^browser: title [0-9]* session safari sees w back$' ||
    fail "the session page didn't keep its cookie and item in the store of Default's path: $(grep '^browser: title [0-9]* session' "$log" | tail -1)"
  exec 3>&-
  quit
  grep -q '^browser: quit: system stores written at [0-9]* ms$' "$log" ||
    fail "the quit didn't have Safari's engine write its stores: $(grep '^browser: quit: system stores' "$log" | tail -1)"
  old_store_prefs '' unswept
  store_launch '' old-swept localhost
  await '^browser: old system stores swept$' ||
    fail "the launch after an old version's didn't sweep its stores: $(grep 'system store' "$log" | tail -3)"
  grep -q "^browser: system engine loaded for listing the profiles' stores" "$log" ||
    fail "the sweep wasn't the launch's first call into Safari's engine: $(grep '^browser: system engine loaded for ' "$log" | head -1)"
  deleted=$(grep -c '^browser: system store deleted$' "$log" || true)
  [ "$deleted" = 1 ] ||
    fail "the sweep deleted $deleted stores, not the one of Profile 1's path alone: $(grep '^browser: system store' "$log" | tail -3)"
  exec 3>&-
  quit
  ! grep -q '^browser: quit: system stores' "$log" ||
    fail "a quit with no store made waited for Safari's engine: $(grep '^browser: quit: system stores' "$log")"
  old_stores_marked || fail "the sweep didn't mark the folder swept"
  old_store_prefs "$kept_store"
  store_launch '' old-kept-after
  await '^browser: title [0-9]* session safari sees w back$' ||
    fail "the sweep deleted the store of Default's path, whose folder is there: $(grep '^browser: title [0-9]* session' "$log" | tail -1)"
  exec 3>&-
  quit
  old_store_prefs "$gone_store"
  store_launch '' old-gone-after
  await '^browser: title [0-9]* session safari sees none$' ||
    fail "the store of Profile 1's path, which has no folder, kept its session after the sweep: $(grep '^browser: title [0-9]* session' "$log" | tail -1)"
  exec 3>&-
  quit
  old_store_prefs '' unswept
  store_launch '' old-quit localhost
  await '^browser: title [0-9]* session chromium sees ' ||
    fail "the session page didn't show: $(grep '^browser: title [0-9]* session' "$log" | tail -1)"
  exec 3>&-
  quit
  ! sed -n '/^browser: terminating, /,$p' "$log" |
    grep -q "^browser: system engine loaded for listing the profiles' stores\|^browser: old system stores swept\$" ||
    fail "the sweep started or ended after the quit: $(sed -n '/^browser: terminating, /,$p' "$log" | grep 'system' | head -2)"
  rm -rf "$store_dir"
  store_dir="$PWD/$out/clear-saved"
  rm -rf "$store_dir"
  mkdir -p "$store_dir/Default"
  store_launch '?webkit' saved
  await "^browser: loaded [0-9]* http://127.0.0.1:$port/session?webkit\$" ||
    fail "the session page didn't load in Safari's engine: $(grep '^browser: loaded ' "$log" | tail -1)"
  go_from_bar "127.0.0.1:$port/session?moved"
  expect "^browser: loaded [0-9]* http://127.0.0.1:$port/session?moved\$" \
    "going to another page of the site in place didn't load it"
  exec 3>&-
  quit
  log="$out/clear-store-saved-after.log"
  step=0
  BROWSER_DRIVE=1 BROWSER_PROFILE_DIR="$store_dir" BROWSER_STREAMING_TEST_HOST=127.0.0.1 \
    "$browser" < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await "^browser: loaded [0-9]* http://127.0.0.1:$port/session" ||
    fail "the relaunch didn't bring the tab in Safari's engine back"
  grep -q "^browser: loaded [0-9]* http://127.0.0.1:$port/session?moved\$" "$log" ||
    fail "the tab in Safari's engine came back at the page that took it there, not the one it was on: $(grep '^browser: loaded ' "$log" | head -1)"
  exec 3>&-
  quit
  rm -rf "$store_dir"
fi
forget_engine_sites
echo "ok: the pointer on a link shows its address in a plate that goes when the pointer leaves it, and a long one's whole after 1.5 s, Clear Cache and Refresh from the View menu fetches the page's script again, keeping its cookie, and Clear Cookies and Refresh from the command bar deletes its cookie, keeping the cached script. Clear browsing data's Cancel keeps the history and Delete, with Browsing history ticked, empties the history the command bar suggests from, and the browser stays up after each. ⇧⌘C and ⌥⇧⌘C from the page and the UI copy the tab's URL and a Markdown link to it, without its tracking parameters, and ⇧⌘C's toast says Copied Current URL, with the capture toast's Share where there's a share sheet, which shares the page from either. ⌥⌘V from the UI and the page and the command bar's Paste URL as New Tab open the link copied in a new tab at the top of Today, and a Markdown link copied nothing. The sidebar shows the URL field's button only while the pointer is over it, and the button copies the URL. ⇧⌘K from the page and the UI, and Clear on the New Tab line, close the Today tabs but the one shown, with no toast, and ⌘Z from the page and the UI brings them back in place, unloaded, but not from the page's text field, where it undoes typing. With only the tab shown left, Clear closes that tab too, and ⌘Z brings it back, shown. ⇧⌘T from the page and the UI reopens the tab closed last, where it was, with its history, muted if it was and with its icon, and ⌘Z brings back only the tabs ⇧⌘T didn't. A right-click on a row shows its tab's menu, Arc's for a Today tab: Duplicate copies the tab with its history and icon under it, Archive Tabs Below closes the Today tabs under it without showing them, and Unpin Tab unpins. ⌘W archives a Today tab, and ⇧⌘L, Window › Open Library… and the footer's button open the Library, which pushes the page right at its width; History lists the pages visited among the closed tabs, a row under the pointer shows its trash, and a click on a visited page's row opens it in Peek, which Esc closes, leaving the Library; a click on an archived tab reopens it at the top of Today with its history and closes the Library, a right-click on one shows its menu, whose Copy URL copies its URL and Delete from Archive takes it out; and Clear Archive, from a right-click on the Archived Tabs section and the Archive menu, empties it at once, ⌘Z bringing its tabs back, and the section's is dimmed once it's empty. A page's question about a permission shows under the URL field while its tab is shown, and brings a hidden sidebar out until it's answered: × dismisses it, Block refuses the site now and later, and Allow grants. The URL field's Site Controls button and the command bar's Site Controls list the site's permissions as Chrome does; Block there sticks and refuses the site, Reset permissions has it ask again, Share shares the page, as File › Share… does where there's a share sheet, the lock does nothing without a certificate, the … menu lists Arc's items and opens the site's settings, and the button, escape and a click outside close them. A page that asks for Widevine brings a note under the URL field, while one that asks for ClearKey brings none. Its button used $drm_done: Safari's engine shows the page in the tab with the site's cookies, HttpOnly too, and localStorage from Chromium there before its first request and script, keeps the site for it until the Site Controls turn it off, which brings the cookies and the item its page stored back to Chromium, gives another site back to Chromium, keeps a link whose redirects pass through another site and come back, and gives back one whose redirects end there, opens a new tab from ⌘T at the site there, gives a private window's tab there a session of its own, which the regular window doesn't see and which ends with the window, and with its page focused ⌘T, ⌘L and ⌘W reach the UI, the click that closes the command bar reaches the page, as it does Chromium's, and in its text field ⌘A and ⌘C stay with the page and a Japanese composition commits; Safari opens the page there, leaving the note until the tab is at another site. The note's × closes it for the site, which leaves it closed after a reload, in another tab and after another site and back, while another site's note still shows; from macOS 14 the Site Controls offer Safari's engine for the site instead, and On shows the page there, as they do for a site turned off. From macOS 14 a page that asks for Widevine on the user's click moves to Safari's engine by itself, and its note says so. From macOS 14 a listed streaming service opens in Safari's engine on its first load, without Chromium's first, in a private window too; the Site Controls show it on, and Off shows it in Chromium after a reload, in a new tab, after another site and back and after a relaunch, where On brings it back without keeping it as the user's, and a profile made where one's folder was removed by hand starts with an empty session there, the old store deleted, as is once a store an old version gave a profile that's gone, keeping one whose profile's folder is there, but never on a data folder's first launch, which marks it however short, nor once the user has quit, and a tab there comes back after a quit at the page it was on. ⇧⌘Z redoes Clear, and Archive Tabs Below offers Undo, which brings back its tabs in place and shows the one that was shown, and ⇧⌘Z closes them again. Windows: $out/link-target.png, $out/link-target-whole.png, $out/clear-site.png, $out/url-toast.png, $out/pasted-url.png, $out/sidebar-hovered.png, $out/row-hovered.png, $out/sidebar-away.png, $out/clear.png, $out/clear-last.png, $out/clear-last-undone.png, $out/reopen.png, $out/tab-menu.png, $out/library.png, $out/history-hover-closed.png, $out/history-hover-visited.png, $out/history-peek-visited.png, $out/archived-menu.png, $out/archive-section-menu.png, $out/library-empty.png, $out/question.png, $out/question-reveal.png, $out/site-controls.png, $out/site-controls-blocked.png, $out/drm-note.png, and from macOS 14 $out/drm-engine.png, $out/drm-moved.png, $out/engine-ime.png, $out/site-controls-engine.png, $out/site-controls-offered.png, $out/listed.png, $out/site-controls-listed-on.png and $out/site-controls-listed-off.png"
