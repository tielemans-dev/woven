# check.sh runs this at 20.

page='data:text/html,<title>loading</title>
<textarea id=text autofocus style="font:24px system-ui;width:95%25;height:90vh"></textarea>
<script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
text.oninput = () => document.title = "value " + text.value;
addEventListener("keydown", e => {
  if (e.key == "Escape") document.title = "page saw escape";
});
</script>'
serve
log="$out/keys.log"
step=0
rm -f "$saved" "$launch_frame" "$(dirname "$saved")/Shortcuts"
BROWSER_DRIVE=1 BROWSER_URL="$page" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
for _ in $(seq 3000); do
  grep -q '^browser: first frame at ' "$log" && break
  kill -0 "$pid" 2>/dev/null || fail "the app exited"
  sleep 0.005
done
send key t cmd
if [ "$active" = 1 ]; then
  expect '^browser: ui2 field shown ' "⌘T as the window came on screen didn't open One Field"
  send key escape
  expect '^browser: ui2 modal hidden$' "escape didn't close the One Field ⌘T opened at launch"
  launch_field="ok: ⌘T as the window comes on screen opens One Field, and escape closes it."
else
  launch_field="skip: ⌘T at launch. Browser wasn't the active app."
fi
await_load
await '^browser: title [0-9]* ready$' || fail "the test page didn't draw"
first=$(today | cut -d' ' -f1)

send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "$launch_field"
  echo "skip: keyboard and focus. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
[ "$focus" = RenderWidgetHostViewCocoa ] || fail "a click on the page left focus on $focus"
send type abc
expect '^browser: title [0-9]* value abc$' "typing didn't reach the focused page"

send key t cmd
expect '^browser: command new-tab via \(page\|ui\)$' "⌘T with the page focused didn't run New Tab"
field_keyboard "⌘T with the page focused didn't give One Field the keyboard"
send type xyz
send key escape
expect '^browser: ui2 modal hidden$' "escape didn't close One Field"
send state
[ "$focus" = RenderWidgetHostViewCocoa ] ||
  fail "escape from One Field left the keyboard in $key, on $focus, not the page"
send type d
expect '^browser: title [0-9]* value abcd$' \
  "the page didn't take the keyboard back after escape, or One Field's text reached it: $(grep '^browser: title [0-9]* value ' "$log" | tail -1)"
! grep -q '^browser: title [0-9]* page saw escape$' "$log" ||
  fail "escape in One Field reached the page"

send key l cmd
expect '^browser: command edit-url via \(page\|ui\)$' "⌘L with the page focused didn't run Edit URL"
expect '^browser: ui2 field shown Address$' "⌘L didn't open One Field over the address"
field_keyboard "⌘L didn't give One Field the keyboard"
send type "http://localhost:$port/one.html"
send key return
expect '^browser: ui2 field opens Address$' "return in One Field over the address didn't go"
expect "^browser: loaded $first http://localhost:$port/one.html\$" \
  "⌘L, a URL and return didn't load it in the same tab, replacing the address"
[ "$(today)" = "$first" ] || fail "⌘L opened a tab: Today is \"$(today)\", not \"$first\""

open_from_bar "http://localhost:$port/two.html"
second=$tab
[ "$(today)" = "$second $first" ] || fail "Today is \"$(today)\", not two.html's tab over one.html's"
switch "2 cmd" "$first"
switch "1 cmd" "$second"
send key w cmd
expect '^browser: command close-tab via \(page\|ui\)$' "⌘W didn't run Close Tab"
expect "^browser: today $first\$" "⌘W didn't close two.html's tab: Today is \"$(today)\""
expect "^browser: selected $first" "⌘W didn't show the tab left"
send key t cmd shift
expect '^browser: command reopen-closed-tab via \(page\|ui\)$' "⇧⌘T didn't run Reopen Closed Tab"
expect "^browser: loaded [0-9]* http://localhost:$port/two.html\$" "⇧⌘T didn't bring two.html back"

send key , cmd
expect '^browser: command settings via \(page\|ui\)$' "⌘, didn't run Settings"
expect '^browser: ui2 settings opened$' "⌘, didn't open Settings"
settings_ime="skip: composing in Settings' search. The driver's input method is Linux's here."
if [ "$(uname)" = Linux ]; then
  settings_typing() {
    why=$1
    shift
    send state
    typing=$(since | sed -n 's/^browser: ui2 state .*"settings_typing":\({[^}]*}\).*/\1/p' | tail -1)
    [ -n "$typing" ] || fail "$why, and Settings didn't say what it types into"
    for want in "$@"; do
      case $typing in *"$want"*) ;; *) fail "$why: Settings' search is $typing" ;; esac
    done
  }
  settings_typing "⌘, opened Settings with something typed" '"text":""' '"composing":false'
  logged '"key_window":"settings"' || fail "⌘, didn't give Settings the keyboard: $(since | grep '^browser: ui2 state' | tail -1)"
  send ime on
  send type zoom
  settings_typing "composing \"zoom\" didn't reach Settings' search" '"text":"zoom"' '"composing":true'
  send key return
  settings_typing "return didn't commit the composition to Settings' search" '"text":"zoom"' \
    '"composing":false'
  case $typing in *'"results":0'* | *'"results":null'*) fail "Settings found nothing for \"zoom\": $typing" ;; esac
  none_since '^browser: ui2 settings Set' || fail "return while composing changed a setting"
  send type xy
  settings_typing "composing after the commit didn't add to it" '"text":"zoomxy"' '"composing":true'
  send key escape
  settings_typing "escape while composing didn't end only the composition" '"text":"zoom"' \
    '"composing":false'
  none_since '^browser: ui2 settings closed$' || fail "escape while composing closed Settings"
  send ime off
  send key escape
  settings_typing "escape didn't clear Settings' search" '"text":""'
  send key escape
  expect '^browser: ui2 settings closed$' "escape on an empty search didn't close Settings"
  send state
  expect '"settings_typing":null' "Settings still says it types after it closed"
  send key t cmd
  field_keyboard "⌘T after Settings closed didn't give One Field the keyboard"
  send ime on
  send type ab
  [ "$marked" = 0,2 ] || fail "after Settings closed, One Field didn't take the composition: marked $marked"
  send key return
  send ime off
  send key escape
  expect '^browser: ui2 modal hidden$' "escape didn't close One Field after Settings"
  ! grep -q "input method isn't active" "$log" ||
    fail "the driver's input method found no text input: $(grep "input method isn't active" "$log" | head -1)"
  settings_ime="ok: Settings' search composes, commits, cancels and finds settings through the input method, and One Field composes after Settings closes."
fi
exec 3>&-
quit
switches=$(sed -n 's/^browser: selected [0-9]* in \([0-9.]*\) ms$/\1/p' "$log" | paste -sd' ' -)
echo "$launch_field"
echo "ok: the page takes keys after a click; ⌘T opens One Field with the keyboard and escape gives" \
  "it back to the page untouched; ⌘L replaces the address in place; ⌘1 and ⌘2 switch tabs" \
  "(${switches:-no timing} ms); ⌘W closes, ⇧⌘T reopens; ⌘, opens Settings."
echo "$settings_ime"
