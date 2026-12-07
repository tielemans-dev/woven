# check.sh runs this at 190.

serve
printf '%s' 'self.adLoaded = true;' > "$out/site/check-ad.js"
printf '%s' '<title>loading</title>
<div class=check-ad style="height:60px;background:#c33;color:#fff;font:20px system-ui">an ad</div>
<script src="check-ad.js"></script>
<script>
const report = () => {
  const hidden = getComputedStyle(document.querySelector(".check-ad")).display == "none";
  const title = "ad script " + (self.adLoaded ? "loaded" : "blocked") +
    ", element " + (hidden ? "hidden" : "shown");
  if (document.title != title) {
    document.title = title;
  }
};
requestAnimationFrame(() => setTimeout(report));
setInterval(report, 100);
</script>' > "$out/site/ads.html"
ads="${site}ads.html"
printf '%s' 'self.listedLoaded = true;' > "$out/site/listed-ad.js"
printf '%s' '<title>loading</title>
<script src="listed-ad.js"></script>
<script>
requestAnimationFrame(() => setTimeout(() => {
  document.title = "listed script " + (self.listedLoaded ? "loaded" : "blocked");
}));
</script>' > "$out/site/listed.html"
listed="${site}listed.html"
printf '%s' '<title>loading</title>
<div class=check-filtered style="height:60px">filtered</div>
<script>
const report = () => {
  const hidden = getComputedStyle(document.querySelector(".check-filtered")).display == "none";
  const title = "filtered element " + (hidden ? "hidden" : "shown");
  if (document.title != title) {
    document.title = title;
  }
};
requestAnimationFrame(() => setTimeout(report));
setInterval(report, 100);
</script>' > "$out/site/filtered.html"
filtered="${site}filtered.html"
if [ -d "$app/ublock" ]; then
  ublock_dir="$app/ublock"
else
  ublock_dir="$(echo "$app"/Contents/Frameworks/*Framework.framework)/Resources/ublock"
fi
mkdir -p "$out/site/lists"
printf '%s\n' '! Title: Check annoyances' '/listed-ad.js' > "$out/site/lists/annoyances.txt"
python3 -I - "$ublock_dir/assets/assets.json" "${site}lists/annoyances.txt" \
  > "$out/site/lists/assets.json" << 'EOF'
import json, sys
with open(sys.argv[1], encoding="utf-8") as f:
    assets = json.load(f)
listed = {}
for key, entry in assets.items():
    urls = entry.get("contentURL", [])
    local = [url for url in ([urls] if isinstance(urls, str) else urls)
             if not url.startswith(("http:", "https:"))]
    if key == "ublock-annoyances":
        local = [sys.argv[2]]
    if local:
        entry["contentURL"] = local
        entry.pop("cdnURLs", None)
        entry.pop("patchURLs", None)
        listed[key] = entry
if not listed.get("ublock-annoyances", {}).get("off"):
    sys.exit("uBlock filters - Annoyances isn't off as uBlock Origin comes")
json.dump(listed, sys.stdout)
EOF
[ -s "$out/site/lists/assets.json" ] || fail "the run couldn't make its lists' source"
lists="${site}lists/assets.json"
ublock=oghkpboejbohceocapipmnjifoklonij
profile_dir="$PWD/$out/adblock/profile"
rm -rf "$profile_dir"
mkdir -p "$profile_dir"
log="$out/adblock.log"
step=0
filters="$(printf '/check-ad.js\n127.0.0.1##.check-ad')"
launched=$(python3 -I -c 'import time; print(time.time())')
BROWSER_DRIVE=1 BROWSER_URL="$ads" BROWSER_PROFILE_DIR="$profile_dir" \
  "$browser" --ad-block-engine=ublock --ad-block-filters="$filters" --ad-block-lists="$lists" \
  < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
tab=$(today | cut -d' ' -f1)
await "^browser: title $tab ad script " || fail "the ad page didn't report"
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: adblock. Browser wasn't the active app, so the page didn't get its keys."
  exit 0
fi
report="ad script "
reload_until() {
  for _ in $(seq 20); do
    send key r cmd
    expect "^browser: title $tab $report" "the page didn't report after ⌘R"
    for _ in $(seq 20); do
      none_since "^browser: title $tab $1\$" || return 0
      sleep 0.1
    done
  done
  fail "$2: $(grep "^browser: title $tab " "$log" | tail -1)"
}
blocked="ad script blocked, element hidden"
reload_until "$blocked" "the check's filter didn't block the ad script and hide the ad"
first_block=$(python3 -I -c 'import sys, time; print("%.1f" % (time.time() - float(sys.argv[1])))' \
  "$launched")
