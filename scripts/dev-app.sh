#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
cargo build --release --locked -p pirap
app="target/Pirap Dev.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/pirap "$app/Contents/MacOS/pirap"
cp packaging/pirap.icns "$app/Contents/Resources/pirap.icns"
cp packaging/Info.plist "$app/Contents/Info.plist"
plutil -replace CFBundleIdentifier -string work.hamcache.pirap.dev "$app/Contents/Info.plist"
plutil -replace CFBundleName -string "Pirap Dev" "$app/Contents/Info.plist"
plutil -replace CFBundleDisplayName -string "Pirap Dev" "$app/Contents/Info.plist"
plutil -insert CFBundleVersion -string 0 "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "$PWD/$app"
