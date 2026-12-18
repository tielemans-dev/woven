#!/bin/bash
# Keep the experimental dependencies out of the app workspace and the normal bundle.
set -euo pipefail
cd "$(dirname "$0")/../../.."
dir=platform/mac/rune
lib=$dir/target/release
app=build/Rune.app
[ -x build/Browser.app/Contents/MacOS/Browser ] || ./build.sh
cargo build --locked --release --manifest-path "$dir/Cargo.toml"
clang++ -std=c++20 -fobjc-arc -mmacosx-version-min=15.0 -O2 -I../core/public \
  -c "$dir/host.mm" -o "$lib/host.o"
# Cargo can put dependency artifacts together or in a separate directory per unit.
paths=()
for d in "$lib"/deps "$lib"/build/*/*/out; do
  [ ! -d "$d" ] || paths+=(-L "dependency=$d")
done
# Cargo doesn't watch foreign link inputs. Change the fingerprint when they change.
revision=$(cat "$lib/host.o" "$lib/libwoven_rune.rlib" | shasum | cut -c1-16)
cargo rustc --locked --release --bin Browser -- --cfg woven_rune -C "metadata=$revision" \
  --extern "woven_rune=$lib/libwoven_rune.rlib" "${paths[@]}" \
  -C "link-arg=$lib/host.o" -l framework=QuartzCore
if pgrep -f "^$PWD/$app/" >/dev/null; then
  echo "Quit $app before rebuilding." >&2
  exit 1
fi
if [ ! -d "$app" ] || [ build/Browser.app/Contents/MacOS/Browser -nt "$app/Contents/MacOS/Browser" ]; then
  # Refresh the whole development bundle when the engine or its resources change.
  ditto build/Browser.app "$app"
fi
cp target/release/Browser "$app/Contents/MacOS/Browser"
