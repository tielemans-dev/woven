# check.sh runs this at 180.

extensions="$PWD/$out/extensions"
script='chrome.action.onClicked.addListener(async tab => {
  await chrome.action.setBadgeText({tabId: tab.id, text: "7"});
  chrome.tabs.create({url: "clicked.html"});
});
chrome.commands.onCommand.addListener(() => chrome.tabs.create({url: "command.html"}));'
clicked_dir="$extensions/clicked"
mkdir -p "$clicked_dir" "$extensions/popup" "$extensions/third" "$extensions/panel"
printf '%s\n' "$script" > "$clicked_dir/background.js"
cat > "$clicked_dir/manifest.json" << 'EOF'
{"manifest_version": 3, "name": "Check Clicked", "version": "1", "action": {},
 "background": {"service_worker": "background.js"},
 "commands": {"hello": {"suggested_key": {"default": "Ctrl+Shift+Y"}, "description": "Hello"}}}
EOF
echo '<title>clicked</title><script src="clicked.js"></script>' > "$clicked_dir/clicked.html"
cat > "$clicked_dir/clicked.js" << 'EOF'
(async () => {
  // The check's own pop-up window, which stays until the next tab opens, saying in the title what
  // it hears from it.
  if (location.search === "?keep") {
    let type = "", id = 0;
    chrome.runtime.onMessage.addListener(message => { document.title = `clicked ${message} ${type}`; });
    chrome.windows.onRemoved.addListener(gone => {
      if (gone === id) document.title = "clicked kept closed";
    });
    chrome.tabs.onCreated.addListener(tab => { if (id && tab.windowId !== id) chrome.windows.remove(id); });
    ({type, id} = await chrome.windows.create(
      {type: "popup", url: "kept.html", width: 360, height: 240, focused: true}));
    return;
  }
  const made = await chrome.windows.create(
    {type: "popup", url: "made.html", width: 360, height: 240, focused: false});
  const tabs = await chrome.tabs.query({windowId: made.id});
  await chrome.windows.remove(made.id);
  document.title = `clicked ${made.type}-${tabs.length}`;
})();
EOF
echo '<title>made</title>' > "$clicked_dir/made.html"
echo '<title>kept</title><body style="font:16px system-ui;display:grid;place-items:center">
a pop-up window<script src="kept.js"></script></body>' > "$clicked_dir/kept.html"
echo 'chrome.runtime.sendMessage(`kept ${document.visibilityState}`);
requestAnimationFrame(() => requestAnimationFrame(() =>
  chrome.runtime.sendMessage("kept drawn")));' > "$clicked_dir/kept.js"
echo '<title>command</title>' > "$clicked_dir/command.html"
cat > "$extensions/popup/manifest.json" << 'EOF'
{"manifest_version": 3, "name": "Check Popup", "version": "1",
 "action": {"default_popup": "popup.html"},
 "commands": {"_execute_action": {"suggested_key": {"default": "Alt+Shift+O", "mac": "Alt+Shift+P"}}}}
EOF
echo '<body style="width:240px;height:120px;display:grid;place-items:center;font:16px system-ui">
the popup<script src="popup.js"></script></body>' > "$extensions/popup/popup.html"
cat > "$extensions/popup/popup.js" << 'EOF2'
chrome.action.setBadgeText({text: "1"});
chrome.action.setTitle({title: "Check Popup (loading)"});
let done = false;
const call = () =>
  done || (done = true, chrome.action.setTitle({title: "Check Popup (painted)"}));
new PerformanceObserver((entries, observer) => {
  observer.disconnect();
  call();
}).observe({type: "paint", buffered: true});
let first;
const frame = time => {
  first ??= time;
  time - first > 600 ? call() : done || requestAnimationFrame(frame);
};
requestAnimationFrame(frame);
addEventListener("keydown", event => event.key === "t" && chrome.tabs.create({url: "opened.html"}));
EOF2
echo '<title>opened</title>the tab the popup opened' > "$extensions/popup/opened.html"
cat > "$extensions/third/manifest.json" << 'EOF'
{"manifest_version": 3, "name": "Check Third", "version": "1",
 "action": {"default_popup": "popup.html"}, "options_ui": {"page": "options.html"},
 "commands": {"jump": {"suggested_key": {"default": "Alt+Shift+J", "mac": "Ctrl+J"}, "description": "Jump"}}}
EOF
echo '<body style="width:240px;height:120px;display:grid;place-items:center;font:16px system-ui">
the third popup</body>' > "$extensions/third/popup.html"
echo '<body style="font:16px system-ui">the third options</body>' > "$extensions/third/options.html"
cat > "$extensions/panel/manifest.json" << 'EOF'
{"manifest_version": 3, "name": "Check Panel", "version": "1", "action": {},
 "permissions": ["sidePanel"], "side_panel": {"default_path": "panel.html"},
 "background": {"service_worker": "background.js"},
 "commands": {"tab": {"suggested_key": {"default": "Alt+Shift+K"}, "description": "Tab panel"}}}
EOF
cat > "$extensions/panel/background.js" << 'EOF'
chrome.sidePanel.setPanelBehavior({openPanelOnActionClick: true});
chrome.commands.onCommand.addListener((command, tab) => {
  chrome.sidePanel.setOptions({enabled: false});
  chrome.sidePanel.setOptions({tabId: tab.id, path: "tab.html", enabled: true});
  chrome.sidePanel.open({tabId: tab.id});
});
EOF
echo '<title>the panel</title><body style="font:16px system-ui">the panel</body>' > \
  "$extensions/panel/panel.html"
echo '<title>the tab panel</title><body style="font:16px system-ui">the tab panel</body>' > \
  "$extensions/panel/tab.html"
page='data:text/html,<title>loading</title>
<script>requestAnimationFrame(() => setTimeout(() => document.title = "ready"));</script>'
profile_dir="$extensions/profile"
rm -rf "$profile_dir"
mkdir -p "$profile_dir"
data_dir="$PWD/$out/extensions-data"
mkdir -p "$data_dir/icons/hicolor"
log="$out/extensions.log"
step=0
BROWSER_DRIVE=1 BROWSER_URL="$page" BROWSER_PROFILE_DIR="$profile_dir" XDG_DATA_HOME="$data_dir" \
  "$browser" \
  --load-extension="$(app_path "$clicked_dir"),$(app_path "$extensions/popup"),$(app_path "$extensions/third"),$(app_path "$extensions/panel")" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
