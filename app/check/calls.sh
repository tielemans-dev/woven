# check.sh runs this at 520.

serve
printf '%s' '<title>loading</title><body style="background:#333">
<script>
const names = ["call", "listening", "quiet", "last", "extra"];
const name = location.search.slice(1) || "call";
requestAnimationFrame(() => setTimeout(() => document.title = name));
const held = [];
const gathered = peer => new Promise(done => {
  const check = () => peer.iceGatheringState == "complete" && done();
  peer.onicegatheringstatechange = check;
  check();
});
onkeydown = async e => {
  try {
    if (e.key == "c") {
      held.push(await navigator.mediaDevices.getUserMedia({video: true, audio: true}));
      document.title = "in a call";
    } else if (e.key == "w") {
      // Each peer makes the channel, so neither is handed it by the other: Blink takes a channel
      // the other peer made as open before WebRTC has opened it, opens it again when WebRTC does,
      // and an engine with DCHECKs aborts the renderer on that (#2395).
      const a = new RTCPeerConnection(), b = new RTCPeerConnection();
      const channel = a.createDataChannel("check", {negotiated: true, id: 0});
      channel.onopen = () => document.title = "connected";
      held.push(a, b, channel, b.createDataChannel("check", {negotiated: true, id: 0}));
      await a.setLocalDescription();
      await gathered(a);
      await b.setRemoteDescription(a.localDescription);
      await b.setLocalDescription();
      await gathered(b);
      await a.setRemoteDescription(b.localDescription);
    } else if (e.key == "o") {
      open("?" + names[names.indexOf(name) + 1]);
    }
  } catch (error) {
    document.title = "failed " + error.name;
  }
};
</script>' > "$out/site/calls.html"

log="$out/calls.log"
step=0
profile_dir="$PWD/$out/calls/profile"
rm -rf "$profile_dir"
mkdir -p "$profile_dir/Default"
printf '%s' '{"webrtc": {"ip_handling_policy": "default"}}' > "$profile_dir/Default/Preferences"
cdp_log="$out/calls-cdp.log"
scratch=$(mktemp -d)
start_with_cdp "${site}calls.html" "$profile_dir" /calls.html --use-fake-device-for-media-stream \
  --disable-features=MacAppCodeSignClone,WebRtcHideLocalIpsWithMdns
await_load
await '^browser: title [0-9]* call$' || fail "the call page didn't draw"
a=$(today | cut -d' ' -f1)
send click $page_point
if [ "$active" != 1 ]; then
  quit
  exec 5>&-
  rm -rf "$scratch"
  echo "skip: calls. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
send key c
expect "^browser: page $a asks ${site%/} to " "the call didn't ask for the camera and microphone"
expect "^browser: question $a at " "the call's question wasn't drawn"
expect "^browser: question $a takes input\$" "the call's question never took input"
send layout
read -r qx qy qw qh << EOF
$(grep "^browser: question $a at " "$log" | tail -1 | cut -d' ' -f5-)
EOF
send click $((qx + qw * 3 / 4)) $((qy + qh - 26))
expect "^browser: title $a in a call\$" "Allow didn't give the call the camera and microphone"
expect "^browser: page $a camera 1 microphone 1 sharing 0 shared 0\$" \
  "the call's tab didn't show it uses the camera"
send key t cmd
bar_shown "⌘T didn't open the command bar"
before=$(today)
send type "${site}calls.html?behind"
send key return cmd
expect "^browser: command bar behind ${site}calls.html?behind\$" "⌘↩ didn't open the call page behind"
expect "^browser: today [0-9][0-9]* $before\$" "⌘↩'s tab didn't open at the top of Today"
expect "^browser: page $(today | cut -d' ' -f1) unloaded 1\$" "⌘↩'s tab didn't wait to load"
send key escape
bar_hidden "escape didn't close the command bar after ⌘↩"
opened() {
  send click $page_point
  send key o
  expect "^browser: title [0-9]* $1\$" "the page didn't open the page $1"
  tab=$(grep "^browser: title [0-9]* $1\$" "$log" | tail -1 | cut -d' ' -f3)
  expect "^browser: selected $tab\( in .*\)\{0,1\}\$" "the page $1 wasn't shown"
  send click $page_point
}
opened listening
b=$tab
send key w
expect "^browser: title $b connected\$" \
  "the page's two peers didn't connect: $(grep "^browser: title $b " "$log" | tail -1)"
opened quiet
c=$tab
opened last
d=$tab
opened extra
e=$tab

pressure() {
  taken=$(grep -c '^cdp: pressure critical$' "$cdp_log" || true)
  echo "pressure critical" >&5
  for _ in $(seq 100); do
    [ "$(grep -c '^cdp: pressure critical$' "$cdp_log" || true)" -gt "$taken" ] && return 0
    kill -0 "$helper" 2>/dev/null || fail "cdp.py stopped: $(tail -3 "$cdp_log")"
    sleep 0.1
  done
  fail "DevTools didn't take the memory pressure: $(tail -3 "$cdp_log")"
}
unloaded_since() {
  sed -n "/^browser: drive $1: /,\$p" "$log" |
    sed -n 's/^.*browser: tab \([0-9]*\) without its page$/\1/p' | tr '\n' ' '
}
send layout
pressed=$step
pressure
expect "browser: tab $c without its page\$" "memory short, the tab unseen longest in no call kept its page" \
  "$pressed"
[ "$(unloaded_since "$pressed")" = "$c " ] ||
  fail "memory short, the tabs $(unloaded_since "$pressed")let go of their pages, not $c alone"
send layout
pressed=$step
pressure
expect "browser: tab $d without its page\$" "memory short again, the next tab in no call kept its page" \
  "$pressed"
[ "$(unloaded_since "$pressed")" = "$d " ] ||
  fail "memory short again, the tabs $(unloaded_since "$pressed")let go of their pages, not $d alone"
send layout
pressed=$step
pressure
send layout
[ -z "$(unloaded_since "$pressed")" ] ||
  fail "memory short a third time, the tabs $(unloaded_since "$pressed")let go of their pages"
n=$(today | tr ' ' '\n' | grep -nx "$c" | cut -d: -f1)
switch "$((n + $(pinned | wc -w))) cmd" "$c"
send age 7200
aged=$step
n=$(today | tr ' ' '\n' | grep -nx "$d" | cut -d: -f1)
switch "$((n + $(pinned | wc -w))) cmd" "$d"
expect 'browser: idle tabs checked$' "showing a tab didn't check for tabs unseen 2 hours"
sed -n "/^browser: drive $aged: /,\$p" "$log" | grep -q "browser: tab $e without its page\$" ||
  fail "the tab in no call, unseen 2 hours, kept its page"
for kept in "$a using the camera and microphone" "$b holding a WebRTC connection"; do
  sed -n "/^browser: drive $aged: /,\$p" "$log" | grep -q "browser: tab ${kept%% *} without its page\$" &&
    fail "the tab ${kept#* } let go of its page"
done
../tools/window-screenshot.sh "$pid" "$out/calls.png" || fail "no window to capture"
quit
exec 5>&-
rm -rf "$profile_dir" "$scratch"
echo "ok: memory short, the tab with a page unseen longest in no call let go of its page, one each" \
  "time, passing over the tab opened behind, and none once only the calls and the tab shown had" \
  "theirs; unseen 2 hours, a tab using the camera and microphone and one holding a WebRTC" \
  "connection that takes nothing and makes no sound kept their pages, and a tab in no call let" \
  "go of its page. Window: $out/calls.png"
