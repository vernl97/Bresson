#!/usr/bin/env bash
# Builds NLP Studio.app (SwiftUI + Metal, over the Rust FFI staticlib) and
# wraps it in a drag-to-Applications DMG.
#
#   packaging/make_dmg.sh                 # DMG in dist/ (ad-hoc or Developer ID signed)
#
# The Xcode project runs scripts/build-rust-ffi.sh as a build phase, so this
# builds the Rust staticlib and the SwiftUI app together. The app icon comes
# from assets/icon.icon (an Icon Composer document). When Xcode's actool is
# available the script regenerates the .icns (and the Liquid Glass Assets.car)
# from it; otherwise it falls back to the committed packaging/AppIcon.icns.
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
XCODE_PROJECT="$ROOT/macos/NLPStudio.xcodeproj"
SCHEME="NLPStudio"
BUNDLE_ID="com.vernl97.nlpstudio.swiftui"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
ARCH="$(uname -m)"
DIST="$ROOT/dist"
STAGE="$DIST/stage"
APP="$STAGE/$APP_NAME.app"
DMG="$DIST/NLPStudio-$VERSION-$ARCH.dmg"
BUILD="$ROOT/target/xcode-dmg"
BUILT_APP="$BUILD/Build/Products/Release/NLPStudio.app"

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

echo "==> Building macOS app ($VERSION, $ARCH)"
# CODE_SIGNING_ALLOWED=NO keeps Xcode's automatic signing out of the way;
# the finished bundle is signed explicitly below. ONLY_ACTIVE_ARCH/ARCHS
# keep the Release link to the host architecture: the Rust staticlib is
# host-only, so a universal build would try to link a missing slice.
BUILD_LOG="$ROOT/target/xcode-build.log"
if ! xcodebuild -project "$XCODE_PROJECT" -scheme "$SCHEME" \
    -configuration Release -derivedDataPath "$BUILD" \
    -destination "platform=macOS,arch=$ARCH" \
    ONLY_ACTIVE_ARCH=YES ARCHS="$ARCH" \
    CODE_SIGNING_ALLOWED=NO build >"$BUILD_LOG" 2>&1; then
    echo "xcodebuild failed; see $BUILD_LOG" >&2
    grep -E "error:|BUILD FAILED|failing" "$BUILD_LOG" | head -20 >&2
    exit 1
fi
[[ -d "$BUILT_APP" ]] || {
    echo "missing Xcode product: $BUILT_APP" >&2
    exit 1
}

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
mkdir -p "$STAGE"
ditto "$BUILT_APP" "$APP"

cp "$ICNS" "$APP/Contents/Resources/AppIcon.icns"
if [[ -n "$CAR" ]]; then
    cp "$CAR" "$APP/Contents/Resources/Assets.car"
    /usr/libexec/PlistBuddy -c "Add :CFBundleIconName string icon" \
        "$APP/Contents/Info.plist" >/dev/null 2>&1 \
        || /usr/libexec/PlistBuddy -c "Set :CFBundleIconName icon" \
            "$APP/Contents/Info.plist"
fi
/usr/libexec/PlistBuddy -c "Add :CFBundleIconFile string AppIcon" \
    "$APP/Contents/Info.plist" >/dev/null 2>&1 \
    || /usr/libexec/PlistBuddy -c "Set :CFBundleIconFile AppIcon" \
        "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $VERSION" \
    "$APP/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Set :CFBundleVersion $VERSION" \
    "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist" >/dev/null

echo "==> Code signing ($BUNDLE_ID)"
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
MIN_MACOS="$(/usr/libexec/PlistBuddy -c 'Print :LSMinimumSystemVersion' \
    "$APP/Contents/Info.plist" 2>/dev/null || echo 26.0)"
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

Requires macOS $MIN_MACOS or later on Apple silicon.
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