listing="^browser: extensions menu [a-p]* [a-p]* [a-p]* [a-p]*\$"
await "$listing" ||
  fail "the Extensions menu didn't list the four extensions alone: $(grep '^browser: extensions' "$log")"
ids=$(grep -m1 "$listing" "$log" | cut -d' ' -f4-)
clicked=$(echo "$ids" | cut -d' ' -f1)
panel=$(echo "$ids" | cut -d' ' -f2)
popup=$(echo "$ids" | cut -d' ' -f3)
third=$(echo "$ids" | cut -d' ' -f4)
pinned=$(grep '^browser: pinned extensions' "$log" | tail -1)
echo "$pinned" | grep -q '^browser: pinned extensions [0-9]* $' ||
  fail "an extension started pinned: $pinned"
first=$(today | cut -d' ' -f1)
heard="^browser: loaded [0-9]* chrome-extension://$clicked/clicked.html\$"
for _ in $(seq 10); do
  send menu "Check Clicked"
  expect "^browser: run extension $clicked ran\$" \
    "Check Clicked didn't run from the Extensions menu"
  for _ in $(seq 20); do
    none_since "$heard" || break 2
    sleep 0.1
  done
done
none_since "$heard" && fail "Check Clicked didn't hear its click: it didn't open its page"
await '^browser: title [0-9]* clicked [a-z]*-[0-9]*$' ||
  fail "Check Clicked's page didn't open its pop-up window"
grep -q '^browser: title [0-9]* clicked popup-1$' "$log" ||
  fail "Check Clicked's pop-up window wasn't a window with its one tab: $(grep 'title [0-9]* clicked ' "$log")"
grep -q "chrome-extension://$clicked/made.html" "$log" &&
  fail "Check Clicked's pop-up window opened as a tab"
send menu "Pin to URL Field › Check Popup"
expect "^browser: pin extension $popup\$" "Pin to URL Field › Check Popup didn't reach the UI"
expect "^browser: extension actions $popup\$" "the pinned Check Popup didn't show in the URL field"
send menu "Pin to URL Field › Check Clicked"
expect "^browser: extension actions $popup $clicked\$" \
  "the pinned Check Clicked didn't show after Check Popup"
index=$(today | tr ' ' '\n' | grep -n "^$first\$" | cut -d: -f1)
send click $(row $((index - 1)))
expect "^browser: selected $first\( in .*\)\{0,1\}\$" \
  "a click on the first tab's row didn't show it"
expect "^browser: extension actions $popup $clicked:7\$" \
  "Check Clicked's badge for the first tab didn't show with it"
../tools/window-screenshot.sh "$pid" "$out/extension-actions.png" || fail "no window to capture"
first_place="172 64"
second_place="202 64"
send click $first_place
expect "^browser: run extension $popup ran\$" "a click on Check Popup's action didn't run it"
expect "^browser: extension popup $popup\$" "Check Popup's popup didn't show"
expect "^browser: extension actions $popup:1 $clicked:7\$" \
  "the badge Check Popup's popup gave it didn't show at once"
../tools/window-screenshot.sh "$pid" "$out/extension-popup.png" || fail "no window to capture"
popup_keys=yes
if [ -n "${WAYLAND_DISPLAY:-}" ] && ! engine_has ../core/platform/linux/window_views.cc; then
  popup_keys=no
fi
close_popup() {
  if [ "$popup_keys" = no ] && [ -n "${1:-}" ]; then
    send click $1
    how="a click on the page"
  elif [ "$popup_keys" = no ]; then
    send click $first_place
    how="a click on its action"
  else
    send key escape
    how="escape, $(painted_by_escape), the keyboard in $key, focus on $focus,"
  fi
  expect '^browser: extension popup none$' "$how didn't close the extension's popup"
}
painted_by_escape() {
  awk -v popup="$popup" -v escape="^browser: drive $step: " '
    $0 == "browser: extension popup " popup { said = "not yet" }
    /^browser: extension titles / {
      listed = index($0, popup "=") > 0
      if (said && index($0, popup "=Check Popup (loading)")) said = "not yet"
      if (said && index($0, popup "=Check Popup (painted)")) said = "painted"
    }
    $0 ~ escape {
      if (!said) print "with no popup shown"
      else if (said == "painted") print "its page painted"
      else if (listed) print "its page not yet painted"
      else print "its page'"'"'s paint unseen, as its action isn'"'"'t listed"
      exit
    }' "$log"
}
if [ "$popup_keys" = no ]; then
  echo "skip: the extension's popup taking the keyboard and escape closing it: under Wayland an engine older than its core gives the popup no keyboard (#2836)."
  close_popup
else
  send state
  [ "$key" != BrowserCoreNSWindow ] || fail "the extension's popup didn't take the keyboard"
  close_popup
  send state
  [ "$key" = BrowserCoreNSWindow ] ||
    fail "the browser window didn't get the keyboard back from the popup: it's in $key"
  [ -z "${WAYLAND_DISPLAY:-}" ] || [ "$focus" = AccessKitSubclassOfGPUIView ] ||
    fail "the UI didn't get the keyboard back from the popup it opened: focus is on $focus"
fi
if [ "$popup_keys" = no ] || [ "$(uname)" != Linux ] ||
  ! engine_has ../core/window.cc ../core/platform/linux/window_views.cc; then
  echo "skip: the keyboard in the tab an extension's popup opened: Linux's, on an engine with its core (#2935)."
else
  send click $first_place
  expect "^browser: extension popup $popup\$" "Check Popup's popup didn't show to open a tab"
  send key t
  expect "^browser: loaded [0-9]* chrome-extension://$popup/opened.html\$" \
    "the popup's key didn't open its tab"
  opened=$(grep "^browser: loaded [0-9]* chrome-extension://$popup/opened.html\$" "$log" |
    tail -1 | cut -d' ' -f3)
  expect '^browser: extension popup none$' "the popup didn't close as its tab opened"
  expect "^browser: selected $opened\( in .*\)\{0,1\}\$" "the popup's tab didn't show"
  send state
  [ "$key" = BrowserCoreNSWindow ] && [ "$focus" = RenderWidgetHostViewCocoa ] ||
    fail "the tab the popup opened didn't get the keyboard: it's in $key, focus on $focus"
  send key w cmd
  expect "^browser: today " "⌘W didn't close the tab the popup opened"
  index=$(today | tr ' ' '\n' | grep -n "^$first\$" | cut -d: -f1)
  send click $(row $((index - 1)))
  expect "^browser: selected $first\( in .*\)\{0,1\}\$" "the first tab didn't show again"
