#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

cargo build --release --locked -p pirap --features dev
built="${CARGO_TARGET_DIR:-target}"
app="target/Pirap Dev.app"
resources="$app/Contents/Resources"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$resources"
cp "$built/release/pirap" "$app/Contents/MacOS/pirap"
cp packaging/pirap.icns "$resources/pirap.icns"
cp LICENSE-MIT LICENSE-APACHE "$resources/"
python3 -B scripts/licences.py "$resources/THIRD-PARTY-LICENSES.txt" >&2
cp packaging/Info.plist "$app/Contents/Info.plist"
plutil -replace CFBundleIdentifier -string work.hamcache.pirap.dev "$app/Contents/Info.plist"
plutil -replace CFBundleName -string "Pirap Dev" "$app/Contents/Info.plist"
plutil -replace CFBundleDisplayName -string "Pirap Dev" "$app/Contents/Info.plist"
plutil -insert CFBundleVersion -string 0 "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"

data="$PWD/target/dev-data"
mkdir -p "$data"
cat <<USAGE
$PWD/$app

Open it behind the other windows, with its own settings folder:
  open -g -n "$PWD/$app" --env PIRAP_BACKGROUND=1 --env PIRAP_DATA_DIR="$data" --args --workspace <folder>
Show one draft state, with no workspace and no saved settings:
  open -g -n "$PWD/$app" --env PIRAP_BACKGROUND=1 --args --state env-list --theme dark --language th
List the states:
  "$PWD/$app/Contents/MacOS/pirap" --state list
USAGE
