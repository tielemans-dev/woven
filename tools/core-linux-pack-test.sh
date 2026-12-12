#!/bin/bash
# tools/core-linux-pack.sh: which pack stands for a head, and which runs may give one. A fake gh
# answers from JSON fixtures through the real jq, as gh's --jq does.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
failed=0
fail() {
  echo "core-linux-pack-test: $*"
  failed=1
}

mkdir -p "$scratch/bin" "$scratch/api"
cat >"$scratch/bin/gh" <<'EOF'
#!/bin/bash
[ "$1" = api ] || exit 2
path=${2%%\?*} jq=.
[ "${3:-}" != --jq ] || jq=$4
file=$GH_FIXTURES/$(tr '/' '_' <<<"${path#repos/$GITHUB_REPOSITORY/actions/}").json
[ -f "$file" ] || { echo "gh: no fixture $file" >&2; exit 1; }
jq -r "$jq" "$file"
EOF
chmod +x "$scratch/bin/gh"
export PATH=$scratch/bin:$PATH GH_FIXTURES=$scratch/api GITHUB_REPOSITORY=us/woven GH_TOKEN=x

repo=$scratch/repo
git init -q -b main "$repo"
cd "$repo" || exit 1
git config user.email t@example.com && git config user.name t
mkdir -p engine/linux core tools
cp "$here/../engine/core_syntax.py" engine/
printf '[chromium]\n\tversion = 159.0.1\n' >engine/pins.ini
printf 'x\n' >engine/linux/prepare.sh
printf 'source_set("c") {\n  sources = [\n    "a.cc",\n  ]\n}\n' >core/BUILD.gn
printf 'p\n' >engine/series
git add -A && git commit -qm base
base=$(git rev-parse HEAD)
commit() { git add -A && git commit -qm "$1" && git rev-parse HEAD; }

pack() { "$here/core-linux-pack.sh" "$@"; }

# --- stale: what a pack can and can't follow ---------------------------------------------------
printf 'int a;\n' >core/a.cc
commit "core source" >/dev/null
[ -z "$(pack stale "$base")" ] || fail "a core .cc change made the pack stale"
printf 'source_set("c") {\n  sources = [\n    "a.cc",\n    "b.cc",\n  ]\n}\n' >core/BUILD.gn
plain=$(commit "plain source")
[ -z "$(pack stale "$base")" ] || fail "a BUILD.gn adding a plain source made the pack stale"
printf 'p\nq\n' >engine/series
series=$(commit "series")
[ -z "$(pack stale "$base")" ] || fail "a series change made a PR's pack stale"
[ "$(pack stale "$base" --producer)" = engine/series ] || fail "the producer didn't count a series change"
printf 'y\n' >engine/linux/prepare.sh
printf 'module x;\n' >core/x.mojom
printf 'deps = []\n' >>core/BUILD.gn
commit "generation inputs" >/dev/null
got=$(pack stale "$base" | tr '\n' ' ')
[ "$got" = "core/BUILD.gn core/x.mojom engine/linux/prepare.sh " ] || fail "stale named '$got'"
pack stale >/dev/null 2>&1; [ $? = 2 ] || fail "stale without a sha didn't stop"
pack stale "$base" --nope >/dev/null 2>&1; [ $? = 2 ] || fail "stale took an unknown flag"

# --- find: trusted runs only, the newest compatible one -----------------------------------------
head=$(git rev-parse HEAD)
artifacts() {
  local rows=() a
  for a in "$@"; do rows+=("{\"expired\":false,\"workflow_run\":{\"id\":${a%,*},\"head_sha\":\"${a#*,}\"}}"); done
  printf '{"artifacts":[%s]}\n' "$(IFS=,; echo "${rows[*]}")" >"$GH_FIXTURES/artifacts.json"
}
run() { # id path event branch [repo]
  printf '{"path":".github/workflows/%s","event":"%s","head_branch":"%s","head_repository":{"full_name":"%s"}}\n' \
    "$2" "$3" "$4" "${5:-us/woven}" >"$GH_FIXTURES/runs_$1.json"
}
run 1 pr.yml pull_request main
run 2 engine-linux.yml push feature
run 3 engine-linux.yml push main fork/woven
run 4 engine.yml pull_request main
run 5 engine-linux.yml push main
run 6 engine.yml schedule main
run 7 engine-linux.yml push main

artifacts "1,$head" "2,$head" "3,$head" "4,$head"
out=$(pack find) && fail "an untrusted run's pack was taken: $out"
grep -q "No trusted" <<<"$out" || fail "no trusted pack said '$out'"

artifacts "1,$head" "5,$base" "6,$plain"
[ "$(pack find)" = "6 $plain engine-linux-core-159.0.1" ] && fail "a stale pack was taken"
git checkout -q "$plain"
[ "$(pack find)" = "5 $base engine-linux-core-159.0.1" ] || fail "the newest trusted, compatible pack wasn't taken"
git checkout -q main

artifacts "7,$head" "6,$plain"
[ "$(pack find)" = "7 $head engine-linux-core-159.0.1" ] || fail "main's Core pack on Linux run wasn't taken"
artifacts "6,$plain" "7,$base"
out=$(pack find) && fail "find took a pack HEAD's generation inputs left: $out"
grep -q "Since the newest pack's commit, $plain" <<<"$out" || fail "find's reason was '$out'"
artifacts "5,$base"
git checkout -q "$series"
out=$(pack find --producer) && fail "the producer took a pack from before a series change: $out"
[ "$(pack find)" = "5 $base engine-linux-core-159.0.1" ] || fail "a PR didn't take a pack from before a series change"
git checkout -q main

CORE_LINUX_PACK_TRIES=1 && export CORE_LINUX_PACK_TRIES
artifacts "6,$plain" "7,$head"
out=$(pack find) && fail "find tried more packs than CORE_LINUX_PACK_TRIES: $out"

[ "$failed" = 0 ] && echo "core-linux-pack-test: ok"
exit "$failed"
