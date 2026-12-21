#!/bin/sh
# Builds Amnis.app, a macOS application bundle, from a release build.
#
#   ./scripts/bundle-macos.sh              for the machine it runs on
#   ./scripts/bundle-macos.sh --universal  for both Apple silicon and Intel
#
# The universal build needs both Rust targets:
#
#   rustup target add aarch64-apple-darwin x86_64-apple-darwin
#
# The bundle is signed ad hoc. That is enough to run it on the machine that
# built it. Anywhere else macOS asks for confirmation before opening it,
# because the signature is not tied to an Apple Developer ID.
set -eu

cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
icon=crates/amnis/assets/icon/icon-1024.png

case "${1:-}" in
"")
    cargo build --release --locked -p amnis
    out=target/release
    ;;
--universal)
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --release --locked -p amnis --target "$target"
    done
    out=target/universal-apple-darwin/release
    mkdir -p "$out"
    lipo -create -output "$out/amnis" \
        target/aarch64-apple-darwin/release/amnis \
        target/x86_64-apple-darwin/release/amnis
    ;;
*)
    echo "usage: $0 [--universal]" >&2
    exit 2
    ;;
esac

app=$out/bundle/Amnis.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$out/amnis" "$app/Contents/MacOS/amnis"

# The licenses travel inside the bundle. The full list of third-party
# licenses is only there when scripts/third-party-licenses.sh has been run.
mkdir -p "$app/Contents/Resources/licenses"
cp LICENSE-MIT LICENSE-APACHE THIRD-PARTY.md \
    crates/amnis/assets/fonts/Inter-LICENSE.txt "$app/Contents/Resources/licenses/"
if [ -f THIRD-PARTY-LICENSES.txt ]; then
    cp THIRD-PARTY-LICENSES.txt "$app/Contents/Resources/licenses/"
fi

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
