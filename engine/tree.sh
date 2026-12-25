engine=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

unlink_esbuild() {
  local module=$1/third_party/devtools-frontend/src/node_modules/esbuild
  if [ -L "$module" ]; then
    rm "$module"
  fi
}

remove_agent_instructions() {
  local src=$1
  find "$src" \( -name AGENTS.md -o -name CLAUDE.md -o -name GEMINI.md -o -name SKILL.md \
    -o -name .cursorrules -o -name .rules -o -name copilot-instructions.md \) \
    \( -type f -o -type l \) -delete
  find "$src" \( -name .claude -o -name .gemini -o -name .cursor -o -name .agents \) -type d -prune \
    -exec rm -rf {} +
  rm -rf "$src/agents"
}

# ENGINE_PROFILE picks how the engine is built. `official` (the default, and what every release engine
# is) keeps thin LTO, PGO and Chromium's official-build settings. `fast` is for day-to-day, ABI and
# nightly engines: no LTO, PGO or symbols, so links take minutes instead of the better part of an hour.
# engine.yml picks `fast` unless the ref is engine-build/batch-* or the dispatch asks for `official`.
engine_profile() {
  case ${ENGINE_PROFILE:-official} in
  official | fast) echo "${ENGINE_PROFILE:-official}" ;;
  *)
    echo "engine: ENGINE_PROFILE is '$ENGINE_PROFILE', which isn't fast or official" >&2
    return 1
    ;;
  esac
}

# GN args the fast profile appends after a platform's own flags, so they win. is_debug and the
# proprietary codecs stay as the platform sets them. Prints nothing for official.
engine_profile_args() {
  local profile
  profile=$(engine_profile) || return 1
  engine_component >/dev/null || return 1
  [ "$profile" = fast ] || return 0
  printf '%s\n' '# ENGINE_PROFILE=fast (engine/tree.sh)' is_official_build=false use_thin_lto=false \
    chrome_pgo_phase=0 symbol_level=0 v8_symbol_level=0 blink_symbol_level=0
  # Chromium defaults to a CIPD copy of mold for fast Linux builds. The
  # portable tree ships LLVM's lld instead. Never pass Linux args to other targets.
  if [ "${1:-}" = linux ]; then echo use_mold=false; fi
  # A component build links chrome from many shared libraries (.so, .dll, .dylib), so a change to the
  # core relinks one of them, not all of Chromium. Off unless asked: Linux's and Windows's package.sh
  # ship the monolithic chrome and refuse a component tree, and app/build.sh prod refuses a Mac one.
  [ "$(engine_component)" = 1 ] && echo is_component_build=true
  return 0
}

# ENGINE_COMPONENT=1 asks for a component build; unset or 0 is the monolithic one. Only the fast
# profile may have it: a release engine is never a component build. Prints 1 or 0.
engine_component() {
  case ${ENGINE_COMPONENT:-0} in
  0) echo 0 ;;
  1)
    if [ "$(engine_profile)" != fast ]; then
      echo "engine: ENGINE_COMPONENT=1 needs ENGINE_PROFILE=fast; a release engine is never a component build" >&2
      return 1
    fi
    echo 1
    ;;
  *)
    echo "engine: ENGINE_COMPONENT is '$ENGINE_COMPONENT', which isn't 0 or 1" >&2
    return 1
    ;;
  esac
}

# Which tool builds the tree whose out directory is the argument: siso, Chromium's ninja-compatible
# builder, or ninja. ENGINE_SISO=0 says ninja; ENGINE_SISO=1 insists on siso and fails without it; unset
# takes siso when there is one. siso is ENGINE_SISO_BIN, else `siso` on PATH (CI's engine-runner puts it
# there; depot_tools' wrapper isn't used, as it fetches from the network), and it needs the tree's own
# config, build/config/siso/main.star, which out/<name> sits two levels under.
engine_build_tool() {
  local bin=${ENGINE_SISO_BIN:-siso} usable=1
  case ${ENGINE_SISO:-} in
  0) echo ninja && return 0 ;;
  '' | 1) ;;
  *)
    echo "engine: ENGINE_SISO is '$ENGINE_SISO', which isn't 0 or 1" >&2
    return 1
    ;;
  esac
  command -v "$bin" >/dev/null 2>&1 || usable=0
  [ -f "$1/../../build/config/siso/main.star" ] || usable=0
  if [ "$usable" = 1 ]; then
    echo siso
  elif [ "${ENGINE_SISO:-}" = 1 ]; then
    echo "engine: ENGINE_SISO=1, but there's no $bin on PATH, or no build/config/siso in the tree" >&2
    return 1
  else
    echo ninja
  fi
}

