# check.sh runs this at 60.

serve
plain="plain-$(date +%s).example.com"
nearby="history-$(date +%s).localhost"
written="written-$(date +%s).example.com"
agent_opened="agent-opened-$(date +%s).example.com"
agent_moved="agent-moved-$(date +%s).example.com"
linked="linked-$(date +%s).example.com"
barred="barred-$(date +%s).example.com"
python3 -I -c '
import socket, time
server = socket.socket()
server.bind(("127.0.0.1", 0))
server.listen()
print(server.getsockname()[1], flush=True)
time.sleep(600)' > "$out/port" &
stuck=$!
for _ in $(seq 50); do
  [ -s "$out/port" ] && break
  sleep 0.1
done
[ -s "$out/port" ] || fail "the server that never answers didn't start"
page='data:text/html,<title>loading</title>
<link rel="icon" href="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAGUlEQVR42mN44GDwnxLMMGrAqAGjBgwXAwCb4E8fp7RFqwAAAABJRU5ErkJggg==">
<script>requestAnimationFrame(() => setTimeout(() => document.title = "ready"));</script>'
log="$out/history.log"
step=0
rm -f "$saved" "$launch_frame"
serve_tls example '<meta charset=utf-8><link rel=icon href="data:,"><title>Example Domain</title>
<h1>Example Domain</h1>' example.com example.org
BROWSER_DRIVE=1 BROWSER_URL="$page" "$browser" \
  --host-resolver-rules="MAP stuck.test 127.0.0.1:$(cat "$out/port"), \
MAP $plain 127.0.0.1:$port, MAP $nearby 127.0.0.1:$port, \
MAP $written 127.0.0.1:$port, MAP $agent_opened 127.0.0.1:$port, \
MAP $agent_moved 127.0.0.1:$port, MAP $linked 127.0.0.1:$port, \
MAP $barred 127.0.0.1:$port, $tls_rules" --ignore-certificate-errors-spki-list="$tls_key" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the history test page didn't draw"
tab=$(grep -m1 '^browser: today [0-9]' "$log" | cut -d' ' -f3)
await "^browser: page $tab back 0 forward 0 loading 0 data:" || fail "a fresh tab can go back or forward"
await "^browser: favicon $tab [1-9][0-9]* bytes\$" || fail "the start page's favicon didn't reach the UI"
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: history. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
back_button="158 24"
forward_button="182 24"
reload_button="206 24"

go_from_bar example.com
expect_page example.com 1 0 "after loading a page"
expect "^browser: favicon $tab 0 bytes\$" "the start page's favicon stayed on example.com"
dropped=$(grep -n "^browser: favicon $tab 0 bytes\$" "$log" | head -1 | cut -d: -f1)
loaded=$(grep -n "^browser: page $tab back 1 forward 0 loading 0 https://example.com/\$" "$log" | head -1 | cut -d: -f1)
[ "$dropped" -gt "$loaded" ] || fail "the start page's favicon went before example.com had loaded"
go_from_bar example.org
expect_page example.org 1 0 "after loading another"
../tools/window-screenshot.sh "$pid" "$out/history.png" || fail "no window to capture"
history_key left back page
expect_page example.com 1 1 "after ⌘←"
history_key right forward page
expect_page example.org 1 0 "after ⌘→"
send click $back_button
expect '^browser: command back via sidebar$' "a click on back didn't go back"
expect_page example.com 1 1 "after a click on back"
send click $forward_button
expect '^browser: command forward via sidebar$' "a click on forward didn't go forward"
expect_page example.org 1 0 "after a click on forward"
history_key left back ui
expect_page example.com 1 1 "after ⌘← with the UI focused"
history_key right forward ui
expect_page example.org 1 0 "after ⌘→ with the UI focused"
if windows; then
  echo "skip: swipe between pages: the Windows driver can't send one yet."
else
  send pageswipe $page_point back
  expect "^browser: swiped back $tab\$" "a swipe over the page didn't reach the UI"
  expect_page example.com 1 1 "after a swipe back"
  send pageswipe $page_point forward
  expect "^browser: swiped forward $tab\$" "a swipe forward over the page didn't reach the UI"
  expect_page example.org 1 0 "after a swipe forward"
  swipe=$((step + 1))
  send pageswipe $sidebar_point back
fi
history_key r reload ui
[ -z "${swipe:-}" ] || none_since '^browser: swiped' "$swipe" || fail "a swipe over the sidebar went back"
expect "^browser: loaded $tab https://example.org/\$" "⌘R didn't load the page again"
send key r cmd shift
expect '^browser: command force-reload via ui$' "⇧⌘R didn't run force-reload"
expect "^browser: loaded $tab https://example.org/\$" "⇧⌘R didn't load the page again"
expect_page example.org 1 0 "after ⇧⌘R"
for _ in $(seq 100); do
  [ "$(last 'nav shows')" = reload ] && break
  sleep 0.1
done
[ "$(last 'nav shows')" = reload ] || fail "the stop button didn't turn back into reload"
send click $reload_button
expect '^browser: command reload via sidebar$' "a click on reload didn't reload"
expect "^browser: loaded $tab https://example.org/\$" "a click on reload didn't load the page again"

