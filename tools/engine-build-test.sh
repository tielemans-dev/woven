#!/bin/bash
# engine/tree.sh's builder pick (siso or ninja), its fast-profile component build, and
# tools/engine-siso.sh's download, all with fake siso and ninja programs: no Chromium, no network.
# BASH_UNDER_TEST=<bash> runs them under another bash (CI's 3.2.57).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
bash=${BASH_UNDER_TEST:-bash}
unset ENGINE_PROFILE ENGINE_COMPONENT ENGINE_SISO ENGINE_SISO_BIN ENGINE_SISO_VERSION ENGINE_SISO_URL ILO_SCCACHE
failed=0

fail() {
  echo "engine-build-test: $*"
  failed=1
}

# expect NAME WANT GOT
expect() { [ "$2" = "$3" ] || fail "$1: wanted '$2', got '$3'"; }

# A tree with siso's config (src/out/Default) and one without (bare/out/Default).
mkdir -p "$scratch/src/out/Default" "$scratch/src/build/config/siso" "$scratch/bare/out/Default" "$scratch/bin"
: >"$scratch/src/build/config/siso/main.star"
out=$scratch/src/out/Default
bare=$scratch/bare/out/Default

# Fake tools that record how they were called.
for tool in siso ninja sccache; do
  printf '#!/bin/sh\necho "%s $*" >>"%s/calls"\n' "$tool" "$scratch" >"$scratch/bin/$tool"
  chmod +x "$scratch/bin/$tool"
done
nosiso=$scratch/nosiso
mkdir -p "$nosiso"
cp "$scratch/bin/ninja" "$nosiso/"

# tree CODE: runs CODE with engine/tree.sh sourced, the fake tools first on PATH (PATH_ADD).
tree() {
  PATH="${PATH_ADD:-$scratch/bin}:$PATH" "$bash" -c '. "$1/../engine/tree.sh"; '"$1" _ "$here" 2>&1
}

expect "siso is picked when it and the tree's config are there" siso "$(tree "engine_build_tool $out")"
expect "no config in the tree: ninja" ninja "$(tree "engine_build_tool $bare")"
expect "ENGINE_SISO=0: ninja" ninja "$(ENGINE_SISO=0 tree "engine_build_tool $out")"
# A PATH with ninja but no siso: tree() puts PATH_ADD ahead of the real PATH, so hide a real siso too.
nosiso_pick=$(PATH_ADD=$nosiso ENGINE_SISO_BIN=siso-that-is-not-here tree "engine_build_tool $out")
expect "no siso binary: ninja" ninja "$nosiso_pick"
got=$(PATH_ADD=$nosiso ENGINE_SISO=1 ENGINE_SISO_BIN=siso-that-is-not-here tree "engine_build_tool $out; echo status=\$?" | tail -n 1)
expect "ENGINE_SISO=1 without siso fails" status=1 "$got"
case $(ENGINE_SISO=2 tree "engine_build_tool $out; echo status=\$?") in *"isn't 0 or 1"*status=1) ;; *) fail "ENGINE_SISO=2 isn't refused" ;; esac

# engine_build runs siso offline, or ninja, with the same jobs and targets.
: >"$scratch/calls"
tree "engine_build $out 7 chrome chrome_crashpad_handler" >/dev/null
expect "siso's command line" "siso ninja -C $out -offline -j 7 chrome chrome_crashpad_handler" "$(cat "$scratch/calls")"
: >"$scratch/calls"
tree "engine_build $bare 3 chrome" >/dev/null
expect "ninja's command line" "ninja -C $bare -j 3 chrome" "$(cat "$scratch/calls")"
tree "engine_build $out 2 chrome; echo status=\$?" | tail -n 1 | grep -qx status=0 || fail "engine_build's status is lost"

# A failing build's status comes through (set -e callers stop on it).
printf '#!/bin/sh\nexit 9\n' >"$scratch/bin/siso"
expect "a failed siso build's status" status=9 "$(tree "engine_build $out 2 chrome; echo status=\$?" | tail -n 1)"

