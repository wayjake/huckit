#!/bin/bash
# Build nu-shell and install it as /Applications/nu-shell.app.
#
#   scripts/install-app.sh                 # installs to /Applications
#   APP_DIR=~/Applications scripts/install-app.sh
#
# Quit nu-shell before reinstalling; a running copy keeps its old binary.
set -euo pipefail

cd "$(dirname "$0")/.."
APP_DIR="${APP_DIR:-/Applications}"
BUNDLE="target/nu-shell.app"

cargo build --release

# The icon only needs regenerating when the drawing changes.
if [ ! -f assets/AppIcon.icns ] || [ scripts/make-icon.py -nt assets/AppIcon.icns ]; then
  echo "Drawing icon…"
  tmp="$(mktemp -d)"
  python3 scripts/make-icon.py "$tmp/icon.png"
  mkdir -p "$tmp/AppIcon.iconset" assets
  for size in 16 32 128 256 512; do
    sips -z $size $size "$tmp/icon.png" --out "$tmp/AppIcon.iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z $double $double "$tmp/icon.png" --out "$tmp/AppIcon.iconset/icon_${size}x${size}@2x.png" >/dev/null
  done
  iconutil -c icns "$tmp/AppIcon.iconset" -o assets/AppIcon.icns
  rm -rf "$tmp"
fi

scripts/bundle-app.sh "$BUNDLE"

if pgrep -f "$APP_DIR/nu-shell.app/Contents/MacOS/nu-shell" >/dev/null; then
  echo "nu-shell is running from $APP_DIR. Quit it (⌘Q) and run this again." >&2
  exit 1
fi
rm -rf "$APP_DIR/nu-shell.app"
cp -R "$BUNDLE" "$APP_DIR/nu-shell.app"
# Make Finder and the Dock pick up the new icon.
touch "$APP_DIR/nu-shell.app"
echo "Installed $APP_DIR/nu-shell.app"
