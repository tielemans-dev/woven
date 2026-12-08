#!/bin/bash
# Runs tools/linux-install.sh against fixture releases in a throwaway home: install, update, a bad
# checksum, an old glibc, the wrong architecture, a blocked sandbox, a taken launcher and uninstall.
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
install=$here/tools/linux-install.sh
flatpak=$here/app/platform/linux/flatpak
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
failed=0
fail() { echo "linux-install-test: $*"; failed=1; }

for shell in sh bash; do
  "$shell" -n "$install" || fail "$shell -n refuses linux-install.sh"
done
command -v dash > /dev/null && { dash -n "$install" || fail "dash -n refuses linux-install.sh"; }
grep -n -- 'no-sandbox\|disable-setuid-sandbox\|disable-namespace-sandbox' "$install" &&
  fail "linux-install.sh names a flag that turns the sandbox off"
# sudo only in the steps it prints, which are quoted strings, never as a command it runs.
grep -n 'sudo' "$install" | grep -vE '^[0-9]+:[[:space:]]*("|#)' &&
  fail "linux-install.sh calls sudo"

# A pretend machine: Linux on x86_64 (FAKE_ARCH), glibc FAKE_GLIBC, sha256sum where there's none.
stubs=$scratch/stubs
mkdir -p "$stubs"
cat > "$stubs/uname" << 'EOF'
#!/bin/sh
case $1 in -s) echo Linux ;; -m) echo "${FAKE_ARCH:-x86_64}" ;; esac
EOF
cat > "$stubs/getconf" << 'EOF'
#!/bin/sh
[ "$1" = GNU_LIBC_VERSION ] && echo "glibc ${FAKE_GLIBC:-2.39}"
EOF
command -v sha256sum > /dev/null || printf '#!/bin/sh\nexec shasum -a 256 "$@"\n' > "$stubs/sha256sum"
chmod +x "$stubs"/*
for tool in curl tar xz; do
  [ -x "/usr/bin/$tool" ] || [ -x "/bin/$tool" ] || ln -s "$(command -v "$tool")" "$stubs/$tool"
done

# A release with one build, saying it's $2: chrome prints it.
release() {
  local dir=$scratch/$1 build=$scratch/build-$1/woven
  mkdir -p "$dir" "$build"
  printf '#!/bin/sh\necho %s\n' "$2" > "$build/chrome"
  chmod +x "$build/chrome"
  echo 2.28 > "$build/glibc"
  cp "$flatpak/app.woven.browser.desktop" "$flatpak/app.woven.browser.svg" "$build/"
  tar -cJf "$dir/woven-linux-x86_64.tar.xz" -C "${build%/woven}" woven
  (cd "$dir" && sha256sum woven-linux-x86_64.tar.xz > woven-linux-x86_64.tar.xz.sha256)
}
release one first
release two second
release bad third
cp "$scratch/two/woven-linux-x86_64.tar.xz.sha256" "$scratch/bad/"

home=$scratch/home root=$scratch/root
share=$home/.local/share
mkdir -p "$home/.config/woven" "$root"
echo kept > "$home/.config/woven/Local State"

# run <release> [args...]: the installer's status, with its output in $out.
run() {
  local from=$1
  shift
  out=$(env -i HOME="$home" PATH="$stubs:/usr/bin:/bin:/usr/sbin:/sbin" LANG=C.UTF-8 \
    FAKE_ARCH="${FAKE_ARCH:-}" FAKE_GLIBC="${FAKE_GLIBC:-}" WOVEN_INSTALL_ROOT="$root" \
    WOVEN_RELEASE_URL="file://$scratch/$from" sh "$install" "$@" 2>&1)
}
installed() { [ -x "$home/.local/bin/woven" ] && "$home/.local/bin/woven"; }
expect() { [[ $out == *"$1"* ]] || fail "$2: it said \"$out\", not \"$1\""; }
nothing() {
  local path
  for path in "$share/woven" "$share/.woven-new" "$share/.woven-old" "$home/.local/bin/woven" \
    "$share/applications/app.woven.browser.desktop" "$share/icons/hicolor/scalable/apps/app.woven.browser.svg"; do
    [ ! -e "$path" ] || fail "$1 left $path"
  done
}

FAKE_ARCH=aarch64 run one && fail "an aarch64 machine installed"
expect "is for x86_64" "the wrong architecture"
expect "this machine is aarch64" "the wrong architecture"
nothing "the wrong architecture"

mkdir -p "$root/proc/sys/kernel"
echo 1 > "$root/proc/sys/kernel/apparmor_restrict_unprivileged_userns"
run one && fail "a machine whose AppArmor blocks the sandbox installed"
expect "AppArmor blocks Chromium's sandbox" "a blocked sandbox"
expect "sudo apparmor_parser -r /etc/apparmor.d/woven" "a blocked sandbox's step"
expect "profile woven \"$share/woven/chrome\" flags=(unconfined)" "a blocked sandbox's profile"
nothing "a blocked sandbox"
mkdir -p "$root/etc/apparmor.d"
printf 'abi <abi/4.0>,\nprofile woven "%s" flags=(unconfined) {\n  userns,\n}\n' \
  "$share/woven/chrome" > "$root/etc/apparmor.d/woven"
run one || fail "a machine with woven's AppArmor profile didn't install: $out"
run one --uninstall > /dev/null
rm -rf "${root:?}"/*

mkdir -p "$root/proc/sys/kernel"
echo 0 > "$root/proc/sys/kernel/unprivileged_userns_clone"
run one && fail "a machine without user namespaces installed"
expect "kernel.unprivileged_userns_clone=1" "user namespaces turned off"
nothing "user namespaces turned off"
rm -rf "${root:?}"/*

FAKE_GLIBC=2.17 run one && fail "a machine with glibc 2.17 installed a build needing 2.28"
expect "needs the GNU C library (glibc) 2.28 or later; this system has 2.17" "an old glibc"
nothing "an old glibc"

run one || fail "the install failed: $out"
expect "woven is installed" "a fresh install"
[ "$(installed)" = first ] || fail "a fresh install's launcher doesn't start the build"
[ "$(readlink "$home/.local/bin/woven")" = "$share/woven/chrome" ] || fail "the launcher isn't a link to chrome"
desktop=$share/applications/app.woven.browser.desktop
grep -qx "Exec=\"$home/.local/bin/woven\" %U" "$desktop" || fail "the desktop entry doesn't start the launcher"
grep -q '^Exec=woven' "$desktop" && fail "the desktop entry has an Exec the launcher doesn't serve"
grep -q 'no-sandbox' "$desktop" && fail "the desktop entry turns the sandbox off"
[ -f "$share/icons/hicolor/scalable/apps/app.woven.browser.svg" ] || fail "a fresh install has no icon"

run two || fail "the update failed: $out"
expect "woven is updated" "an update"
[ "$(installed)" = second ] || fail "an update didn't replace the build"
[ ! -e "$share/.woven-new" ] && [ ! -e "$share/.woven-old" ] || fail "an update left its staging behind"

run bad && fail "a build that doesn't match its checksum installed"
expect "doesn't match its checksum" "a bad checksum"
[ "$(installed)" = second ] || fail "a bad checksum touched the installed build"
[ ! -e "$share/.woven-new" ] || fail "a bad checksum left its staging behind"

FAKE_GLIBC=2.17 run two && fail "an old glibc updated"
[ "$(installed)" = second ] || fail "an old glibc touched the installed build"

run missing && fail "a release without the build installed"
expect "download of file://$scratch/missing/woven-linux-x86_64.tar.xz failed" "a missing build"

run two --force && fail "an unknown argument installed"

[ "$(cat "$home/.config/woven/Local State")" = kept ] || fail "installing touched the profile"

run two --uninstall || fail "uninstall failed: $out"
expect "Your profile is left as it was, in $home/.config/woven" "uninstall"
nothing "uninstall"
[ "$(cat "$home/.config/woven/Local State")" = kept ] || fail "uninstall touched the profile"

mkdir -p "$home/.local/bin"
echo mine > "$home/.local/bin/woven"
run one && fail "an install replaced someone else's $home/.local/bin/woven"
expect "is already something else" "a taken launcher"
run one --uninstall > /dev/null
[ "$(cat "$home/.local/bin/woven")" = mine ] || fail "uninstall removed someone else's launcher"

[ "$failed" = 0 ] || exit 1
echo "ok: linux-install.sh installs, updates, uninstalls keeping the profile, and refuses a bad checksum," \
  "an old glibc, the wrong architecture, a blocked sandbox and a taken launcher."
