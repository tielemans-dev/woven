#!/bin/sh
set -e
cd "$(dirname "$0")"
engine_changes() {
  mkdir -p build
  if changes=$(../tools/engine-changes.sh 2> /dev/null); then
    printf '%s\n' "$changes" > build/engine-changes
  else
    rm -f build/engine-changes
  fi
}
if [ "$(uname -s)" = Linux ]; then
  [ -e .deps/engine/chrome ] || ./setup.sh
  [ -e .deps/engine/chrome ] || { echo "No Linux engine in .deps/engine." >&2; exit 1; }
  engine_changes
  features=
  [ "${1:-}" != prod ] || features="--features prod"
  # shellcheck disable=SC2086
  cargo build --release --manifest-path linux/Cargo.toml --target-dir target $features
  # shellcheck disable=SC2086
  cargo build --release --bin mcp-bridge --bin ilo-command $features
  rm -rf build/Browser
  mkdir -p build
  engine=$(cd .deps/engine && pwd -P)
  if ! cp -al "$engine" build/Browser 2>/dev/null; then
    rm -rf build/Browser
    cp -a "$engine" build/Browser
  fi
  cp target/release/libBrowser.so target/release/mcp-bridge target/release/ilo-command build/Browser/
  cp -R "$(./fetch-ublock.sh)" build/Browser/ublock
  ./copy-board.sh build/Browser/board
  # shellcheck disable=SC2086
  ../tools/licences.sh build/Browser linux/Cargo.toml "$(rustc -vV | sed -n 's/^host: //p')" $features
  exit 0
fi
case "$(uname -s)" in
  MINGW* | MSYS*)
    [ -e .deps/engine/chrome.exe ] || ./setup.sh
    [ -e .deps/engine/chrome.exe ] || { echo "No Windows engine in .deps/engine." >&2; exit 1; }
    engine_changes
    features=
    [ "${1:-}" != prod ] || features="--features prod"
    if [ "${1:-}" = updates ]; then
      case ${UPDATE_FEED:-} in
        http://127.0.0.1:*/*) ;;
        *)
          echo "build.sh updates takes UPDATE_FEED here: http://127.0.0.1:<port>/…" >&2
          exit 1
          ;;
      esac
      [ -n "${UPDATE_PUBLIC_KEY:-}" ] || {
        echo "build.sh updates takes UPDATE_PUBLIC_KEY" >&2
        exit 1
      }
      [ -d build/Browser ] || { echo "No build/Browser. Build it with ./build.sh" >&2; exit 1; }
      cargo build --release --manifest-path windows/Cargo.toml --target-dir target
      rm -rf build/Updates
      cp -al build/Browser build/Updates
      rm build/Updates/Browser.dll
      cp target/release/Browser.dll build/Updates/
      echo build/Updates
      exit 0
    fi
    # shellcheck disable=SC2086
    cargo build --release --manifest-path windows/Cargo.toml --target-dir target $features
    # shellcheck disable=SC2086
    cargo build --release --bin mcp-bridge --bin ilo-command $features
    rm -rf build/Browser
    mkdir -p build
    cp -al .deps/engine build/Browser
    cp target/release/Browser.dll target/release/mcp-bridge.exe build/Browser/
    mkdir build/Browser/bin
    command=$(cat branding/product)
    [ "${1:-}" = prod ] || command="$command-dev"
    cp target/release/ilo-command.exe "build/Browser/bin/$command.exe"
    cp -R "$(./fetch-ublock.sh)" build/Browser/ublock
    ./copy-board.sh build/Browser/board
    # shellcheck disable=SC2086
    ../tools/licences.sh build/Browser windows/Cargo.toml "$(rustc -vV | sed -n 's/^host: //p')" $features
    exit 0
    ;;
