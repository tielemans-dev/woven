# check.sh runs this at 204.

if ! engine_has ../core/native_ad_block.cc ../core/ad_block.cc; then
  echo "skip: adblock-page. This engine is from before the native ad blocker's page warning or" \
    "its carry-over of My filters."
  exit 0
fi
serve
site_from=$(($(wc -l < "$out/site.log") + 1))
site_since() {
  tail -n +"$site_from" "$out/site.log"
}
printf '%s' '<title>the blocked page</title>' > "$out/site/blocked.html"
printf '%s' '<title>the opener</title>
<a id=link href="popup.html" target="_blank" style="position:fixed;inset:0 0 0 100px">a pop-up</a>
<script>
link.onmousedown = () => document.title = "the opener pressed";
onblur = () => document.title = "the opener blurred";
onkeydown = event => document.title = "the opener has " + event.key;
requestAnimationFrame(() => requestAnimationFrame(() => document.title = "the opener ready"));
</script>' > "$out/site/opener.html"
printf '%s' '<title>the pop-up</title>' > "$out/site/popup.html"
said() {
  printf '<script>
onmousedown = () => document.title = "%s pressed";
requestAnimationFrame(() => requestAnimationFrame(() => document.title = "%s ready"));
</script>' "$1" "$1"
}
printf '%s' '<title>the held opener</title>
<a href="held" target="_blank" style="position:fixed;inset:0">a pop-up let through</a>' \
  > "$out/site/opener-held.html"
said "the held opener" >> "$out/site/opener-held.html"
printf '%s' '<title>the script opener</title>
<script>onclick = () => open("held")</script>' > "$out/site/opener-open.html"
said "the script opener" >> "$out/site/opener-open.html"
printf '%s' '<title>the blank opener</title>
<script>onclick = () => { open("").location = "popup.html" }</script>' > "$out/site/opener-blank.html"
said "the blank opener" >> "$out/site/opener-blank.html"
printf '%s' '<title>headers</title>
<script>var ran = [];</script>
<script src="headed?x-ad=1&n=a"></script>
<script src="headed?x-ad=0&n=b"></script>
<script src="headed?x-ad=1&to=headed%3Fn%3Dc"></script>
<script>document.title = "ran " + ran.join(" ");</script>' > "$out/site/headers.html"
printf '%s' 'self.checkAd = true;' > "$out/site/check-ad.js"
printf '%s' '<title>loading</title><script src="check-ad.js"></script>
<script>document.title = self.checkAd ? "ad script ran" : "ad script blocked";</script>' \
  > "$out/site/ad.html"
blocked="http://localhost:$port/blocked.html"
filters="$(printf '%s\n' localhost '/popup.html$popup' '/headed?$script,header=x-ad:1' \
  '/check-ad.js')"
profile_dir="$PWD/$out/adblock-page/profile"
rm -rf "$profile_dir"
mkdir -p "$profile_dir"
log="$out/adblock-page.log"
step=0
BROWSER_DRIVE=1 BROWSER_URL="$blocked" BROWSER_PROFILE_DIR="$profile_dir" \
  "$browser" --ad-block-engine=native --ad-block-filters="$filters" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
tab=$(today | cut -d' ' -f1)
await "^browser: title $tab Page blocked\$" ||
  fail "the listed page didn't show the warning: $(grep "^browser: title $tab " "$log" | tail -1)"
site_since | grep -q '/blocked\.html' && fail "the listed page reached the server"
warning_shown() {
  if windows; then
    to_bmp "$1" "$out/warning.bmp" || fail "PowerShell couldn't read $1"
  elif [ "$(uname)" = Linux ]; then
    magick "$1" BMP3:"$out/warning.bmp" || fail "ImageMagick couldn't read $1"
  else
    sips -s format bmp "$1" --out "$out/warning.bmp" > /dev/null || fail "sips couldn't read $1"
  fi
  python3 -I - "$out/warning.bmp" << 'PY'
import struct, sys
data = open(sys.argv[1], "rb").read()
offset, = struct.unpack_from("<I", data, 10)
width, height, _, bits = struct.unpack_from("<iiHH", data, 18)
stride = (bits * width + 31) // 32 * 4
def at(x, y):
    row = y if height < 0 else abs(height) - 1 - y
    i = offset + row * stride + x * bits // 8
    return data[i:i + 3]
# The card's own colour, high in its right half, against its middle, where the heading, the
# address and Open anyway are.
card = at(int(width * 0.9), int(abs(height) * 0.2))
marks = (sum(abs(a - b) for a, b in zip(at(x, y), card)) > 150
         for y in range(int(abs(height) * 0.4), int(abs(height) * 0.6), 2)
         for x in range(int(width * 0.45), int(width * 0.75), 2))
sys.exit(0 if any(marks) else 1)
PY
}
shown=
for _ in $(seq 100); do
  ../tools/window-screenshot.sh "$pid" "$out/adblock-page.png" || fail "no window to capture"
  warning_shown "$out/adblock-page.png" && shown=1 && break
  sleep 0.1
