# import.sh sources this. It places the made-up Zen profile (src/import/fixture-zen) where this
# OS keeps Zen, and names the workspace whose Space import.sh looks for once Zen's Spaces come.
zen_from="src/import/fixture-zen/Library/Application Support/zen"
if [ "$(uname)" = Darwin ]; then
  zen_to="$home/Library/Application Support/zen"
elif windows; then
  zen_to="$home/AppData/Roaming/zen"
else
  zen_to="$home/.zen"
fi
mkdir -p "$(dirname "$zen_to")"
rm -rf "$zen_to"
cp -R "$zen_from" "$zen_to" || fail "couldn't place the made-up Zen profile"
sidebar_source=Zen
sidebar_space=Studio
