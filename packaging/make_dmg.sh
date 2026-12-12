#!/usr/bin/env bash
# Builds NLP Studio.app and wraps it in a drag-to-Applications DMG.
#
#   packaging/make_dmg.sh                 # DMG in dist/ (ad-hoc or Developer ID signed)
#
# The app icon comes from assets/icon.icon (an Icon Composer document). When
# Xcode's actool is available the script regenerates the .icns (and the
# Liquid Glass Assets.car) from it; otherwise it falls back to the committed
# packaging/AppIcon.icns.
#
# Optional environment:
#   SIGN_IDENTITY="Developer ID Application: Name (TEAMID)"   sign with hardened runtime
#                                     (default: the sole Developer ID Application identity
#                                     in the keychain, if there is one; else ad-hoc)
#   NOTARY_PROFILE="profile"          notarize + staple (needs SIGN_IDENTITY; profile made with
#                                     `xcrun notarytool store-credentials`)
#   GH_RELEASE=1                      publish a GitHub release with the DMG (default: off;
#                                     needs `gh`, a clean tree and a branch)
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT="$PWD"

APP_NAME="NLP Studio"
BIN_NAME="nlp_studio"
BUNDLE_ID="com.vernl97.nlpstudio"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ARCH="$(uname -m)"
DIST="$ROOT/dist"
STAGE="$DIST/stage"
APP="$STAGE/$APP_NAME.app"
DMG="$DIST/NLPStudio-$VERSION-$ARCH.dmg"

# SIGN_IDENTITY (explicit) wins. Otherwise fall back to the keychain's sole
# Developer ID Application identity, if there is exactly one (bash 3.2 safe).
if [[ -z "${SIGN_IDENTITY:-}" ]]; then
    _dev_id="$(security find-identity -v -p codesigning 2>/dev/null \
        | sed -n 's/.*"\(Developer ID Application: .*\)".*/\1/p')"
    if [[ -n "$_dev_id" && "$_dev_id" != *$'\n'* ]]; then
        SIGN_IDENTITY="$_dev_id"
    fi
    unset _dev_id
fi

echo "==> Building release binary ($VERSION, $ARCH)"
cargo build --release
BIN="$ROOT/target/release/$BIN_NAME"

echo "==> App icon"
ICNS="$ROOT/packaging/AppIcon.icns"
CAR=""
ICON_SRC="$ROOT/assets/icon.icon"
if [[ -d "$ICON_SRC" ]] && xcrun --find actool >/dev/null 2>&1; then
    ICON_BUILD="$ROOT/target/icon-build"
    rm -rf "$ICON_BUILD" && mkdir -p "$ICON_BUILD"
    if xcrun actool --compile "$ICON_BUILD" --platform macosx \
        --minimum-deployment-target 26.0 --app-icon icon \
        --output-partial-info-plist "$ICON_BUILD/partial.plist" \
        "$ICON_SRC" >/dev/null 2>&1 && [[ -f "$ICON_BUILD/icon.icns" ]]; then
        ICNS="$ICON_BUILD/icon.icns"
        [[ -f "$ICON_BUILD/Assets.car" ]] && CAR="$ICON_BUILD/Assets.car"
    else
        echo "    actool could not read $ICON_SRC; using packaging/AppIcon.icns"
    fi
fi
[[ -f "$ICNS" ]] || { echo "missing app icon: packaging/AppIcon.icns" >&2; exit 1; }

echo "==> Assembling $APP_NAME.app"
rm -rf "$DIST"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/$BIN_NAME"
cp "$ICNS" "$APP/Contents/Resources/AppIcon.icns"
if [[ -n "$CAR" ]]; then
    cp "$CAR" "$APP/Contents/Resources/Assets.car"
fi
printf 'APPL????' > "$APP/Contents/PkgInfo"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleName</key><string>$APP_NAME</string>
    <key>CFBundleDisplayName</key><string>$APP_NAME</string>
    <key>CFBundleExecutable</key><string>$BIN_NAME</string>
    <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundleIconName</key><string>icon</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.photography</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSPrincipalClass</key><string>NSApplication</string>
    <key>NSHumanReadableCopyright</key><string>NLP Studio</string>
</dict>
</plist>
PLIST
plutil -lint "$APP/Contents/Info.plist" >/dev/null

echo "==> Code signing"
if [[ -n "${SIGN_IDENTITY:-}" ]]; then
    echo "    identity: $SIGN_IDENTITY"
    codesign --force --deep --options runtime --timestamp \
        --sign "$SIGN_IDENTITY" "$APP"
else
    # Ad-hoc signature: enough to launch on this Mac and for the bundle to be valid.
    # Recipients will need to right-click > Open the first time (see the note in the DMG).
    codesign --force --deep --sign - "$APP"
fi
codesign --verify --deep --strict "$APP"

echo "==> Creating DMG"
ln -s /Applications "$STAGE/Applications"
cat > "$STAGE/Read Me First.txt" <<TXT
$APP_NAME $VERSION

1. Drag "$APP_NAME" onto the Applications folder.
2. Open it from Applications. If macOS says it cannot be verified,
   right-click the app, choose Open, then click Open again.
   (Only needed once. Builds signed with a Developer ID and notarized
   do not show this prompt.)

Open a folder of scans, or a single scan, by dropping it on the window
or passing it on the command line:
   open -a "$APP_NAME" --args /path/to/scans

Requires macOS 11 or later on Apple silicon.
TXT
hdiutil create -quiet -volname "$APP_NAME $VERSION" -srcfolder "$STAGE" \
    -fs HFS+ -format UDZO -imagekey zlib-level=9 "$DMG"

if [[ -n "${SIGN_IDENTITY:-}" ]]; then
    codesign --force --timestamp --sign "$SIGN_IDENTITY" "$DMG"
fi

if [[ -n "${NOTARY_PROFILE:-}" ]]; then
    if [[ -z "${SIGN_IDENTITY:-}" ]]; then
        echo "NOTARY_PROFILE needs SIGN_IDENTITY" >&2; exit 1
    fi
    echo "==> Notarizing (this can take several minutes)"
    xcrun notarytool submit "$DMG" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$DMG"
fi

rm -rf "$STAGE"
hdiutil verify -quiet "$DMG"
echo "==> Done: $DMG"
shasum -a 256 "$DMG"

# ---- Publish to GitHub Releases (default off; set GH_RELEASE=1) ----
if [[ "${GH_RELEASE:-0}" == "1" ]]; then
    TAG="v$VERSION"
    echo "==> Publishing GitHub release $TAG"
    if ! command -v gh >/dev/null 2>&1; then
        echo "    skipped: gh CLI not found" >&2
    elif [[ -n "$(git status --porcelain)" ]]; then
        echo "    skipped: working tree dirty — commit first so the tag matches the DMG" >&2
    elif gh release view "$TAG" >/dev/null 2>&1; then
        echo "    release exists — replacing DMG asset"
        gh release upload "$TAG" "$DMG" --clobber
    elif git rev-parse -q --verify "refs/tags/$TAG" >/dev/null 2>&1; then
        gh release create "$TAG" "$DMG" --title "$APP_NAME $VERSION" --generate-notes
    elif [[ -z "$(git branch --show-current)" ]]; then
        echo "    skipped: detached HEAD (tagging needs a branch)" >&2
    else
        git tag -a "$TAG" -m "$APP_NAME $VERSION"
        git push origin "$(git branch --show-current)" "$TAG"
        gh release create "$TAG" "$DMG" --title "$APP_NAME $VERSION" --generate-notes
    fi
fi
