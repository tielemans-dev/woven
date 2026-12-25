#!/bin/bash
set -uo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
export LC_ALL=C GITHUB_REPOSITORY=example/woven
export FAKE_STATE=$scratch/state
download=https://github.com/$GITHUB_REPOSITORY/releases/download
failed=0
mkdir -p "$scratch/bin" "$FAKE_STATE/releases" "$FAKE_STATE/drafts/untagged" "$FAKE_STATE/drafts/v0.1.0-nightly.7900"
echo 0 > "$FAKE_STATE/stale"
echo draft > "$FAKE_STATE/drafts/v0.1.0-nightly.7900/woven-mac-arm64-7900.dmg"

cat > "$scratch/bin/gh" <<'EOF'
#!/bin/bash
state=$FAKE_STATE
releases=$state/releases
echo "gh $*" >> "$state/log"
arguments=("$@")
die() {
  echo "fake gh: $* (gh ${arguments[*]})" >&2
  exit 1
}
command=$1
shift
[ "$command" != release ] || { command="release $1" && shift; }
declare -A option
positional=()
while [ $# -gt 0 ]; do
  case $1 in
    --repo | --target | --title | --notes-file | --jq) option[$1]=$2 && shift 2 ;;
    -*) option[$1]=1 && shift ;;
    *) positional+=("$1") && shift ;;
  esac
done
tag=${positional[0]:-}
if [ "$command" != api ]; then
  [ "${option[--repo]:-}" = "$GITHUB_REPOSITORY" ] || die "no --repo $GITHUB_REPOSITORY"
  [ -n "$tag" ] || die "no tag"
fi
need() {
  local flag
  for flag; do [ -n "${option[$flag]:-}" ] || die "no $flag"; done
}
case $command in
  api)
    need --paginate --jq
    [ "$tag" = "repos/$GITHUB_REPOSITORY/releases?per_page=100" ] || die "not the releases"
    python3 -I - "$state" <<'PY' | jq -c "${option[--jq]}"
import json, os, sys
listed = []
for kind in ("releases", "drafts"):
    base = os.path.join(sys.argv[1], kind)
    for tag in sorted(os.listdir(base)):
        listed.append({
            "tag_name": None if tag == "untagged" else tag,
            "draft": kind == "drafts",
            "assets": [{"name": name} for name in sorted(os.listdir(os.path.join(base, tag)))],
        })
print(json.dumps(listed))
PY
    ;;
  "release view") [ -d "$releases/$tag" ] ;;
  "release create")
    [ ! -d "$releases/$tag" ] || die "$tag exists"
    [ -f "${option[--notes-file]:-}" ] || die "no notes file"
    need --title
    mkdir "$releases/$tag" && echo "${arguments[*]} " > "$state/created-$tag"
    ;;
  "release upload")
    need --clobber
    [ -d "$releases/$tag" ] || die "no release $tag"
    [ ${#positional[@]} -gt 1 ] || die "no files"
    for file in "${positional[@]:1}"; do [ -f "$file" ] || die "no file $file"; done
    for file in "${positional[@]:1}"; do cp "$file" "$releases/$tag/"; done
    ;;
  "release edit")
    [ -d "$releases/$tag" ] || die "no release $tag"
    [ -f "${option[--notes-file]:-}" ] || die "no notes file"
    ;;
  "release delete")
    need --cleanup-tag -y
    [ -d "$releases/$tag" ] || die "no release $tag"
    rm -r -- "${releases:?}/${tag:?}"
    ;;
  "release delete-asset")
    need -y
    asset=${positional[1]:-}
    [ -n "$asset" ] && [ -f "$releases/$tag/$asset" ] || die "no asset $asset"
    rm -- "${releases:?}/${tag:?}/${asset:?}"
    ;;
  *) die "no such command" ;;
esac
EOF
cat > "$scratch/bin/curl" <<'EOF'
#!/bin/bash
for url; do :; done
echo "curl $url" >> "$FAKE_STATE/log"
stale=$(cat "$FAKE_STATE/stale")
if [ "$stale" -gt 0 ]; then
  echo $((stale - 1)) > "$FAKE_STATE/stale"
  [ $((stale % 2)) = 0 ] || exit 22
  echo "the appcast before"
  exit 0