done
[ -n "$shown" ] || fail "the warning's page never drew its warning: $out/adblock-page.png"

send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: adblock-page, after the warning. Browser wasn't the active app, so the page didn't get its keys."
  exit 0
fi
send key tab
send key space
expect "^browser: title $tab the blocked page\$" \
  "Open anyway didn't open the page: $(grep "^browser: title $tab " "$log" | tail -1)"
served '/blocked\.html' "Open anyway didn't ask the server for the page"
../tools/window-screenshot.sh "$pid" "$out/adblock-page-opened.png" || fail "no window to capture"

go_from_bar "${site#http://}opener.html"
expect "^browser: title $tab the opener ready\$" "the opener page didn't draw"
send press $page_point
pressed=$step
expect "^browser: title $tab the opener pressed\$" "the opener page didn't take the press on its link"
send release $page_point
expect "^browser: ad block closed a pop-up at ${site}popup.html\$" \
  "the pop-up filter didn't close the tab the link opened"
expect '^browser: tab [0-9]* closed$' "the pop-up's tab didn't close"
for _ in $(seq 30); do
  [ "$(today)" = "$tab" ] && break
  sleep 0.1
done
[ "$(today)" = "$tab" ] || fail "the pop-up's tab stayed: Today is \"$(today)\""
site_since | grep -q '/popup\.html' && fail "the pop-up's page reached the server"
since "$pressed" | grep -q "^browser: title $tab the opener blurred\$" &&
  fail "the page that opened the pop-up the filter closed lost the keyboard: $(since "$pressed" | grep -e '^browser: drive' -e "^browser: title $tab " | tr '\n' ' ')"
send key x
expect "^browser: title $tab the opener has x\$" \
  "a key after the pop-up filter closed the link's tab didn't reach the page that opened it: the keyboard is in $key, on $focus"
