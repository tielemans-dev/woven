#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
engine=$PWD
deps=$engine/.deps
ucm=$deps/ungoogled-chromium-macos
uc=$ucm/ungoogled-chromium
src=$deps/src
update=
[ "${1:-}" = update ] && update=1 && shift
case ${1:-} in
  "") config=Release extra_args= ;;
  dev) config=Dev extra_args=args.dev.gn ;;
  *) echo "usage: setup.sh [update] [dev]" >&2 && exit 2 ;;
esac
out=$src/out/$config
gn=$src/out/Release/gn
stamps=$deps/stamps
. ./tree.sh

version=$(git config -f pins.ini chromium.version)
ucm_tag=$(git config -f pins.ini ungoogled-chromium-macos.tag)

fail() {
  echo "setup: $*" >&2
  exit 1
}

for tool in ninja go esbuild tsc greadlink uv node; do
  command -v "$tool" >/dev/null || fail "$tool is missing: brew install ninja go esbuild typescript coreutils uv node"
done
xcrun metal --version >/dev/null 2>&1 ||
  fail "the Metal toolchain is missing: xcodebuild -downloadComponent MetalToolchain"

mkdir -p "$deps/bin" "$deps/downloads" "$stamps"
touch "$deps/.metadata_never_index"
uv python install -q 3.13
ln -sf "$(uv python find 3.13)" "$deps/bin/python3"
export PATH=$deps/bin:$PATH

stage() {
  local name=$1
  shift
  [ -e "$stamps/$name.done" ] && return
  [ -e "$stamps/$name.started" ] &&
    fail "the $name stage stopped halfway. Start over with: rm -rf $src $stamps"
  echo "setup: $name" >&2
  touch "$stamps/$name.started"
  "$@"
  mv "$stamps/$name.started" "$stamps/$name.done"
}

mac_llvm_package() {
  local llvm=$1 cache=$2 archive=$3 sha=$4
  shift 4
  [ ! -e "$llvm/.woven-$sha" ] || return 0
  if [ ! -f "$cache/$archive" ]; then
    curl -fsSL --retry 3 -o "$cache/$archive.partial" \
      "https://commondatastorage.googleapis.com/chromium-browser-clang/Mac_arm64/$archive"
    mv "$cache/$archive.partial" "$cache/$archive"
  fi
  [ "$(shasum -a 256 <"$cache/$archive" | cut -d' ' -f1)" = "$sha" ] ||
    { echo "$archive does not match Chromium 159's DEPS" >&2; return 1; }
  tar -xJf "$cache/$archive" -C "$llvm" "$@"
  touch "$llvm/.woven-$sha"
}

mac_clang_159() {
  local llvm=$1/third_party/llvm-build/Release+Asserts
  local rust=$1/third_party/rust-toolchain
  mac_llvm_package "$llvm" "$2" clang-llvmorg-24-init-17044-gc3223914-1.tar.xz \
    f9294be515a0096120c497bdb70374e3846baa244f039a68444ff44899510c74
  # bindgen loads @rpath/libclang.dylib through DYLD_LIBRARY_PATH (LLVM)
  # or LIBCLANG_PATH (Rust). Both must parse the same flags as clang++.
  mac_llvm_package "$llvm" "$2" \
    rust-libclang-96a18bf5ffa2b24f9cf3d1c731a9eb121c1acad9-4-llvmorg-24-init-17044-gc3223914.tar.xz \
    47e232e3e635f84d41ddaa5d949ae312b813c8dfaf64264ffc424e7f44763839 lib/libclang.dylib
  cmp -s "$llvm/lib/libclang.dylib" "$rust/lib/libclang.dylib" ||
    cp -p "$llvm/lib/libclang.dylib" "$rust/lib/libclang.dylib"
  "$llvm/bin/clang++" -x c++ -c /dev/null -o /dev/null -fsanitize=alloc-token \
    -Xclang=-falloc-token-mode=typefunchashpointersplit
}