reloads=$(grep -c "^browser: title $tab ad script " "$log" || true)
echo "adblock: a new profile's first launch blocked within $first_block s, over $reloads loads"
../tools/window-screenshot.sh "$pid" "$out/adblock-blocked.png" || fail "no window to capture"
listed_ublock() {
  grep -e "^browser: extensions menu .*$ublock" -e "^browser: extension actions .*$ublock" "$log" |
    head -1
}
[ -z "$(listed_ublock)" ] || fail "an extension list showed uBlock Origin: $(listed_ublock)"

go_from_bar "${ads#http://}?id=1&fbclid=2"
expect "^browser: loaded $tab ${ads}.id=1\$" \
  "the tab kept fbclid in its address: $(grep "^browser: loaded $tab " "$log" | tail -1)"
expect "^browser: title $tab $blocked\$" "the page without fbclid didn't block its ad"

controls="^browser: site controls http://127.0.0.1:$port: [^;]*; "
open_site_controls() {
  send key l cmd
  expect '^browser: command bar shown$' "⌘L didn't open the command bar"
  send type site controls
  expect '^browser: command bar commands "site controls": Site Controls$' \
    "the command bar didn't find Site Controls"
  send key return
  expect '^browser: site controls settled$' "the Site Controls didn't open"
}
open_site_controls
expect "${controls}Ad blocking On ([0-9>][0-9k]* blocked)" \
  "the Site Controls didn't list ad blocking as on, first, with what it blocked"
blocked_count=$(grep "^${controls#^}" "$log" | sed -n 's/.*Ad blocking On (\([^)]*\) blocked).*/\1/p' |
  tail -1)
click_placed send shield
expect '^browser: site controls set ad blocking off$' "a click on the shield didn't run"
expect "^browser: title $tab ad script loaded, element shown\$" \
  "off for the site, the page didn't load its ad script and show its ad"
expect "${controls}Ad blocking Off" "the Site Controls didn't show ad blocking as off for the site"
../tools/window-screenshot.sh "$pid" "$out/adblock-off-for-site.png" || fail "no window to capture"
click_placed send shield
expect '^browser: site controls set ad blocking on$' "a second click didn't turn it on again"
expect "^browser: title $tab $blocked\$" "on again, the page didn't block its ad"
expect "${controls}Ad blocking On ([0-9>][0-9k]* blocked)" \
  "on again, the open Site Controls didn't say what the reloaded page blocked"
keyed() { grep '^browser: site controls keyed ' "$log" | tail -1 | cut -d' ' -f5-; }
for _ in 1 2 3 4 5 6 7 8; do
  send key tab
  expect '^browser: site controls keyed ' "Tab didn't move the Site Controls' ring"
  [ "$(keyed)" = AdBlocking ] && break
done
[ "$(keyed)" = AdBlocking ] || fail "Tab didn't reach the shield: the ring is on $(keyed)"
../tools/window-screenshot.sh "$pid" "$out/site-controls-keyed.png" || fail "no window to capture"
send key space
expect '^browser: site controls set ad blocking off$' "space on the ringed shield didn't turn ad blocking off"
expect "^browser: title $tab ad script loaded, element shown\$" \
  "off from the keyboard, the page didn't load its ad script and show its ad"
send key return
expect '^browser: site controls set ad blocking on$' "return on the ringed shield didn't turn it on again"
expect "^browser: title $tab $blocked\$" "on again from the keyboard, the page didn't block its ad"
send key escape
expect '^browser: site controls hidden$' "escape didn't close the Site Controls"

open_site_controls
click_placed send shield
expect '^browser: site controls set ad blocking off$' "a third click on the shield didn't run"
expect "^browser: title $tab ad script loaded, element shown\$" \
  "off for the site again, the page didn't load its ad script and show its ad"
send key escape
expect '^browser: site controls hidden$' "escape didn't close the Site Controls"
send menu Settings…
settings_on_general "Settings… didn't show Settings"
settings_drew General
send clickkey $(drawn "toolbar Privacy")
expect '^browser: settings tab Privacy$' "a click on Privacy didn't show its section"
settings_drew Privacy
expect '^browser: settings ad blocking off on 127\.0\.0\.1$' \
  "Settings didn't list the site ad blocking is off on, alone"