open_from() {
  expect "^browser: title $1 $2 ready\$" "the $2 page didn't draw"
  send press $page_point
  expect "^browser: title $1 $2 pressed\$" "the $2 page didn't take the press"
  send release $page_point
}
held_said=". This engine is from before the pop-up hold"
if engine_has ../core/popup_hold.cc ../core/native_ad_block.cc; then
  held=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep '^browser: \(today\|selected\) ' |
    grep -v "^browser: \(today\|selected\) $tab\$" || true)
  [ -z "$held" ] || fail "the app listed or showed the pop-up's tab before it closed: $held"

  rm -f "$out/site/held.go"
  go_from_bar "${site#http://}opener-held.html"
  open_from "$tab" "the held opener"
  expect "^browser: tab [0-9]* opened by $tab in the foreground\$" \
    "the tab the link opened wasn't listed while its page hadn't come: the hold waits for more than the filters' answer"
  link_tab=$(sed -n "/^browser: drive $step: /,\$s/^browser: tab \([0-9]*\) opened by $tab in the foreground\$/\1/p" "$log" | head -1)
  site_since | grep -q '"GET /held HTTP' && fail "/held answered before the run let it"
  link_cost=$(sed -n "s/^browser: tab $link_tab listed +\([0-9.]*\) ms after the press in tab $tab\$/\1/p" "$log")
  link_held=$(sed -n "s/^browser: pop-up $link_tab held \([0-9.]*\) ms\$/\1/p" "$log")
  [ -n "$link_cost" ] && [ -n "$link_held" ] ||
    fail "the core didn't say how long the link's tab took and how long it was held: $(grep "^browser: \(tab\|pop-up\) $link_tab " "$log" | head -4 | tr '\n' ' ')"
  touch "$out/site/held.go"
  expect "^browser: title $link_tab held\$" "the link's pop-up the filters let through didn't load"
  send key x
  expect "^browser: title $link_tab held has x\$" \
    "a key after the link's pop-up the filters let through loaded didn't reach its page: the keyboard is in $key, on $focus"

  go_from_bar "${site#http://}opener-open.html"
  open_from "$link_tab" "the script opener"
  expect "^browser: tab [0-9]* opened by $link_tab in the foreground\$" "window.open()'s tab wasn't listed"
  open_tab=$(sed -n "/^browser: drive $step: /,\$s/^browser: tab \([0-9]*\) opened by $link_tab in the foreground\$/\1/p" "$log" | head -1)
  open_cost=$(sed -n "s/^browser: tab $open_tab listed +\([0-9.]*\) ms after the press in tab $link_tab\$/\1/p" "$log")
  open_held=$(sed -n "s/^browser: pop-up $open_tab held \([0-9.]*\) ms\$/\1/p" "$log")
  [ -n "$open_cost" ] && [ -n "$open_held" ] ||
    fail "the core didn't say how long window.open()'s tab took and how long it was held: $(grep "^browser: \(tab\|pop-up\) $open_tab " "$log" | head -4 | tr '\n' ' ')"
  expect "^browser: title $open_tab held\$" "window.open()'s pop-up the filters let through didn't load"

  go_from_bar "${site#http://}opener-blank.html"
  open_from "$open_tab" "the blank opener"
  expect "^browser: tab [0-9]* opened by $open_tab in the foreground\$" \
    "window.open() with no address wasn't listed at once"
  blank_tab=$(sed -n "/^browser: drive $step: /,\$s/^browser: tab \([0-9]*\) opened by $open_tab in the foreground\$/\1/p" "$log" | head -1)
  sed -n "/^browser: drive $step: /,\$p" "$log" | grep -q "^browser: pop-up $blank_tab held " &&
    fail "window.open() with no address was held"
  expect "^browser: tab $blank_tab closed\$" \
    "window.open()'s tab didn't close once sent to the page a pop-up filter names"

  go_from_bar "${site#http://}opener.html"
  expect "^browser: title [0-9]* the opener ready\$" "the opener page didn't draw again"
  tab=$(sed -n "/^browser: drive $step: /,\$s/^browser: title \([0-9]*\) the opener ready\$/\1/p" "$log" | head -1)
  send middleclick $page_point
  expect "^browser: tab [0-9]* opened by $tab in the background\$" \
    "the tab a middle click opened wasn't listed at once"
  held_said=", and the app never listed it. A link's pop-up the filters let through was listed \
$link_cost ms after the click, held $link_held ms, before its page came; window.open()'s \
$open_cost ms, held $open_held ms. window.open() with no address and a middle click were listed at \
once"
fi

go_from_bar "${site#http://}headers.html"
expect "^browser: title $tab ran" "the headers page didn't run its scripts"
ran=$(grep "^browser: title $tab ran" "$log" | tail -1 | sed "s/^browser: title $tab //")
[ "$ran" = "ran b" ] || fail "the header filter let through what it names: the page says \
\"$ran\", where only b, whose x-ad header is 0, should run; a's is 1, and c is where a redirect \
whose x-ad is 1 goes"
served '/headed?x-ad=1&n=a' "a's request never reached the server"
site_since | grep -q '/headed?n=c' &&
  fail "the redirect whose response has the header went on to c"
printf '%s' '<title>the empty opener</title>
<script>
onclick = () => { open("").location = "popup.html?empty" };
onmousedown = () => document.title = "the empty opener pressed";
requestAnimationFrame(() => requestAnimationFrame(() => document.title = "the empty opener ready"));
</script>' > "$out/site/opener-empty.html"
go_from_bar "${site#http://}opener-empty.html"
expect "^browser: title $tab the empty opener ready\$" "the empty opener page didn't draw"
send press $page_point
expect "^browser: title $tab the empty opener pressed\$" "the empty opener page didn't take the press"
send release $page_point
expect "^browser: \(ad block closed a pop-up at ${site}popup.html?empty\|loaded [0-9]* ${site}popup.html?empty\)\$" \
  "the tab window.open() opened with no address, sent on to the page a pop-up filter names, neither closed nor loaded it"