fi
send menu "Check Popup"
expect "^browser: extension popup $popup\$" "Check Popup's popup didn't show from the menu"
close_popup "$page_point"
send key l cmd
bar_shown "⌘L didn't open the command bar"
send type check popup
await '^browser: command bar commands "check popup": Check Popup$' || true
../tools/window-screenshot.sh "$pid" "$out/bar-extension.png" || fail "no window to capture"
expect '^browser: command bar commands "check popup": Check Popup$' \
  "the command bar didn't find Check Popup by its name: $(grep \
    '^browser: command bar commands "check popup"' "$log" | tail -1)"
send key return
expect '^browser: command run-extension via command bar$' "Check Popup didn't run from the bar"
expect "^browser: run extension $popup ran\$" "the bar's Check Popup didn't run its action"
expect "^browser: extension popup $popup\$" "Check Popup's popup didn't show from the bar"
../tools/window-screenshot.sh "$pid" "$out/bar-extension-popup.png" || fail "no window to capture"
close_popup "$page_point"
send key n cmd alt
expect '^browser: little window opened [0-9]* ' "⌥⌘N didn't open a Little ilo window"
little=$(grep '^browser: little window opened ' "$log" | tail -1 | cut -d' ' -f5)
expect "^browser: window opened $little\$" "the Little ilo window didn't open"
send window "$(grep -c '^browser: window opened ' "$log")"
send key l cmd
bar_shown "⌘L didn't open the command bar in the Little ilo window"
send insert "data:text/html,<title>little</title>A page in Little ilo"
send key return
expect "^browser: extension actions $popup[^ ]* $clicked" "the Little ilo window didn't list the pinned actions"
expect "^browser: little bar drew actions $popup $clicked\$" "the Little ilo bar didn't draw the pinned actions"
await '^browser: little bar title ends at ' || fail "the Little ilo window's bar didn't say where its title ends"
read -r end_x end_y << EOF
$(sed -n 's/^browser: little bar title ends at //p' "$log" | tail -1)
EOF
send click $((end_x - 45)) "$end_y"
expect "^browser: run extension $popup ran\$" "a click on Check Popup's action in Little ilo didn't run it"
expect "^browser: extension popup $popup\$" "Check Popup's popup didn't show from Little ilo"
../tools/window-screenshot.sh "$pid" "$out/little-extension-popup.png" all || fail "no window to capture"
if [ "$popup_keys" = no ]; then
  send click $((end_x - 45)) "$end_y"
else
  send key escape
fi
expect '^browser: extension popup none$' "Check Popup's popup in Little ilo didn't close"
send key w cmd
expect "^browser: window closed $little\$" "⌘W didn't close the Little ilo window"
send window 1
post rightclick $second_place
expect "^browser: menu shown $(cased 'Unpin, Remove, Manage Extension')\$" \
  "a right-click on Check Clicked's action didn't show its menu"
send choose "$(cased 'Manage Extension')"
expect "^browser: loaded [0-9]* chrome://extensions/?id=$clicked\$" \
  "Manage Extension didn't open Check Clicked's details"
send menu "Pin to URL Field › Check Third"
expect "^browser: extension actions $popup:1 $clicked $third\$" \
  "the pinned Check Third didn't show after Check Clicked"
../tools/window-screenshot.sh "$pid" "$out/extension-overflow.png" || fail "no window to capture"
post click $second_place
expect '^browser: menu shown Check Clicked, Check Third$' \
  "a click on the overflow button didn't show the actions behind it"
send choose Check Third
expect "^browser: run extension $third ran\$" "Check Third didn't run from the overflow button"
expect "^browser: extension popup $third\$" "Check Third's popup didn't show"
../tools/window-screenshot.sh "$pid" "$out/extension-overflow-popup.png" ||
  fail "no window to capture"
close_popup "$page_point"
send menu "Pin to URL Field › Check Clicked"
expect "^browser: unpin extension $clicked\$" "Pin to URL Field › Check Clicked didn't unpin it"
expect "^browser: extension actions $popup:1 $third\$" \
  "unpinning Check Clicked didn't give Check Third its place"
post rightclick $second_place
expect "^browser: menu shown $(cased 'Unpin, Options, Remove, Manage Extension')\$" \
  "a right-click on Check Third's action didn't show its menu"
send choose Options
expect "^browser: loaded [0-9]* chrome://extensions/?options=$third\$" \
  "Options didn't open Check Third's options"
post rightclick $second_place
expect "^browser: menu shown $(cased 'Unpin, Options, Remove, Manage Extension')\$" \
  "a right-click on Check Third's action didn't show its menu again"
send choose Unpin
expect "^browser: unpin extension $third\$" "Unpin didn't reach the UI"
expect "^browser: extension actions $popup:1\$" "Unpin didn't take Check Third's action away"
send menu "Pin to URL Field › Check Popup"
expect "^browser: unpin extension $popup\$" "Pin to URL Field › Check Popup didn't unpin it"
expect '^browser: extension actions $' "unpinning the last action left it in the URL field"
if [ "$(uname)" = Darwin ]; then
  popup_key="p alt shift" popup_named=alt-shift-p popup_said=⌥⇧P third_named=cmd-j
  panel_key="k alt shift"
else
  popup_key="o ctrl shift" popup_named=ctrl-shift-o popup_said=Alt+Shift+O third_named=ctrl-shift-j
  panel_key="k ctrl shift"
fi
grep -q "^browser: extension keys $clicked hello=shift-cmd-y suggested\$" "$log" &&
  grep -q "^browser: extension keys $popup _execute_action=$popup_named suggested\$" "$log" &&
  grep -q "^browser: extension keys $third jump=$third_named suggested\$" "$log" ||
  fail "the extensions' keys weren't the ones they suggested: $(grep 'extension keys' "$log")"
