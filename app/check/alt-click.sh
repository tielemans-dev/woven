# check.sh runs this at 245.

serve
# Chromium drops a new page's input until its first contentful paint, which a page with no text never
# has, so the link has text and the page names itself once it's painted (#3019).
printf '%s' '<body style="margin:0;height:100vh">
<a id=l href="notes.txt" style="position:fixed;left:0;top:0;width:40px;height:40px">notes</a>
<script>
new PerformanceObserver((list) => {
  if (list.getEntries().some((e) => e.name == "first-contentful-paint")) document.title = "alt-click";
}).observe({ type: "paint", buffered: true });
let n = 0, seen = [], open = false;
const link = document.getElementById("l");
const say = () => { document.title = "p" + n + ": " + seen.join(" "); };
const add = (s) => { if (open) { seen.push(s); say(); } };
addEventListener("mousedown", (e) => {
  if (link.contains(e.target)) { n++; seen = []; open = true; }
  add("md" + (e.altKey ? "a" : ""));
}, true);
addEventListener("mouseup", () => add("mu"), true);
addEventListener("click", (e) => { add("ck"); e.preventDefault(); }, true);
addEventListener("selectstart", () => add("ss"), true);
addEventListener("mousemove", (e) => {
  if (!e.buttons && open && !link.contains(e.target)) {
    add("end");
    open = false;
  }
}, true);
</script>' > "$out/site/alt-click.html"

log="$out/alt-click.log"
step=0
BROWSER_DRIVE=1 BROWSER_URL="${site}alt-click.html" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* alt-click$' || fail "the page didn't paint its text"
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: alt-click. Browser wasn't the active app."
  exit 0
fi
send layout
frame=$(sed -n "/^browser: drive $step: /,\$p" "$log" | grep -m1 '^browser: layout' |
  grep -o 'WebContentsViewCocoa [0-9,]*' | head -1 | cut -d' ' -f2)
x=$((${frame%%,*} + 20))
y=$((${frame#*,} + 20))
pressed=0
alt_press() {
  pressed=$((pressed + 1))
  send move $page_point
  send press $x $y alt cmd
  if ! logged '^browser: drive: real press'; then
    exec 3>&-
    quit
    echo "skip: alt-click. The driver posts its presses here, with no keys down before them."
    exit 0
  fi
  at=$x
  for to in "$@"; do
    send dragto $to $y alt cmd
    at=$to
  done
  send release $at $y alt cmd
  send move $page_point
  await "^browser: title [0-9]* p$pressed: .* end\$" ||
    fail "press $pressed: the page didn't say the press ended, after it was let go and the pointer left the link: $(grep '^browser: title ' "$log" | tail -1)"
  seen=$(grep "^browser: title [0-9]* p$pressed: " "$log" | tail -1 | cut -d' ' -f4-)
}
for _ in 1 2 3 4; do
  alt_press $((x + 1)) $x
  case " $seen " in *" mda "*) ;; *) fail "press $pressed: the page didn't see the ⌥ press on the link. The page saw: $seen" ;; esac
  case " $seen " in
    *" ck "*) ;;
    *) fail "press $pressed: ⌥⌘ on a link, moved a pixel and back with the button down, didn't click it. The page saw: $seen" ;;
  esac
done
for _ in 1 2; do
  alt_press $((x + 6)) $((x + 12))
  case " $seen " in *" mda "*) ;; *) fail "press $pressed: the page didn't see the ⌥ press on the link. The page saw: $seen" ;; esac
  case " $seen " in
    *" ck "*) fail "press $pressed: ⌥⌘-drag on a link past the drag distance clicked it. The page saw: $seen" ;;
    *" ss "*) ;;
    *) fail "press $pressed: ⌥⌘-drag on a link past the drag distance selected nothing. The page saw: $seen" ;;
  esac
done
exec 3>&-
quit
echo "ok: with ⌥⌘ held, a press on a link moved a pixel and back clicks it, 4 of 4, and a drag past the drag distance selects its text without a click, 2 of 2."
