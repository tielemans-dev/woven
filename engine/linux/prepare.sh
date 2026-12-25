#!/bin/bash
set -euo pipefail
kept=
[ "${1:-}" != --kept ] || { kept=1 && shift; }
[ $# -eq 1 ] || { echo "usage: prepare.sh [--kept] <work directory>" >&2 && exit 2; }
work=$(mkdir -p "$1" && cd "$1" && pwd)
. "$(dirname "$0")/../tree.sh"
src=$work/src
exec 3>&1 1>&2

fail() {
  echo "prepare: $*" >&2
  exit 1
}

not_kept() {
  echo "prepare: $*" >&2
  exit 3
}

for tool in ninja node gperf go clang-format rsync; do
  command -v "$tool" >/dev/null || fail "$tool is missing"
done
[ -d /usr/lib/node_modules/esbuild ] || fail "esbuild is missing: sudo npm install -g --prefix /usr esbuild"

flags=("${CFLAGS:-}" "${CXXFLAGS:-}" "${CPPFLAGS:-}")

tag=$(git config -f "$engine/pins.ini" ungoogled-chromium-portablelinux.tag)
stamp=$(platform_stamp ungoogled-chromium-portablelinux "$tag")
[ -z "$kept" ] || [ "$(cat "$src/.portablelinux-tag" 2>/dev/null)" = "$stamp" ] ||
  not_kept "the tree is prepared from '$(cat "$src/.portablelinux-tag" 2>/dev/null || echo nothing)', and this head pins '$stamp'"
ucl=$work/ucl
if [ "$(cat "$ucl/.ilo-platform" 2>/dev/null)" != "$stamp" ]; then
  rm -rf "$ucl"
  git clone -q -c advice.detachedHead=false --depth 1 --branch "$tag" --recurse-submodules \
    --shallow-submodules https://github.com/ungoogled-software/ungoogled-chromium-portablelinux.git "$ucl"
  rebase_platform "$ucl" ungoogled-chromium-portablelinux || exit 1
  echo "$stamp" >"$ucl/.ilo-platform"
fi
check_ungoogled "$ucl/ungoogled-chromium" "ungoogled-chromium-portablelinux $tag"

. "$ucl/scripts/shared.sh"
setup_paths
portablelinux_rustup "$work"

if [ "$(cat "$src/.portablelinux-tag" 2>/dev/null)" != "$stamp" ]; then
  _src_dir=$work/next
  _out_dir=$_src_dir/out/Default
  fetch_sources false false ""
  ln -sfn "$work/rustup" "$_src_dir/rustup"
  apply_patches
  apply_domsub
  write_gn_args
  engine_gn_args linux >>"$_out_dir/args.gn"
  fix_tool_downloading
  unlink_esbuild "$_src_dir"
  setup_toolchain
  remove_agent_instructions "$_src_dir"
  apply_series "$_src_dir"
  linux_icons "$_src_dir"
  echo "$stamp" >"$_src_dir/.portablelinux-tag"
  if [ -d "$src" ]; then
    rsync -rlpD --checksum --delete --exclude=/out/ "$_src_dir/" "$src/"
    rm -rf "$_src_dir" "$src/out/Default/gn"
  else
    mv "$_src_dir" "$src"
  fi
  rm -rf "$_dl_cache"
fi

_src_dir=$src
_out_dir=$src/out/Default
ln -sfn "$work/rustup" "$src/rustup"
ln -sfn ../../../../../crubit "$src/third_party/rust-toolchain/crubit/lib/third_party/crubit"
remove_agent_instructions "$src"
apply_series "$src"
linux_icons "$src"
args=$(mktemp -d)
trap 'rm -rf "$args"' EXIT
_out_dir=$args write_gn_args >/dev/null
grep -qx 'enable_widevine=true' "$args/args.gn" || fail "ungoogled-chromium's GN args no longer turn Widevine on"
if [ -n "$kept" ]; then
  # A kept tree may have been built under another profile or compiler cache (engine_gn_args), which
  # the core's tests don't care about: only the platform's own args have to match.
  sed '/^# engine_gn_args /,$d' "$src/out/Default/args.gn" >"$args/tree.gn"
  cmp -s "$args/args.gn" "$args/tree.gn" ||
    not_kept "the GN args differ from the tree's: $(diff "$args/tree.gn" "$args/args.gn" | grep '^[<>]' | tr '\n' ' ')"
else
  engine_gn_args linux >>"$args/args.gn"
  cmp -s "$args/args.gn" "$src/out/Default/args.gn" || cp "$args/args.gn" "$src/out/Default/args.gn"
fi

clang=$src/third_party/llvm-build/Release+Asserts/bin
export CC=$clang/clang CXX=$clang/clang++ AR=$clang/llvm-ar NM=$clang/llvm-nm LLVM_BIN=$clang
resource="-resource-dir=$("$CC" --print-resource-dir) -B$clang"
export CFLAGS="${flags[0]} $resource" CXXFLAGS="${flags[1]} $resource" CPPFLAGS="${flags[2]} $resource"

cd "$src"
[ -x out/Default/gn ] || ./tools/gn/bootstrap/bootstrap.py -o out/Default/gn --skip-generate-buildfiles
echo "$src" >&3
