# check.sh runs this at 30.

# A tab that lets go of its page (#1951) wakes still signed in. The page signs itself in, so this
# runs with Browser in the background too.
serve
log="$out/tabs-sign-in.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_DRIVE=1 BROWSER_URL="${site}session-sign-in.html?tabs&set" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
signed=$(today)
all_kept="cookie kept persistent kept local kept storage kept"
await "^browser: title $signed sign-in [a-z ]*, \(set\|drawn\)\$" ||
  fail "the session sign-in page didn't draw"
grep -q "^browser: title $signed sign-in $all_kept, set\$" "$log" ||
  fail "the session sign-in page didn't sign in: $(grep "^browser: title $signed sign-in " "$log" | tail -1)"
open_from_bar "${site}notes.txt"
send age 7200
open_from_bar "${site}notes.txt?again"
expect 'browser: idle tabs checked$' "showing a tab didn't check for tabs unseen 2 hours"
await "browser: tab $signed without its page\$" || fail "the sign-in's tab, unseen 2 hours, kept its page"
switch "3 cmd" "$signed"
expect "browser: tab $signed has its page\$" "the sign-in's tab didn't get its page back once shown"
expect "^browser: title $signed sign-in [a-z ]*, \(set\|drawn\)\$" \
  "the sign-in's tab didn't draw its page once shown"
found=$(grep "^browser: title $signed sign-in " "$log" | tail -1)
case "$found" in
  *"$all_kept, drawn") ;;
  *", set") fail "the tab that let go of its page came back signed out: its cookies and storage are all gone" ;;
  *) fail "the tab that let go of its page came back with only part of its sign-in: ${found#*sign-in }" ;;
esac
../tools/window-screenshot.sh "$pid" "$out/unloaded-sign-in.png" || fail "no window to capture"
exec 3>&-
quit
echo "ok: a tab unseen 2 hours lets go of its page and, shown again, comes back with its session" \
  "and persistent cookies, localStorage and sessionStorage ($out/unloaded-sign-in.png)."

page='data:text/html,<title>loading</title>
<script>
requestAnimationFrame(() => setTimeout(() => document.title = "ready"));
</script>'
serve
log="$out/tabs.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_DRIVE=1 BROWSER_URL="$page" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the test page didn't draw"
a=$(today)
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: tabs. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
open_from_bar "http://localhost:$port/one.html"
b=$tab
open_from_bar "http://localhost:$port/two.html"
c=$tab
[ "$(today)" = "$c $b $a" ] || fail "Today is \"$(today)\", not the tabs newest first: $c $b $a"

for _ in 1 2 3; do
  switch "3 cmd" "$a"
  switch "2 cmd" "$b"
  switch "1 cmd" "$c"
done
switch "9 cmd" "$a"
send key tab ctrl
tapped=$step
send flags
expect "^browser: selected $c in " "a quick ⌃Tab didn't show $c, the tab shown before $a" "$tapped"
expect '^browser: command recent-tab via \(page\|ui\)$' "⌃Tab didn't run Recent Tab" "$tapped"

send key w cmd
expect '^browser: command close-tab via \(page\|ui\)$' "⌘W didn't run Close Tab"
expect "^browser: today $b $a\$" "⌘W didn't close $c: Today is \"$(today)\""
send key t cmd shift
expect '^browser: command reopen-closed-tab via \(page\|ui\)$' "⇧⌘T didn't run Reopen Closed Tab"
expect "^browser: loaded [0-9]* http://localhost:$port/two.html\$" "⇧⌘T didn't bring two.html back"
reopened=$(grep "^browser: loaded [0-9]* http://localhost:$port/two.html\$" "$log" | tail -1 | cut -d' ' -f3)
expect "^browser: selected $reopened" "⇧⌘T didn't show the tab it reopened"

for _ in 1 2 3; do
  send key w cmd
  expect '^browser: command close-tab via \(page\|ui\)$' "⌘W didn't run Close Tab"
done
expect '^browser: today *$' "⌘W on every tab didn't leave the Space empty: Today is \"$(today)\""
send key t cmd
expect '^browser: ui2 field shown EmptySpace$' "⌘T in an empty Space didn't open its One Field"
field_keyboard "⌘T in an empty Space didn't give One Field the keyboard"
send type "http://localhost:$port/three.html"
send key return
expect "^browser: loaded [0-9]* http://localhost:$port/three.html\$" "the empty Space's One Field didn't open three.html"
exec 3>&-
quit
switches=$(sed -n 's/^browser: selected [0-9]* in \([0-9.]*\) ms$/\1/p' "$log" | sort -n | paste -sd' ' -)
echo "ok: One Field opens tabs newest first in Today; ⌘1-⌘9 and a quick ⌃Tab switch tabs" \
  "(${switches:-no timing} ms); ⌘W closes and ⇧⌘T reopens; closing every tab leaves an empty" \
  "Space whose ⌘T opens One Field."