fi
cat "$FAKE_STATE/releases/${url#https://github.com/*/*/releases/download/}"
EOF
cat > "$scratch/bin/sleep" <<'EOF'
#!/bin/bash
echo "sleep $*" >> "$FAKE_STATE/log"
EOF
chmod +x "$scratch/bin/gh" "$scratch/bin/curl" "$scratch/bin/sleep"
export PATH="$scratch/bin:$PATH"

cast() {
  local out=$1 os build tag bases base url
  shift
  {
    echo '<?xml version="1.0" encoding="utf-8"?>'
    echo '<rss xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle" version="2.0"><channel>'
    for entry; do
      IFS=: read -r os build tag bases <<< "$entry"
      if [ "$os" = raw ]; then
        echo "<item><enclosure url=\"$download/$build\"/></item>"
        continue
      fi
      if [ "$os" = windows ]; then
        url=$download/$tag/woven-windows-x64-setup-$build.exe
        echo "<item><sparkle:version>$build</sparkle:version><enclosure url=\"$url\" sparkle:os=\"windows-x64\"/></item>"
        continue
      fi
      echo "<item><sparkle:version>$build</sparkle:version>"
      echo "<enclosure url=\"$download/$tag/woven-mac-arm64-$build.dmg\" sparkle:os=\"macos\"/><sparkle:deltas>"
      for base in ${bases//,/ }; do
        echo "<enclosure url=\"$download/$tag/woven-mac-arm64-$base-to-$build.delta\" sparkle:deltaFrom=\"$base\"/>"
      done
      echo "</sparkle:deltas></item>"
    done
    echo '</channel></rss>'
  } > "$out"
}

urls() {
  sed -n 's#.*url="'"$download"'/\([^"]*\)".*#\1#p' "$1"
}

files_of() {
  local release=$1 appcast=$2 dir=$3 path
  for path in $(urls "$appcast"); do
    [ "${path%%/*}" != "$release" ] || [ "${path#*/}" = appcast.xml ] || echo "$path" > "$dir/${path#*/}"
  done
}

seed() {
  cast "$scratch/seed.xml" "$@"
  local path
  for path in $(urls "$scratch/seed.xml"); do
    mkdir -p "$FAKE_STATE/releases/${path%%/*}"
    echo "$path" > "$FAKE_STATE/releases/$path"
  done
}

state() {
  local release
  for release in "$FAKE_STATE"/releases/*; do
    echo "${release##*/}: $(find "$release" -type f | sed 's#.*/##' | sort | paste -sd' ' -)"
  done
}

fail() {
  echo "FAIL nightly-release-test: $*"
  failed=1
}

night() {
  local name=$1 feed=$2 release=$3 want=$4 dir path line was=$failed existed=
  failed=0
  shift 4
  dir=$scratch/$name
  mkdir "$dir"
  cast "$dir/appcast.xml" "$@"
  files_of "$release" "$dir/appcast.xml" "$dir"
  [ ! -d "$FAKE_STATE/releases/$release" ] || existed=1
  echo "woven $release" > "$scratch/$name.md"
  : > "$FAKE_STATE/log"
  if ! "$here/tools/nightly-release.sh" "$feed" "$release" "c0ffee$name" "woven $release" "$scratch/$name.md" "$dir" \
    > "$scratch/$name.out" 2>&1; then
    fail "$name: it failed: $(cat "$scratch/$name.out")"
    failed=$((failed | was))
    return
  fi
  for path in $(urls "$dir/appcast.xml"); do
    [ -f "$FAKE_STATE/releases/$path" ] || fail "$name: the appcast points at $path, which isn't published"
  done
  [ "$(state)" = "$want" ] || fail "$name: the releases are
$(state)
and should be
$want"
  line=$(grep -n "upload $feed .*appcast.xml" "$FAKE_STATE/log" | head -1 | cut -d: -f1)
  if grep -n 'release delete' "$FAKE_STATE/log" | cut -d: -f1 | awk -v at="${line:-0}" '$1 < at { bad = 1 } END { exit !bad }'; then
    fail "$name: it deleted before the appcast was up"
  fi
  if [ -n "$existed" ]; then
    ! grep -q "^gh release create $release " "$FAKE_STATE/log" || fail "$name: it made $release again"
  else
    grep -qF -- "--prerelease --latest=false --target c0ffee$name " "$FAKE_STATE/created-$release" 2> /dev/null ||
      fail "$name: $release isn't a prerelease, not latest, on its commit"
  fi
  if [ ! -d "$FAKE_STATE/drafts/v0.1.0-nightly.7900" ] || grep -q "release delete v0.1.0-nightly.7900 " "$FAKE_STATE/log"; then
    fail "$name: it took a draft for a published build"
  fi
  [ "$failed" = 1 ] || echo "ok: $name"
  failed=$((failed | was))
}

