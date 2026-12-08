#!/bin/bash
set -euo pipefail
[ $# -eq 2 ] || { echo "usage: msix.sh <app folder> <out.msix>" >&2 && exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
app=$(cd "$here/../../.." && pwd)
from=$(cd "$1" && pwd)

fail() {
  echo "msix: $*" >&2
  exit 1
}

name=$(cat "$app/branding/name")
product=$(cat "$app/branding/product")
store() { git config -f "$app/branding/windows-store.ini" "store.$1"; }

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp -r "$from/." "$stage/"
mkdir -p "$stage/Assets"
cp "$here/Assets/"*.png "$stage/Assets/"
commands=("$stage"/bin/*.exe)
[ ${#commands[@]} = 1 ] && [ -f "${commands[0]}" ] || fail "$1/bin should hold one command, not: ${commands[*]##*/}"
command=$(basename "${commands[0]}" .exe)
shopt -u patsub_replacement 2>/dev/null || true
xml() {
  local value=${1//&/&amp;}
  value=${value//</&lt;}
  value=${value//>/&gt;}
  printf '%s' "${value//\"/&quot;}"
}
manifest=$(<"$here/AppxManifest.xml")
manifest=${manifest//@IDENTITY_NAME@/$(xml "$(store identity-name)")}
manifest=${manifest//@PUBLISHER_DISPLAY_NAME@/$(xml "$(store publisher-display-name)")}
manifest=${manifest//@PUBLISHER@/$(xml "$(store publisher)")}
manifest=${manifest//@VERSION@/$("$here/version.sh")}
manifest=${manifest//@NAME@/$(xml "$name")}
manifest=${manifest//@PRODUCT@/$(xml "$product")}
manifest=${manifest//@COMMAND@/$(xml "$command")}
printf '%s\n' "$manifest" >"$stage/AppxManifest.xml"
! grep -q '@[A-Z_]*@' "$stage/AppxManifest.xml" || fail "AppxManifest.xml has a value msix.sh doesn't fill."

makeappx=$(ls -d "/c/Program Files (x86)/Windows Kits/10/bin/"10.*/x64/makeappx.exe 2>/dev/null | sort -V | tail -1)
[ -n "$makeappx" ] || fail "no makeappx.exe: install the Windows SDK."
makepri=$(ls -d "/c/Program Files (x86)/Windows Kits/10/bin/"10.*/x64/makepri.exe 2>/dev/null | sort -V | tail -1)
[ -n "$makepri" ] || fail "no makepri.exe: install the Windows SDK."
# Windows reads Square44x44Logo.targetsize-N (and its unplated twin) only through resources.pri.
(cd "$stage" && MSYS2_ARG_CONV_EXCL='*' "$makepri" createconfig /cf priconfig.xml /dq en-US /o &&
  MSYS2_ARG_CONV_EXCL='*' "$makepri" new /pr "$(cygpath -w "$stage")" /cf priconfig.xml \
    /mn "$(cygpath -w "$stage/AppxManifest.xml")" /of resources.pri /o) >&2 ||
  fail "makepri failed."
[ -f "$stage/resources.pri" ] || fail "makepri wrote no resources.pri."
rm -f "$stage/priconfig.xml"
alone=
[ -f "$stage/chrome.exe" ] || alone=1
MSYS2_ARG_CONV_EXCL='*' "$makeappx" pack /o ${alone:+/nv} /d "$(cygpath -w "$stage")" \
  /p "$(cygpath -w "$2")"