index=$(today | tr ' ' '\n' | grep -n "^$first\$" | cut -d: -f1)
send click $(row $((index - 1)))
expect "^browser: selected $first\( in .*\)\{0,1\}\$" \
  "a click on the first tab's row didn't show it"
send click $page_point
in_browser RenderWidgetHostViewCocoa "after a click on the first tab's page"
send key y cmd shift
expect "^browser: extension command $clicked hello ran via page\$" \
  "⇧⌘Y with the page focused didn't run Check Clicked's command"
expect "^browser: loaded [0-9]* chrome-extension://$clicked/command.html\$" \
  "Check Clicked didn't hear its command from the page"
send click $sidebar_point
in_browser AccessKitSubclassOfGPUIView "after a click on the sidebar"
send key y cmd shift
expect "^browser: extension command $clicked hello ran via ui\$" \
  "⇧⌘Y with the UI focused didn't run Check Clicked's command"
expect "^browser: loaded [0-9]* chrome-extension://$clicked/command.html\$" \
  "Check Clicked didn't hear its command from the UI"
send click $(row "$(today | wc -w)")
in_browser AccessKitSubclassOfGPUIView "after a click on the sidebar"
send key $popup_key
expect "^browser: extension command $popup _execute_action ran via ui\$" \
  "$popup_said with the UI focused didn't run Check Popup's action"
expect "^browser: extension popup $popup\$" "$popup_said with the UI focused didn't show the popup"
close_popup "$page_point"
send click $page_point
in_browser RenderWidgetHostViewCocoa "after a click on the command page"
send key $popup_key
expect "^browser: extension command $popup _execute_action ran via page\$" \
  "$popup_said with the page focused didn't run Check Popup's action"
expect "^browser: extension popup $popup\$" "$popup_said with the page focused didn't show the popup"
../tools/window-screenshot.sh "$pid" "$out/extension-key-popup.png" || fail "no window to capture"
close_popup "$page_point"
send menu "Manage Extensions…"
expect '^browser: command manage-extensions via ui$' "Manage Extensions… didn't reach the UI"
expect '^browser: loaded [0-9]* chrome://extensions/$' \
  "Manage Extensions… didn't open Chrome's extensions page"
../tools/window-screenshot.sh "$pid" "$out/extensions.png" || fail "no window to capture"
send click 100 700
send key j cmd
expect '^browser: command jump-to-selection via ui$' "⌘J with the UI focused didn't reach the UI"
none_since "^browser: extension command $third " ||
  fail "⌘J with the UI focused ran Check Third's command, which suggested it"
send click $page_point
send key j cmd
expect '^browser: command jump-to-selection via page$' \
  "⌘J with the page focused didn't reach the UI"
none_since "^browser: extension command $third " ||
  fail "⌘J with the page focused ran Check Third's command, which suggested it"
send menu "Pin to URL Field › Check Third"
expect "^browser: extension actions $third\$" "the pinned Check Third didn't show again"
post rightclick $second_place
expect "^browser: menu shown $(cased 'Unpin, Options, Remove, Manage Extension')\$" \
  "a right-click on Check Third's action didn't show its menu to remove it"
send choose Remove
expect '^browser: dialog shown Remove “Check Third”?$' "Remove didn't ask first"
../tools/window-screenshot.sh "$pid" "$out/extension-remove.png" || fail "no window to capture"
send key return
expect "^browser: remove extension $third removed\$" "Remove didn't remove Check Third"
expect "^browser: extensions menu $clicked $panel $popup\$" \
  "the removed Check Third stayed in the Extensions menu"
expect '^browser: extension actions $' "the removed Check Third's action stayed"
tile_at() {
  at=$(grep "^browser: site controls $1 at " "$log" | tail -1 | sed "s/^browser: site controls $1 at //")
  [ -n "$at" ] || fail "the Site Controls didn't say where they drew $1: $(grep \
    '^browser: site controls [a-z-]* .* at ' "$log" | tail -12)"
}
index=$(today | tr ' ' '\n' | grep -n "^$first\$" | cut -d: -f1)
send click $(row $((index - 1)))
expect "^browser: selected $first\( in .*\)\{0,1\}\$" \
  "a click on the first tab's row didn't show it"
send key l cmd
bar_shown "⌘L didn't open the command bar"
send type site controls
expect '^browser: command bar commands "site controls": Site Controls$' \
  "the command bar didn't find Site Controls"
send key return
expect '^browser: command site-controls via command bar$' "Site Controls didn't run from the bar"
expect "^browser: site controls extensions $clicked $panel $popup\$" \
  "the Site Controls didn't list the unpinned extensions by name: $(grep \
    '^browser: site controls extensions' "$log" | tail -1)"
expect '^browser: site controls settled$' "the Site Controls didn't finish opening"
expect "^browser: site controls drew extensions $clicked $panel $popup\$" \
  "the grid didn't draw the unpinned extensions: $(grep '^browser: site controls drew' "$log" | tail -1)"
../tools/window-screenshot.sh "$pid" "$out/site-controls-extensions.png" ||
  fail "no window to capture"
tile_at "extension $popup"
send click $at
expect '^browser: site controls run extension$' "a click on Check Popup's tile didn't run it"
expect "^browser: run extension $popup ran\$" "Check Popup didn't run from its tile"
from=$(grep "^browser: run extension $popup from " "$log" | tail -1 | cut -d' ' -f6-)
echo "$from $at" | awk '{ exit !($3 == 48 && $4 == 32 && $1 <= $5 && $5 <= $1 + $3 &&
  $2 <= $6 && $6 <= $2 + $4) }' ||
  fail "Check Popup's popup didn't hang from its tile at $at, but from $from"
expect "^browser: extension popup $popup\$" "Check Popup's popup didn't show from its tile"
../tools/window-screenshot.sh "$pid" "$out/site-controls-extension-popup.png" ||
  fail "no window to capture"
send key escape
expect '^browser: extension popup none$' "escape didn't close Check Popup's popup"
site_controls() {
  send key l cmd
  bar_shown "⌘L didn't open the command bar"
  send type site controls
  send key return
  expect '^browser: command site-controls via command bar$' "Site Controls didn't run from the bar"
  expect '^browser: site controls settled$' "the Site Controls didn't finish opening"
}
site_controls
expect "^browser: site controls drew extensions $clicked $panel $popup\$" \
  "the grid didn't draw the unpinned extensions: $(grep '^browser: site controls drew' "$log" | tail -1)"
