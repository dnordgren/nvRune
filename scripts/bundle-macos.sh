#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_NAME="nvRune"
BIN_NAME="nvrune"
DIST_DIR="$ROOT_DIR/dist"
APP_BUNDLE="$DIST_DIR/$APP_NAME.app"
ICONSET_DIR="$DIST_DIR/AppIcon.iconset"
BASE_PNG="$DIST_DIR/AppIcon-1024.png"

echo "==> Generating macOS AppIcon.icns..."
rm -rf "$APP_BUNDLE" "$ICONSET_DIR" "$BASE_PNG"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

swift -module-cache-path /tmp/swift-module-cache "$ROOT_DIR/scripts/generate-icon.swift" "$ROOT_DIR/macos/AppIcon.icns"
cp "$ROOT_DIR/macos/AppIcon.icns" "$APP_BUNDLE/Contents/Resources/AppIcon.icns"

echo "==> Building $BIN_NAME (release)..."
cargo build --release --manifest-path "$ROOT_DIR/Cargo.toml"

echo "==> Assembling $APP_BUNDLE..."
cp "$ROOT_DIR/macos/Info.plist" "$APP_BUNDLE/Contents/Info.plist"
cp "$ROOT_DIR/target/release/$BIN_NAME" "$APP_BUNDLE/Contents/MacOS/$BIN_NAME"
chmod +x "$APP_BUNDLE/Contents/MacOS/$BIN_NAME"

# Strip local debug symbols for a leaner app binary.
strip -x "$APP_BUNDLE/Contents/MacOS/$BIN_NAME" || true

echo "==> Ad-hoc code signing $APP_BUNDLE..."
codesign --force --deep --sign - "$APP_BUNDLE"
touch "$APP_BUNDLE"

echo "==> Done! App bundle created at:"
echo "    $APP_BUNDLE"
echo ""
echo "Launch with:  open \"$APP_BUNDLE\""
echo "Install with: cp -R \"$APP_BUNDLE\" /Applications/"
