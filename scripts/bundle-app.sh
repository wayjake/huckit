#!/bin/bash
# Assemble nu-shell.app from target/release/nu-shell, with an ad-hoc signature.
#
#   scripts/bundle-app.sh [BUNDLE]     # BUNDLE defaults to target/nu-shell.app
#
# Run `cargo build --release` first. The icon must already be in assets/.
set -euo pipefail

cd "$(dirname "$0")/.."
BUNDLE="${1:-target/nu-shell.app}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# macOS wants the bundle's short version to be numbers only; the full
# string (with any -alpha.N) goes in CFBundleVersion.
SHORT="${VERSION%%-*}"

rm -rf "$BUNDLE"
mkdir -p "$BUNDLE/Contents/MacOS" "$BUNDLE/Contents/Resources"
cp target/release/nu-shell "$BUNDLE/Contents/MacOS/nu-shell"
cp assets/AppIcon.icns "$BUNDLE/Contents/Resources/AppIcon.icns"
cat > "$BUNDLE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>nu-shell</string>
  <key>CFBundleDisplayName</key><string>nu-shell</string>
  <key>CFBundleIdentifier</key><string>com.wayjake.nu-shell</string>
  <key>CFBundleExecutable</key><string>nu-shell</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${SHORT}</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST

# With DEVELOPER_ID set, sign with that Developer ID Application identity and
# the hardened runtime, which notarization requires. Otherwise use an ad-hoc
# signature so macOS runs a locally built bundle without complaint.
if [ -n "${DEVELOPER_ID:-}" ]; then
  codesign --force --options runtime --timestamp --sign "$DEVELOPER_ID" "$BUNDLE"
  codesign --verify --strict --verbose=2 "$BUNDLE" >/dev/null 2>&1
  echo "Signed $BUNDLE with $DEVELOPER_ID"
else
  codesign --force --sign - "$BUNDLE" >/dev/null
fi
echo "Bundled $BUNDLE ($VERSION)"