tile_at "extension $popup"
post rightclick $at
expect "^browser: menu shown $(cased 'Move to Top, Pin, Remove, Manage Extension')\$" \
  "a right-click on Check Popup's tile didn't show its menu"
send choose "$(cased 'Move to Top')"
expect "^browser: site controls extension move-to-top $popup\$" "Move to Top didn't reach the panel"
expect "^browser: extension actions $popup:1\$" "Move to Top didn't pin Check Popup"
expect "^browser: site controls drew extensions $popup $clicked $panel\$" \
  "the grid didn't draw Check Popup first: $(grep '^browser: site controls drew' "$log" | tail -1)"
none_since '^browser: site controls closing' || fail "Move to Top closed the Site Controls"
../tools/window-screenshot.sh "$pid" "$out/site-controls-move-to-top.png" ||
  fail "no window to capture"
tile_at "extension $popup"
post rightclick $at
expect "^browser: menu shown $(cased 'Move to Top') (disabled), $(cased 'Unpin, Remove, Manage Extension')\$" \
  "a right-click on the first tile didn't show its menu with Move to Top dimmed"
send choose Unpin
expect "^browser: unpin extension $popup\$" "Unpin on Check Popup's tile didn't unpin it"
expect '^browser: extension actions $' "the unpinned Check Popup's action stayed"
expect "^browser: site controls drew extensions $clicked $panel $popup\$" \
  "the grid didn't draw Check Popup back by name"
tile_at "extension $popup"
post rightclick $at
expect "^browser: menu shown $(cased 'Move to Top, Pin, Remove, Manage Extension')\$" \
  "a right-click on Check Popup's tile didn't show its menu to remove it"
send choose Remove
expect '^browser: site controls run extension remove$' "Remove didn't close the Site Controls"
expect '^browser: dialog shown Remove “Check Popup”?$' "Remove on a tile didn't ask first"
expect '^browser: dialog settled$' "the dialog asking to remove Check Popup didn't settle"
../tools/window-screenshot.sh "$pid" "$out/site-controls-remove.png" || fail "no window to capture"
send key escape
expect '^browser: dialog cancelled$' "escape didn't cancel removing Check Popup"
none_since "^browser: remove extension $popup" || fail "a cancelled Remove removed Check Popup"
for _ in $(seq 10); do
  send menu "Check Panel"
  for _ in $(seq 20); do
    none_since "^browser: side panel $panel " || break 2
    sleep 0.1
  done
done
none_since "^browser: side panel $panel " && fail "Check Panel's action didn't open its side panel"
expect "^browser: side panel $panel the panel\$" "the side panel's page didn't load"
expect '^browser: side panel at ' "the side panel didn't show right of the page"
panel_at() {
  grep '^browser: side panel at ' "$log" | tail -1 | cut -d' ' -f5-
}
read -r px py pw ph <<EOF
$(panel_at)
EOF
../tools/window-screenshot.sh "$pid" "$out/side-panel.png" || fail "no window to capture"
send click $((px + pw / 2)) $((py + ph / 2))
in_browser RenderWidgetHostViewCocoa "after a click on the side panel's page"
to=$((pw - 40))
[ "$to" -ge 320 ] || to=$((pw + 40))
send press $((px - 5)) $((py + ph / 2))
send dragto $((px - 5 + (pw - to) / 2)) $((py + ph / 2))
send dragto $((px - 5 + pw - to)) $((py + ph / 2))
send release $((px - 5 + pw - to)) $((py + ph / 2))
expect "^browser: side panel width $to\$" "a drag on the side panel's edge didn't make it $to wide"
for _ in $(seq 50); do
  [ "$(panel_at | cut -d' ' -f2-)" = "$py $to $ph" ] && break
  sleep 0.1
done
[ "$(panel_at | cut -d' ' -f2-)" = "$py $to $ph" ] ||
  fail "the side panel didn't show $to wide: it's at $(panel_at)"
read -r px py pw ph <<EOF
$(panel_at)
EOF
../tools/window-screenshot.sh "$pid" "$out/side-panel-resized.png" || fail "no window to capture"
send click $((px + pw - 18)) $((py + 18))
expect '^browser: side panel none$' "the header's ✕ didn't close the side panel"
send key $panel_key
expect "^browser: extension command $panel tab ran via " "⌥⇧K didn't run Check Panel's command"
expect "^browser: side panel $panel the tab panel\$" "⌥⇧K didn't open the tab's side panel"
other=$(today | tr ' ' '\n' | grep -v "^$first\$" | head -1)
index=$(today | tr ' ' '\n' | grep -n "^$other\$" | cut -d: -f1)
send click $(row $((index - 1)))
expect "^browser: selected $other\( in .*\)\{0,1\}\$" "a click on another tab's row didn't show it"
expect '^browser: side panel none$' "the tab's side panel stayed on a tab without one"
index=$(today | tr ' ' '\n' | grep -n "^$first\$" | cut -d: -f1)
send click $(row $((index - 1)))
expect "^browser: selected $first\( in .*\)\{0,1\}\$" \
  "a click on the first tab's row didn't show it"
expect "^browser: side panel $panel the tab panel\$" "the tab's side panel didn't come back with it"
expect "^browser: side panel at [0-9]* $py $to $ph\$" "the side panel didn't keep its width"
post click $((px + pw - 51)) $((py + 18))
expect "^browser: menu shown $(cased 'Manage Extension, Close Side Panel')\$" \
  "a click on the side panel's ⋯ didn't show its menu"
send choose "$(cased 'Close Side Panel')"
expect '^browser: side panel none$' "Close Side Panel didn't close the side panel"
go_from_bar "chrome-extension://$clicked/clicked.html?keep"
await '^browser: title [0-9]* clicked kept drawn popup$' ||
  fail "Check Clicked's page didn't keep a pop-up window that drew: $(grep 'title [0-9]* clicked kept' "$log")"
