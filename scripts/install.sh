#!/bin/sh
# Installs nerdload as ~/Applications/nerdload.app and tells Chrome how to reach it.
#   scripts/install.sh              build, install, register the Chrome helper
#   scripts/install.sh --uninstall  remove both (downloads and saved list stay)
# Then, once: chrome://extensions, turn on Developer mode, Load unpacked, pick
#   ~/Applications/nerdload.app/Contents/Resources/chrome-extension
set -eu
cd "$(dirname "$0")/.."
APP="${NERDLOAD_INSTALL_DIR:-$HOME/Applications}/nerdload.app"
HOSTS="${NERDLOAD_CHROME_HOSTS:-$HOME/Library/Application Support/Google/Chrome/NativeMessagingHosts}"
MANIFEST="$HOSTS/dev.nerdload.host.json"

if [ "${1:-}" = "--uninstall" ]; then
  rm -rf "$APP" "$MANIFEST"
  echo "Removed $APP and $MANIFEST"
  exit 0
fi

cargo build --release
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/nerdload target/release/nerdload-host "$APP/Contents/MacOS/"
cp assets/nerdload.icns "$APP/Contents/Resources/nerdload.icns"
cp -R extension "$APP/Contents/Resources/chrome-extension"
rm -f "$APP/Contents/Resources/chrome-extension/ID"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>nerdload</string>
<key>CFBundleDisplayName</key><string>nerdload</string>
<key>CFBundleIdentifier</key><string>dev.nerdload.app</string>
<key>CFBundleExecutable</key><string>nerdload</string>
<key>CFBundleIconFile</key><string>nerdload</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>0.1.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true

ID="$(cat extension/ID)"
mkdir -p "$HOSTS"
cat > "$MANIFEST" <<JSON
{
  "name": "dev.nerdload.host",
  "description": "nerdload download hand-off",
  "path": "$APP/Contents/MacOS/nerdload-host",
  "type": "stdio",
  "allowed_origins": ["chrome-extension://$ID/"]
}
JSON
echo "Installed $APP"
echo "Chrome helper registered: $MANIFEST"
echo "Last step, once: chrome://extensions > Developer mode > Load unpacked > $APP/Contents/Resources/chrome-extension"