expect '^browser: settings turn on 127\.0\.0\.1 at ' "Settings didn't draw the site's Turn On"
in_sight "turn on 127.0.0.1" '^browser: settings drew Privacy$' ||
  fail "Settings didn't draw the site's Turn On"
turn_on=$at
../tools/window-screenshot.sh "$pid" "$out/adblock-off-sites.png" all || fail "no window to capture"
send clickkey $turn_on
expect '^browser: ad blocking on for 127\.0\.0\.1$' "a click on the site's Turn On didn't run"
expect '^browser: settings ad blocking off on $' "turned on, Settings still listed the site"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
send click $page_point
reload_until "$blocked" "turned on again in Settings' list, the page didn't block its ad"

send menu Settings…
expect '^browser: settings shown Privacy$' "Settings… didn't show Privacy again"
settings_drew Privacy
in_sight "switch ad blocking" '^browser: settings drew Privacy$' ||
  fail "Settings didn't draw Block ads and trackers' switch"
send clickkey $at
expect '^browser: ad blocking off$' "a click on Block ads and trackers' switch didn't turn it off"
../tools/window-screenshot.sh "$pid" "$out/adblock-settings.png" all || fail "no window to capture"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
send click $page_point
send key r cmd
expect "^browser: title $tab ad script loaded, element shown\$" \
  "turned off in Settings, the page didn't load its ad"
open_site_controls
expect "$controls" "the Site Controls didn't list the site's rows"
none_since "${controls}Ad blocking" || fail "turned off in Settings, the Site Controls listed it"
send key escape
expect '^browser: site controls hidden$' "escape didn't close the Site Controls"
send menu Settings…
expect '^browser: settings shown Privacy$' "Settings… didn't show Privacy a third time"
settings_drew Privacy
in_sight "switch ad blocking" '^browser: settings drew Privacy$' ||
  fail "Settings didn't draw Block ads and trackers' switch"
send clickkey $at
expect '^browser: ad blocking on$' "a second click on the switch didn't turn it on"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
send click $page_point
reload_until "$blocked" "turned on again in Settings, the page didn't block its ad"

go_from_bar "${filtered#http://}"
expect "^browser: loaded $tab $filtered\$" "the tab didn't load the filtered page"
expect "^browser: title $tab filtered element shown\$" "the filtered page's element didn't show first"
send menu Settings…
expect '^browser: settings shown Privacy$' "Settings… didn't show Privacy for My filters"
settings_drew Privacy
in_sight "filter field" '^browser: settings drew Privacy$' || fail "Settings didn't draw My filters' field"
send clickkey $at
expect '^browser: field New filter has the keyboard$' \
  "a click on My filters' field didn't give it the keyboard in a frame drawn"
send insert "127.0.0.1##.check-filtered"
send key return
expect '^browser: ad block filter added 127\.0\.0\.1##\.check-filtered$' \
  "return in My filters' field didn't add the rule"
expect '^browser: settings remove filter 2 at ' "My filters didn't list the rule added, third"
../tools/window-screenshot.sh "$pid" "$out/adblock-my-filters.png" all || fail "no window to capture"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
send click $page_point
report="filtered element "
reload_until "filtered element hidden" "My filters' rule didn't hide the page's element"
send menu Settings…
expect '^browser: settings shown Privacy$' "Settings… didn't show Privacy to remove the rule"
settings_drew Privacy
in_sight "remove filter 2" '^browser: settings drew Privacy$' || fail "Settings didn't draw the rule's Remove"
send clickkey $at
expect '^browser: ad block filter removed 127\.0\.0\.1##\.check-filtered$' \
  "My filters' Remove didn't remove the rule"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
send click $page_point
reload_until "filtered element shown" "My filters' rule removed, the page's element stayed hidden"

go_from_bar "${listed#http://}"
expect "^browser: loaded $tab $listed\$" "the tab didn't load the listed page"
expect "^browser: title $tab listed script loaded\$" \
  "with the annoyance list off, the listed page's script didn't load"
send menu Settings…
expect '^browser: settings shown Privacy$' "Settings… didn't show Privacy for its lists"
settings_drew Privacy
send clickkey $(drawn "search")
expect '^browser: field Search has the keyboard$' \
  "a click on Settings' search didn't give it the keyboard in a frame drawn"