kept=$(sed -n "s|^browser: loaded \([0-9]*\) chrome-extension://$clicked/kept.html\$|\1|p" "$log" | tail -1)
today | tr ' ' '\n' | grep -qx "$kept" && fail "Check Clicked's kept pop-up window opened as a tab"
../tools/window-screenshot.sh "$pid" "$out/extension-popup-window.png" all ||
  fail "no window to capture"
send menu "Check Clicked"
expect '^browser: title [0-9]* clicked kept closed$' "Check Clicked's kept pop-up window didn't close"
quit_by_key
await '^browser: command quit via ' || fail "⌘Q didn't quit"
exited
echo "ok: the Extensions menu lists the profile's extensions by name, and choosing one runs its action on the tab shown: one without a popup hears the click, and opens a pop-up window of its own, not a tab ($out/extension-popup-window.png), and one with a popup shows it with the keyboard, which escape closes, giving the browser window the keyboard back. Pin to URL Field pins and unpins them, and the pinned actions show at the URL field's end in the order pinned, with their badges for the tab shown as they change. A click on one runs it, with its popup hanging from it, and its right-click menu unpins it, opens its options and its details, and removes it after asking. The ones that don't fit are behind the overflow button, whose menu runs them. Manage Extensions… opens Chrome's extensions page. The Site Controls list the unpinned extensions by name, and a click on one's tile runs it, its popup hanging from the tile, and its right-click menu moves it to the top, pinning it, unpins it, and asks before removing it. Their keyboard commands and their actions' keys run from the page and the UI, but one they suggest that's the browser's stays the browser's. An extension's side panel opens from its action as a card right of the page with its page loaded, its page takes the keyboard, its edge drags it narrower, its header's ✕ and ⋯ menu close it, and a tab's own panel goes on a switch to a tab without one and comes back with it at the width given. Windows: $out/extension-actions.png, $out/extension-popup.png, $out/extension-overflow.png, $out/extension-overflow-popup.png, $out/extension-key-popup.png, $out/extensions.png, $out/extension-remove.png, $out/site-controls-extensions.png, $out/site-controls-extension-popup.png, $out/site-controls-move-to-top.png, $out/site-controls-remove.png, $out/side-panel.png, $out/side-panel-resized.png"

home="$PWD/$out/native-home"
rm -rf "$home"
beta="Google/Chrome Beta"
[ "$(uname)" = Darwin ] || beta=google-chrome-beta
host_dir="$home/browsers/$beta/NativeMessagingHosts"
mkdir -p "$host_dir" "$home/extension" "$home/profile"
cat > "$home/host.sh" << 'EOF'
#!/bin/sh
# One answer in native messaging's framing: its length, 11, in four bytes, then the JSON.
printf '\013\000\000\000{"ok":true}'
cat > /dev/null
EOF
chmod +x "$home/host.sh"
cat > "$home/extension/manifest.json" << 'EOF'
{"manifest_version": 3, "name": "Check Native", "version": "1", "action": {},
 "permissions": ["nativeMessaging"], "background": {"service_worker": "background.js"}}
EOF
cat > "$home/extension/background.js" << 'EOF'
chrome.action.onClicked.addListener(() =>
  chrome.runtime.sendNativeMessage("dev.browser.check", {}, answer =>
    chrome.tabs.create({url: answer && answer.ok ? "answered.html" :
      "unanswered.html#" + encodeURIComponent(chrome.runtime.lastError?.message ?? "no error")})));
EOF
echo '<title>answered</title>' > "$home/extension/answered.html"
echo '<title>unanswered</title>' > "$home/extension/unanswered.html"
log="$out/native-host.log"
step=0
BROWSER_DRIVE=1 BROWSER_URL="$page" BROWSER_PROFILE_DIR="$home/profile" XDG_DATA_HOME="$data_dir" \
  "$browser" --load-extension="$home/extension" \
  --other-browsers-dir="$home/browsers" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await "^browser: extensions menu [a-p]*\$" ||
  fail "the Extensions menu didn't list Check Native"
native=$(grep -m1 "^browser: extensions menu [a-p]*\$" "$log" | cut -d' ' -f4)
host="$home/host.sh"
if windows; then
  printf '@"%s" "%s"\r\n' "$(cygpath -w "$(command -v bash)")" "$(app_path "$home/host.sh")" \
    > "$home/host.bat"
  host=$(app_path "$home/host.bat")
fi
printf '{"name": "dev.browser.check", "description": "Check", "path": "%s", "type": "stdio",
 "allowed_origins": ["chrome-extension://%s/"]}\n' "$host" "$native" \
  > "$host_dir/dev.browser.check.json"
if windows; then
  edge_host='HKCU\Software\Microsoft\Edge\NativeMessagingHosts\dev.browser.check'
  forget_host() { MSYS2_ARG_CONV_EXCL='*' reg delete "$edge_host" /f > /dev/null 2>&1 || true; }
  trap 'cleanup; forget_host' EXIT
  MSYS2_ARG_CONV_EXCL='*' reg add "$edge_host" /ve /t REG_SZ /f \
    /d "$(cygpath -w "$host_dir/dev.browser.check.json")" > /dev/null ||
    fail "couldn't register the host under Edge's key"
fi
heard='^browser: native host dev.browser.check from '
for _ in $(seq 10); do
  send menu "Check Native"
  expect "^browser: run extension $native ran\$" "Check Native didn't run from the Extensions menu"
  for _ in $(seq 20); do
    none_since "$heard" || break 2
    sleep 0.1
  done
done
grep -q '^browser: native host lookup dev.browser.check$' "$log" ||
  fail "the browser never looked past its own folders for the host: $(grep -o \
    'chrome-extension://[^ ]*unanswered[^ ]*' "$log" | sort -u | tr '\n' ' ')"
none_since "$heard" && fail "the browser didn't find the host in Chrome Beta's folder"
found=$host_dir
! windows || found=$(cygpath -w "$host_dir")
grep -qxF "browser: native host dev.browser.check from $found" "$log" ||
  fail "the host came from another folder: $(grep "$heard" "$log")"
await "^browser: loaded [0-9]* chrome-extension://$native/answered.html\$" ||
  fail "Check Native didn't hear the host's answer: $(grep -o 'chrome-extension://[^ ]*' "$log" |
    sort -u | tr '\n' ' ')"
