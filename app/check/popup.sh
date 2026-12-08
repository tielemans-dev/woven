# check.sh runs this at 50.

serve
page='data:text/html,<title>loading</title>
<a href="'"http://localhost:$port/two.html"'" style="font:24px system-ui">a link</a>
<div id="opens" style="position:absolute;left:0;top:100px;width:200px;height:60px">a window</div>
<textarea id="field" style="position:absolute;left:0;top:200px;width:300px;height:60px">teh note</textarea>
<a href="'"http://localhost:$port/popup-file.bin"'" style="position:absolute;left:0;top:300px;width:200px;height:60px">a file</a>
<script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
// A window the page can reach, behind with ⌘ held.
document.getElementById("opens").onclick = () => open("'"http://localhost:$port/one.html"'");
// The text of the field as the title, for the check to read what typing did to it.
document.getElementById("field").oninput = e => document.title = e.target.value;
// A popup needs a user gesture, which a key press is.
addEventListener("keydown", e =>
  e.key == "p" && !e.'"$cmd_key"' && open("'"http://localhost:$port/one.html"'", "", "popup,width=400,height=300"));
addEventListener("keydown", e =>
  e.key == "f" && !e.'"$cmd_key"' && document.documentElement.requestFullscreen());
</script>'
printf 'popup\n' > "$out/site/popup-file.bin"
log="$out/popup.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_DRIVE=1 BROWSER_URL="$page" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the popup test page didn't draw"
opener=$(grep -m1 '^browser: today [0-9]' "$log" | cut -d' ' -f3)
open_from_bar "http://localhost:$port/three.html"
other=$tab
send drag $(row 0) 100 330
expect "^browser: dragged $other to today 1\$" "a drag of the top row to the bottom didn't move it"
expect "^browser: today $opener $other\$" \
  "the dragged tab didn't go under the page: $(grep '^browser: today' "$log" | tail -1)"
switch "1 cmd" "$opener"
send click $page_point
send key p
expect '^browser: tab [0-9]* opened by [0-9]* in the foreground$' "the page's popup didn't open as a tab"
popup=$(grep '^browser: tab [0-9]* opened by' "$log" | cut -d' ' -f3)
expect "^browser: today $opener $popup $other\$" "the popup's tab didn't go under the page: $(grep '^browser: today' "$log" | tail -1)"
expect "^browser: loaded [0-9]* http://localhost:$port/one.html\$" "the popup's page didn't load in its tab"
check_layout "with the popup's tab"
../tools/window-screenshot.sh "$pid" "$out/popup.png" || fail "no window to capture"
if windows || [ "$(uname)" = Linux ]; then
  in_tab='Open in new tab'
  link_items="Peek link, Open in split view, $in_tab, Copy link address, Open link in new window, "
  link_items="${link_items}Open link in private window, Save link as…"
else
  in_tab='Open in New Tab'
  link_items="Peek Link, Open in Split View, $in_tab, Copy Link Address, Open Link in New Window, "
  link_items="${link_items}Open Link in Private Window, Save Link As…"
fi
send key 1 cmd
expect "^browser: selected $opener in " "⌘1 didn't show the page again"
post rightclick 250 30
expect "^browser: page menu $opener at 250,30\$" \
  "the page's menu isn't at the click: $(grep '^browser: page menu' "$log" | tail -1)"
expect "^browser: menu shown $link_items, " \
  "a right-click on the page's link didn't show the link's menu"
menu=$(grep '^browser: menu shown' "$log" | tail -1 | cut -d' ' -f4-)
case "$menu" in
*"Link Text"* | *"link text"* | *"Reading Mode"* | *"reading mode"* | *Lens* | *"QR Code"* | \
  *"QR code"* | *Cast*)
  fail "the link's menu offers what Arc's leaves out: $menu" ;;
esac
../tools/window-screenshot.sh "$pid" "$out/link-menu.png" || fail "no window to capture"
send choose $in_tab
expect "^browser: tab [0-9]* opened by $opener in the background\$" \
  "Open Link in New Tab didn't open a tab under the page"
none_since '^browser: selected' || fail "Open Link in New Tab showed its tab"
behind() {
  grep "^browser: tab [0-9]* opened by $opener in the background\$" "$log" | tail -1 | cut -d' ' -f3
}
first=$(behind)
expect "^browser: today $opener $popup $first $other\$" \
  "the link's tab didn't go after the popup's: $(grep '^browser: today' "$log" | tail -1)"
expect "^browser: loaded $first http://localhost:$port/two.html\$" "the link's tab behind didn't load at once"
expect "^browser: page $first back 0 forward 0 loading 0 http://localhost:$port/two.html\$" \
  "the link's tab behind doesn't have the link's address"
post rightclick 250 30
expect "^browser: menu shown $in_tab, " \
  "a right-click on the link didn't show its menu"
send choose $in_tab
expect "^browser: tab [0-9]* opened by $opener in the background\$" \
  "Open Link in New Tab didn't open a second tab"
second=$(behind)
expect "^browser: today $opener $popup $first $second $other\$" \
  "the second link's tab didn't go after the first's: $(grep '^browser: today' "$log" | tail -1)"
expect "^browser: loaded $second http://localhost:$port/two.html\$" \
  "the second link's tab behind didn't load at once"
expect "^browser: title $second Two\$" "the second link's tab behind didn't take its page's title"
none_since '^browser: selected' || fail "a link's tab loading behind showed itself"
../tools/window-screenshot.sh "$pid" "$out/links-behind.png" || fail "no window to capture"
send key 4 cmd
expect "^browser: selected $second\( in .*\)\{0,1\}\$" "⌘4 didn't show the second link's tab"
send key w cmd
expect "^browser: selected $first\( in .*\)\{0,1\}\$" \
  "closing a link's tab didn't show the page's other link's tab"
switch "1 cmd" "$opener"
post rightclick 250 30
expect "^browser: menu shown $in_tab, " \
  "a right-click on the link didn't show its menu"
send choose $in_tab
expect "^browser: tab [0-9]* opened by $opener in the background\$" \
  "Open Link in New Tab didn't open a third tab"
third=$(behind)
expect "^browser: loaded $third http://localhost:$port/two.html\$" "the third link's tab didn't load at once"
send click 300 140 cmd
expect "^browser: tab [0-9]* opened by $opener in the background\$" \
  "⌘-click on what opens a window didn't open a tab behind"
made=$(behind)
expect "^browser: loaded $made http://localhost:$port/one.html\$" \
  "the window the page made behind didn't load at once"
if engine_has ../core/downloads.cc ../core/window.cc; then
  send click 300 340 cmd
  expect "^browser: tab [0-9]* opened by $opener in the background\$" \
    "⌘-click on a link to a file didn't open it behind"
  file=$(behind)
  expect '^browser: download [0-9]* done popup-file.bin$' "the ⌘-clicked link to a file didn't download"
  expect "^browser: tab $file closed\$" "the blank tab of a ⌘-clicked download stayed in the sidebar"
  clicked_download=" A ⌘-clicked link to a file downloads it and leaves no blank tab."
else
  echo "skip: ⌘-click on a link to a file: the engine is older than core/downloads.cc's close of the tab it left blank."
fi
print_preview() {
  child=""
  for _ in $(seq 50); do
    send layout
    child=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout child' |
      cut -d' ' -f4-)
    [ -n "$child" ] && break
    sleep 0.1
  done
  [ -n "$child" ] || fail "$1 didn't show print preview"
  shown=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout content' |
    grep -o 'WebContentsViewCocoa [0-9,]* [0-9x]*' | cut -d' ' -f2-)
  x=${child%%,*} y=${child#*,} y=${y%% *} width=${child#* } width=${width%x*}
  page_x=${shown%%,*} page_y=${shown#*,} page_y=${page_y%% *} page_width=${shown#* }
  page_width=${page_width%x*}
  off=$((2 * x + width - 2 * page_x - page_width))
  [ "$y" -eq "$page_y" ] && [ "$off" -ge -1 ] && [ "$off" -le 1 ] ||
    fail "$1 showed print preview at $child, over the page at $shown"
  for _ in $(seq 50); do
    ../tools/window-screenshot.sh "$pid" "$out/$2" || fail "no window to capture"
    cmp -s "$out/before-print.png" "$out/$2" || break
    sleep 0.1
  done
  if [ -n "${3:-}" ]; then
    typed=$step
    send type "$3"
    send key tab
    ../tools/window-screenshot.sh "$pid" "$out/${2%.png}-typed.png" || fail "no window to capture"
    sed -n "/^browser: drive $typed: /,\$p" "$log" | grep -E '^browser: (title|command) ' &&
      fail "typing with $1's print preview shown reached the page or the app"
  fi
  for _ in $(seq 50); do
    send key escape
    send layout
    sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q '^browser: layout child' || break
    sleep 0.1
  done
  sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q '^browser: layout child' &&
    fail "escape didn't close the print preview $1 showed"
  rm "${out:?}/before-print.png"
}
send click $page_point
../tools/window-screenshot.sh "$pid" "$out/before-print.png" || fail "no window to capture"
post rightclick $page_point
expect '^browser: menu shown Back' "a right-click on the page didn't show the page's menu"
send dismiss
expect '^browser: menu closed$' "dismiss didn't close the page's menu"
post rightclick $page_point
expect '^browser: menu shown Back' "the page didn't show its menu again after a dismiss"
menu=$(grep '^browser: menu shown' "$log" | tail -1 | cut -d' ' -f4-)
if windows || [ "$(uname)" = Linux ]; then
  page_items="Back (disabled), Forward (disabled), Reload, Save as…, Print…, Cast…, View page source, Inspect"
else
  page_items="Back (disabled), Forward (disabled), Reload, Save As…, Print…, Cast…, View Page Source, Inspect"
fi
[ "$menu" = "$page_items" ] ||
  fail "the page's menu is $menu"
../tools/window-screenshot.sh "$pid" "$out/page-menu.png" || fail "no window to capture"
send choose Print…
print_preview "the page menu's Print…" print.png
send click 300 250
send type s
expect "^browser: title $opener .*notes\$" "typing in the page's text field didn't reach it"
../tools/window-screenshot.sh "$pid" "$out/before-print.png" || fail "no window to capture"
page_shortcut p print
print_preview ⌘P print-key.png xy
if windows || [ "$(uname)" = Linux ]; then
  select_all='Select all' languages='Language settings'
else
  select_all='Select All' languages='Language Settings'
fi
send click 300 250
post rightclick 300 250
expect "^browser: menu shown .*$select_all" \
  "a right-click in the page's text field didn't show its menu"
menu=$(grep '^browser: menu shown' "$log" | tail -1 | cut -d' ' -f4-)
case "$menu" in
*"Paste"*"$select_all"*"$languages"*"Writing Direction › Default"*"Inspect") ;;
*) fail "the text field's menu lacks Paste, $select_all, $languages, Writing Direction or Inspect, in that order: $menu" ;;
esac
../tools/window-screenshot.sh "$pid" "$out/field-page-menu.png" || fail "no window to capture"
send choose "$select_all"
send type ok
expect "^browser: title $opener ok\$" \
  "Select All in the field's menu didn't select its text for typing to replace"
