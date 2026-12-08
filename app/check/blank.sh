# check.sh runs this at 230.

serve
log="$out/blank.log"
step=0
rm -f "$saved" "$launch_frame"
BROWSER_DRIVE=1 BROWSER_URL="$site" "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await_load
await '^browser: title [0-9]* ready$' || fail "the test page didn't draw"
await '^browser: window opened [0-9]' || fail "the app didn't say which window opened"
main=$(grep -m1 '^browser: window opened ' "$log" | cut -d' ' -f4)
home=$(space)
send click $page_point
if [ "$active" != 1 ]; then
  exec 3>&-
  quit
  echo "skip: blank. Browser wasn't the active app, so the page ignored the click."
  exit 0
fi
archived=$(grep '^browser: archive [0-9]* tabs$' "$log" | tail -1 | cut -d' ' -f3)

bar_command new-blank-window "New Blank Window" "blank window"
expect '^browser: blank window opened [0-9]* profile [0-9]*$' "New Blank Window opened no Blank Window"
blank=$(grep '^browser: blank window opened ' "$log" | tail -1 | cut -d' ' -f5)
expect "^browser: window opened $blank\$" "the Blank Window didn't open"
none_since "^browser: spaces .*" || fail "opening a Blank Window changed the Spaces listed"
send window "$(grep -c '^browser: window opened ' "$log")"
resting_key l "Blank Window"
send insert "${site}notes.txt"
send key return
expect "^browser: loaded [0-9]* ${site}notes.txt\$" "the Blank Window didn't load its page"
first=$(sed -n "s|^browser: loaded \([0-9]*\) ${site}notes.txt\$|\1|p" "$log" | tail -1)
expect "^browser: window $blank shows $first\$" "the Blank Window didn't show its page"
expect "^browser: today \(.* \)\{0,1\}$first\( .*\)\{0,1\}\$" "the Blank Window's tab isn't in its own Today"
../tools/window-screenshot.sh "$pid" "$out/blank.png" all || fail "no window to capture"
frame_of() {
  grep "^browser: window $1 frame " "$log" | tail -1 | cut -d' ' -f5-
}
set -- $(frame_of "$main") $(frame_of "$blank")
[ $# -eq 8 ] || fail "the app didn't log both windows' frames"
if [ "$(uname)" = Linux ]; then
  across=0 at_x=$5 at_y=$6
else
  from_x=$(($1 < $5 ? $1 : $5))
  from_y=$(($2 < $6 ? $2 : $6))
  across=$(($1 + $3 > $5 + $7 ? $1 + $3 - from_x : $5 + $7 - from_x))
  at_x=$(($5 - from_x)) at_y=$(($6 - from_y))
fi
if windows; then
  to_bmp "$out/blank.png" "$out/blank.bmp" || fail "PowerShell couldn't read $out/blank.png"
elif [ "$(uname)" = Linux ]; then
  magick "$out/blank.png" BMP3:"$out/blank.bmp" || fail "ImageMagick couldn't read $out/blank.png"
else
  sips -s format bmp "$out/blank.png" --out "$out/blank.bmp" > /dev/null || fail "sips couldn't read $out/blank.png"
fi
inks=$(python3 -I - "$out/blank.bmp" "$across" "$at_x" "$at_y" << 'PY'
import struct, sys
data = open(sys.argv[1], "rb").read()
offset, = struct.unpack_from("<I", data, 10)
width, height, _, bits = struct.unpack_from("<iiHH", data, 18)
across, at_x, at_y = (float(arg) for arg in sys.argv[2:5])
scale = width / across if across else 1.0
stride = (bits * width + 31) // 32 * 4
def at(x, y):
    x, y = x + int(at_x * scale), y + int(at_y * scale)
    row = y if height < 0 else abs(height) - 1 - y
    start = offset + row * stride + x * bits // 8
    b, g, r = data[start:start + 3]
    return r + g + b
def first_ink(top, bottom):
    ys = range(int(top * scale), int(bottom * scale))
    ground = at(int(36 * scale), int((top + bottom) / 2 * scale))
    for x in range(int(36 * scale), int(90 * scale)):
        if any(abs(at(x, y) - ground) > 150 for y in ys):
            return x / scale
    return -1
print("%.1f %.1f" % (first_ink(98, 114), first_ink(142, 158)))
PY
)
set -- $inks
awk "BEGIN { d = $1 - $2; exit !(d <= 1 && d >= -1) }" ||
  fail "the Blank Window's name starts at x $1, not on the tab titles' column at x $2"

send key t cmd
bar_shown "⌘T didn't open the command bar in the Blank Window"
send insert "${site}?kept"
send key return
expect "^browser: loaded [0-9]* ${site}?kept\$" "the Blank Window didn't load its second page"
second=$(sed -n "s|^browser: loaded \([0-9]*\) ${site}?kept\$|\1|p" "$log" | tail -1)

post rightclick $(row 1)
expect '^browser: menu shown .*Move to › ' "the Blank Window's tab menu offers no Move to"
send choose "$(grep '^browser: menu shown ' "$log" | tail -1 | sed 's/.*Move to › \([^,]*\).*/\1/')"
expect "^browser: blank window $blank moved $first to window $main space $home\$" \
  "Move to didn't move the Blank Window's tab to Space $home"
expect "^browser: window $main shows $first\$" "the regular window didn't show the tab moved out"
none_since "^browser: loaded $first " || fail "the tab moved out of the Blank Window loaded again"

send window "$(grep -c '^browser: window opened ' "$log")"
send key w cmd shift
expect "^browser: window closed $blank\$" "⇧⌘W didn't close the Blank Window"
expect "^browser: archive $((${archived:-0} + 1)) tabs\$" \
  "closing the Blank Window didn't put its tab in the archive"
none_since "^browser: tab $first closed\$" || fail "the tab moved out closed with the Blank Window"
send window 1

exec 3>&-
quit
log="$out/blank-relaunch.log"
step=0
BROWSER_DRIVE=1 "$browser" < "$out/drive" > "$log" 2>&1 &
pid=$!
exec 3> "$out/drive"
await '^browser: window opened [0-9]' || fail "the relaunch opened no window"
send state
none_since '^browser: blank window opened' || fail "the relaunch brought back a Blank Window"
[ "$(grep -c '^browser: window opened ' "$log")" = 1 ] ||
  fail "the relaunch opened $(grep -c '^browser: window opened ' "$log") windows, not the regular one alone"
grep -q "^browser: loaded [0-9]* ${site}?kept\$" "$log" &&
  fail "the relaunch loaded the Blank Window's tab"
exec 3>&-
quit
echo "ok: New Blank Window opens a window with a Space of its own that the Spaces don't list, whose pages stay in it; Move to takes a tab out, live, to the regular window; closing it puts its tabs in the archive; and a relaunch brings none of it back. Windows: $out/blank.png"