esac
add_sparkle() {
  ditto .deps/Sparkle/Sparkle.framework "$1/Contents/Frameworks/Sparkle.framework"
  rm -rf "$1/Contents/Frameworks/Sparkle.framework/XPCServices" \
    "$1/Contents/Frameworks/Sparkle.framework/Versions/B/XPCServices"
  plutil -replace SUFeedURL -string "$2" "$1/Contents/Info.plist"
  plutil -replace SUPublicEDKey -string "$3" "$1/Contents/Info.plist"
  plutil -replace SUEnableAutomaticChecks -bool YES "$1/Contents/Info.plist"
  plutil -replace SUAutomaticallyUpdate -bool YES "$1/Contents/Info.plist"
  plutil -replace SUScheduledCheckInterval -integer 28800 "$1/Contents/Info.plist"
  [ -z "${4:-}" ] || plutil -replace NightlyFeedURL -string "$4" "$1/Contents/Info.plist"
}
mark_nightly() {
  [ "${APP_TRACK:-}" != nightly ] || plutil -replace NightlyBuild -bool YES "$1/Contents/Info.plist"
}
check_update_key() {
  [ -d .deps/Sparkle/Sparkle.framework ] || { echo "No .deps/Sparkle. Run ./setup.sh again." >&2; exit 1; }
  python3 -I -c 'import base64, sys; sys.exit(len(base64.b64decode(sys.argv[1], validate=True)) != 32)' \
    "$UPDATE_PUBLIC_KEY" 2>/dev/null || {
    echo "The update key isn't an EdDSA public key: generate_keys -p prints one." >&2
    exit 1
  }
}
if [ "${1:-}" = updates ]; then
  for feed in "${UPDATE_FEED:-}" "${UPDATE_FEED_NIGHTLY-http://127.0.0.1:0/}"; do
    case $feed in
      http://127.0.0.1:*/*) ;;
      *)
        echo "build.sh updates takes feeds on this Mac: http://127.0.0.1:<port>/…" >&2
        exit 1
        ;;
    esac
  done
  [ -d build/Browser.app ] || { echo "No build/Browser.app. Build it with ./build.sh" >&2; exit 1; }
  check_update_key
  rm -rf build/Updates.app
  cp -cR build/Browser.app build/Updates.app
  add_sparkle build/Updates.app "$UPDATE_FEED" "$UPDATE_PUBLIC_KEY" "${UPDATE_FEED_NIGHTLY:-}"
  mark_nightly build/Updates.app
  plutil -replace CFBundleIdentifier -string dev.browser.app.updates \
    build/Updates.app/Contents/Info.plist
  echo build/Updates.app
  exit 0
fi
[ -e .deps/Chromium.app ] || ./setup.sh
engine_changes
[ -d .deps/accesskit_macos ] || {
  echo "No .deps/accesskit_macos. Run ./setup.sh again, with dev for the dev engine." >&2
  exit 1
}
engine_out=$(dirname "$(cd .deps/Chromium.app && pwd -P)")
id=dev.browser.app
features=
name=$(cat branding/name)
rework=
if [ "${1:-}" = prod ] || [ "${1:-}" = rework ]; then
  if [ -e "$engine_out/libchrome_dll.dylib" ]; then
    echo "A prod build needs the Release engine: ./setup.sh" >&2
    exit 1
  fi
  id=$(cat branding/id)
  features="--features prod"
  if [ "$1" = rework ]; then
    rework=1
    id=$(cat branding/rework/id)
    name=$(cat branding/rework/name)
    features="--features rework"
    unset UPDATE_PUBLIC_KEY
    if [ "$id" = "$(cat branding/id)" ] || [ "$name" = "$(cat branding/name)" ] ||
      [ "$name" = "$(cat branding/product)" ]; then
      echo "branding/rework names the daily app's id or name, or the product's." >&2
      exit 1
    fi
  else
    if [ -z "${UPDATE_PUBLIC_KEY:-}" ] && [ -f branding/update-key ]; then
      UPDATE_PUBLIC_KEY=$(tr -d '[:space:]' < branding/update-key)
    fi
    [ -z "${UPDATE_PUBLIC_KEY:-}" ] || check_update_key
  fi
fi
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
if [ "$(git rev-parse --is-shallow-repository)" = true ]; then
  [ -z "$features" ] || { echo "A prod build needs the whole history: git fetch --unshallow" >&2; exit 1; }
fi
build=$(git rev-list --count HEAD)
if [ -n "$features" ]; then export APP_BUILD="$build"; else unset APP_BUILD; fi
cargo build --release --bin Browser --bin mcp-bridge --bin ilo-command $features

