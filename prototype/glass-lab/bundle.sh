#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
cargo build --release
app="target/Pirap Glass Lab.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/glass-lab "$app/Contents/MacOS/glass-lab"
cp ../../packaging/pirap.icns "$app/Contents/Resources/pirap.icns"
cat >"$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>work.hamcache.pirap.glass-lab</string>
  <key>CFBundleName</key><string>Pirap Glass Lab</string>
  <key>CFBundleExecutable</key><string>glass-lab</string>
  <key>CFBundleIconFile</key><string>pirap</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
codesign --force --sign - "$app"
echo "$PWD/$app"