send click $page_point
send key f
expect '^browser: page entered full screen$' "the page didn't go full screen"
expect '^browser: window entered full screen$' "the window didn't go full screen with the page"
send key down cmd alt
expect '^browser: page left full screen$' "switching tabs didn't take the page out of full screen"
expect '^browser: window left full screen$' "the window stayed full screen as its page's tab left"
check_layout "after switching away from a full-screen page"
send key up cmd alt
expect "^browser: selected $opener in " "⌥⌘↑ didn't show the page again"
send key f
expect '^browser: window entered full screen$' "the page didn't go full screen again"
send key w cmd
expect '^browser: page left full screen$' "closing its tab didn't take the page out of full screen"
expect "^browser: selected $popup\( in .*\)\{0,1\}\$" \
  "closing the page didn't show the tab it opened first"
expect '^browser: window left full screen$' "the window didn't leave full screen as its page closed"
check_layout "after closing a full-screen page's tab"
send key t cmd
expect '^browser: command bar shown$' "⌘T didn't open the command bar"
before=$(today)
send type "http://localhost:$port/two.html"
send key return cmd
expect "^browser: command bar behind http://localhost:$port/two.html\$" "⌘↩ didn't open the visited page behind"
expect "^browser: today [0-9][0-9]* $before\$" "⌘↩'s tab didn't open at the top of Today"
kept=$(today | cut -d' ' -f1)
expect "^browser: page $kept unloaded 1\$" "⌘↩'s tab didn't wait to load"
expect "^browser: title $kept Two\$" "⌘↩'s tab waiting to load didn't take the page's title from history"
send key escape
expect '^browser: command bar hidden$' "escape didn't close the command bar after ⌘↩"
grep -q "^browser: loaded $kept " "$log" && fail "⌘↩'s tab loaded before it was shown"
exec 3>&-
quit