refused() {
  local name=$1 feed=$2 release=$3 why=$4 dir before
  shift 4
  dir=$scratch/$name
  mkdir -p "$dir"
  cast "$dir/appcast.xml" "$@"
  files_of "$release" "$dir/appcast.xml" "$dir"
  echo "woven $release" > "$scratch/$name.md"
  before=$(state)
  : > "$FAKE_STATE/log"
  if "$here/tools/nightly-release.sh" "$feed" "$release" c0ffee "woven $release" "$scratch/$name.md" "$dir" \
    > "$scratch/$name.out" 2>&1; then
    fail "$name: it published, and should have refused: $why"
  elif ! grep -q "$why" "$scratch/$name.out"; then
    fail "$name: it refused, but not because $why: $(cat "$scratch/$name.out")"
  elif [ "$(state)" != "$before" ] || grep -qv '^gh api ' "$FAKE_STATE/log"; then
    fail "$name: it refused after changing a release: $(cat "$FAKE_STATE/log")"
  else
    echo "ok: $name"
  fi
}

# Migrate only the former repository's enclosure URLs, including nested deltas.
download=https://github.com/MartinPTielemans/woven/releases/download cast "$scratch/old.xml" \
  mac:8021:v0.1.0-nightly.8021:8014 windows:8021:v0.1.0-nightly.8021