grep -q "^browser: loaded [0-9]* ${site}popup.html?empty\$" "$log" &&
  fail "the tab window.open() opened with no address loaded the page a pop-up filter names, sent on to it after its about:blank"
expect '^browser: tab [0-9]* closed$' "the empty pop-up's tab didn't close"
site_since | grep -q '/popup\.html?empty' && fail "the empty pop-up's page reached the server"
send key n cmd shift
expect '^browser: private window opened [0-9]* profile [0-9]*$' "⇧⌘N didn't open a private window"
new_window_bar
send window 2
resting_key t "private window"
send insert "${site}ad.html"
send key return
expect "^browser: loaded [0-9]* ${site}ad.html\$" "the private window didn't load the ad page"
private_tab=$(sed -n "s|^browser: loaded \([0-9]*\) ${site}ad.html\$|\1|p" "$log" | tail -1)
expect "^browser: title $private_tab ad script " "the private window's ad page didn't say"
grep -q "^browser: title $private_tab ad script blocked\$" "$log" ||
  fail "the private window didn't block the page's script: $(grep "^browser: title $private_tab " "$log" | tail -1)"
site_since | grep -q '/check-ad\.js' && fail "the private window's script reached the server"
../tools/window-screenshot.sh "$pid" "$out/adblock-page-private.png" all ||
  fail "no window to capture"

quit

printf '%s' 'self.carried = true;' > "$out/site/carried-ad.js"
printf '%s' '<title>loading</title>
<script>
let n = 0;
setInterval(() => fetch("carried-ad.js?" + n++).then(
  () => document.title = "carried script loaded",
  () => document.title = "carried script blocked"), 100);
</script>' > "$out/site/carried.html"
carried="${site}carried.html"
carry_dir="$PWD/$out/adblock-page/carry"
rm -rf "$carry_dir"
mkdir -p "$carry_dir"
for carry_engine in ublock native; do
  log="$out/adblock-page-carry-$carry_engine.log"
  step=0
  if [ "$carry_engine" = ublock ]; then
    carry_switch=--ad-block-filters=/carried-ad.js
  else
    carry_switch=--ad-block-engine=native
  fi
  BROWSER_DRIVE=1 BROWSER_URL="$carried" BROWSER_PROFILE_DIR="$carry_dir" \
    "$browser" "$carry_switch" < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await "^browser: loaded [0-9]* $carried\$" ||
    fail "$carry_engine: the app didn't load the carried page"
  tab=$(sed -n "s|^browser: loaded \([0-9]*\) $carried\$|\1|p" "$log" | head -1)
  await "^browser: title $tab carried script blocked\$" ||
    fail "$carry_engine: the carried filter didn't block the page's script, which last said:" \
      "$(grep "^browser: title $tab " "$log" | tail -1)"
  quit
done
python3 -I -c '
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    filters = json.load(f).get("ad_block_filters")
if filters != "/carried-ad.js":
    sys.exit("My filters after the carry-over: %r" % (filters,))
' "$carry_dir/Ad Blocking/Choices.json" ||
  fail "the carried filter isn't the profile's My filters in Ad Blocking/Choices.json"
[ -d "$carry_dir/Default/Local Extension Settings/oghkpboejbohceocapipmnjifoklonij" ] ||
  fail "uBlock Origin's storage went with the carry-over, so the way back has no filters"

echo "ok: a host a list names on a line of its own never reached the server: the tab showed the" \
  "warning, whose Open anyway, from the keyboard, opened the page. A pop-up filter closed the tab" \
  "a link opened before its page reached the server$held_said. A pop-up filter also" \
  "closed the tab window.open() opened with no address, once sent on to the page it names. A" \
  "header filter failed a script and a" \
  "redirect by their responses' header. In a private window, a script a filter names never" \
  "reached the server. A filter uBlock Origin kept in its own storage blocked with the browser's" \
  "own engine on that profile's next launch, given no filters, and stayed as its My filters, with" \
  "uBlock Origin's storage kept. Windows: $out/adblock-page.png, $out/adblock-page-opened.png," \
  "$out/adblock-page-private.png"
