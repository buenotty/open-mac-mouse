#!/bin/sh
# Builds dist/FreeMouseFix-<version>-<arch>.dmg for local testing (ad-hoc signed, not notarized).
set -eu
cd "$(dirname "$0")"

name="Open Mac Mouse"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
dmg="dist/OpenMacMouse-$version-$(uname -m).dmg"

sips -s format png icon.svg --out icon.png >/dev/null
# Keep the builder's home folder out of the published binary.
RUSTFLAGS="--remap-path-prefix=$HOME=/build" cargo build --release

rm -rf dist/dmg dist/icon.iconset
app="dist/dmg/$name.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" dist/icon.iconset
cp target/release/open_mac_mouse "$app/Contents/MacOS/"
swiftc -O -swift-version 5 -parse-as-library -target "$(uname -m)-apple-macos14.0" \
    -file-prefix-map "$PWD=." settings/Settings.swift -o "$app/Contents/MacOS/OpenMacMouseSettings"
for size in 16 32 128 256 512; do
    sips -z $size $size icon.png --out "dist/icon.iconset/icon_${size}x$size.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) icon.png --out "dist/icon.iconset/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns dist/icon.iconset -o "$app/Contents/Resources/icon.icns"
cp THIRD_PARTY_NOTICES.md "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>$name</string>
    <key>CFBundleIdentifier</key><string>local.buenotty.openmacmouse</string>
    <key>CFBundleExecutable</key><string>open_mac_mouse</string>
    <key>CFBundleIconFile</key><string>icon</string>
    <key>LSUIElement</key><true/>
    <key>LSAppNapIsDisabled</key><true/>
    <key>LSMinimumSystemVersion</key><string>14.0</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
# A fixed identity keeps the Accessibility permission across updates and lets the app update itself.
identity="Open Mac Mouse Signing"
security find-identity -p codesigning | grep -q "$identity" || identity="-"
# Hardened runtime: no library injection into a process that holds Accessibility access.
codesign --force --options runtime --sign "$identity" "$app/Contents/MacOS/OpenMacMouseSettings"
codesign --force --options runtime --sign "$identity" "$app"
codesign --verify --strict "$app"

ln -s /Applications dist/dmg/Applications
hdiutil create -volname "$name" -srcfolder dist/dmg -ov -format UDZO "$dmg"
hdiutil verify "$dmg"
echo "$dmg"