python3 -I "$here/tools/appcast.py" nightly "$scratch/old.xml" 8022 3 || fail "couldn't carry over the previous feed"
[ "$(grep -c 'url="https://github.com/tielemans-dev/woven/releases/download/' "$scratch/old.xml")" = 3 ] ||
  fail "a retained download still points to the former repository"

seed mac:7923:woven-nightly:7883,7845,7840 mac:7883:woven-nightly:7845,7840 mac:7845:woven-nightly:7840
echo feed > "$FAKE_STATE/releases/woven-nightly/appcast.xml"
mkdir "$FAKE_STATE/releases/ilo-v0.3.0" "$FAKE_STATE/releases/nightly" "$FAKE_STATE/releases/woven-updates"
echo dmg > "$FAKE_STATE/releases/ilo-v0.3.0/ilo-mac-arm64.dmg"
echo feed > "$FAKE_STATE/releases/woven-updates/appcast.xml"
seed mac:7000:v0.1.0-nightly-foo.7000
echo feed > "$FAKE_STATE/releases/v0.1.0-nightly-foo.7000/appcast.xml"
mkdir "$FAKE_STATE/releases/woven-nightly-foo"
echo feed > "$FAKE_STATE/releases/woven-nightly-foo/appcast.xml"
others="ilo-v0.3.0: ilo-mac-arm64.dmg
nightly: "

refused "a removed file" woven-nightly v0.1.0-nightly.7950 "woven-nightly/woven-mac-arm64-7840.dmg" \
  mac:7950:v0.1.0-nightly.7950:7923 mac:7923:woven-nightly mac:7840:woven-nightly
refused "a file in no release" woven-nightly v0.1.0-nightly.7950 "v0.1.0-nightly.7901/woven-mac-arm64-7901.dmg" \
  mac:7950:v0.1.0-nightly.7950 mac:7901:v0.1.0-nightly.7901
refused "a file in a draft" woven-nightly v0.1.0-nightly.7950 "v0.1.0-nightly.7900/woven-mac-arm64-7900.dmg" \
  mac:7950:v0.1.0-nightly.7950 mac:7900:v0.1.0-nightly.7900
refused "a file the build doesn't upload" woven-nightly v0.1.0-nightly.7950 "v0.1.0-nightly.7950/notes.md" \
  mac:7950:v0.1.0-nightly.7950 raw:v0.1.0-nightly.7950/notes.md
refused "the appcast as a package" woven-nightly v0.1.0-nightly.7950 "v0.1.0-nightly.7950/appcast.xml" \
  mac:7950:v0.1.0-nightly.7950 raw:v0.1.0-nightly.7950/appcast.xml
refused "no packages" woven-nightly v0.1.0-nightly.7950 "has no woven-\* packages" raw:v0.1.0-nightly.7950/notes.md
refused "a branch's tag on main's feed" woven-nightly v0.1.0-nightly-foo.7950 "isn't a build of woven-nightly" \
  mac:7950:v0.1.0-nightly-foo.7950
refused "main's tag on a branch's feed" woven-nightly-foo v0.1.0-nightly.7950 "isn't a build of woven-nightly-foo" \
  mac:7950:v0.1.0-nightly.7950
refused "a release's tag" woven-nightly v0.1.0 "isn't a build of woven-nightly" mac:7950:v0.1.0
mkdir "$scratch/a build in no release"
echo stray > "$scratch/a build in no release/woven-mac-arm64-7950.dmg"
refused "a build in no release" woven-nightly v0.1.0-nightly.7950 "points at nothing in v0.1.0-nightly.7950" \
  mac:7923:woven-nightly:7883,7845,7840

night "the first build of its own, beside woven-nightly's" woven-nightly v0.1.0-nightly.7950 "$others
v0.1.0-nightly-foo.7000: appcast.xml woven-mac-arm64-7000.dmg
v0.1.0-nightly.7950: woven-mac-arm64-7845-to-7950.delta woven-mac-arm64-7883-to-7950.delta woven-mac-arm64-7923-to-7950.delta woven-mac-arm64-7950.dmg woven-windows-x64-setup-7950.exe
woven-nightly: appcast.xml woven-mac-arm64-7840-to-7883.delta woven-mac-arm64-7840-to-7923.delta woven-mac-arm64-7845-to-7883.delta woven-mac-arm64-7845-to-7923.delta woven-mac-arm64-7883-to-7923.delta woven-mac-arm64-7883.dmg woven-mac-arm64-7923.dmg
woven-nightly-foo: appcast.xml
woven-updates: appcast.xml" \
  mac:7950:v0.1.0-nightly.7950:7923,7883,7845 mac:7923:woven-nightly:7883,7845,7840 \
  mac:7883:woven-nightly:7845,7840 windows:7950:v0.1.0-nightly.7950

night "the second" woven-nightly v0.1.0-nightly.7990 "$others
v0.1.0-nightly-foo.7000: appcast.xml woven-mac-arm64-7000.dmg
v0.1.0-nightly.7950: woven-mac-arm64-7845-to-7950.delta woven-mac-arm64-7883-to-7950.delta woven-mac-arm64-7923-to-7950.delta woven-mac-arm64-7950.dmg woven-windows-x64-setup-7950.exe
v0.1.0-nightly.7990: woven-mac-arm64-7883-to-7990.delta woven-mac-arm64-7923-to-7990.delta woven-mac-arm64-7950-to-7990.delta woven-mac-arm64-7990.dmg woven-windows-x64-setup-7990.exe
woven-nightly: appcast.xml woven-mac-arm64-7840-to-7923.delta woven-mac-arm64-7845-to-7923.delta woven-mac-arm64-7883-to-7923.delta woven-mac-arm64-7923.dmg
woven-nightly-foo: appcast.xml
woven-updates: appcast.xml" \
  mac:7990:v0.1.0-nightly.7990:7950,7923,7883 mac:7950:v0.1.0-nightly.7950:7923,7883,7845 \
  mac:7923:woven-nightly:7883,7845,7840 windows:7990:v0.1.0-nightly.7990 windows:7950:v0.1.0-nightly.7950

night "the third, when woven-nightly holds the appcast alone" woven-nightly v0.1.0-nightly.8030 "$others
v0.1.0-nightly-foo.7000: appcast.xml woven-mac-arm64-7000.dmg
v0.1.0-nightly.7950: woven-mac-arm64-7845-to-7950.delta woven-mac-arm64-7883-to-7950.delta woven-mac-arm64-7923-to-7950.delta woven-mac-arm64-7950.dmg woven-windows-x64-setup-7950.exe
v0.1.0-nightly.7990: woven-mac-arm64-7883-to-7990.delta woven-mac-arm64-7923-to-7990.delta woven-mac-arm64-7950-to-7990.delta woven-mac-arm64-7990.dmg woven-windows-x64-setup-7990.exe
v0.1.0-nightly.8030: woven-mac-arm64-7923-to-8030.delta woven-mac-arm64-7950-to-8030.delta woven-mac-arm64-7990-to-8030.delta woven-mac-arm64-8030.dmg woven-windows-x64-setup-8030.exe
woven-nightly: appcast.xml
woven-nightly-foo: appcast.xml
woven-updates: appcast.xml" \
  mac:8030:v0.1.0-nightly.8030:7990,7950,7923 mac:7990:v0.1.0-nightly.7990:7950,7923,7883 \
  mac:7950:v0.1.0-nightly.7950:7923,7883,7845 windows:8030:v0.1.0-nightly.8030 \
  windows:7990:v0.1.0-nightly.7990 windows:7950:v0.1.0-nightly.7950

night "a Mac build alone keeps the build whose Windows installer is still listed" woven-nightly v0.1.0-nightly.8070 "$others
v0.1.0-nightly-foo.7000: appcast.xml woven-mac-arm64-7000.dmg
v0.1.0-nightly.7950: woven-mac-arm64-7845-to-7950.delta woven-mac-arm64-7883-to-7950.delta woven-mac-arm64-7923-to-7950.delta woven-mac-arm64-7950.dmg woven-windows-x64-setup-7950.exe
v0.1.0-nightly.7990: woven-mac-arm64-7883-to-7990.delta woven-mac-arm64-7923-to-7990.delta woven-mac-arm64-7950-to-7990.delta woven-mac-arm64-7990.dmg woven-windows-x64-setup-7990.exe
v0.1.0-nightly.8030: woven-mac-arm64-7923-to-8030.delta woven-mac-arm64-7950-to-8030.delta woven-mac-arm64-7990-to-8030.delta woven-mac-arm64-8030.dmg woven-windows-x64-setup-8030.exe
v0.1.0-nightly.8070: woven-mac-arm64-7950-to-8070.delta woven-mac-arm64-7990-to-8070.delta woven-mac-arm64-8030-to-8070.delta woven-mac-arm64-8070.dmg
woven-nightly: appcast.xml
woven-nightly-foo: appcast.xml
woven-updates: appcast.xml" \
  mac:8070:v0.1.0-nightly.8070:8030,7990,7950 mac:8030:v0.1.0-nightly.8030:7990,7950,7923 \
  mac:7990:v0.1.0-nightly.7990:7950,7923,7883 windows:8030:v0.1.0-nightly.8030 \
  windows:7990:v0.1.0-nightly.7990 windows:7950:v0.1.0-nightly.7950

night "the next Windows build lets it go" woven-nightly v0.1.0-nightly.8110 "$others
v0.1.0-nightly-foo.7000: appcast.xml woven-mac-arm64-7000.dmg
v0.1.0-nightly.7990: woven-mac-arm64-7883-to-7990.delta woven-mac-arm64-7923-to-7990.delta woven-mac-arm64-7950-to-7990.delta woven-mac-arm64-7990.dmg woven-windows-x64-setup-7990.exe
v0.1.0-nightly.8030: woven-mac-arm64-7923-to-8030.delta woven-mac-arm64-7950-to-8030.delta woven-mac-arm64-7990-to-8030.delta woven-mac-arm64-8030.dmg woven-windows-x64-setup-8030.exe
v0.1.0-nightly.8070: woven-mac-arm64-7950-to-8070.delta woven-mac-arm64-7990-to-8070.delta woven-mac-arm64-8030-to-8070.delta woven-mac-arm64-8070.dmg
v0.1.0-nightly.8110: woven-mac-arm64-7990-to-8110.delta woven-mac-arm64-8030-to-8110.delta woven-mac-arm64-8070-to-8110.delta woven-mac-arm64-8110.dmg woven-windows-x64-setup-8110.exe
woven-nightly: appcast.xml
woven-nightly-foo: appcast.xml
woven-updates: appcast.xml" \
  mac:8110:v0.1.0-nightly.8110:8070,8030,7990 mac:8070:v0.1.0-nightly.8070:8030,7990,7950 \
  mac:8030:v0.1.0-nightly.8030:7990,7950,7923 windows:8110:v0.1.0-nightly.8110 \
  windows:8030:v0.1.0-nightly.8030 windows:7990:v0.1.0-nightly.7990

night "a branch's nightly prunes its own builds alone" woven-nightly-foo v0.1.0-nightly-foo.7010 "$others
v0.1.0-nightly-foo.7010: woven-mac-arm64-7010.dmg
v0.1.0-nightly.7990: woven-mac-arm64-7883-to-7990.delta woven-mac-arm64-7923-to-7990.delta woven-mac-arm64-7950-to-7990.delta woven-mac-arm64-7990.dmg woven-windows-x64-setup-7990.exe
v0.1.0-nightly.8030: woven-mac-arm64-7923-to-8030.delta woven-mac-arm64-7950-to-8030.delta woven-mac-arm64-7990-to-8030.delta woven-mac-arm64-8030.dmg woven-windows-x64-setup-8030.exe
v0.1.0-nightly.8070: woven-mac-arm64-7950-to-8070.delta woven-mac-arm64-7990-to-8070.delta woven-mac-arm64-8030-to-8070.delta woven-mac-arm64-8070.dmg
v0.1.0-nightly.8110: woven-mac-arm64-7990-to-8110.delta woven-mac-arm64-8030-to-8110.delta woven-mac-arm64-8070-to-8110.delta woven-mac-arm64-8110.dmg woven-windows-x64-setup-8110.exe
woven-nightly: appcast.xml
woven-nightly-foo: appcast.xml
woven-updates: appcast.xml" \
  mac:7010:v0.1.0-nightly-foo.7010

night "a branch's first nightly makes its feed" woven-nightly-bar v0.1.0-nightly-bar.7020 "$others
v0.1.0-nightly-bar.7020: woven-mac-arm64-7020.dmg
v0.1.0-nightly-foo.7010: woven-mac-arm64-7010.dmg
v0.1.0-nightly.7990: woven-mac-arm64-7883-to-7990.delta woven-mac-arm64-7923-to-7990.delta woven-mac-arm64-7950-to-7990.delta woven-mac-arm64-7990.dmg woven-windows-x64-setup-7990.exe
v0.1.0-nightly.8030: woven-mac-arm64-7923-to-8030.delta woven-mac-arm64-7950-to-8030.delta woven-mac-arm64-7990-to-8030.delta woven-mac-arm64-8030.dmg woven-windows-x64-setup-8030.exe
v0.1.0-nightly.8070: woven-mac-arm64-7950-to-8070.delta woven-mac-arm64-7990-to-8070.delta woven-mac-arm64-8030-to-8070.delta woven-mac-arm64-8070.dmg
v0.1.0-nightly.8110: woven-mac-arm64-7990-to-8110.delta woven-mac-arm64-8030-to-8110.delta woven-mac-arm64-8070-to-8110.delta woven-mac-arm64-8110.dmg woven-windows-x64-setup-8110.exe
woven-nightly: appcast.xml
woven-nightly-bar: appcast.xml
woven-nightly-foo: appcast.xml
woven-updates: appcast.xml" \
  mac:7020:v0.1.0-nightly-bar.7020
grep -qF -- "--prerelease --latest=false --title woven-nightly-bar " "$FAKE_STATE/created-woven-nightly-bar" 2> /dev/null ||
  fail "a branch's first nightly: woven-nightly-bar isn't a prerelease, not latest"

# shellcheck disable=SC2054
next=(mac:8150:v0.1.0-nightly.8150:8110,8070,8030 mac:8110:v0.1.0-nightly.8110:8070,8030,7990
  mac:8070:v0.1.0-nightly.8070:8030,7990,7950 windows:8150:v0.1.0-nightly.8150 windows:8110:v0.1.0-nightly.8110
  windows:8030:v0.1.0-nightly.8030)
mkdir "$scratch/stale"
cast "$scratch/stale/appcast.xml" "${next[@]}"
files_of v0.1.0-nightly.8150 "$scratch/stale/appcast.xml" "$scratch/stale"
echo 99 > "$FAKE_STATE/stale"
: > "$FAKE_STATE/log"
before=$(state)
if "$here/tools/nightly-release.sh" woven-nightly v0.1.0-nightly.8150 c0ffee "woven 8150" "$scratch/stale/appcast.xml" \
  "$scratch/stale" > "$scratch/stale.out" 2>&1; then
  fail "a stale appcast: it went on"
elif ! grep -q "isn't the appcast just uploaded, so nothing was deleted" "$scratch/stale.out"; then
  fail "a stale appcast: it failed, but not on the stale read: $(cat "$scratch/stale.out")"
elif grep -q 'release delete' "$FAKE_STATE/log" || grep -qvxFf <(state) <<< "$before" ||
  [ "$(grep -c '^curl ' "$FAKE_STATE/log")" -lt 4 ]; then
  fail "a stale appcast: it deleted, or didn't read it again: $(cat "$FAKE_STATE/log")"
else
  echo "ok: a stale appcast deletes nothing"
fi
rm -- "${FAKE_STATE:?}/releases/v0.1.0-nightly.8150/woven-windows-x64-setup-8150.exe"

echo 2 > "$FAKE_STATE/stale"
night "a rerun of a build whose release is there, after two stale reads" woven-nightly v0.1.0-nightly.8150 "$others
v0.1.0-nightly-bar.7020: woven-mac-arm64-7020.dmg
v0.1.0-nightly-foo.7010: woven-mac-arm64-7010.dmg
v0.1.0-nightly.8030: woven-mac-arm64-7923-to-8030.delta woven-mac-arm64-7950-to-8030.delta woven-mac-arm64-7990-to-8030.delta woven-mac-arm64-8030.dmg woven-windows-x64-setup-8030.exe
v0.1.0-nightly.8070: woven-mac-arm64-7950-to-8070.delta woven-mac-arm64-7990-to-8070.delta woven-mac-arm64-8030-to-8070.delta woven-mac-arm64-8070.dmg
v0.1.0-nightly.8110: woven-mac-arm64-7990-to-8110.delta woven-mac-arm64-8030-to-8110.delta woven-mac-arm64-8070-to-8110.delta woven-mac-arm64-8110.dmg woven-windows-x64-setup-8110.exe
v0.1.0-nightly.8150: woven-mac-arm64-8030-to-8150.delta woven-mac-arm64-8070-to-8150.delta woven-mac-arm64-8110-to-8150.delta woven-mac-arm64-8150.dmg woven-windows-x64-setup-8150.exe
woven-nightly: appcast.xml
woven-nightly-bar: appcast.xml
woven-nightly-foo: appcast.xml
woven-updates: appcast.xml" "${next[@]}"
[ "$(grep -c '^sleep ' "$FAKE_STATE/log")" = 2 ] || fail "a rerun: it didn't wait out two stale reads"

printf '%s\n' '{"tag": null, "assets": []}' '{"tag": "v0.1.0-nightly.1", "assets": ["woven-mac-arm64-1.dmg"]}' \
  > "$scratch/untagged.jsonl"
cast "$scratch/one.xml" mac:2:v0.1.0-nightly.2
if [ "$(python3 -I "$here/tools/nightly-release.py" prune "$GITHUB_REPOSITORY" woven-nightly "$scratch/one.xml" \
  "$scratch/untagged.jsonl" 2>&1)" = "release v0.1.0-nightly.1" ]; then
  echo "ok: a release with no tag is skipped"
else
  fail "a release with no tag: it wasn't skipped"
fi
cast "$scratch/none.xml"
if python3 -I "$here/tools/nightly-release.py" prune "$GITHUB_REPOSITORY" woven-nightly "$scratch/none.xml" \
  "$scratch/untagged.jsonl" > /dev/null 2>&1; then
  fail "prune: it pruned for an appcast that points at nothing"
else
  echo "ok: prune refuses an appcast that points at nothing"
fi
if python3 -I "$here/tools/nightly-release.py" prune "$GITHUB_REPOSITORY" updates "$scratch/one.xml" \
  "$scratch/untagged.jsonl" > /dev/null 2>&1; then
  fail "prune: it pruned for the feed updates"
else
  echo "ok: prune refuses a feed that isn't a nightly's"
fi

exit "$failed"
