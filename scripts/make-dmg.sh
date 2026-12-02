#!/bin/bash
# Build the install disk image for nu-shell: an Apple silicon app bundle in a
# .dmg, with an Applications shortcut and the install window's artwork.
#
#   scripts/make-dmg.sh      # writes target/release-dist/nu-shell-<version>-arm64.dmg
#
# By default the app is ad-hoc signed and the image is not notarized, so macOS
# asks once on first launch. For a public release, set both:
#
#   DEVELOPER_ID="Developer ID Application: Name (TEAMID)"   # signs app and image
#   NOTARY_PROFILE=nu-shell                                   # a notarytool keychain profile
#
# The profile is created once with `xcrun notarytool store-credentials`.
# README → Install has the steps.
set -euo pipefail

cd "$(dirname "$0")/.."
if [ -n "${NOTARY_PROFILE:-}" ] && [ -z "${DEVELOPER_ID:-}" ]; then
  echo "NOTARY_PROFILE needs DEVELOPER_ID: Apple only notarizes Developer ID signed software." >&2
  exit 1
fi
if [ "$(uname -m)" != arm64 ]; then
  echo "Build on an Apple silicon Mac: this produces an arm64-only image." >&2
  exit 1
fi

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
DIST="target/release-dist"
DMG="$DIST/nu-shell-$VERSION-arm64.dmg"
mkdir -p "$DIST"

cargo build --release
if [ "$(lipo -archs target/release/nu-shell)" != arm64 ]; then
  echo "target/release/nu-shell is not arm64 only." >&2
  exit 1
fi

# The window artwork only needs redrawing when the drawing changes. Both sizes
# go in one TIFF, so Finder picks the sharp one on Retina screens.
if [ ! -f assets/dmg-background.tiff ] || [ scripts/make-dmg-background.swift -nt assets/dmg-background.tiff ]; then
  echo "Drawing the install window…"
  tmp="$(mktemp -d)"
  swift scripts/make-dmg-background.swift "$tmp"
  tiffutil -cathidpicheck "$tmp/background.png" "$tmp/background@2x.png" -out assets/dmg-background.tiff
  rm -rf "$tmp"
fi

# dmgbuild writes the disk image without opening Finder, so it runs headless.
if [ ! -x target/dmg-venv/bin/dmgbuild ]; then
  echo "Installing dmgbuild into target/dmg-venv…"
  python3 -m venv target/dmg-venv
  target/dmg-venv/bin/pip install -q dmgbuild
fi

scripts/bundle-app.sh "$DIST/nu-shell.app"

rm -f "$DMG"
target/dmg-venv/bin/dmgbuild \
  -s scripts/dmg-settings.py \
  -D app="$PWD/$DIST/nu-shell.app" \
  -D background="$PWD/assets/dmg-background.tiff" \
  -D icon="$PWD/assets/AppIcon.icns" \
  "nu-shell" "$DMG"

hdiutil verify "$DMG" >/dev/null

if [ -n "${DEVELOPER_ID:-}" ]; then
  codesign --force --timestamp --sign "$DEVELOPER_ID" "$DMG"
  codesign --verify --verbose=2 "$DMG" >/dev/null 2>&1
fi
if [ -n "${NOTARY_PROFILE:-}" ]; then
  echo "Notarizing (Apple usually answers in a few minutes)…"
  xcrun notarytool submit "$DMG" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$DMG"
  xcrun stapler validate "$DMG"
  # The app inside has to pass Gatekeeper's assessment too.
  mkdir -p "$DIST/mnt"
  hdiutil attach -nobrowse -readonly -mountpoint "$DIST/mnt" "$DMG" >/dev/null
  spctl --assess --type execute --verbose=2 "$DIST/mnt/nu-shell.app"
  hdiutil detach "$DIST/mnt" >/dev/null
fi

echo "Built $DMG"
shasum -a 256 "$DMG"
