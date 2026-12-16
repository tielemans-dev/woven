#!/bin/bash
set -uo pipefail
[ $# -eq 2 ] || { echo "usage: $0 <preview> <output directory>" >&2; exit 2; }
preview=$(realpath "$1")
out=$(realpath -m "$2")
here=$(cd "$(dirname "$0")" && pwd)
face=$here/../app/assets/fonts/Inter-Regular.ttf
if command -v magick >/dev/null; then convert=(magick) montage=(magick montage); else convert=(convert) montage=(montage); fi

screens=(
  "shell|ui2 Shell shown|PREVIEW_SCENE=shell"
  "sheet|ui2 Sheet shown|PREVIEW_SCENE=sheet"
  "handoff|ui2 Handoff shown|PREVIEW_SCENE=handoff"
  "pill|ui2 Pill shown|PREVIEW_SCENE=pill"
  "field|ui2 Field shown|PREVIEW_SCENE=field"
  "peek|ui2 Peek shown|PREVIEW_SCENE=peek"
  "thread|ui2 Thread shown|PREVIEW_SCENE=thread"
  "tile-focus|ui2 TileFocus shown|PREVIEW_SCENE=tile-focus"
  "settings|ui2 Settings shown|PREVIEW_SCENE=settings"
  "onboarding|ui2 Onboarding shown|PREVIEW_SCENE=onboarding"
)
case $(uname -s) in
  MINGW* | MSYS*) systems=(windows) drag= ;;
  *)
    systems=(wayland x11)
    cargo build -q --release --manifest-path "$here/../app/check/drag/Cargo.toml" \
      --target-dir "$here/../app/target"
    drag=$here/../app/target/release/drag
    ;;
esac
capture() {
  local then=() point=()
  [ -z "${4:-}" ] || point=(-Point "$4")
  [ -z "${4:-}" ] || then=(--then "set -e; at=\$(grep -m1 '$4' \"\$LOG\" | awk '{ print \$(NF - 1), \$NF }')
    set -- \$at
    { sleep 0.5; echo \"move \$1 \$2\"; sleep 0.5; echo \"move \$((\$1 + 1)) \$2\"; sleep 3; } |
      '$drag' 1280x800 > /dev/null &
    sleep 2; grim -c '$2'; wait")
  case $1 in
    windows) timeout 90 powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$here/window-capture.ps1" \
      "$2" "$3" "$preview" -Moving 400 "${point[@]}" ;;
    x11) timeout 90 "$here/headless.sh" --moving 400 "${then[@]}" --x11 "$2" "$3" "$preview" ;;
    *) timeout 90 "$here/headless.sh" --moving 400 "${then[@]}" "$2" "$3" "$preview" ;;
  esac
}
missing=()
tiles=()
for screen in "${screens[@]}"; do
  IFS='|' read -r name ready settings point <<<"$screen"
  for system in "${systems[@]}"; do
    mkdir -p "$out/$system"
    png=$out/$system/$name.png
    if ! (eval "export PREVIEW_SIZE=1280x800 $settings" && capture "$system" "$png" "$ready" "$point" >/dev/null); then
      missing+=("$system/$name")
      rm -f "$png"
      "${convert[@]}" -size 1280x800 xc:'#301010' -font "$face" -pointsize 28 -fill white \
        -gravity center -annotate +0+0 "no capture: see $system/$name.log" "$out/$system/$name.missing.png"
      png=$out/$system/$name.missing.png
    fi
    tiles+=(-label "$name, $system" "$png")
  done
done
"${montage[@]}" -font "$face" -pointsize 20 -fill white -background '#101010' -tile 2x \
  -geometry +12+12 "${tiles[@]}" "$out/sheet.png"
echo "$out/sheet.png"
for gap in "${missing[@]}"; do
  echo "No capture of $gap: its log is $out/$gap.log." >&2
  [ -z "${GITHUB_ACTIONS:-}" ] || echo "::warning title=Parity captures::No capture of $gap"
done
exit 0