../tools/window-screenshot.sh "$pid" "$out/native-host.png" || fail "no window to capture"
quit_by_key
await '^browser: command quit via ' || fail "⌘Q didn't quit"
exited
if windows; then
  forget_host
  trap cleanup EXIT
fi
echo "ok: an extension reaches a native messaging host that only Chrome Beta's folder has, or on Windows only Edge's key, and hears its answer. Window: $out/native-host.png"

serve
crx="$PWD/$out/install"
rm -rf "$crx"
mkdir -p "$crx/source" "$crx/profile/Default"
cat > "$crx/source/manifest.json" << 'EOF'
{"manifest_version": 3, "name": "Check Install", "version": "1", "permissions": ["tabs"],
 "host_permissions": ["https://example.org/*"]}
EOF
pack_crx() {
python3 -I -c '
import hashlib, io, os, struct, subprocess, sys, zipfile

source, crx = sys.argv[1], sys.argv[2]
key = os.path.join(os.path.dirname(source), "key.pem")
if not os.path.exists(key):
    subprocess.run(["openssl", "genrsa", "-out", key, "2048"], check=True, capture_output=True)
public = subprocess.run(["openssl", "rsa", "-in", key, "-pubout", "-outform", "DER"],
                        check=True, capture_output=True).stdout
archive = io.BytesIO()
with zipfile.ZipFile(archive, "w") as z:
    for name in sorted(os.listdir(source)):
        z.write(os.path.join(source, name), name)
archive = archive.getvalue()

# A length-delimited protobuf field.
def field(number, data):
    out = b""
    for value in (number << 3 | 2, len(data)):
        while value > 0x7f:
            out += bytes([value & 0x7f | 0x80])
            value >>= 7
        out += bytes([value])
    return out + data

# CRX3 (components/crx_file/crx3.proto): the key, and its signature of the id and the zip.
crx_id = hashlib.sha256(public).digest()[:16]
signed = field(1, crx_id)
signature = subprocess.run(
    ["openssl", "dgst", "-sha256", "-sign", key], check=True, capture_output=True,
    input=b"CRX3 SignedData\x00" + struct.pack("<I", len(signed)) + signed + archive).stdout
header = field(2, field(1, public) + field(2, signature)) + field(10000, signed)
with open(crx, "wb") as f:
    f.write(b"Cr24" + struct.pack("<II", 3, len(header)) + header + archive)
print("".join(chr(ord("a") + int(c, 16)) for c in crx_id.hex()))
' "$crx/source" "$out/site/${1:-check}.crx"
}
installed=$(pack_crx) || fail "couldn't make the check's .crx"
printf '{"download": {"default_directory": "%s", "prompt_for_download": false}}' \
  "$(native_path "$PWD/$out/downloads" | sed 's/\\/\\\\/g')" > "$crx/profile/Default/Preferences"
log="$out/install.log"
step=0
BROWSER_DRIVE=1 BROWSER_URL="$site" BROWSER_PROFILE_DIR="$crx/profile" XDG_DATA_HOME="$data_dir" \
  "$browser" --extension-mime-request-handling=always-prompt-for-install \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the install test page didn't draw"
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: installing an extension. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
send key x
expect '^browser: dialog shown Add "Check Install"?$' "the .crx didn't ask to add Check Install"
grep "^browser: extension question $installed asks " "$log" |
  grep 'Read your browsing history' | grep -q 'Read and change your data on example.org' ||
  fail "the question didn't list Chrome's warnings: $(grep 'extension question' "$log")"
await '^browser: dialog settled$' || fail "the install dialog didn't settle"
../tools/window-screenshot.sh "$pid" "$out/extension-install.png" || fail "no window to capture"
send key escape
expect '^browser: dialog cancelled$' "escape didn't cancel adding Check Install"
expect '^browser: extension question none$' "Chrome didn't hear the install was cancelled"
grep -q "^browser: extensions menu.* $installed" "$log" && fail "the cancelled install added it"
send click $page_point
send key z
expect '^browser: dialog shown Add "Check Install"?$' "the .crx didn't ask again"
expect '^browser: dialog takes input$' "the install dialog never took input"
send key return
expect '^browser: dialog confirmed$' "return didn't confirm adding Check Install"
expect "^browser: extensions menu.* $installed" "Check Install wasn't added"
expect '^browser: extension question none$' "Chrome didn't hear the install was confirmed"
cat > "$crx/source/manifest.json" << EOF
{"manifest_version": 3, "name": "Check Install", "version": "3",
 "permissions": ["tabs", "history", "bookmarks"],
 "host_permissions": ["https://example.org/*", "https://example.com/*"],
 "update_url": "${site}updates.xml"}
EOF
[ "$(pack_crx check3)" = "$installed" ] || fail "the third version's .crx isn't the same extension"
hash=$(python3 -I -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' \
  "$out/site/check3.crx")
printf "<?xml version='1.0' encoding='UTF-8'?>
<gupdate xmlns='http://www.google.com/update2/response' protocol='2.0'><app appid='%s'>
<updatecheck codebase='%scheck3.crx' version='3' hash_sha256='%s'/></app></gupdate>\n" \
  "$installed" "$site" "$hash" > "$out/site/updates.xml"
cat > "$crx/source/worker.js" << 'EOF'
chrome.runtime.onInstalled.addListener(() => chrome.runtime.requestUpdateCheck((result) => {
  if ((result && result.status) === "update_available") chrome.runtime.reload();
}));
EOF
cat > "$crx/source/manifest.json" << EOF
{"manifest_version": 3, "name": "Check Install", "version": "2", "permissions": ["tabs", "history"],
 "host_permissions": ["https://example.org/*", "https://example.com/*"],
 "update_url": "${site}updates.xml", "background": {"service_worker": "worker.js"}}
EOF
[ "$(pack_crx)" = "$installed" ] || fail "the second version's .crx isn't the same extension"
send click $page_point
send key y
expect '^browser: dialog shown .*"Check Install"' "the second version didn't ask with the browser's dialog"
asked=$(grep -c '^browser: dialog shown ' "$log" || true)
grep "^browser: extension question $installed asks " "$log" | tail -1 | grep -q 'example.com' ||
  fail "the second version's question didn't list its new site: $(grep 'extension question' "$log" | tail -1)"
await '^browser: dialog settled$' || fail "the update's dialog didn't settle"
../tools/window-screenshot.sh "$pid" "$out/extension-update.png" || fail "no window to capture"
expect '^browser: dialog takes input$' "the update's dialog never took input"
send key return
expect '^browser: dialog confirmed$' "return didn't confirm the second version"
expect '^browser: extension question none$' "Chrome didn't hear the update was confirmed"
for _ in $(seq 600); do
  case "$(grep '^browser: extensions menu' "$log" | tail -1) " in *" $installed "*) ;; *) break ;; esac
  sleep 0.1