# engine_build OUT JOBS TARGET...: builds the targets with engine_build_tool's pick. siso runs
# -offline, so it only runs commands here and never reaches for Google's remote execution. Both write
# out/.ninja_log, which the CI summaries read; siso adds its own .siso_* state beside it, which stays
# in out/ and so in the Mac tree's overlay (tools/engine-mac-tree.sh).
engine_build() {
  local out=$1 jobs=$2 tool
  local -a builder
  shift 2
  tool=$(engine_build_tool "$out") || return 1
  echo "engine: building with $tool" >&2
  if [ "$tool" = siso ]; then
    builder=("${ENGINE_SISO_BIN:-siso}" ninja -C "$out" -offline -j "$jobs")
  else
    builder=(ninja -C "$out" -j "$jobs")
  fi
  if [ -n "${ENGINE_SHARD:-}" ]; then
    python3 -I "$engine/../tools/engine-shard.py" "$out" "$ENGINE_SHARD" "$@" -- "${builder[@]}"
  else
    "${builder[@]}" "$@"
  fi
}

# sccache as Chromium's compiler wrapper: on when ILO_SCCACHE=1 (and sccache must exist), or when
# ILO_SCCACHE is unset and sccache is on PATH; ILO_SCCACHE=0 turns it off. Neither precompiled
# headers nor Clang modules are cacheable, including the Windows cross-build's module cache path.
engine_sccache_args() {
  case ${ILO_SCCACHE:-} in
  0) return 0 ;;
  1)
    command -v sccache >/dev/null || {
      echo "engine: ILO_SCCACHE=1, but sccache isn't on PATH" >&2
      return 1
    }
    ;;
  *) command -v sccache >/dev/null || return 0 ;;
  esac
  printf '%s\n' '# sccache (engine/tree.sh)' 'cc_wrapper="sccache"' enable_precompiled_headers=false \
    use_clang_modules=false
}

# Everything engine_profile_args and engine_sccache_args add; the engine's platform scripts append it
# to their args.gn.
engine_gn_args() {
  echo '# engine_gn_args (engine/tree.sh)'
  engine_profile_args "$@" && engine_sccache_args
}

# sccache's environment for a build whose args.gn (the one argument) has it as cc_wrapper. A runner
# with ILO_ENGINE_ROOT keeps a 60 GB cache of its own in $ILO_ENGINE_ROOT/sccache; SCCACHE_DIR and
# SCCACHE_CACHE_SIZE override it. SCCACHE_BUCKET (and SCCACHE_ENDPOINT, with AWS_ACCESS_KEY_ID and
# AWS_SECRET_ACCESS_KEY) make it an S3 or R2 cache instead. Unset values are empty in a workflow, and
# sccache takes an empty SCCACHE_BUCKET as a bucket, so they're dropped. Does nothing without it.
sccache_env() {
  grep -qx 'cc_wrapper="sccache"' "$1" 2>/dev/null || return 0
  local name
  for name in SCCACHE_DIR SCCACHE_CACHE_SIZE SCCACHE_BUCKET SCCACHE_ENDPOINT SCCACHE_REGION \
    AWS_ACCESS_KEY_ID AWS_SECRET_ACCESS_KEY; do
    [ -n "${!name:-}" ] || unset "$name"
  done
  if [ -n "${ILO_ENGINE_ROOT:-}" ]; then
    export SCCACHE_DIR=${SCCACHE_DIR:-$ILO_ENGINE_ROOT/sccache}
    export SCCACHE_CACHE_SIZE=${SCCACHE_CACHE_SIZE:-60G}
  fi
  [ -z "${SCCACHE_ENDPOINT:-}" ] || export SCCACHE_REGION=${SCCACHE_REGION:-auto}
}

# sccache_env, then zeroed stats, so a build's summary counts that build alone.
sccache_build_env() {
  sccache_env "$1"
  if grep -qx 'cc_wrapper="sccache"' "$1" 2>/dev/null && command -v sccache >/dev/null; then
    sccache --zero-stats >/dev/null 2>&1 || true
  fi
}

# The sccache stats of a build, in the step summary; never fails, and says nothing without sccache.
sccache_summary() {
  grep -qx 'cc_wrapper="sccache"' "$1" 2>/dev/null || return 0
  command -v sccache >/dev/null 2>&1 || return 0
  (
    sccache_env "$1"
    echo '### sccache'
    echo '```'
    sccache --show-stats 2>&1 || true
    echo '```'
  ) >>"${GITHUB_STEP_SUMMARY:-/dev/stdout}" || true
  return 0
}