fetch_ungoogled() {
  rm -rf "$ucm"
  git clone -q -c advice.detachedHead=false --depth 1 --branch "$ucm_tag" --recurse-submodules \
    --shallow-submodules https://github.com/ungoogled-software/ungoogled-chromium-macos.git "$ucm"
  rebase_platform "$ucm" ungoogled-chromium-macos || exit 1
  check_ungoogled "$uc" "ungoogled-chromium-macos $ucm_tag"
  platform_stamp ungoogled-chromium-macos "$ucm_tag" >"$stamps/platform"
  mkdir -p "$ucm/build" "$src"
  ln -s "$src" "$ucm/build/src"
  ln -s "$deps/downloads" "$ucm/build/download_cache"
}

live=$src live_ucm=$ucm
tree_version() { sed -n 's/^[A-Z]*=//p' "$1/chrome/VERSION" | paste -sd. -; }
if [ -e "$live/chrome/VERSION" ] && [ "$(tree_version "$live")" != "$version" ]; then
  [ -n "$update" ] ||
    fail "the tree has Chromium $(tree_version "$live") and pins.ini names $version. Update it in place with: engine/setup.sh update ${1:-}"
  src=$deps/next/src stamps=$deps/next/stamps ucm=$deps/next/ungoogled-chromium-macos
  uc=$ucm/ungoogled-chromium
  mkdir -p "$stamps"
else
  update=
fi
if [ -e "$stamps/patches.done" ] &&
  [ "$(cat "$stamps/platform" 2>/dev/null || echo "$ucm_tag")" != "$(platform_stamp ungoogled-chromium-macos "$ucm_tag")" ]; then
  fail "the tree has other patches of ungoogled-chromium-macos's than engine/patches/ungoogled-chromium-macos. Start over with: rm -rf $src $stamps"
fi

stage ungoogled fetch_ungoogled
stage source "$ucm/retrieve_and_unpack_resource.py" -d -g arm64
stage prune python3 "$uc/utils/prune_binaries.py" "$src" "$uc/pruning.list"
stage patches python3 "$uc/utils/patches.py" apply "$src" "$uc/patches" "$ucm/patches"
stage domains python3 "$uc/utils/domain_substitution.py" apply \
  -r "$uc/domain_regex.list" -f "$uc/domain_substitution.list" "$src"
stage agents remove_agent_instructions "$src"
stage toolchain "$ucm/retrieve_and_unpack_resource.py" -p arm64

pgo=$(cat "$src/chrome/build/mac-arm.pgo.txt")
if [ ! -e "$deps/downloads/$pgo" ]; then
  curl -fL --retry 3 -C - -o "$deps/downloads/$pgo.partial" \
    "https://storage.googleapis.com/chromium-optimization-profiles/pgo_profiles/$pgo"
  mv "$deps/downloads/$pgo.partial" "$deps/downloads/$pgo"
fi
ln -f "$deps/downloads/$pgo" "$src/chrome/build/pgo_profiles/$pgo"

sdk_version=$(sed -n 's/^ *mac_sdk_official_universal_version = "\(.*\)"$/\1/p' "$src/build/config/mac/mac_sdk.gni")
sdk=
for dir in "$(xcode-select -p)/Platforms/MacOSX.platform/Developer/SDKs" \
  /Library/Developer/CommandLineTools/SDKs; do
  [ -d "$dir/MacOSX$sdk_version.sdk" ] && sdk=$dir/MacOSX$sdk_version.sdk && break
done
[ -n "$sdk" ] || fail "Chromium $version builds with the macOS $sdk_version SDK, which isn't installed.
Xcode $sdk_version or its Command Line Tools have it: developer.apple.com/download/all"
export SDKROOT=$sdk

