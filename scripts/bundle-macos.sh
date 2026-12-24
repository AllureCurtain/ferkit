#!/usr/bin/env bash
set -euo pipefail

# Packages a native Retina macOS `FerKit.app` bundle containing both
# `ferkit-gui` (GPUI desktop app) and `ferkit` (CLI & MCP engine).
#
# Environment variables:
#   FERKIT_CODESIGN_IDENTITY  Developer ID identity (default "-" = ad-hoc signing)
#   FERKIT_SKIP_CODESIGN      Set to 1 to skip codesign entirely
#   FERKIT_UNIVERSAL          "1" forces Universal Binary (arm64 + x86_64); "0" disables;
#                             default "auto" builds Universal when both Rust targets are installed
#   FERKIT_SKIP_DMG           Set to 1 to skip DMG creation
#   FERKIT_NOTARY_PROFILE     notarytool keychain profile name; when set, submits the DMG for
#                             Apple notarization and staples the ticket (requires Developer ID signing)
#   FERKIT_NOTARY_KEYCHAIN    Optional keychain path storing FERKIT_NOTARY_PROFILE credentials

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

APP_NAME="FerKit"
BUNDLE_DIR="$ROOT_DIR/dist/${APP_NAME}.app"
CONTENTS_DIR="$BUNDLE_DIR/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"
DIST_DIR="$ROOT_DIR/dist"
VERSION="$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)"
CODESIGN_IDENTITY="${FERKIT_CODESIGN_IDENTITY:--}"
ICON_SRC="$ROOT_DIR/assets/icons/icon.icns"

mkdir -p "$DIST_DIR" "$MACOS_DIR" "$RESOURCES_DIR"

BUILD_MODE="${FERKIT_UNIVERSAL:-auto}"
HAS_ARM64=0
HAS_X86_64=0
if command -v rustup >/dev/null 2>&1; then
    installed_targets="$(rustup target list --installed 2>/dev/null || true)"
    if grep -q '^aarch64-apple-darwin$' <<<"$installed_targets"; then
        HAS_ARM64=1
    fi
    if grep -q '^x86_64-apple-darwin$' <<<"$installed_targets"; then
        HAS_X86_64=1
    fi
fi

build_universal=0
if [[ "$BUILD_MODE" != "0" && "$HAS_ARM64" == "1" && "$HAS_X86_64" == "1" ]] && command -v lipo >/dev/null 2>&1; then
    build_universal=1
fi
if [[ "$BUILD_MODE" == "1" && "$build_universal" != "1" ]]; then
    echo "error: FERKIT_UNIVERSAL=1 requires both aarch64-apple-darwin and x86_64-apple-darwin targets (install via: rustup target add aarch64-apple-darwin x86_64-apple-darwin)" >&2
    exit 1
fi

export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-13.0}"

if [[ "$build_universal" == "1" ]]; then
    echo "==> Building Universal release binaries (aarch64-apple-darwin + x86_64-apple-darwin)..."
    cargo build --locked --release --target aarch64-apple-darwin -p ferkit-gpui -p ferkit-cli
    cargo build --locked --release --target x86_64-apple-darwin -p ferkit-gpui -p ferkit-cli
    for bin in ferkit-gui ferkit; do
        lipo -create \
            "$ROOT_DIR/target/aarch64-apple-darwin/release/$bin" \
            "$ROOT_DIR/target/x86_64-apple-darwin/release/$bin" \
            -output "$DIST_DIR/$bin.universal"
    done
    GUI_SRC="$DIST_DIR/ferkit-gui.universal"
    CLI_SRC="$DIST_DIR/ferkit.universal"
else
    echo "==> Building release binaries for host architecture (LTO enabled, unsafe_code forbidden)..."
    cargo build --locked --release -p ferkit-gpui -p ferkit-cli
    GUI_SRC="$ROOT_DIR/target/release/ferkit-gui"
    CLI_SRC="$ROOT_DIR/target/release/ferkit"
fi

echo "==> Assembling ${BUNDLE_DIR} (v${VERSION})..."
rm -rf "$BUNDLE_DIR"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

cp "$GUI_SRC" "$MACOS_DIR/ferkit-gui"
cp "$CLI_SRC" "$MACOS_DIR/ferkit"
chmod +x "$MACOS_DIR/ferkit-gui" "$MACOS_DIR/ferkit"
rm -f "$DIST_DIR/ferkit-gui.universal" "$DIST_DIR/ferkit.universal"