log="$out/popup-relaunch.log"
step=0
BROWSER_DRIVE=1 "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await '^browser: restored in ' || fail "the relaunch didn't restore the Spaces"
await '^browser: today [0-9]* [0-9]* [0-9]* [0-9]* [0-9]* [0-9]*$' ||
  fail "the relaunch didn't bring back ⌘↩'s, the popup's, the links', the page's window and the other tab"
kept=$(today | cut -d' ' -f1)
waited=$(today | cut -d' ' -f4)
await "^browser: page $kept unloaded 1\$" || fail "⌘↩'s tab waiting at the quit didn't come back unloaded"
await "^browser: title $kept Two\$" || fail "⌘↩'s tab waiting at the quit didn't come back with its title"
await "^browser: page $waited back 0 forward 0 loading 0 http://localhost:$port/two.html\$" ||
  fail "the link's tab didn't come back with its address after the relaunch"
grep -q "^browser: loaded $waited " "$log" &&
  fail "the link's tab loaded after the relaunch before it was shown"
await "^browser: loaded [0-9]* http://localhost:$port/one.html\$" ||
  fail "the shown tab didn't load after the relaunch"
send key 4 cmd
expect "^browser: selected $waited\( in .*\)\{0,1\}\$" "⌘4 didn't show the link's tab"
expect "^browser: loaded $waited http://localhost:$port/two.html\$" \
  "the link's tab didn't load once shown after the relaunch"
