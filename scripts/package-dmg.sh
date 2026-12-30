#!/usr/bin/env bash
set -euo pipefail

fail() {
  echo "package-dmg: $1" >&2
  exit 1
}

version="${1:-}"
[[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] ||
  fail "give a version such as 0.1.0, without the leading v"

arm="target/aarch64-apple-darwin/release/pirap"
intel="target/x86_64-apple-darwin/release/pirap"
for binary in "$arm" "$intel"; do
  [[ -f "$binary" ]] || fail "${binary} is missing, so build it first"
done

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
app="$work/dmg/Pirap.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

lipo -create "$arm" "$intel" -output "$app/Contents/MacOS/pirap"
cp packaging/pirap.icns "$app/Contents/Resources/pirap.icns"
cp LICENSE-MIT LICENSE-APACHE "$app/Contents/Resources/"
cp packaging/Info.plist "$app/Contents/Info.plist"
plutil -insert CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
plutil -insert CFBundleVersion -string "$version" "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"

ln -s /Applications "$work/dmg/Applications"
name="Pirap-${version}.dmg"
mkdir -p target/dmg
hdiutil create -quiet -volname "Pirap ${version}" -srcfolder "$work/dmg" -format UDZO -ov "target/dmg/$name"
(cd target/dmg && shasum -a 256 "$name" >"$name.sha256")
echo "target/dmg/$name"