mkdir -p "$out" "$(dirname "$gn")"
cd "$src"
# GN in Chromium 159 downloads its own compiler through cipd unless CXX is set.
# Use the selected Xcode for this host tool only.
[ -x "$gn" ] || CXX=${CXX:-clang++} ./tools/gn/bootstrap/bootstrap.py -o "$gn" --skip-generate-buildfiles
crubit=third_party/rust-toolchain/crubit/bin/cc_bindings_from_rs
if [ -n "$update" ] && [ -x "$live/third_party/rust-toolchain/bin/bindgen" ] &&
  [ -e "$live/third_party/rust-toolchain/lib/libclang.dylib" ] &&
  cmp -s "$live_ucm/downloads-arm64.ini" "$ucm/downloads-arm64.ini" &&
  cmp -s "$live_ucm/downloads-arm64-rustlib.ini" "$ucm/downloads-arm64-rustlib.ini"; then
  cp -p "$live/third_party/rust-toolchain/bin/bindgen" third_party/rust-toolchain/bin/
  cp -p "$live/third_party/rust-toolchain/lib/libclang.dylib" third_party/rust-toolchain/lib/
  if [ -x "$live/$crubit" ]; then
    mkdir -p "$(dirname "$crubit")"
    cp -p "$live/$crubit" "$crubit"
  fi
fi
[ -x third_party/rust-toolchain/bin/bindgen ] || ./tools/rust/build_bindgen.py --skip-test
[ -x "$crubit" ] || "$ucm/build_crubit.sh"
# The rebased 158 Mac recipe uses LLVM 23, which rejects 159's allocator
# instrumentation. Overlay the compiler, linker and libclang
# from Chromium's DEPS after building the host tools, including on kept bases.
if [[ $version = 159.* && $ucm_tag = 158.* ]]; then
  mac_clang_159 "$src" "$deps/downloads"
fi
cd "$engine"

esbuild_version=$(esbuild --version)
esbuild_module=$deps/esbuild-node/node_modules/esbuild
if [ "$(node -p 'require(process.argv[1]).version' "$esbuild_module/package.json" 2>/dev/null)" != "$esbuild_version" ]; then
  npm install -s --prefix "$deps/esbuild-node" --no-save --package-lock=false --no-bin-links \
    --ignore-scripts --omit=optional --no-audit --no-fund "esbuild@$esbuild_version"
fi
ln -sfn "$esbuild_module" "$src/third_party/devtools-frontend/src/node_modules/esbuild"

apply_series "$src" mac

if [ -n "$update" ]; then
  echo "setup: updating the tree in place" >&2
  rsync -rlp --checksum --delete --exclude=/out/ "$src/" "$live/"
  find "$live" -path "$live/out" -prune -o -type l \( -lname "$ucm/build/src/*" -o -lname "$src/*" \) -print |
    while IFS= read -r link; do
      target=$(readlink "$link")
      target=${target#"$ucm/build/src/"}
      ln -sfn "$live/${target#"$src/"}" "$link"
    done
  mv "$stamps/platform" "$deps/stamps/platform"
  rm -rf "$stamps" "$live_ucm"
  mv "$ucm" "$live_ucm"
  ln -sfn "$live" "$live_ucm/build/src"
  rm -rf "$deps/next"
  src=$live ucm=$live_ucm uc=$live_ucm/ungoogled-chromium
fi

mkdir -p "$out/sdk/xcode_links"
ln -sfn "$sdk" "$out/sdk/xcode_links/$(basename "$sdk")"
{
  cat "$uc/flags.gn" "$ucm/flags.macos.gn" args.gn $extra_args
  # The 158 Mac patch sets the headers for bindgen to lib/clang/23.
  if [[ $version = 159.* && $ucm_tag = 158.* ]]; then echo 'clang_version="24"'; fi
  # Dev has its own settings; ENGINE_PROFILE is for Release.
  if [ "$config" = Release ]; then engine_gn_args; else echo '# engine_gn_args (engine/tree.sh)' && engine_sccache_args; fi
  echo "mac_sdk_path = \"//out/$config/sdk/xcode_links/$(basename "$sdk")\""
} >"$out/args.gn"
(cd "$src" && "$gn" gen "$out" --fail-on-unused-args)
echo "setup: ready. Build with engine/build.sh ${1:-}" >&2
