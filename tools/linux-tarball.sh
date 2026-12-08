#!/bin/sh
# Packs a Linux build (app/build/Browser) for tools/linux-install.sh: woven-linux-x86_64.tar.xz, its
# .sha256, and install.sh, in <out>. The tarball's woven/ holds the build, its desktop entry and icon,
# and glibc: the oldest GNU C library its programs run on.
set -eu
[ $# -eq 2 ] || { echo "usage: $0 <build/Browser> <out>" >&2; exit 2; }
build=$1 out=$2
tools=$(cd "$(dirname "$0")" && pwd)
linux=$tools/../app/platform/linux/flatpak
[ -x "$build/chrome" ] || { echo "$build has no chrome: it isn't a Linux build." >&2; exit 1; }

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp -a "$build" "$stage/woven"
cp "$linux/app.woven.browser.desktop" "$linux/app.woven.browser.svg" "$stage/woven/"
# The newest GLIBC_x.y symbol version any of its programs or libraries asks for.
glibc=$(find "$stage/woven" -type f \( -perm -u+x -o -name '*.so*' \) -exec objdump -T {} + 2> /dev/null |
  sed -n 's/.*GLIBC_\([0-9][0-9]*\.[0-9][0-9]*\(\.[0-9][0-9]*\)*\).*/\1/p' | sort -t. -k1,1n -k2,2n -k3,3n | tail -1)
[ -n "$glibc" ] || { echo "No GLIBC symbol versions in $build: is objdump installed?" >&2; exit 1; }
printf '%s\n' "$glibc" | cut -d. -f1,2 > "$stage/woven/glibc"

mkdir -p "$out"
tar -cf - -C "$stage" woven | xz -T0 -6 > "$out/woven-linux-x86_64.tar.xz"
(cd "$out" && sha256sum woven-linux-x86_64.tar.xz > woven-linux-x86_64.tar.xz.sha256)
cp "$tools/linux-install.sh" "$out/install.sh"
echo "woven-linux-x86_64.tar.xz needs glibc $(cat "$stage/woven/glibc"); in $out"