send sideclick $page_point back
expect_page example.com 1 1 "after the back side button over the page"
send sideclick $page_point forward
expect_page example.org 1 0 "after the forward side button over the page"

send click $page_point
for stop in "key . cmd|page|⌘." "key escape|page|escape" "click $reload_button|sidebar|a click on stop"; do
  IFS='|' read -r action from what << EOF
$stop
EOF
  go_from_bar stuck.test
  expect "^browser: page $tab back 1 forward 0 loading 1 http://stuck.test/\$" "stuck.test didn't show as loading"
  if [ "$from" = sidebar ]; then
    ../tools/window-screenshot.sh "$pid" "$out/loading.png" || fail "no window to capture"
  fi
  send $action
  expect "^browser: command stop via $from\$" "$what while loading didn't run stop"
  expect_page example.org 1 0 "after $what stopped the load"
done

tls() {
  grep -a -c 'code 400, message Bad ' "$out/site.log" || true
}
await '^browser: settings about Version .*, on Chromium [0-9]' ||
  fail "the engine's version wasn't said"
major=$(sed -n 's/^browser: settings about .*on Chromium \([0-9]*\)\..*/\1/p' "$log" | head -1)
before=$(tls)
go_from_bar "$plain"
expect "^browser: page $tab back 1 forward 0 loading 0 http://$plain/\$" \
  "$plain didn't come to its http address: $(grep "^browser: page $tab" "$log" | tail -1)"
if [ "$major" -ge 157 ]; then
  expect "^browser: page $tab trouble network -20\$" \
    "$plain had no warning before http: $(grep "^browser: loaded $tab" "$log" | tail -1)"
  expect "^browser: loaded $tab chrome-error://chromewebdata/\$" \
    "the warning before http didn't load"
else
  expect "^browser: loaded $tab http://$plain/\$" \
    "$plain's own page didn't load over http: $(grep "^browser: loaded $tab" "$log" | tail -1)"
fi
[ "$(tls)" -gt "$before" ] || fail "$plain came to http without trying https first"
before=$(tls)
page="$plain's page"
[ "$major" -lt 157 ] || page="Chrome's warning before http"
send key l cmd
bar_shown "⌘L on $page didn't open the command bar"
send type "$nearby:$port"
send key return
bar_hidden "going to $nearby:$port didn't close the command bar"
expect "^browser: page $tab back 1 forward 0 loading 0 http://$nearby:$port/\$" \
  "$nearby:$port didn't come over http: $(grep "^browser: page $tab" "$log" | tail -1)"
[ "$(tls)" = "$before" ] || fail "$nearby:$port was tried over https"
go_from_bar "http://$written"
expect "^browser: page $tab back 1 forward 0 loading 0 http://$written/\$" \
  "http://$written didn't come to its address: $(grep "^browser: page $tab" "$log" | tail -1)"
expect "^browser: loaded $tab http://$written/\$" \
  "http://$written didn't load as written$([ "$major" -lt 157 ] || echo ", without Chrome's warning"): \
$(grep "^browser: loaded $tab" "$log" | tail -1)"
[ "$(tls)" = "$before" ] || fail "http://$written was tried over https"

upgraded() {
  expect "^browser: page $1 back [0-9]* forward 0 loading 0 http://$2/\$" \
    "$3 didn't come to http://$2/: $(grep "^browser: page $1 " "$log" | tail -1)"
  if [ "$major" -ge 157 ]; then
    expect "browser: tab $1 error -20\$" \
      "$3 to http://$2/ had no warning before http: $(grep "^browser: loaded $1 " "$log" | tail -1)"
  else
    expect "^browser: loaded $1 http://$2/\$" \
      "$3 to http://$2/ didn't load over http: $(grep "^browser: loaded $1 " "$log" | tail -1)"
  fi
  [ "$(tls)" -gt "$before" ] || fail "$3 came to http://$2/ without trying https first"
}
printf '%s' "<title>link</title><a id=go href=\"http://$linked/\">$linked</a>
<script>onload = () => setTimeout(() => go.click());</script>" > "$out/site/link.html"
before=$(tls)
go_from_bar "$nearby:$port/link.html"
expect "^browser: loaded $tab http://$nearby:$port/link.html\$" \
  "the page with the link didn't load: $(grep "^browser: loaded $tab " "$log" | tail -1)"
upgraded "$tab" "$linked" "a link"