windows_icons() {
  local theme=$1/chrome/app/theme/chromium/win name
  local ico=$engine/../app/platform/windows/package/Assets/woven.ico
  for name in chromium chromium_doc chromium_pdf; do
    cmp -s "$ico" "$theme/$name.ico" || cp "$ico" "$theme/$name.ico"
  done
}

linux_icons() {
  local theme=$1/chrome/app/theme size file png
  local ico=$engine/../app/platform/windows/package/Assets/woven.ico
  png=$(mktemp)
  while read -r size file; do
    python3 -I "$engine/icons.py" png "$ico" "$size" "$png"
    cmp -s "$png" "$theme/$file" || cp "$png" "$theme/$file"
  done <<'LOGOS'
16 chromium/product_logo_16.png
24 chromium/product_logo_24.png
64 chromium/product_logo_64.png
128 chromium/product_logo_128.png
64 chromium/linux/product_logo_64.png
128 chromium/linux/product_logo_128.png
256 chromium/linux/product_logo_256.png
16 default_100_percent/chromium/linux/product_logo_16.png
32 default_100_percent/chromium/product_logo_32.png
64 default_200_percent/chromium/product_logo_32.png
LOGOS
  rm -f "$png"
}

portablelinux_rustup() {
  export RUSTUP_HOME=$1/rustup CARGO_HOME=$1/rustup PATH=$1/rustup/bin:$PATH
  [ -x "$1/rustup/bin/rustc" ] || install_rustup
}

rebased_platform() {
  local tag
  tag=$(git config -f "$engine/pins.ini" "$1.tag") || return 1
  [ -d "$engine/patches/$1" ] && [ "${tag%%-*}" != "$(git config -f "$engine/pins.ini" chromium.version)" ]
}

rebase_platform() {
  local dir=$1 name=$2 copies=$engine/patches/$2 uc_tag file
  rebased_platform "$name" || return 0
  uc_tag=$(git config -f "$engine/pins.ini" ungoogled-chromium.tag)
  git -C "$dir/ungoogled-chromium" fetch -q --depth 1 origin "refs/tags/$uc_tag:refs/tags/$uc_tag"
  git -C "$dir/ungoogled-chromium" -c advice.detachedHead=false checkout -q "refs/tags/$uc_tag"
  for file in $(cd "$copies" && find patches -name '*.patch' -type f | sort); do
    if [ ! -f "$dir/$file" ]; then
      echo "$name has no $file for ilo's rebased copy to replace" >&2
      return 1
    fi
    if grep -q '^--- ' "$copies/$file"; then
      cp "$copies/$file" "$dir/$file"
    else
      grep -vxF "${file#patches/}" "$dir/patches/series" >"$dir/patches/series.new" || true
      mv "$dir/patches/series.new" "$dir/patches/series"
    fi
  done
  for file in $(cd "$copies" && find . -type f ! -path './patches/*' | sed 's|^\./||' | sort); do
    if [ ! -f "$dir/$file" ]; then
      echo "$name has no $file for ilo's rebased copy to replace" >&2
      return 1
    fi
    cp "$copies/$file" "$dir/$file"
  done
}

platform_stamp() {
  local sum
  rebased_platform "$1" || { echo "$2" && return; }
  sum=$(cd "$engine/patches/$1" && find . -type f | sort | xargs cat | cksum | cut -d' ' -f1)
  echo "$2 on ungoogled-chromium $(git config -f "$engine/pins.ini" ungoogled-chromium.tag), rebased $sum"
}

