#!/bin/bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
cd "$scratch"
git init -q
git config user.name test
git config user.email test@example.org
mkdir engine
pins=engine/pins.ini
cat > gh <<'GH'
#!/bin/bash
echo "${RUNS:?}"
GH
chmod +x gh
export PATH="$scratch:$PATH" GITHUB_REPOSITORY=test/repo GITHUB_RUN_ID=123 HAS_WINDOWS=true
export RUNS='{"workflow_runs":[{"id":123,"status":"in_progress"},{"id":12,"status":"completed"}]}'
set_pins() {
  git config -f "$pins" chromium.version "$1"
  git config -f "$pins" ungoogled-chromium-portablelinux.tag "$1-1"
  git config -f "$pins" ungoogled-chromium-windows.tag "${2:-$1}-1"
  git add engine
  git commit -qm candidate
}
expect() {
  got=$("$here/engine-prebuild.sh")
  want=
  if [ -n "$1" ]; then
    want=$(printf 'sha=%s\ntargets=%s' "$(git rev-parse HEAD)" "$1")
  fi
  [ "$got" = "$want" ] || { echo "Expected '$want', got '$got'"; exit 1; }
}
set_pins 158.0.1.1
GITHUB_SHA=$(git rev-parse HEAD)
export GITHUB_SHA
set_pins 158.0.1.2
expect '["linux","windows"]'
HAS_WINDOWS=false expect '["linux"]'
RUNS='{"workflow_runs":[{"id":12,"status":"queued"}]}' expect ''
RUNS='{}' expect ''
touch engine/extra
git add engine/extra
git commit --amend --no-edit -q
expect ''
git switch --detach -q "$GITHUB_SHA"
set_pins 159.0.1.1
expect ''
git switch --detach -q "$GITHUB_SHA"
set_pins 158.0.1.2 158.0.1.1
expect '["linux"]'
GITHUB_SHA=$(git rev-parse HEAD)
set_pins 158.0.1.2
expect '["windows"]'
echo "engine-prebuild-test: ok"
