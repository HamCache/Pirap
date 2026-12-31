#!/usr/bin/env bash
set -euo pipefail

fail() {
  echo "package-dmg: $1" >&2
  exit 1
}

cd "$(dirname "${BASH_SOURCE[0]}")/.."

version="${1:-}"
[[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] ||
  fail "give a version such as 0.1.0, without the leading v"

minimum="$(plutil -extract LSMinimumSystemVersion raw packaging/Info.plist)"
build="MACOSX_DEPLOYMENT_TARGET=${minimum} cargo build --release --locked --bin pirap --target aarch64-apple-darwin --target x86_64-apple-darwin"

check_binary() {
  local binary="$1" expected="$2" archs arch found
  archs="$(lipo -archs "$binary" | tr ' ' '\n' | sort | xargs)"
  [[ "$archs" == "$expected" ]] || fail "${binary} is built for '${archs}', not '${expected}'"
  for arch in $archs; do
    found="$(vtool -arch "$arch" -show-build "$binary" | awk '$1 == "minos" || $1 == "version" { print $2; exit }')"
    [[ "$found" == "$minimum" ]] ||
      fail "${binary} (${arch}) needs macOS '${found}', not ${minimum}. Cargo does not notice a new deployment target, so run: touch crates/pirap/src/main.rs && ${build}"
  done
}

built="${CARGO_TARGET_DIR:-target}"
arm="$built/aarch64-apple-darwin/release/pirap"
intel="$built/x86_64-apple-darwin/release/pirap"
for binary in "$arm" "$intel"; do
  [[ -f "$binary" ]] || fail "${binary} is missing, so build it with: ${build}"
done
check_binary "$arm" "arm64"
check_binary "$intel" "x86_64"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
app="$work/dmg/Pirap.app"
resources="$app/Contents/Resources"
mkdir -p "$app/Contents/MacOS" "$resources"

lipo -create "$arm" "$intel" -output "$app/Contents/MacOS/pirap"
check_binary "$app/Contents/MacOS/pirap" "arm64 x86_64"
cp packaging/pirap.icns "$resources/pirap.icns"
cp LICENSE-MIT LICENSE-APACHE "$resources/"
python3 scripts/licences.py "$resources/THIRD-PARTY-LICENSES.txt" >&2
cp "$resources/THIRD-PARTY-LICENSES.txt" "$work/dmg/"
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