grep -q "^browser: loaded $kept " "$log" && fail "⌘↩'s tab loaded after the relaunch before it was shown"
send key 1 cmd
expect "^browser: selected $kept\( in .*\)\{0,1\}\$" "⌘1 didn't show ⌘↩'s tab"
expect "^browser: loaded $kept http://localhost:$port/two.html\$" \
  "⌘↩'s tab didn't load once shown after the relaunch"
exec 3>&-
quit

printf '%s' '<title>loading</title><script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
let got = "", gone = false;
const say = () => document.title = (got ? "signed in " + got : "waiting") + (gone ? " closed" : "");
onmessage = e => {
  if (e.origin == location.origin) {
    got = e.data;
    say();
  }
};
// A popup needs a user gesture, which a key press is.
onkeydown = e => {
  if (e.key != "o" || e.'"$cmd_key"') {
    return;
  }
  const popup = open("http://localhost:" + location.port + "/consent.html", "",
    "popup,width=500,height=600");
  // Sign-in libraries watch for the popup to close, which ends the sign-in.
  const watch = setInterval(() => {
    if (popup.closed) {
      clearInterval(watch);
      gone = true;
      say();
    }
  }, 100);
};
</script>' > "$out/site/sign-in-page.html"
printf '%s' '<title>loading</title><a id=a style="position:fixed;inset:0;font:24px system-ui">Continue</a>
<script>
a.href = "/bounce?to=" + encodeURIComponent(
  "http://127.0.0.1:" + location.port + "/callback.html?ada");