send type ublock annoyances
expect '^browser: settings search "ublock annoyances" finds uBlock filters – Annoyances$' \
  "Settings' search didn't find uBlock filters – Annoyances alone"
send clickkey $(drawn "switch ad block list ublock-annoyances")
expect '^browser: ad block list ublock-annoyances on$' "a click on the list's switch didn't turn it on"
served "/lists/annoyances.txt" "uBlock Origin didn't fetch the list switched on"
../tools/window-screenshot.sh "$pid" "$out/adblock-list-on.png" all || fail "no window to capture"
send key w cmd
expect '^browser: settings hidden$' "⌘W didn't hide Settings"
send click $page_point
report="listed script "
reload_until "listed script blocked" "the list switched on in Settings didn't block its script"
report="ad script "
go_from_bar "${ads#http://}"
expect "^browser: loaded $tab $ads\$" "the tab didn't load the ad page again"
expect "^browser: title $tab $blocked\$" "back on the ad page, it didn't block its ad"

send key n cmd shift
expect '^browser: private window opened [0-9]* profile [0-9]*$' "⇧⌘N didn't open a private window"
new_window_bar
send window 2
resting_key t "private window"
private_ads="$ads?private"
send insert "$private_ads"
send key return
expect "^browser: loaded [0-9]* $private_ads\$" "the private window didn't load the ad page"
tab=$(sed -n "s|^browser: loaded \([0-9]*\) $private_ads\$|\1|p" "$log" | tail -1)
expect "^browser: title $tab ad script " "the private window's ad page didn't report"
send window 2
send click $page_point
reload_until "$blocked" "the private window didn't block the ad"
../tools/window-screenshot.sh "$pid" "$out/adblock-private.png" all || fail "no window to capture"

quit
if [ -d "$app/ublock" ]; then
  ublock_js="$app/ublock/js"
else
  ublock_js="$(echo "$app"/Contents/Frameworks/*Framework.framework)/Resources/ublock/js"
fi
rearming=$(cat "$ublock_js/tab.js" "$ublock_js/traffic.js" | grep -cxF \
  -e '        gcTimer.on(30011);' -e '            this.gcTimer.on(gcPeriod);' \
  -e '        pageStoreJanitorTimer.on(pageStoreJanitorPeriod);' || true)
[ "$rearming" = 0 ] || fail "uBlock Origin ships with $rearming timers that wake an idle browser"
echo "adblock: uBlock Origin timers that wake an idle browser: $rearming"
pinned_version=$(git config -f ublock.ini ublock.version)
shipped_version=$(sed -n 's/^ *"version": "\([^"]*\)",*$/\1/p' "$ublock_js/../manifest.json")
[ "$shipped_version" = "$pinned_version" ] ||
  fail "the app ships uBlock Origin $shipped_version, not ublock.ini's $pinned_version"
trusted=$(sed -n '/^ *defaultTrustedSiteDirectives: \[$/,/^ *\],$/p' "$ublock_js/background.js")
[ -n "$trusted" ] || fail "the run found no trusted sites in uBlock Origin's background.js"
echo "$trusted" | grep -qi youtube && fail "uBlock Origin trusts YouTube by default: $trusted"

for n in 2 3 4; do
  log="$out/adblock-launch-$n.log"
  step=0
  BROWSER_DRIVE=1 BROWSER_URL="$ads?$n" BROWSER_PROFILE_DIR="$profile_dir" \
    "$browser" --ad-block-engine=ublock --ad-block-filters="$filters" --ad-block-lists="$lists" \
    < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await "^browser: loaded [0-9]* $ads?$n\$" ||
    fail "launch $n on its profile: the app didn't load the ad page"
  tab=$(sed -n "s|^browser: loaded \([0-9]*\) $ads?$n\$|\1|p" "$log" | head -1)
  await "^browser: title $tab ad script " || fail "launch $n on its profile: the ad page didn't report"
  first_page=$(grep "^browser: title $tab ad script " "$log" | head -1 | cut -d' ' -f4-)
  case $first_page in
  "ad script blocked"*) ;;
  *) fail "launch $n on its profile: the first page loaded its ad script ($first_page)" ;;
  esac
  await "^browser: title $tab $blocked\$" ||
    fail "launch $n on its profile: the ad wasn't hidden: $(grep "^browser: title $tab " "$log" | tail -1)"
  loads=$(grep -c "^browser: loaded $tab " "$log")
  [ "$loads" = 1 ] || fail "launch $n on its profile: the page loaded $loads times, not once"
  [ -z "$(listed_ublock)" ] ||
    fail "launch $n on its profile: an extension list showed uBlock Origin: $(listed_ublock)"
  held=$(sed -n 's/^browser: ad blocking held a page \([0-9]*\) ms, ready$/\1/p' "$log" | head -1)
  frame=$(sed -n 's/^browser: first frame at \([0-9]*\).*/\1/p' "$log" | head -1)
  echo "adblock: launch $n on its profile blocked from its first page, held ${held:-0} ms; UI's first frame at $frame ms"
  [ "$n" != 4 ] || ../tools/window-screenshot.sh "$pid" "$out/adblock-existing.png" ||
    fail "no window to capture"
  [ "$n" = 4 ] || quit
