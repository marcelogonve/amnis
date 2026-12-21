#!/bin/sh
# Builds Amnis.app, a macOS application bundle, from a release build.
#
# The bundle is signed ad hoc, which is enough to run it on the machine that
# built it. Distributing it to other people needs a Developer ID signature.
set -eu

cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
app=target/release/bundle/Amnis.app
icon=crates/amnis/assets/icon/icon-1024.png

cargo build --release -p amnis

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/amnis "$app/Contents/MacOS/amnis"

iconset=$(mktemp -d)/Amnis.iconset
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
    double=$((size * 2))
    sips -z "$size" "$size" "$icon" --out "$iconset/icon_${size}x${size}.png" >/dev/null
    sips -z "$double" "$double" "$icon" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Amnis.icns"

cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Amnis</string>
    <key>CFBundleDisplayName</key>
    <string>Amnis</string>
    <key>CFBundleIdentifier</key>
    <string>io.github.marcelogonve.amnis</string>
    <key>CFBundleExecutable</key>
    <string>amnis</string>
    <key>CFBundleIconFile</key>
    <string>Amnis</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.utilities</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSLocalNetworkUsageDescription</key>
    <string>Amnis looks for peers and for your router on the local network.</string>
</dict>
</plist>
PLIST

codesign --force --sign - "$app" >/dev/null 2>&1

echo "Built $app"