requestAnimationFrame(() => setTimeout(() => document.title = "consent"));
</script>' > "$out/site/consent.html"
printf '%s' '<title>loading</title><script>
if (!opener) {
  document.title = "no opener";
}
opener.postMessage(location.search.slice(1), location.origin);
close();
</script>' > "$out/site/callback.html"
log="$out/popup-sign-in.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_DRIVE=1 BROWSER_URL="${site}sign-in-page.html" "$browser" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the sign-in page didn't draw"
page=$(grep -m1 '^browser: today [0-9]' "$log" | cut -d' ' -f3)
send click $page_point
send key o
expect "^browser: tab [0-9]* opened by $page in the foreground\$" \
  "the sign-in popup didn't open as a tab"
signing=$(grep "^browser: tab [0-9]* opened by $page" "$log" | tail -1 | cut -d' ' -f3)
expect "^browser: title $signing consent\$" "the identity site didn't draw in the popup's tab"
../tools/window-screenshot.sh "$pid" "$out/sign-in.png" || fail "no window to capture"
send click $page_point
served "^GET chromium 127.0.0.1:$port/callback.html?ada " \
  "Continue didn't bring the popup back to the page's site"
expect "^browser: title \($page signed in ada\|$signing no opener\)" \
  "the page didn't get the popup's message"
grep -q "^browser: title $signing no opener\$" "$log" &&
  fail "the popup lost its opener on its way through the identity site"
expect "^browser: tab $signing closed\$" "the popup's window.close() didn't close its tab"
expect "^browser: title $page signed in ada closed\$" "the page didn't see its popup close"
expect "^browser: selected $page\( in .*\)\{0,1\}\$" \
  "closing the popup didn't show the page that opened it"
expect "^browser: today $page\$" "the popup's tab stayed in Today: $(today)"
../tools/window-screenshot.sh "$pid" "$out/signed-in.png" || fail "no window to capture"
exec 3>&-
quit
echo "ok: a page's popup opens as a tab in the window, under the page. The page's context menu leaves out what the window can't do and shows in ilo's menu at the click, a dismiss leaves the page free to show the next, and a text field's has its spelling and writing direction items and a Select All that works. Open Link in New Tab opens tabs under the page, after the ones it opened and above the others, which load at once behind and come back after a quit unloaded, a ⌘↩ tab of a page visited before waits to load with the page's title from history, after a quit too, while a window the page makes behind loads at once, and closing one shows the nearest other tab the page opened. Print and ⌘P show print preview centred over the page, at its top, which takes the keys typed and escape closes. Switching or closing a full-screen page's tab ends its full screen and the window's, and closing it shows the tab it opened first. A sign-in popup keeps its opener through the identity site and back, sends the page what it got and closes itself, which the page sees, and the page shows again.${clicked_download:-} Windows: $out/popup.png, $out/link-menu.png, $out/links-behind.png, $out/page-menu.png, $out/print.png, $out/print-key.png, $out/print-key-typed.png, $out/field-page-menu.png, $out/sign-in.png, $out/signed-in.png. The text field's menu: $(grep '^browser: menu shown .*Select All' "$log" | tail -1 | cut -d' ' -f4-)"