done
if engine_has ../core/ad_block.cc; then
  before=$(today)
  send key t cmd
  expect '^browser: command bar shown$' "⌘T didn't open the command bar"
  send type "chrome://extensions/?id=$ublock"
  send key return
  expect "^browser: loaded [0-9]* chrome://extensions/?id=$ublock\$" \
    "Chrome's extensions page didn't open on uBlock Origin"
  send key tab
  send key tab
  send key space
  send key w cmd
  expect "^browser: today $before\$" "⌘W didn't close Chrome's extensions page"
  send click $page_point
  reload_until "ad script loaded, element shown" \
    "turned off in Chrome's extensions page, uBlock Origin still blocked the ad"
  quit
  log="$out/adblock-launch-5.log"
  step=0
  BROWSER_DRIVE=1 BROWSER_URL="$ads?5" BROWSER_PROFILE_DIR="$profile_dir" \
    "$browser" --ad-block-engine=ublock --ad-block-filters="$filters" --ad-block-lists="$lists" \
    < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await "^browser: loaded [0-9]* $ads?5\$" ||
    fail "launched after uBlock Origin was turned off in Chrome's extensions page, the app didn't load the ad page"
  tab=$(sed -n "s|^browser: loaded \([0-9]*\) $ads?5\$|\1|p" "$log" | head -1)
  await "^browser: title $tab ad script " ||
    fail "launched after uBlock Origin was turned off in Chrome's extensions page, the ad page didn't report"
  send click $page_point
  reload_until "$blocked" \
    "launched again after uBlock Origin was turned off in Chrome's extensions page, with Ad blocking on in Settings, it stayed off"
  relaunched=" Turned off in Chrome's extensions page, it blocked again at the next launch, as Settings says."
else
  relaunched=" The engine's ad blocking core isn't this tree's, so the run didn't turn uBlock Origin off in Chrome's extensions page and launch again."
fi
quit
! grep -h "^browser: ad block engine " "$out/adblock.log" "$out"/adblock-launch-*.log ||
  fail "with --ad-block-engine=ublock, the browser's own ad block engine loaded"
[ ! -e "$profile_dir/Ad Blocking" ] ||
  fail "with --ad-block-engine=ublock, the profile has the native engine's folder:" \
    "$(ls "$profile_dir/Ad Blocking")"
