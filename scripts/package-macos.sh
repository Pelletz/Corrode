#!/usr/bin/env bash
# Builds Corrode.app and Corrode-<version>.dmg in dist/. macOS only.
#
#   scripts/package-macos.sh
#
# The app runs on Apple Silicon and Intel Macs (a "universal" binary) with
# macOS 11 or newer. It is not signed with an Apple Developer ID, only
# ad-hoc, which Apple Silicon needs to run it at all.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ "$(uname)" != "Darwin" ]]; then
    echo "This script builds the Mac app and needs macOS." >&2
    exit 1
fi

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
APP=dist/Corrode.app
DMG=dist/Corrode-$VERSION.dmg
TARGETS=(aarch64-apple-darwin x86_64-apple-darwin)
export MACOSX_DEPLOYMENT_TARGET=11.0

echo "==> Corrode $VERSION"
rustup target add "${TARGETS[@]}" >/dev/null

for target in "${TARGETS[@]}"; do
    echo "==> Building for $target"
    cargo build --release --locked -p corrode --target "$target"
done

echo "==> Putting $APP together"
rm -rf "$APP" "$DMG"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/Corrode" \
    "target/aarch64-apple-darwin/release/corrode" \
    "target/x86_64-apple-darwin/release/corrode"
sed "s/@VERSION@/$VERSION/g" packaging/macos/Info.plist > "$APP/Contents/Info.plist"
cp packaging/macos/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
plutil -lint "$APP/Contents/Info.plist" >/dev/null

echo "==> Signing ad-hoc"
codesign --force --sign - --timestamp=none "$APP"
codesign --verify --strict "$APP"

echo "==> Making $DMG"
STAGE=$(mktemp -d)
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "Corrode" -srcfolder "$STAGE" -ov -format UDZO "$DMG"
rm -rf "$STAGE"

echo "==> Done"
lipo -archs "$APP/Contents/MacOS/Corrode"
ls -lh "$DMG"
