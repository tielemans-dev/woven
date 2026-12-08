ardia_fixture=src/import/fixture-ardia
if [ "$(uname)" = Darwin ]; then
  mkdir -p "$home/Library/Application Support"
  cp -R "$ardia_fixture/Library/Application Support/com.ardia.browser" "$home/Library/Application Support/"
  sidebar_source=Ardia sidebar_space=Side
elif windows; then
  mkdir -p "$home/AppData/Local"
  cp -R "$ardia_fixture/Library/Application Support/com.ardia.browser" "$home/AppData/Local/Ardia"
  mv "$home/AppData/Local/Ardia/Chromium" "$home/AppData/Local/Ardia/User Data"
  sidebar_source=Ardia sidebar_space=Side
else
  mkdir -p "$home/.config"
  cp -R "$ardia_fixture/.config/ardia" "$home/.config/ardia"
  sidebar_source=Ardia sidebar_space=Desk
fi