if [[ -f "$ICON_SRC" ]]; then
    cp "$ICON_SRC" "$RESOURCES_DIR/AppIcon.icns"
else
    echo "warning: icon not found at $ICON_SRC; run python3 scripts/gen-icons.py" >&2
fi

for doc in THIRD_PARTY_NOTICES.md LICENSE-MIT LICENSE-APACHE; do
    if [[ -f "$ROOT_DIR/$doc" ]]; then
        cp "$ROOT_DIR/$doc" "$RESOURCES_DIR/$doc"
    fi
done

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
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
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
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.developer-tools</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Text &amp; Data Documents</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.plain-text</string>
                <string>public.json</string>
                <string>net.daringfireball.markdown</string>
            </array>
        </dict>
    </array>
</dict>
</plist>
PLIST

if command -v codesign >/dev/null 2>&1 && [[ "${FERKIT_SKIP_CODESIGN:-0}" != "1" ]]; then
    echo "==> Signing bundle with identity '${CODESIGN_IDENTITY}'..."
    sign_args=(--force --sign "$CODESIGN_IDENTITY")
    if [[ "$CODESIGN_IDENTITY" != "-" ]]; then
        sign_args+=(--options runtime --timestamp)
    fi
    for component in "$MACOS_DIR/ferkit" "$MACOS_DIR/ferkit-gui" "$BUNDLE_DIR"; do
        codesign "${sign_args[@]}" "$component"
    done
    codesign --verify --deep --strict "$BUNDLE_DIR"
fi

DMG_PATH="$DIST_DIR/${APP_NAME}-${VERSION}.dmg"
if [[ "${FERKIT_SKIP_DMG:-0}" != "1" && "$(uname -s)" == "Darwin" ]]; then
    echo "==> Creating ${DMG_PATH}..."
    rm -f "$DMG_PATH"
    STAGING_DIR="$DIST_DIR/dmg-staging"
    rm -rf "$STAGING_DIR"
    mkdir -p "$STAGING_DIR"
    cp -R "$BUNDLE_DIR" "$STAGING_DIR/"
    if command -v create-dmg >/dev/null 2>&1; then
        create-dmg \
            --volname "$APP_NAME" \
            --volicon "$RESOURCES_DIR/AppIcon.icns" \
            --window-pos 200 120 \
            --window-size 600 400 \
            --icon-size 128 \
            --icon "${APP_NAME}.app" 150 190 \
            --hide-extension "${APP_NAME}.app" \
            --app-drop-link 450 190 \
            "$DMG_PATH" \
            "$STAGING_DIR" || rm -f "$DMG_PATH"
    fi
    if [[ ! -f "$DMG_PATH" ]]; then
        ln -s /Applications "$STAGING_DIR/Applications"
        hdiutil create -volname "$APP_NAME" -srcfolder "$STAGING_DIR" -ov -format UDZO "$DMG_PATH"
    fi
    rm -rf "$STAGING_DIR"
    hdiutil verify "$DMG_PATH"

    if [[ -n "${FERKIT_NOTARY_PROFILE:-}" ]]; then
        if [[ "$CODESIGN_IDENTITY" == "-" ]]; then
            echo "error: FERKIT_NOTARY_PROFILE requires a Developer ID codesign identity (FERKIT_CODESIGN_IDENTITY)" >&2
            exit 1
        fi
        echo "==> Submitting ${DMG_PATH} for Apple notarization (profile: ${FERKIT_NOTARY_PROFILE})..."
        notary_args=(submit "$DMG_PATH" --keychain-profile "$FERKIT_NOTARY_PROFILE" --wait)
        if [[ -n "${FERKIT_NOTARY_KEYCHAIN:-}" ]]; then
            notary_args+=(--keychain "$FERKIT_NOTARY_KEYCHAIN")
        fi
        xcrun notarytool "${notary_args[@]}"
        echo "==> Stapling notarization ticket..."
        xcrun stapler staple "$DMG_PATH"
        xcrun stapler validate "$DMG_PATH"
    fi
fi

echo "==> Done!"
echo "    Launch with:  open \"$BUNDLE_DIR\""
echo "    CLI & MCP binary also bundled at: \"$MACOS_DIR/ferkit\""
if [[ -f "$DMG_PATH" ]]; then
    echo "    DMG: \"$DMG_PATH\""
fi
