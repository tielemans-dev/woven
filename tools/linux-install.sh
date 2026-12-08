#!/bin/sh
# Installs woven on Linux, in your home folder, without root:
#   curl -fsSL https://github.com/tielemans-dev/woven/releases/latest/download/install.sh | sh
# Run it again to update; run it with --uninstall to remove it. It sends nothing anywhere: the only
# requests are the two downloads, the build and its checksum. Your profile, in ~/.config/woven, is
# never touched. woven always runs with Chromium's sandbox; where it can't, this stops and says why.
set -eu

release=${WOVEN_RELEASE_URL:-https://github.com/tielemans-dev/woven/releases/latest/download}
tarball=woven-linux-x86_64.tar.xz
id=app.woven.browser
share=${XDG_DATA_HOME:-$HOME/.local/share}
app=$share/woven
bin=$HOME/.local/bin
desktop=$share/applications/$id.desktop
icon=$share/icons/hicolor/scalable/apps/$id.svg
profile=${XDG_CONFIG_HOME:-$HOME/.config}/woven
# Only the tests set this, to read a pretend /proc and /etc.
root=${WOVEN_INSTALL_ROOT:-}

say() { printf '%s\n' "$*"; }
stop() { printf 'woven was not installed: %s\n' "$*" >&2; exit 1; }

if [ "${1:-}" = --uninstall ]; then
  [ -L "$bin/woven" ] && [ "$(readlink "$bin/woven")" = "$app/chrome" ] && rm -f "$bin/woven"
  rm -rf "$app" "$share/.woven-new" "$share/.woven-old"
  rm -f "$desktop" "$icon"
  ! command -v update-desktop-database > /dev/null || update-desktop-database -q "${desktop%/*}" 2> /dev/null || true
  say "woven is uninstalled. Your profile is left as it was, in $profile."
  exit 0
fi
[ $# -eq 0 ] || stop "it takes no arguments but --uninstall, not $*."

[ "$(uname -s)" = Linux ] || stop "this installs woven on Linux; this is $(uname -s)."
arch=$(uname -m)
[ "$arch" = x86_64 ] || stop "woven's Linux build is for x86_64 (64-bit Intel and AMD); this machine is $arch."
for tool in curl tar xz sha256sum; do
  command -v "$tool" > /dev/null || stop "it needs $tool, which isn't installed. Install it with your package manager, then run this again."
done
if [ -e "$bin/woven" ] && [ "$(readlink "$bin/woven" || true)" != "$app/chrome" ]; then
  stop "$bin/woven is already something else. Move it away, then run this again."
fi

# Chromium's sandbox needs unprivileged user namespaces. Without them woven doesn't install: it never
# runs with the sandbox off, and this names the one step that turns them on.
sysctl() { cat "$root/proc/sys/$1" 2> /dev/null || true; }
sandbox() {
  say "woven was not installed: $1, and woven never runs without Chromium's sandbox." >&2
  say "To let the sandbox run (it needs your password), run this, then the install line again:" >&2
  say "" >&2
  say "  $2" >&2
  exit 1
}
if [ "$(sysctl kernel/apparmor_restrict_unprivileged_userns)" = 1 ]; then
  grep -qsF "$app/chrome" "$root"/etc/apparmor.d/* ||
    sandbox "your system's AppArmor blocks Chromium's sandbox for programs it doesn't know" \
      "printf '%s\\n' 'abi <abi/4.0>,' 'profile woven \"$app/chrome\" flags=(unconfined) {' '  userns,' '}' | sudo tee /etc/apparmor.d/woven > /dev/null && sudo apparmor_parser -r /etc/apparmor.d/woven"
elif [ "$(sysctl kernel/unprivileged_userns_clone)" = 0 ]; then
  sandbox "your system turns off the user namespaces Chromium's sandbox needs" \
    "echo kernel.unprivileged_userns_clone=1 | sudo tee /etc/sysctl.d/60-woven-userns.conf > /dev/null && sudo sysctl --system"
elif [ "$(sysctl user/max_user_namespaces)" = 0 ]; then
  sandbox "your system allows no user namespaces, which Chromium's sandbox needs" \
    "echo user.max_user_namespaces=15000 | sudo tee /etc/sysctl.d/60-woven-userns.conf > /dev/null && sudo sysctl --system"
elif [ -z "$root" ] && command -v unshare > /dev/null && ! unshare -Ur true 2> /dev/null; then
  stop "your system doesn't let programs make the user namespaces Chromium's sandbox needs (unshare -Ur true fails), and woven never runs without the sandbox."
fi

# Download and check it before touching what's installed.
mkdir -p "$share"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp" "$share/.woven-new"' EXIT
trap 'exit 1' INT TERM
say "Downloading woven…"
curl -fsSL "$release/$tarball" -o "$tmp/$tarball" || stop "the download of $release/$tarball failed."
curl -fsSL "$release/$tarball.sha256" -o "$tmp/$tarball.sha256" || stop "the download of its checksum failed."
(cd "$tmp" && sha256sum -c --status "$tarball.sha256") ||
  stop "the download doesn't match its checksum, so it was thrown away. Try again; your installed woven, if any, is as it was."

rm -rf "$share/.woven-new"
mkdir "$share/.woven-new"
tar -xJf "$tmp/$tarball" -C "$share/.woven-new" --strip-components 1
new=$share/.woven-new
[ -x "$new/chrome" ] && [ -f "$new/glibc" ] || stop "the download isn't a woven build."

need=$(cat "$new/glibc")
have=$(getconf GNU_LIBC_VERSION 2> /dev/null | cut -d' ' -f2 || true)
[ -n "$have" ] || have=$(ldd --version 2> /dev/null | sed -n '1s/.* //p' || true)
[ -n "$have" ] || stop "woven needs the GNU C library (glibc) $need or later, and this system has none."
older=$(printf '%s\n%s\n' "$need" "$have" | sort -t. -k1,1n -k2,2n | head -1)
[ "$older" = "$need" ] || stop "woven needs the GNU C library (glibc) $need or later; this system has $have."

# Swap the new build in.
updating=
[ ! -d "$app" ] || updating=1
rm -rf "$share/.woven-old"
[ -z "$updating" ] || mv "$app" "$share/.woven-old"
mv "$new" "$app"
rm -rf "$share/.woven-old"

mkdir -p "$bin" "${desktop%/*}" "${icon%/*}"
ln -sfn "$app/chrome" "$bin/woven"
sed "s|^Exec=woven|Exec=\"$bin/woven\"|" "$app/$id.desktop" > "$desktop"
cp "$app/$id.svg" "$icon"
! command -v update-desktop-database > /dev/null || update-desktop-database -q "${desktop%/*}" 2> /dev/null || true

if [ -n "$updating" ]; then
  say "woven is updated. If it's open, restart it to use the new version."
else
  say "woven is installed: open it from your apps, or run $bin/woven."
fi
case ":$PATH:" in *":$bin:"*) ;; *) say "To run it as woven, add $bin to your PATH." ;; esac
say "Your profile is in $profile. To remove woven: curl -fsSL $release/install.sh | sh -s -- --uninstall"