check_ungoogled() {
  local uc=$1 platform_tag=$2 version uc_tag pinned tag_version
  version=$(git config -f "$engine/pins.ini" chromium.version)
  tag_version=${platform_tag##* }
  tag_version=${tag_version%%-*}
  if [ "$tag_version" != "$version" ] && ! rebased_platform "${platform_tag%% *}"; then
    if [ "$(cat "$uc/chromium_version.txt")" != "$tag_version" ]; then
      echo "$platform_tag builds Chromium $(cat "$uc/chromium_version.txt"), not $tag_version" >&2
      exit 1
    fi
    return
  fi
  uc_tag=$(git config -f "$engine/pins.ini" ungoogled-chromium.tag)
  pinned=$(git ls-remote https://github.com/ungoogled-software/ungoogled-chromium.git \
    "refs/tags/$uc_tag^{}" | cut -f1)
  git -C "$uc" fetch -q --deepen=20
  if ! git -C "$uc" merge-base --is-ancestor "$pinned" HEAD 2>/dev/null; then
    echo "$platform_tag doesn't build ungoogled-chromium $uc_tag" >&2
    exit 1
  fi
  if [ "$(cat "$uc/chromium_version.txt")" != "$version" ]; then
    echo "ungoogled-chromium $uc_tag is for Chromium $(cat "$uc/chromium_version.txt"), not $version" >&2
    exit 1
  fi
}

apply_series() {
  local src=$1 platform=${2:-} kept=$1/.browser_core-series name patch first=0 i list
  local -a names=() applied=()
  ln -sfn "$(dirname "$engine")/core" "$src/browser_core"
  list=$(series_for "$(sed -n 's/^MAJOR=//p' "$src/chrome/VERSION")" "$platform") || exit 1
  while read -r name; do [ -z "$name" ] || names+=("$name"); done <<<"$list"
  if [ -f "$kept/series" ]; then
    while read -r name; do applied+=("$name"); done <"$kept/series"
  elif ! series_fits "$src" "${names[@]}"; then
    unapply_history "$src" "${names[@]}"
  fi
  while [ "$first" -lt "${#applied[@]}" ] && [ "${applied[first]}" = "${names[first]:-}" ] &&
    cmp -s "$kept/${applied[first]}" "$engine/patches/${applied[first]}"; do
    first=$((first + 1))
  done
  for ((i = ${#applied[@]} - 1; i >= first; i--)); do
    patch -d "$src" -p1 -F0 -R -s <"$kept/${applied[i]}" ||
      { echo "${applied[i]} won't come out of the tree" >&2 && exit 1; }
    echo "took out ${applied[i]}" >&2
  done
  mkdir -p "$kept"
  : >"$kept/series"
  for ((i = 0; i < first; i++)); do echo "${applied[i]}" >>"$kept/series"; done
  for ((i = first; i < ${#names[@]}; i++)); do
    name=${names[i]}
    patch=$engine/patches/$name
    if patch -d "$src" -p1 -F0 -N --dry-run -s <"$patch" >/dev/null 2>&1; then
      patch -d "$src" -p1 -F0 -N -s <"$patch"
      echo "applied $name" >&2
    elif ! patch -d "$src" -p1 -F0 -R --dry-run -s <"$patch" >/dev/null 2>&1; then
      echo "$name has drifted: it doesn't apply, and it isn't in the tree" >&2
      exit 1
    fi
    mkdir -p "$(dirname "$kept/$name")"
    cp "$patch" "$kept/$name"
    echo "$name" >>"$kept/series"
  done
}

series_for() {
  local major=$1 platform=${2:-} name when
  [ -n "$major" ] || { echo "series: no Chromium major for the tree" >&2 && return 1; }
  while read -r name when; do
    [ "${name%%/*}" != mac ] || [ "$platform" = mac ] || continue
    case $when in
      '') ;;
      '<'*) [ "$major" -lt "${when#<}" ] || continue ;;
      '>='*) [ "$major" -ge "${when#>=}" ] || continue ;;
      *) echo "series: $name ends in $when, which is neither <N nor >=N" >&2 && return 1 ;;
    esac
    echo "$name"
  done < <(grep -v -e '^#' -e '^$' "$engine/series")
}

series_fits() {
  local src=$1 name file try fits=0
  shift
  try=$(mktemp -d)
  for name in "$@"; do
    for file in $(sed -n 's|^+++ b/\([^[:space:]]*\).*|\1|p' "$engine/patches/$name"); do
      [ ! -e "$src/$file" ] || [ -e "$try/$file" ] ||
        { mkdir -p "$(dirname "$try/$file")" && cp "$src/$file" "$try/$file"; }
    done
  done
  for name in "$@"; do
    patch -d "$try" -p1 -F0 -N -s <"$engine/patches/$name" >/dev/null 2>&1 ||
      patch -d "$try" -p1 -F0 -R --dry-run -s <"$engine/patches/$name" >/dev/null 2>&1 ||
      { fits=1 && break; }
  done
  rm -rf "$try"
  return "$fits"
}

unapply_history() {
  local src=$1 name rev i
  shift
  local -a names=("$@")
  for ((i = ${#names[@]} - 1; i >= 0; i--)); do
    name=${names[i]}
    for rev in $(git -C "$engine" log --format=%H -- "patches/$name"); do
      if git -C "$engine" show "$rev:./patches/$name" |
        patch -d "$src" -p1 -F0 -R --dry-run -s >/dev/null 2>&1; then
        git -C "$engine" show "$rev:./patches/$name" | patch -d "$src" -p1 -F0 -R -s
        echo "took out $name as of ${rev:0:12}" >&2
        break
      fi
    done
  done
}
