#!/bin/bash
# Assemble Huckit.app from target/release/huckit, with an ad-hoc signature.
#
#   scripts/bundle-app.sh [BUNDLE]     # BUNDLE defaults to target/Huckit.app
#
# Run `cargo build --release` first. The icon must already be in assets/.
set -euo pipefail

cd "$(dirname "$0")/.."
BUNDLE="${1:-target/Huckit.app}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# macOS wants the bundle's short version to be numbers only; the full
# string (with any -beta.N) goes in CFBundleVersion.
SHORT="${VERSION%%-*}"

rm -rf "$BUNDLE"
mkdir -p "$BUNDLE/Contents/MacOS" "$BUNDLE/Contents/Resources"
cp target/release/huckit "$BUNDLE/Contents/MacOS/huckit"
cp assets/AppIcon.icns "$BUNDLE/Contents/Resources/AppIcon.icns"
cat > "$BUNDLE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Huckit</string>
  <key>CFBundleDisplayName</key><string>Huckit</string>
  <key>CFBundleIdentifier</key><string>com.wayjake.huckit</string>
  <key>CFBundleExecutable</key><string>huckit</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${SHORT}</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Programs you run in Huckit, such as Claude Code's voice mode, can use the microphone.</string>
</dict>
</plist>
PLIST

# macOS asks the user about the microphone on behalf of the app that owns the
# process, so a program in a tab (Claude Code's voice mode) needs Huckit to
# carry NSMicrophoneUsageDescription above; without it access is refused with
# no prompt. The hardened runtime also needs the audio-input entitlement.
#
# With DEVELOPER_ID set, sign with that Developer ID Application identity and
# the hardened runtime, which notarization requires. Otherwise use an ad-hoc
# signature so macOS runs a locally built bundle without complaint.
if [ -n "${DEVELOPER_ID:-}" ]; then
  codesign --force --options runtime --timestamp --entitlements scripts/huckit.entitlements \
    --sign "$DEVELOPER_ID" "$BUNDLE"
  codesign --verify --strict --verbose=2 "$BUNDLE" >/dev/null 2>&1
  echo "Signed $BUNDLE with $DEVELOPER_ID"
else
  codesign --force --sign - "$BUNDLE" >/dev/null
fi
echo "Bundled $BUNDLE ($VERSION)"
