#!/usr/bin/env bash
# Builds a universal (Apple Silicon + Intel) Soundwave.app and a drag-to-install DMG in dist/.
#
# Optional environment:
#   BUNDLE_ID        bundle identifier (default: dev.soundwave.player) — use a domain you own
#   SIGN_IDENTITY    "Developer ID Application: …" to sign for distribution (default: ad-hoc)
#   NOTARY_PROFILE   notarytool keychain profile; when set, the DMG is notarized and stapled
#                    (create one with: xcrun notarytool store-credentials <name>)
#   ARCHS            space-separated targets (default: "aarch64-apple-darwin x86_64-apple-darwin")
set -euo pipefail

cd "$(dirname "$0")/../.."
ROOT=$(pwd)
NAME=Soundwave
BIN=soundwave
BUNDLE_ID=${BUNDLE_ID:-dev.soundwave.player}
ARCHS=${ARCHS:-"aarch64-apple-darwin x86_64-apple-darwin"}
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
DIST="$ROOT/dist"
APP="$DIST/$NAME.app"
export MACOSX_DEPLOYMENT_TARGET=${MACOSX_DEPLOYMENT_TARGET:-11.0}

# Prefer rustup's toolchain (it can cross-compile to the other architecture).
if command -v rustup >/dev/null; then
    for t in $ARCHS; do rustup target add --toolchain stable "$t" >/dev/null 2>&1; done
    # Call the toolchain's own binaries: another cargo/rustc earlier on PATH (e.g. Homebrew's)
    # would otherwise shadow rustup's and lack the cross-compilation targets.
    SYSROOT=$(rustup run stable rustc --print sysroot)
    export RUSTC="$SYSROOT/bin/rustc"
    CARGO=("$SYSROOT/bin/cargo")
    # Separate build dir: artifacts from two different rustc builds must never mix.
    export CARGO_TARGET_DIR="$ROOT/target/package"
else
    CARGO=(cargo)
fi

TARGET_DIR=${CARGO_TARGET_DIR:-target}
echo "==> Building $NAME $VERSION for: $ARCHS"
BINS=()
for t in $ARCHS; do
    "${CARGO[@]}" build --release --locked --target "$t"
    BINS+=("$TARGET_DIR/$t/release/$BIN")
done

echo "==> Assembling $APP"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
if [ ${#BINS[@]} -gt 1 ]; then
    lipo -create -output "$APP/Contents/MacOS/$BIN" "${BINS[@]}"
else
    cp "${BINS[0]}" "$APP/Contents/MacOS/$BIN"
fi
cp assets/icon.icns "$APP/Contents/Resources/AppIcon.icns"
cp LICENSE "$APP/Contents/Resources/LICENSE"

# Audio document types, so Soundwave shows up in Finder's "Open With" (never as the default).
doc_type() { # name, UTI...
    local name=$1; shift
    printf '    <dict>\n      <key>CFBundleTypeName</key><string>%s</string>\n' "$name"
    printf '      <key>CFBundleTypeRole</key><string>Viewer</string>\n'
    printf '      <key>LSHandlerRank</key><string>Alternate</string>\n'
    printf '      <key>LSItemContentTypes</key>\n      <array>\n'
    for uti in "$@"; do printf '        <string>%s</string>\n' "$uti"; done
    printf '      </array>\n    </dict>\n'
}

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$NAME</string>
  <key>CFBundleDisplayName</key><string>$NAME</string>
  <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
  <key>CFBundleExecutable</key><string>$BIN</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>$MACOSX_DEPLOYMENT_TARGET</string>
  <key>NSHumanReadableCopyright</key><string>Copyright © 2026 Soundwave contributors. MIT License.</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.music</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
  <key>NSAudioCaptureUsageDescription</key><string>Soundwave can visualize the audio other apps play, such as Spotify.</string>
  <key>NSAppleEventsUsageDescription</key><string>Soundwave shows the song Spotify or Music is playing while it visualizes system audio.</string>
  <key>CFBundleDocumentTypes</key>
  <array>
$(doc_type "Audio" public.audio public.mp3 public.mpeg-4-audio com.apple.m4a-audio \
    com.apple.protected-mpeg-4-audio-b public.aac-audio com.microsoft.waveform-audio public.aiff-audio \
    public.aifc-audio org.xiph.flac org.xiph.ogg-audio com.apple.coreaudio-format org.matroska.mka)
$(doc_type "Video" public.mpeg-4 com.apple.m4v-video com.apple.quicktime-movie org.matroska.mkv \
    org.webmproject.webm)
  </array>
</dict>
</plist>
EOF
plutil -lint "$APP/Contents/Info.plist" >/dev/null

echo "==> Signing"
if [ -n "${SIGN_IDENTITY:-}" ]; then
    codesign --force --options runtime --timestamp --entitlements packaging/macos/entitlements.plist --sign "$SIGN_IDENTITY" "$APP"
else
    echo "    (ad-hoc: set SIGN_IDENTITY to a Developer ID for distribution outside this Mac)"
    codesign --force --sign - "$APP"
fi
codesign --verify --strict "$APP"

ARCH_LABEL=$([ ${#BINS[@]} -gt 1 ] && echo universal || echo "${ARCHS%%-*}")
DMG="$DIST/$NAME-$VERSION-macos-$ARCH_LABEL.dmg"
echo "==> Creating $DMG"
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
cp LICENSE "$STAGE/LICENSE.txt"
rm -f "$DMG"
hdiutil create -quiet -volname "$NAME $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG"
if [ -n "${SIGN_IDENTITY:-}" ]; then
    codesign --force --timestamp --sign "$SIGN_IDENTITY" "$DMG"
fi

if [ -n "${NOTARY_PROFILE:-}" ]; then
    echo "==> Notarizing (this can take a few minutes)"
    xcrun notarytool submit "$DMG" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$DMG"
fi

(cd "$DIST" && shasum -a 256 "$(basename "$DMG")") | tee "$DMG.sha256"
echo "==> Done: $DMG"