app=build/Browser.app
rm -rf "$app"
mkdir -p build
cp -cR "$(cd .deps/Chromium.app && pwd -P)" "$app"
rm "$app/Contents/MacOS/Chromium"
cp target/release/Browser target/release/mcp-bridge target/release/ilo-command "$app/Contents/MacOS/"
platform/mac/wall_launcher.sh "$app/Contents/MacOS/wall-launcher"
framework=$(echo "$app"/Contents/Frameworks/*Framework.framework)
cp -R "$(./fetch-ublock.sh)" "$framework/Resources/ublock"
./copy-board.sh "$framework/Resources/board"
rm -f build/*.dylib
if [ -e "$engine_out/libchrome_dll.dylib" ]; then
  ln -s "$engine_out"/*.dylib build/
fi

plist=$app/Contents/Info.plist
plutil -replace CFBundleExecutable -string Browser "$plist"
plutil -replace CFBundleIdentifier -string "$id" "$plist"
shown=$(cat branding/product)
[ -z "$rework" ] || shown=$name
icon=$(cat branding/name)
plutil -replace CFBundleName -string "$shown" "$plist"
plutil -replace CFBundleDisplayName -string "$shown" "$plist"
plutil -replace CrProductDirName -string "$name" "$plist"
plutil -replace CFBundleShortVersionString -string "$version" "$plist"
plutil -replace CFBundleVersion -string "$build" "$plist"
plutil -replace LSMinimumSystemVersion -string 15.0 "$plist"
rm -f "$app/Contents/Resources/scripting.sdef"
cp platform/mac/woven.sdef "$app/Contents/Resources/"
plutil -replace NSAppleScriptEnabled -bool YES "$plist"
plutil -replace OSAScriptingDefinition -string woven.sdef "$plist"
rm "$app/Contents/Resources/app.icns"
cp branding/Assets.car "branding/$icon.icns" "$app/Contents/Resources/"
plutil -replace CFBundleIconFile -string "$icon" "$plist"
plutil -replace CFBundleIconName -string "$icon" "$plist"
# shellcheck disable=SC2086
../tools/licences.sh "$app/Contents/Resources" Cargo.toml "$(rustc -vV | sed -n 's/^host: //p')" $features
for strings in "$app"/Contents/Resources/*.lproj/InfoPlist.strings; do
  plutil -create binary1 "$strings"
done
for helper in "$framework"/Helpers/*" Helper ("*"Alerts).app"; do
  [ -d "$helper" ] || continue
  helper_plist=$helper/Contents/Info.plist
  plutil -replace CFBundleIdentifier -string "$id.framework.AlertNotificationService" "$helper_plist"
  plutil -replace CFBundleName -string "$name" "$helper_plist"
  plutil -replace CFBundleDisplayName -string "$name" "$helper_plist"
  for strings in "$helper"/Contents/Resources/*.lproj/InfoPlist.strings; do
    plutil -create binary1 "$strings"
  done
  rm -f "$helper/Contents/Resources/app.icns"
  cp branding/Assets.car "branding/$icon.icns" "$helper/Contents/Resources/"
  plutil -replace CFBundleIconFile -string "$icon" "$helper_plist"
  plutil -replace CFBundleIconName -string "$icon" "$helper_plist"
done
aperitif=$(echo "$framework"/Helpers/*" Helper (Aperitif Alerts).app")
if [ -d "$aperitif" ]; then
  alerts="$shown Alerts"
  mv "$aperitif/Contents/MacOS/$(basename "$aperitif" .app)" "$aperitif/Contents/MacOS/$alerts"
  plutil -replace CFBundleExecutable -string "$alerts" "$aperitif/Contents/Info.plist"
  mv "$aperitif" "$framework/Helpers/$alerts.app"
  plutil -replace BrowserCoreAlertHelperNamed -bool YES "$plist"
fi
for helper in "$framework"/Helpers/*.app; do
  codesign --force --sign - --preserve-metadata=entitlements,flags,runtime "$helper"
done
codesign --force --sign - --preserve-metadata=entitlements,flags,runtime "$framework"
python3 -I - "$plist" << 'EOF'
import plistlib, sys
with open(sys.argv[1], "rb") as f:
    info = plistlib.load(f)
info["CFBundleURLTypes"] = [
    kind for kind in info.get("CFBundleURLTypes", [])
    if set(kind["CFBundleURLSchemes"]) <= {"http", "https", "file"}
]
info["CFBundleDocumentTypes"] = [
    kind for kind in info.get("CFBundleDocumentTypes", [])
    if not any(name.startswith("org.chromium.") for name in kind.get("LSItemContentTypes", []))
]
info.pop("UTExportedTypeDeclarations", None)
info.pop("ASWebAuthenticationSessionWebBrowserSupportCapabilities", None)
with open(sys.argv[1], "wb") as f:
    plistlib.dump(info, f)
EOF
if [ -z "$features" ] || [ -n "$rework" ]; then
  plutil -remove CFBundleURLTypes "$plist"
  plutil -remove CFBundleDocumentTypes "$plist"
fi
if [ -n "$features" ] && [ -n "${UPDATE_PUBLIC_KEY:-}" ]; then
  nightly_feed=
  if [ -f branding/update-feed-nightly ]; then
    nightly_feed=$(tr -d '[:space:]' < branding/update-feed-nightly)
  fi
  add_sparkle "$app" "$(cat branding/update-feed)" "$UPDATE_PUBLIC_KEY" "$nightly_feed"
fi
mark_nightly "$app"
plutil -replace NSBluetoothAlwaysUsageDescription -string "Websites can ask to use Bluetooth devices." "$plist"
plutil -replace NSCameraUsageDescription -string "Websites can ask to use the camera." "$plist"
plutil -replace NSMicrophoneUsageDescription -string "Use the microphone when you start dictation or grant a website access." "$plist"
plutil -replace NSSpeechRecognitionUsageDescription -string "Turn your speech into an editable Ask draft using on-device recognition." "$plist"
plutil -replace NSLocationUsageDescription -string "Websites can ask for your location." "$plist"
plutil -replace NSLocationWhenInUseUsageDescription -string "Websites can ask for your location." "$plist"
plutil -replace NSLocalNetworkUsageDescription -string "Websites and casting can reach devices on your network." "$plist"
if [ -n "$features" ]; then
  set -- "$app/Contents/MacOS/Browser"
  for dsym in "$engine_out"/*.dSYM; do
    [ -e "$dsym" ] && set -- "$@" "$dsym"
  done
  ../tools/symbols.sh "$@" ||
    echo "symbols: none uploaded, though $app is built. Try again with: tools/symbols.sh $*" >&2
fi
echo "$app"
