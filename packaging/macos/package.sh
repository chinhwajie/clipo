#!/usr/bin/env bash
set -euo pipefail

binary=${1:?Pass the arm64 Clipo executable}
output=${2:?Pass the output directory}
version=${3:?Pass the package version}
repo=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT

test "$(lipo -archs "$binary")" = arm64
app="$work/image/Clipo.app"
iconset="$work/Clipo.iconset"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$iconset" "$output"
install -m 755 "$binary" "$app/Contents/MacOS/Clipo"
install -m 644 "$repo/LICENSE" "$app/Contents/Resources/LICENSE"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$repo/assets/clipo-icon.png" --out "$iconset/icon_${size}x${size}.png" >/dev/null
    retina=$((size * 2))
    sips -z "$retina" "$retina" "$repo/assets/clipo-icon.png" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Clipo.icns"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleExecutable</key><string>Clipo</string>
    <key>CFBundleIdentifier</key><string>app.clipo</string>
    <key>CFBundleName</key><string>Clipo</string>
    <key>CFBundleIconFile</key><string>Clipo.icns</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>${version%%-*}</string>
    <key>LSMinimumSystemVersion</key><string>13.0</string>
    <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST

plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ln -s /Applications "$work/image/Applications"
dmg="$output/Clipo-${version}-macos-arm64.dmg"
hdiutil create -ov -volname Clipo -srcfolder "$work/image" -fs HFS+ -format UDZO "$dmg"
hdiutil verify "$dmg"