# Profiles: fast is monolithic unless ENGINE_COMPONENT=1; official never is.
args() { tree "engine_gn_args"; }
case $(args) in *is_component_build*) fail "official has a component flag" ;; esac
case $(ENGINE_PROFILE=fast args) in *is_component_build*) fail "fast is a component build unasked" ;; esac
case $(ENGINE_PROFILE=fast args) in *use_thin_lto=false*) ;; *) fail "fast lost its flags" ;; esac
case $(ENGINE_PROFILE=fast ENGINE_COMPONENT=0 args) in *is_component_build*) fail "ENGINE_COMPONENT=0 asks for a component build" ;; esac
case $(ENGINE_PROFILE=fast ENGINE_COMPONENT=1 args) in *is_component_build=true*) ;; *) fail "fast + ENGINE_COMPONENT=1 isn't a component build" ;; esac
case $(ENGINE_PROFILE=fast tree "engine_gn_args linux") in
  *use_mold=false*) ;; *) fail "fast Linux would look for the missing CIPD mold" ;;
esac
case $(ENGINE_PROFILE=official tree "engine_gn_args linux")$(ENGINE_PROFILE=fast args) in
  *use_mold*|*use_lld*) fail "changed the official or non-Linux linker" ;;
esac
got=$(ENGINE_COMPONENT=1 tree "engine_gn_args; echo status=\$?")
case $got in *"needs ENGINE_PROFILE=fast"*) ;; *) fail "official + ENGINE_COMPONENT=1 isn't refused: $got" ;; esac
case $got in *is_component_build*) fail "official + ENGINE_COMPONENT=1 got a component flag" ;; esac
case $(ENGINE_PROFILE=fast ENGINE_COMPONENT=2 args) in *"isn't 0 or 1"*) ;; *) fail "ENGINE_COMPONENT=2 isn't refused" ;; esac

# Chromium's default module flags make both clang and clang-cl calls uncacheable.
for profile in official fast; do
  got=$(ENGINE_PROFILE=$profile ILO_SCCACHE=1 args)
  for flag in 'cc_wrapper="sccache"' enable_precompiled_headers=false use_clang_modules=false; do
    grep -qxF "$flag" <<<"$got" || fail "$profile with sccache lacks $flag"
  done
  case $(ENGINE_PROFILE=$profile ILO_SCCACHE=0 args) in
    *cc_wrapper*|*use_clang_modules*|*enable_precompiled_headers*) fail "$profile changed cache flags with sccache off" ;;
  esac
done

# The package scripts refuse a component tree before they look at anything else.
for pkg in engine/linux/package.sh engine/windows/cross/package.sh; do
  grep -q "is_component_build=true" "$here/../$pkg" || fail "$pkg doesn't refuse a component build"
done

# engine-siso.sh: a zip with a siso that runs is installed; anything else leaves ninja to build.
mkdir -p "$scratch/zipsrc/good" "$scratch/zipsrc/bad"
printf '#!/bin/sh\nexit 0\n' >"$scratch/zipsrc/good/siso"
printf 'not a program\n' >"$scratch/zipsrc/bad/siso"
python3 -I - "$scratch" <<'PY'
import sys, zipfile
base = sys.argv[1]
for kind in ("good", "bad"):
    with zipfile.ZipFile(f"{base}/{kind}.zip", "w") as z:
        z.write(f"{base}/zipsrc/{kind}/siso", "siso")
with zipfile.ZipFile(f"{base}/empty.zip", "w") as z:
    z.writestr("README", "no siso here")
PY
install_siso() { ENGINE_SISO_URL="file://$scratch/$1.zip" "$bash" "$here/engine-siso.sh" linux-amd64 "$scratch/dest-$1" 2>"$scratch/err-$1"; }
expect "the installed directory is printed" "$scratch/dest-good" "$(install_siso good)"
[ -x "$scratch/dest-good/siso" ] || fail "a good siso isn't installed"
[ -z "$(install_siso bad)" ] && [ ! -e "$scratch/dest-bad/siso" ] || fail "a siso that won't run is kept"
[ -z "$(install_siso empty)" ] || fail "a zip with no siso is installed"
[ -z "$(install_siso missing)" ] || fail "a missing download is installed"
grep -q '^::warning::' "$scratch/err-missing" || fail "a missing download isn't a warning"
"$bash" "$here/engine-siso.sh" plan9-amd64 "$scratch/x" 2>/dev/null && fail "an unknown platform is accepted"

[ "$failed" = 0 ] && echo "engine-build-test: ok"
exit "$failed"