cat > "$out/site/stored.html" << 'PAGE'
<title>loading</title><script>
const key = location.search.slice(1);
const db = () => new Promise((ok, no) => {
  const open = indexedDB.open(key, 1);
  open.onupgradeneeded = () => open.result.createObjectStore("items");
  open.onsuccess = () => ok(open.result);
  open.onerror = () => no(open.error);
});
const kept = async () => {
  const base = await db();
  const had = await new Promise(ok => {
    const get = base.transaction("items").objectStore("items").get(key);
    get.onsuccess = () => ok(get.result === 1);
    get.onerror = () => ok(false);
  });
  await new Promise(ok => {
    const put = base.transaction("items", "readwrite");
    put.objectStore("items").put(1, key);
    put.oncomplete = ok;
  });
  base.close();
  return had;
};
(async () => {
  const cookie = document.cookie.split("; ").includes(key + "=1") ? 1 : 0;
  const local = localStorage.getItem(key) === "1" ? 1 : 0;
  const entry = await kept() ? 1 : 0;
  document.cookie = key + "=1; max-age=3600; path=/";
  localStorage.setItem(key, "1");
  document.title = `stored cookie ${cookie} local ${local} idb ${entry}`;
})();
</script>
PAGE
stored_key="kept$(date +%s)"
stored() {
  expect "^browser: title $tab stored cookie ${2% * *} local $(echo "$2" | cut -d' ' -f2) idb ${2##* }\$" \
    "$3: $(grep "^browser: title $tab " "$log" | tail -1)"
}
reload_menu="$(cased 'Reload, Hard Reload, Clear Site Data and Reload')"
reload_item() {
  post rightclick $reload_button
  expect "^browser: menu shown $reload_menu\$" \
    "a right-click on reload didn't show its menu: $(grep '^browser: menu shown' "$log" | tail -1)"
  send choose "$(cased "$1")"
}
go_from_bar "http://$nearby:$port/stored.html?$stored_key"
stored "$nearby" "0 0 0" "$nearby's page found its data before it stored it"
go_from_bar "http://127.0.0.1:$port/stored.html?$stored_key"
stored 127.0.0.1 "0 0 0" "127.0.0.1's page found its data before it stored it"
send key r cmd
stored 127.0.0.1 "1 1 1" "⌘R lost the page's cookie, localStorage or IndexedDB"
for look in dark light; do
  item=Dark
  [ $look = dark ] || item=Light
  send menu "Appearance › $item"
  expect "^browser: appearance $look\$" "View › Appearance › $item didn't change the appearance"
  post rightclick $reload_button
  expect "^browser: menu shown $reload_menu\$" \
    "a right-click on reload didn't show its menu: $(grep '^browser: menu shown' "$log" | tail -1)"
  ../tools/window-screenshot.sh "$pid" "$out/reload-menu-$look.png" || fail "no window to capture"
  expect '^browser: menu window at ' "the menu's window didn't take the keyboard"
  send key escape
  expect '^browser: menu closed' "escape didn't close reload's menu"