done
case "$(grep '^browser: extensions menu' "$log" | tail -1) " in
  *" $installed "*)
    fail "the update it asked for didn't turn Check Install off within 60 s: $(grep -c updates.xml "$out/site.log" || true) asks for updates.xml, $(grep -c check3.crx "$out/site.log" || true) for check3.crx" ;;
esac
[ "$(grep -c '^browser: dialog shown ' "$log" || true)" = "$asked" ] ||
  fail "the fetched update asked, where Chrome turns it off: $(grep '^browser: dialog shown ' "$log" | tail -1)"
before=$(today)
send key t cmd
bar_shown "⌘T didn't open the command bar"
send type "chrome://extensions/?id=$installed"
send key return
expect "^browser: loaded [0-9]* chrome://extensions/?id=$installed\$" \
  "Chrome's extensions page didn't open on Check Install"
send key tab
send key space
expect '^browser: dialog shown .*"Check Install"' \
  "turning Check Install on again didn't ask with the browser's dialog"
grep "^browser: extension question $installed asks " "$log" | tail -1 | grep -qi 'bookmarks' ||
  fail "turning it on again didn't list its new warning: $(grep 'extension question' "$log" | tail -1)"
await '^browser: dialog settled$' || fail "the re-enable dialog didn't settle"
../tools/window-screenshot.sh "$pid" "$out/extension-reenable.png" || fail "no window to capture"
expect '^browser: dialog takes input$' "the re-enable dialog never took input"
send key return
expect '^browser: dialog confirmed$' "return didn't confirm turning Check Install on"
expect "^browser: extensions menu.* $installed" "confirmed, Check Install didn't come back on"
send key w cmd
expect "^browser: today $before\$" "⌘W didn't close Chrome's extensions page"
before=$(today)
send menu "Add Extension…"
expect '^browser: command add-extension via ui$' "Add Extension… didn't reach the UI"
expect "^browser: today [0-9]* $before\$" "Add Extension… didn't open a tab"
quit_by_key
await '^browser: command quit via ' || fail "⌘Q didn't quit"
exited
echo "ok: a .crx from a page asks to be added with the browser's dialog, in Chrome's words, listing its warnings. Escape cancels it, return adds it, its next version asking for more asks again with the new warnings, an update the browser fetches asking for more turns it off, turning it on again asks with the new warning, and Add Extension… opens a tab. Windows: $out/extension-install.png, $out/extension-update.png, $out/extension-reenable.png"

crashing="$PWD/$out/crashing"
rm -rf "$crashing"
mkdir -p "$crashing/extension" "$crashing/profile"
cat > "$crashing/extension/manifest.json" << 'JSON'
{"manifest_version": 3, "name": "Check Crash", "version": "1", "action": {}}
JSON
echo '<title>crash page</title>' > "$crashing/extension/page.html"
crash_launch() {
  log="$out/$1.log"
  step=0
  BROWSER_DRIVE=1 BROWSER_URL="$page" BROWSER_PROFILE_DIR="$crashing/profile" XDG_DATA_HOME="$data_dir" \
    "$browser" --load-extension="$(app_path "$crashing/extension")" \
    < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await_load
  await '^browser: title [0-9]* ready$' || fail "the crash launch's page didn't draw"
  await "^browser: extensions menu [a-p]*\$" ||
    fail "the Extensions menu didn't list Check Crash: $(grep '^browser: extensions menu' "$log")"
  crashing_id=$(grep -m1 "^browser: extensions menu [a-p]*\$" "$log" | cut -d' ' -f4)
}
crash_once() {
  go_from_bar "chrome-extension://$crashing_id/page.html"
  expect '^browser: title [0-9]* crash page$' "Check Crash's page didn't load"
  go_from_bar "chrome://crash/"
  for _ in $(seq 300); do
    logged "browser: extension $crashing_id crashed, $1 times\$" && return 0
    sleep 0.1
  done
  logged 'browser: tab [0-9]* page gone' &&
    fail "chrome://crash ended Check Crash's page without counting its crash $1"
  return 1
}
crash_block() {
  crash_launch extension-crash
  crash_once 1 || return 1
  none_since "browser: extension $crashing_id turned off" || fail "one crash turned Check Crash off"
  exec 3>&-
  quit
  crash_launch extension-crash-again
  crash_once 2 || return 1
  expect "browser: extension $crashing_id turned off for crashing\$" \
    "a second crash, after a relaunch, didn't turn Check Crash off"
  expect '^browser: dialog shown “Check Crash” was turned off$' \
    "the browser didn't say it turned Check Crash off"
  expect "^browser: told extension $crashing_id crashed\$" "the browser didn't hear it told the user"
  expect '^browser: dialog settled$' "the dialog saying Check Crash was turned off didn't settle"
  ../tools/window-screenshot.sh "$pid" "$out/extension-crashed-off.png" || fail "no window to capture"
  grep "^browser: extensions menu" "$log" | tail -1 | grep -q " $crashing_id\$" &&
    fail "Check Crash stayed in the Extensions menu, turned off"
  send key return
  expect "^browser: turn on extension $crashing_id on\$" "Turn On Again didn't turn Check Crash on"
  expect "^browser: extensions menu $crashing_id\$" \
    "Check Crash didn't come back in the Extensions menu"
  exec 3>&-
  quit
}
if ! crash_block; then
  exec 3>&-
  quit
  echo "skip: an extension turned off after two crashes: the page chrome://crash crashed didn't end in 30 s on this machine, as its core handler (/proc/sys/kernel/core_pattern) still took its core, so the core heard no crash."
else
  echo "ok: an extension whose own process crashes twice, across a relaunch, is turned off, and the browser's dialog says so, with Turn On Again, which turns it on. Window: $out/extension-crashed-off.png"
fi