store="$profile_dir/Default/Local Extension Settings/$ublock"
[ -d "$store" ] || fail "uBlock Origin kept no storage in the profile: $store"
store_digest() {
  python3 -I -c 'import hashlib, os, sys
digest = hashlib.sha256()
for name in sorted(os.listdir(sys.argv[1])):
    with open(os.path.join(sys.argv[1], name), "rb") as file:
        digest.update(name.encode() + b"\0" + file.read())
print(digest.hexdigest())' "$store"
}
kept=$(store_digest)
way_back_captures() {
  local tone light
  for tone in light dark; do
    if [ $tone = light ]; then light=true; else light=false; fi
    if ! grep '^browser: window light ' "$log" | tail -1 | grep -q " $light\$"; then
      send menu "Appearance › $([ $tone = light ] && echo Light || echo Dark)"
      expect "^browser: window light $light\$" "View › Appearance didn't make the window $tone"
    fi
    ../tools/window-screenshot.sh "$pid" "$out/adblock-way-back-$1-$tone.png" all ||
      fail "no window to capture"
  done
}
for engine in native ublock; do
  log="$out/adblock-way-back-$engine.log"
  step=0
  BROWSER_DRIVE=1 BROWSER_URL="$ads?$engine" BROWSER_PROFILE_DIR="$profile_dir" \
    "$browser" --ad-block-filters="$filters" --ad-block-lists="$lists" \
    < "$out/drive" > "$log" 2>&1 &
  pid=$!
  exec 3> "$out/drive"
  await "^browser: ad blocker $engine at launch\$" ||
    fail "the way back: the launch didn't run $engine: $(grep '^browser: ad blocker ' "$log")"
  await "^browser: loaded [0-9]* $ads?$engine\$" ||
    fail "the way back: the app didn't load the ad page"
  tab=$(sed -n "s|^browser: loaded \([0-9]*\) $ads?$engine\$|\1|p" "$log" | head -1)
  await "^browser: title $tab ad script blocked" ||
    fail "the way back, $engine: the page loaded its ad script:" \
      "$(grep "^browser: title $tab " "$log" | tail -1)"
  if [ "$engine" = ublock ]; then
    ! grep -q "^browser: ad block engine " "$log" ||
      fail "the way back: with uBlock Origin chosen, the browser's own engine loaded"
    await "^browser: title $tab $blocked\$" ||
      fail "the way back: uBlock Origin didn't hide the ad:" \
        "$(grep "^browser: title $tab " "$log" | tail -1)"
  fi
  send menu Settings…
  expect '^browser: settings shown ' "the way back, $engine: Settings… didn't show Settings"
  settings_drew
  send clickkey $(drawn "toolbar Privacy")
  expect '^browser: settings tab Privacy$' "the way back: a click on Privacy didn't show it"
  settings_drew Privacy
  none_since '^browser: settings ad blocker restart at ' ||
    fail "the way back: the row offered a restart before a choice"
  [ "$engine" = ublock ] || way_back_captures before
  in_sight "switch ad blocker" '^browser: settings drew Privacy$' ||
    fail "the way back: Settings didn't draw Block with uBlock Origin's switch"
  send clickkey $at
  if [ "$engine" = native ]; then
    expect '^browser: ad blocker on$' "a click on Block with uBlock Origin didn't turn it on"
    expect '^browser: ad blocker ublock chosen$' "Block with uBlock Origin didn't keep the choice"
  else
    expect '^browser: ad blocker off$' "uBlock Origin running, the switch didn't turn off"
    expect '^browser: ad blocker native chosen$' "the switch didn't keep the way forward"
  fi
  drawn "ad blocker restart" > /dev/null || fail "the way back: the row offered no restart"
  if [ "$engine" = native ]; then
    way_back_captures chosen
  else
    ../tools/window-screenshot.sh "$pid" "$out/adblock-way-back-ublock-chosen.png" all ||
      fail "no window to capture"
  fi
  [ "$engine" = ublock ] || [ "$(store_digest)" = "$kept" ] ||
    fail "the browser's own engine changed uBlock Origin's storage"
  quit
done
[ -d "$store" ] || fail "uBlock Origin's storage went with the way back"

echo "ok: a new profile blocks ads from its first page, with uBlock Origin in no extension list: My filters given through its managed settings block the page's ad script and hide its ad; its own lists take fbclid out of an address. The Site Controls' shield, the action row's last tile, says it blocked $blocked_count on the page, and turns it off for the site and on again, reloading the page and counting it afresh, and Settings › Privacy lists the site while it's off, with a Turn On that lets it block there again; its switch turns it off everywhere, taking it out of the Site Controls, and on again. A rule added in My filters hides an element, and its Remove shows it again; uBlock filters – Annoyances, switched on from Settings' search, is fetched and blocks its script. A private window blocks too, and uBlock Origin ships at ublock.ini's $pinned_version without the timers that woke an idle browser, trusting no site, YouTube neither. The browser's own engine never loaded. Launched again three times, the existing profile blocks from each first page.$relaunched With the browser's own as the default, Block with uBlock Origin goes back to the extension, which blocks after the restart the row offers, its storage as the browser's own left it, and turned off goes forward again. The first launch blocked within $first_block s. Windows: $out/adblock-blocked.png, $out/adblock-off-for-site.png, $out/adblock-off-sites.png, $out/adblock-settings.png, $out/adblock-my-filters.png, $out/adblock-list-on.png, $out/adblock-private.png, $out/adblock-existing.png, $out/adblock-way-back-before-light.png, $out/adblock-way-back-before-dark.png, $out/adblock-way-back-chosen-light.png, $out/adblock-way-back-chosen-dark.png, $out/adblock-way-back-ublock-chosen.png"