done
send menu "Appearance › Automatic"
reload_item Reload
expect '^browser: command reload via sidebar$' "the menu's Reload didn't reload"
stored 127.0.0.1 "1 1 1" "the menu's Reload lost the page's data"
reload_item "Hard Reload"
expect '^browser: command force-reload via sidebar$' "the menu's Hard Reload didn't force a reload"
stored 127.0.0.1 "1 1 1" "the menu's Hard Reload lost the page's data"
reload_item "Clear Site Data and Reload"
expect '^browser: command clear-site-data via sidebar$' "Clear Site Data and Reload didn't run"
stored 127.0.0.1 "0 0 0" "Clear Site Data and Reload kept 127.0.0.1's cookie, localStorage or IndexedDB"
go_from_bar "http://$nearby:$port/stored.html?$stored_key"
stored "$nearby" "1 1 1" "Clear Site Data and Reload on 127.0.0.1 lost $nearby's data"
agent_steps() {
  no_agent_dialog() {
    [ "$major" -ge 157 ] || return 0
    send layout
    shown=$(since | sed -n 's/^browser: layout child //p' | head -1)
    [ -z "$shown" ] ||
      fail "a warning before http, after $1 in the agent's own Space, showed at $shown in the user's window, which shows the user's tab: $(since | grep '^browser: layout' | tr '\n' ' ')"
  }
  not_opened() {
    expect "browser: tab $1 error -20\$" \
      "$3 to http://$2/ wasn't stopped before http: $(grep "^browser: loaded $1 " "$log" | tail -1)" "$4"
    [ "$(tls)" -gt "$before" ] || fail "$3 came to http://$2/ without trying https first"
    expect "browser: tab $1 not secure, not opened: an agent's tab\$" \
      "the core didn't take the page $3 was stopped at, http://$2/, from Chrome's warning" "$4"
    entry="^browser: agent activity claude-code $1 open_page site=$2 refused: not_secure\$"
    expect "$entry" \
      "the page $3 never opened, http://$2/, had no activity entry: $(grep '^browser: agent activity claude-code ' "$log" | tail -1)" "$4"
    expect "^browser: agent logged claude-code open_page $2\$" \
      "the log didn't take the entry of http://$2/, which $3 never opened: $(grep '^browser: agent logged ' "$log" | tail -1)" "$4"
  }
  one_entry() {
    entries=$(grep -c "^browser: agent activity claude-code $1 open_page site=$2 refused: not_secure\$" "$log" || true)
    [ "$entries" = 1 ] || fail "the page $3 never opened, http://$2/, has $entries activity entries, not one"
  }
  send agentspace claude-code Claude Code
  expect '^browser: made space [1-9][0-9]* for agent claude-code$' "the driver didn't make the agent's Space"
  before=$(tls)
  send agentopen claude-code "http://$agent_opened/"
  opened=$step
  expect '^browser: agent claude-code opened [1-9][0-9]*$' "the agent didn't open http://$agent_opened/"
  agent_tab=$(sed -n 's/^browser: agent claude-code opened \([0-9]*\)$/\1/p' "$log" | tail -1)
  if [ "$major" -ge 157 ]; then
    not_opened "$agent_tab" "$agent_opened" "the agent's open_tab" "$opened"
    expect "^browser: tab $agent_tab closed\$" \
      "the tab the agent's open_tab made for http://$agent_opened/, which never opened, stayed open" "$opened"
    no_agent_dialog "its open_tab"
    one_entry "$agent_tab" "$agent_opened" "the agent's open_tab"
    printf '%s' '<title>agent</title>' > "$out/site/agent.html"
    closed_tab=$agent_tab
    send agentopen claude-code "http://$nearby:$port/agent.html"
    expect "^browser: agent claude-code opened [1-9][0-9]*\$" "the agent didn't open http://$nearby:$port/agent.html"
    agent_tab=$(sed -n 's/^browser: agent claude-code opened \([0-9]*\)$/\1/p' "$log" | tail -1)
    [ "$agent_tab" != "$closed_tab" ] || fail "the agent's second open_tab opened no tab of its own"
    expect "^browser: loaded $agent_tab http://$nearby:$port/agent\\.html\$" \
      "the agent's tab didn't load http://$nearby:$port/agent.html: $(grep "^browser: loaded $agent_tab " "$log" | tail -1)"
  else
    upgraded "$agent_tab" "$agent_opened" "the agent's open_tab"
  fi
  before=$(tls)
  send agentnavigate claude-code "$agent_tab" "http://$agent_moved/"
  moved=$step
  expect "^browser: agent claude-code navigated $agent_tab: 1\$" \
    "the core didn't take the agent's navigate to http://$agent_moved/"
  if [ "$major" -ge 157 ]; then
    not_opened "$agent_tab" "$agent_moved" "the agent's navigate" "$moved"
    expect "^browser: page $agent_tab back 0 forward 1 loading 0 http://$nearby:$port/agent\\.html\$" \
      "the agent's tab wasn't put back on http://$nearby:$port/agent.html after its navigate to http://$agent_moved/ never opened: $(grep "^browser: page $agent_tab " "$log" | tail -1)" "$moved"
    no_agent_dialog "its navigate"
    one_entry "$agent_tab" "$agent_moved" "the agent's navigate"
    agent_at="put back from a page that never opened"
  else
    upgraded "$agent_tab" "$agent_moved" "the agent's navigate"
    agent_at="loaded over http"
  fi
  send key l cmd
  bar_shown "⌘L in the user's window, with the agent's tab $agent_at, didn't open the command bar"
  send key escape
  bar_hidden "escape didn't close the command bar ⌘L opened in the user's window"
}
warning_box() {
  send layout
  warning=$(sed -n "/^browser: drive $step: /,\$p" "$log" | sed -n 's/^browser: layout child //p' |
    head -1)
  [ -n "$warning" ] || fail "Chrome's warning before http wasn't a dialog over the page"
  warning_x=${warning%%,*} warning_y=${warning#*,}
  warning_y=${warning_y%% *} warning_size=${warning#* }
  warning_width=${warning_size%%x*} warning_height=${warning_size#*x}
  window_height=$(sed -n "/^browser: drive $step: /,\$p" "$log" |
    sed -n 's/^browser: layout content [0-9]*x\([0-9]*\).*/\1/p' | head -1)
}
warned() {
  go_from_bar "$plain"
  expect "^browser: loaded $tab chrome-error://chromewebdata/\$" "$plain's warning before http didn't load again"
  [ "$(grep "^browser: page $tab trouble " "$log" | tail -1)" = "browser: page $tab trouble network -20" ] ||
    expect "^browser: page $tab trouble network -20\$" "$plain had no warning before http again"
  send state
  echo "note: with Chrome's warning before http up, the keyboard is in $key, on $focus"
  [ "$key" != NativeWidgetMacNSWindow ] || return 0
  warning_box
  send click $((warning_x + warning_width / 2)) $((warning_y + 8))
  [ "$key" = NativeWidgetMacNSWindow ] ||
    fail "a click on Chrome's warning before http at $warning didn't give it the keyboard: $key, $focus"
}
route=page
[ "$(uname)" != Darwin ] || route=ui
ran_on_warning() {
  ran_once "$1" "$2 on Chrome's warning before http"
  since | grep -q "^browser: command $1 via $route\$" ||
    fail "$2 on Chrome's warning before http ran $1 $(since | sed -n "s/^browser: command $1 //p"), not via $route"
}
if [ "$major" -ge 157 ]; then
  printf '%s' '<title>beside</title>
<input id=field style="position:fixed;inset:0;font-size:40px" oninput="document.title = `beside has ${field.value}`">
<script>
onblur = () => document.title = "beside blurred";
requestAnimationFrame(() => requestAnimationFrame(() => document.title = "beside ready"));
</script>' > "$out/site/beside.html"
  go_from_bar "$nearby:$port/beside.html"
  expect "^browser: title $tab beside ready\$" "$nearby:$port/beside.html didn't draw"
  beside=$tab
  send menu Add Split View
  expect '^browser: command add-split via ' "Add Split View didn't run"
  bar_shown "Add Split View didn't open the command bar"
  send type "$plain"
  send key return
  opened=$step
  expect "^browser: splits .*$beside+[0-9][0-9]*" \
    "$plain didn't open beside $nearby:$port/beside.html: $(grep '^browser: splits' "$log" | tail -1)"
  warned_tab=$(grep '^browser: splits' "$log" | tail -1 | grep -o "$beside+[0-9]*" | cut -d+ -f2)
  expect "^browser: loaded $warned_tab chrome-error://chromewebdata/\$" "$plain's warning before http didn't load in the new pane"
  for _ in $(seq 50); do
    send layout
    sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q '^browser: layout child ' && break
    sleep 0.1
  done
  warning_box
  panes=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout' |
    grep -o 'WebContentsViewCocoa [0-9,]* [0-9x]*' | sed 's/^WebContentsViewCocoa //')
  [ "$(echo "$panes" | wc -l)" -eq 2 ] ||
    fail "the layout didn't show two pages beside each other: $(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout')"
  send click $((warning_x + warning_width / 2)) $((warning_y + 8))
  send state
  [ "$key" = NativeWidgetMacNSWindow ] ||
    fail "a click on Chrome's warning before http at $warning, beside a page in a split, didn't give it the keyboard: $key, $focus"
  expect "browser: tab dialog's keys heard\$" \
    "the core never heard the keys of $warned_tab's warning before http, so it can't ask the app about its shortcuts: $(since "$opened" | grep -e '^browser: drive' -e '^browser: selected' -e 'browser: tab dialog' | tail -4 | tr '\n' ' ')" \
    "$opened"
  send key 1 ctrl shift
  shortcut=$step
  expect "^browser: selected $beside in [0-9.]* ms\$" \
    "Go to Pane 1 (⌃⇧1) on $warned_tab's warning before http, in a split, didn't focus the pane beside it: $(since "$shortcut" | grep -e '^browser: drive' -e '^browser: command ' -e '^browser: selected' -e 'browser: tab dialog let' | tail -4 | tr '\n' ' ')"
  since "$shortcut" | grep -q '^browser: command focus-pane via ' ||
    fail "⌃⇧1 on $warned_tab's warning before http focused the pane beside it, but not as Go to Pane 1: $(since "$shortcut" | grep '^browser: command ' | tr '\n' ' ')"
  ! windows || expect "^browser: a tab's dialog hid with the keyboard, which goes to its window\$" \
    "the warning before http hid after Go to Pane 1 with the keyboard, which its window didn't get"
  send key 2 ctrl shift
  expect "^browser: selected $warned_tab in [0-9.]* ms\$" \
    "Go to Pane 2 (⌃⇧2), after ⌃⇧1 on its warning before http, didn't focus $warned_tab's pane again: $(since "$shortcut" | grep -e '^browser: drive' -e '^browser: command ' -e '^browser: selected' | tail -4 | tr '\n' ' ')"
  for _ in $(seq 50); do
    send layout
    sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q '^browser: layout child ' && break
    sleep 0.1
  done
  warning_box
  send click $((warning_x + warning_width / 2)) $((warning_y + 8))
  send state
  [ "$key" = NativeWidgetMacNSWindow ] ||
    fail "a click on Chrome's warning before http at $warning, shown again by Go to Pane 2, didn't give it the keyboard: $key, $focus"
  pane=$(echo "$panes" | sed -n 1p)
  pane_x=${pane%%,*} pane_y=${pane#*,}
  pane_y=${pane_y%% *}
  send click $((pane_x + 100)) $((pane_y + 100))
  clicked=$step
  expect "^browser: selected $beside\$" "a click on the page beside $warned_tab's warning before http didn't focus its pane"
  send state
  send key x
  send key y
  expect "^browser: title $beside beside has xy\$" \
    "typing after a click on the page beside $warned_tab's warning before http didn't reach that page: the keyboard is in $key, on $focus: $(since "$clicked" | grep -e '^browser: drive' -e "^browser: title $beside " | tail -6 | tr '\n' ' ')"
  since "$clicked" | grep -q "^browser: title $beside beside blurred\$" &&
    fail "the page beside $warned_tab's warning before http lost the keyboard after the click into it: $(since "$clicked" | grep -e '^browser: drive' -e "^browser: title $beside " | tail -6 | tr '\n' ' ')"
  pane=$(echo "$panes" | sed -n 2p)
  pane_x=${pane%%,*} pane_y=${pane#*,}
  pane_y=${pane_y%% *} pane_h=${pane#*x}
  send click $((pane_x + 100)) $((pane_y + pane_h - 60))
  pressed=$step
  expect "^browser: selected $warned_tab\$" \
    "a click on $warned_tab's page below its warning before http, beside a page in a split, didn't focus its pane: $(since "$pressed" | grep -e '^browser: drive' -e '^browser: selected' -e "^browser: title $beside " | tail -6 | tr '\n' ' ')"
  expect "^browser: title $beside beside blurred\$" "the page beside kept the keyboard after a click on $warned_tab's page below its warning before http"
  for _ in $(seq 50); do
    send layout
    sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q '^browser: layout child ' && break
    sleep 0.1
  done
  warning_box
  send state
  [ "$key" = NativeWidgetMacNSWindow ] ||
    fail "a click on $warned_tab's page below its warning before http focused its pane, but the warning at $warning didn't take the keyboard: it's in $key, on $focus"
  send key z
  send state
  since "$pressed" | grep -q "^browser: title $beside beside has xyz\$" &&
    fail "a key after a click on $warned_tab's page below its warning before http reached the page beside it"
  since "$pressed" | grep -q "^browser: page $warned_tab back [01] forward [01] loading 1 " &&
    fail "a click on $warned_tab's page below its warning before http reached the page under the warning: $(since "$pressed" | grep "^browser: page $warned_tab " | tail -3 | tr '\n' ' ')"
  send key 1 ctrl shift
  again=$step
  expect "^browser: selected $beside in [0-9.]* ms\$" \
    "Go to Pane 1 (⌃⇧1) on $warned_tab's warning before http, shown again as its pane took the focus, didn't focus the pane beside it: $(since "$again" | grep -e '^browser: drive' -e '^browser: command ' -e '^browser: selected' -e 'browser: tab dialog let' | tail -4 | tr '\n' ' ')"
  send key w cmd
  expect "^browser: tab $beside closed\$" "⌘W didn't close the pane beside $warned_tab's warning before http"
  expect "^browser: panes $warned_tab\$" "⌘W on the pane beside the warning didn't leave $warned_tab alone"
  tab=$warned_tab
  if [ "$(uname)" = Darwin ]; then
    send state
    if [ "$key" != NativeWidgetMacNSWindow ]; then
      send layout
      fail "Chrome's warning before http wasn't shown again with the keyboard once ⌘W closed the pane beside it: the keyboard is in $key, on $focus, and the window's children are$(since | sed -n 's/^browser: layout child / /p' | tr '\n' ',')"
    fi
  fi
fi
if [ "$major" -ge 157 ]; then
  warned
  send key t cmd
  expect '^browser: command new-tab via ' "⌘T on Chrome's warning before http didn't reach the UI"
  bar_shown "⌘T on Chrome's warning before http didn't open the command bar"
  ran_on_warning new-tab "one ⌘T"
  if [ "$(uname)" = Darwin ]; then
    send state
    [ "$key" = GPUIPanel ] && [ "$focus" = GPUIView ] ||
      fail "⌘T on Chrome's warning before http opened the command bar without the keyboard, which is in $key, on $focus"
  else
    echo "skip: which window has the keyboard as the command bar opens and closes over Chrome's warning before http: the warning is a window of its own on the Mac alone, and here the second tab's address typed into the bar shows the bar has it."
  fi
  send key escape
  escaped=$step
  bar_hidden "escape didn't close the command bar ⌘T opened"
  send state
  sed -n "/^browser: drive $escaped: /,\$p" "$log" | grep -q "^browser: page $tab back [01] forward [01] loading 1 " &&
    fail "escape closing the command bar over Chrome's warning before http also left the warning"
  [ "$(grep "^browser: page $tab trouble " "$log" | tail -1)" = "browser: page $tab trouble network -20" ] ||
    fail "Chrome's warning before http went as escape closed the command bar over it: $(grep "^browser: page $tab trouble " "$log" | tail -1)"
  if [ "$(uname)" != Linux ]; then
    [ "$key" = NativeWidgetMacNSWindow ] ||
      fail "the command bar closing over Chrome's warning before http gave the keyboard to $key, on $focus, not back to the warning"
  fi
  if windows; then
    send key f6
    expect '^browser: sidebar keyed ' "F6 from Chrome's warning before http didn't ring the tab's row"
    send state
    in_browser AccessKitSubclassOfGPUIView "after F6 over Chrome's warning before http"
    send key tab
    expect '^browser: sidebar keys left by tab$' \
      "Tab after F6 over Chrome's warning before http didn't reach the ring: the warning took the keyboard back from it"
    expect '^browser: ring gave the page its first control$' \
      "Tab from the ring didn't go into the page under Chrome's warning before http"
    send key return
    expect "^browser: page $tab trouble fine\$" \
      "Return after Tab from the ring didn't leave Chrome's warning before http: the page under it had the keyboard, not the warning"
    warned
  fi
  warning_box
  below=$((warning_y + warning_height + 40))
  [ "$below" -lt $((window_height - 30)) ] ||
    fail "no page showed below Chrome's warning before http, at $warning in a window $window_height high, to click"
  send click $((warning_x + warning_width / 2)) "$below"
  kept=$tab
  send key t cmd
  bar_shown "⌘T after a click on the page beside Chrome's warning before http didn't open the command bar for a second tab"
  send type "$nearby:$port"
  send key return
  expect "^browser: today [0-9][0-9]* $kept\$" "the second tab didn't open over $kept: Today is \"$(today)\""
  tab=$(today | cut -d' ' -f1)
  expect "^browser: loaded $tab http://$nearby:$port/\$" "$nearby:$port didn't load in the second tab"
  warned
  send key w cmd
  expect '^browser: command close-tab via ' "⌘W on Chrome's warning before http didn't reach the UI"
  expect_tabs "$kept" "$kept" "after one ⌘W on Chrome's warning before http"
  ran_on_warning close-tab "one ⌘W"
  send key l cmd
  bar_shown "⌘L after ⌘W closed a tab on Chrome's warning before http didn't open the command bar over tab $kept, on its own warning (#3167)"
  send key escape
  bar_hidden "escape didn't close the command bar ⌘L opened after the ⌘W"
  away_and_back() {
    rm -f "$out/cover-front" "$out/other-window.log"
    python3 -I -u check/app-windows.py cover "$(cat "/proc/$pid/winpid")" aside \
      "$(cygpath -w "$out/cover-front")" > "$out/other-window.log" 2>&1 &
    other=$!
    started=$SECONDS
    while [ $((SECONDS - started)) -lt 30 ]; do
      grep -q '^cover ' "$out/other-window.log" 2> /dev/null && break
      sleep 0.1
    done
    grep -q '^cover .*, foreground away$' "$out/other-window.log" 2> /dev/null ||
      fail "another app's window didn't open and take the foreground from ilo's, in $((SECONDS - started)) s: $(cat "$out/other-window.log" 2>&1)"
    send move $2
    case $1 in
      taskbar) how="coming back from another app with the pointer at $2" && touch "$out/cover-front" ;;
      press) how="a press at $2 from another app" && echo press > "$out/cover-front" ;;
    esac
    wait "$other" ||
      fail "another app's window didn't give ilo's back the foreground: $(cat "$out/other-window.log")"
    back=$step
  }
  back_from_another_app() {
    send click $((warning_x + warning_width / 2)) $((warning_y + warning_height + 40))
    clicked=$step
    for _ in $(seq 50); do
      [ "$key" = NativeWidgetMacNSWindow ] && break
      sleep 0.1
      send state
    done
    [ "$key" = NativeWidgetMacNSWindow ] ||
      fail "a click on the page beside Chrome's warning before http left the keyboard in $key, on $focus, not in the warning: $(since "$clicked" | grep '^browser: drive' | tail -3 | tr '\n' ' ')"
    away_and_back "$1" "$2"
    case $3 in
      warning) wanted=NativeWidgetMacNSWindow ;;
      ui) wanted=BrowserCoreNSWindow ;;
    esac
    for _ in $(seq 50); do
      send state
      [ "$active" = 1 ] && [ "$key" = "$wanted" ] && break
      sleep 0.1
    done
    send state
    [ "$active" = 1 ] && [ "$key" = "$wanted" ] ||
      fail "$how left the keyboard in $key, on $focus (active $active), where $kept's warning before http had it, not in the $3: $(since "$back" | grep '^browser: drive' | tail -3 | tr '\n' ' ')"
    [ "$3" = warning ] ||
      in_browser AccessKitSubclassOfGPUIView "$how, beside $kept's warning before http"
    send key t cmd
    bar_shown "⌘T after $how, beside Chrome's warning before http, didn't open the command bar"
    send key escape
    bar_hidden "escape didn't close the command bar ⌘T opened after $how"
  }
  if windows; then
    back_from_another_app taskbar "$sidebar_point" warning
    back_from_another_app press "$((warning_x + warning_width / 2)) $((warning_y + warning_height + 40))" warning
    back_from_another_app press "$sidebar_point" ui
    send key n cmd
    expect '^browser: window opened [0-9]' "⌘N didn't open a second window"
    new_window_bar
    send window "$(grep -c '^browser: window opened ' "$log")"
    resting_key t "second window"
    send insert "${site}notes.txt"
    send key return
    expect "^browser: loaded [0-9]* ${site}notes.txt\$" "the second window didn't load ${site}notes.txt"
    back_in_second() {
      away_and_back taskbar "$sidebar_point"
      for _ in $(seq 50); do
        send state
        [ "$active" = 1 ] && [ "$key" = BrowserCoreNSWindow ] && [ "$focus" = "$1" ] && break
        sleep 0.1
      done
      [ "$active" = 1 ] && [ "$key" = BrowserCoreNSWindow ] && [ "$focus" = "$1" ] ||
        fail "the second window coming back from another app by the taskbar left the keyboard in $key, on $focus (active $active), where the $2 had it: $(since "$back" | grep '^browser: drive' | tail -3 | tr '\n' ' ')"
    }
    send click $page_point
    in_browser RenderWidgetHostViewCocoa "after a press on the second window's page"
    send key f6
    expect '^browser: sidebar keyed ' "F6 with the second window's page focused didn't give the sidebar the keyboard"
    in_browser AccessKitSubclassOfGPUIView "after F6 from the second window's page"
    back_in_second AccessKitSubclassOfGPUIView "sidebar, after a press on the page and F6,"
    send click $sidebar_point
    in_browser AccessKitSubclassOfGPUIView "after a press on the second window's sidebar"
    send key f6
    expect '^browser: sidebar keyed ' "F6 with the second window's sidebar focused didn't ring a row"
    send key escape
    expect '^browser: sidebar keys left by escape$' "escape didn't take F6's sidebar keyboard away in the second window"
    in_browser RenderWidgetHostViewCocoa "after escape left the second window's sidebar"
    back_in_second RenderWidgetHostViewCocoa "page, after a press on the sidebar, F6 and escape,"
    send key w cmd shift
    expect '^browser: window closed [0-9]' "⇧⌘W didn't close the second window"
    send window 1
  fi
  send click $sidebar_point
  in_browser AccessKitSubclassOfGPUIView "a click on the sidebar beside $kept's warning before http"
  warning_box
  send click $((warning_x + warning_width / 2)) $((warning_y + warning_height + 40))
  clicked=$step
  send key t cmd
  bar_shown \
    "⌘T after a click on the sidebar, then the page beside Chrome's warning before http, didn't open the command bar: $(since "$clicked" | grep -e '^browser: drive' -e '^browser: command ' | tr '\n' ' ')"
  send key escape
  bar_hidden "escape didn't close the command bar ⌘T opened beside the warning"
  tab=$kept
  rm -f "$out/site/held.go"
  printf '%s' "<title>held link</title><a id=go href=\"http://$barred/\">$barred</a>
<script>fetch('/held').then(() => go.click());</script>" > "$out/site/held-link.html"
  go_from_bar "$nearby:$port/held-link.html"
  expect "^browser: loaded $tab http://$nearby:$port/held-link.html\$" \
    "the page whose link waits for /held didn't load: $(grep "^browser: loaded $tab " "$log" | tail -1)"
  served "^GET chromium [^ ]*/held " "the page's wait for /held didn't reach the check's server"
  send key l cmd
  bar_shown "⌘L didn't open the command bar over the page whose link waits"
  opened=$step
  before=$(tls)
  touch "$out/site/held.go"
  upgraded "$tab" "$barred" "the link followed with the command bar open"
  expect "^browser: loaded $tab chrome-error://chromewebdata/\$" \
    "Chrome's warning before http for $barred didn't load under the command bar"
  send state
  ! (step=$opened && event_now ui overlay.hidden command-bar) ||
    fail "the command bar closed as Chrome's warning before http first showed under it: $(since "$opened" | grep -e '^browser: drive' -e '^browser: command bar' | tr '\n' ' ')"
  send type "$nearby:$port"
  send key return
  returned=$step
  expect "^browser: command bar go http://$nearby:$port/\$" \
    "Return in the command bar, over the warning that first showed under it, didn't go from the bar: $(since "$returned" | grep -e '^browser: drive' -e '^browser: command ' -e "^browser: page $tab " | tr '\n' ' ')"
  bar_hidden "going to $nearby:$port from the bar over the warning didn't close it"
  expect "^browser: loaded $tab http://$nearby:$port/\$" \
    "$nearby:$port, typed in the bar over the warning, didn't load: $(grep "^browser: loaded $tab " "$log" | tail -1)"
  if since "$returned" | grep -q -e "^browser: loaded $tab http://$barred/\$" \
    -e "^browser: page $tab back [0-9]* forward [0-9]* loading [01] http://$nearby:$port/held-link.html\$"; then
    fail "Return in the command bar also pressed a button of the warning under it: $(since "$returned" | grep "^browser: \(page\|loaded\) $tab " | tr '\n' ' ')"
  fi
fi

[ -z "${kept:-}" ] || tab=$kept
go_from_bar "$nearby:$port"
expect "^browser: loaded $tab http://$nearby:$port/\$" \
  "$nearby:$port didn't load before the agent's steps: $(grep "^browser: loaded $tab " "$log" | tail -1)"
agent_steps
exec 3>&-
quit
kill "$stuck"
kill "$tls" 2> /dev/null || true
tls=
examples=$(sed -n 's|^browser: loaded [0-9]* \(https\{0,1\}://example\.[a-z]*/.*\)$|\1|p' "$log" | sort -u)
[ -n "$examples" ] || fail "the launch loaded no example.com or example.org page"
for url in $examples; do
  grep -qxF "example: GET $url" "$out/example-tls.log" ||
    fail "$url loaded, but not from the run's server: $(grep -v '^example: ' "$out/example-tls.log" | tail -3)"
done
echo "ok: the example.com and example.org pages the launch loaded came from the run's own server: $(echo $examples)"
echo "ok: ⌘← ⌘→ and the header's buttons go back and forward, with the page or the UI focused, and so does a swipe over the page but not over the sidebar; reload and force reload load the page again; ⌘., escape and the stop button stop a load; the row keeps a page's favicon until the next page has loaded without one; a host typed in the command bar goes over https first and then http, or from Chromium 157 Chrome's warning before http, where ⌘L, ⌘T and ⌘W reach the UI and escape closes the command bar alone, ⌘L still opens it after ⌘W closed a warned tab over another, and the bar keeps Return as a warning first shows under it, and a local one goes over http at once; a link and an agent's open_tab and navigate to http:// go over https first, and ⌘L still opens the command bar with the agent's tab at its last load; a right-click on reload lists Reload, Hard Reload and Clear Site Data and Reload, which each reload, the last with the site's cookie, localStorage and IndexedDB gone and another site's kept. Windows: $out/history.png, $out/loading.png, $out/reload-menu-dark.png, $out/reload-menu-light.png"
