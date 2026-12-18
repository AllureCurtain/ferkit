#!/usr/bin/env bash
set -euo pipefail

# Packages a native Retina macOS `FerKit.app` bundle containing both
# `ferkit-gui` (GPUI desktop app) and `ferkit` (CLI & MCP engine).

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

APP_NAME="FerKit"
BUNDLE_DIR="$ROOT_DIR/dist/${APP_NAME}.app"
CONTENTS_DIR="$BUNDLE_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"
VERSION="$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)"
CODESIGN_IDENTITY="${FERKIT_CODESIGN_IDENTITY:--}"

echo "==> Building release binaries (LTO enabled, unsafe_code forbidden)..."
cargo build --release -p ferkit-gpui -p ferkit-cli

echo "==> Assembling ${BUNDLE_DIR} (v${VERSION})..."
rm -rf "$BUNDLE_DIR"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

cp "$ROOT_DIR/target/release/ferkit-gui" "$MACOS_DIR/ferkit-gui"
cp "$ROOT_DIR/target/release/ferkit" "$MACOS_DIR/ferkit"
chmod +x "$MACOS_DIR/ferkit-gui" "$MACOS_DIR/ferkit"

cat > "$CONTENTS_DIR/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>FerKit</string>
    <key>CFBundleExecutable</key>
    <string>ferkit-gui</string>
    <key>CFBundleIdentifier</key>
    <string>dev.ferkit.app</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>FerKit</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
</dict>
</plist>
PLIST

if command -v codesign >/dev/null 2>&1 && [[ "${FERKIT_SKIP_CODESIGN:-0}" != "1" ]]; then
    echo "==> Signing bundle with identity '${CODESIGN_IDENTITY}'..."
    codesign --force --deep --sign "$CODESIGN_IDENTITY" "$BUNDLE_DIR"
fi

echo "==> Done! Launch with:"
echo "    open \"$BUNDLE_DIR\""
echo "    CLI & MCP binary also bundled at: \"$MACOS_DIR/ferkit\""
