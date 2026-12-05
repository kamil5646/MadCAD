#!/usr/bin/env bash
# Builds MadCAD.app and a DMG for Apple Silicon from this tree (a SolidCraft fork).
# Unsigned by Apple (ad-hoc signature only), like the earlier MadCAD releases.
#   packaging/madcad/build-mac.sh <version>        -> dist/MadCAD-<version>-mac-arm64.{dmg,zip}
#   packaging/madcad/build-mac.sh <version> biuro  -> dist/biuro/MadCAD-<version>-mac-arm64.{dmg,zip}
# The biuro build has Send to job in MAD-MAG Biuro and updates only from its signed folder on the
# home network (packaging/madcad/biuro-updates), never from the public kamil5646/MadCAD releases.
set -euo pipefail

VERSION="${1:?usage: build-mac.sh <version> [biuro]}"
EDITION="${2:-public}"
FEATURES=()
case "$EDITION" in
  public) ;;
  biuro)
    # The public half of the update signing key (packaging/madcad/biuro-updates/README.md).
    if [[ -z "${MADCAD_BIURO_UPDATE_PUBKEY:-}" && -f "$HOME/.madcad-biuro/klucz.pub" ]]; then
      MADCAD_BIURO_UPDATE_PUBKEY="$(tail -1 "$HOME/.madcad-biuro/klucz.pub")"
    fi
    export MADCAD_BIURO_UPDATE_PUBKEY="${MADCAD_BIURO_UPDATE_PUBKEY:-}"
    [[ -n "$MADCAD_BIURO_UPDATE_PUBKEY" ]] || echo "biuro: no update signing key: this build never checks for updates" >&2
    FEATURES=(--features solidcraft/biuro)
    ;;
  *) echo "edition must be public or biuro" >&2; exit 1 ;;
esac
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
HERE="$ROOT/packaging/madcad"
BUNDLE_ID="pl.kamilkasprzak.madcad8"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
WORK="$TARGET_DIR/madcad-package"
DIST="$ROOT/dist"
[[ "$EDITION" == biuro ]] && DIST="$ROOT/dist/biuro"
APP="$WORK/MadCAD.app"

# Refuse mismatched metadata and accidental Intel builds under an arm64 asset name.
WORKSPACE_VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\([^"]*\)"/\1/p' "$ROOT/Cargo.toml")"
[[ "$VERSION" == "$WORKSPACE_VERSION" ]] || { echo "Version must match Cargo.toml ($WORKSPACE_VERSION)" >&2; exit 1; }
[[ "$(uname -m)" == arm64 ]] || { echo "This package requires an Apple Silicon host" >&2; exit 1; }
export MACOSX_DEPLOYMENT_TARGET=11.0
# A release build (update::release_build): the in-app update check and the usage statistics run.
export SOLIDCRAFT_VERSION="$VERSION"
(cd "$ROOT" && cargo build --locked --release -p solidcraft -p solidcraft-cli ${FEATURES[@]+"${FEATURES[@]}"})

rm -rf "$WORK"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/Licenses" "$DIST"
cp "$TARGET_DIR/release/solidcraft" "$APP/Contents/MacOS/MadCAD"
cp "$TARGET_DIR/release/solidcraft-cli" "$APP/Contents/MacOS/madcad-cli"
cp "$HERE/madcad.icns" "$APP/Contents/Resources/MadCAD.icns"
# SolidCraft is MIT OR Apache-2.0: ship its licences and notices with the app.
cp "$ROOT/LICENSE-APACHE" "$ROOT/LICENSE-MIT" "$ROOT/NOTICE" "$ROOT/ATTRIBUTION.md" "$ROOT/THIRD-PARTY-LICENSES.txt" "$APP/Contents/Resources/Licenses/"

cp "$HERE/LICENSE-MadCAD.txt" "$APP/Contents/Resources/LICENSE.txt"
cp "$ROOT/attribution/pending/madcad-branding.md" "$APP/Contents/Resources/Licenses/MadCAD-branding.md"
cp "$HERE/CONTINUATION-2026-11-01.md" "$APP/Contents/Resources/Licenses/MadCAD-changes.md"

# Info.plist from the upstream template with MadCAD's name, identifier, icon and design type
# (Finder shows .sc files as "Projekt MadCAD"; MadCAD owns them).
sed -e "s/@VERSION@/$VERSION/g" -e "s/@SHORT_VERSION@/${VERSION%%-*}/g" \
    -e "s#<string>SolidCraft</string>#<string>MadCAD</string>#g" \
    -e "s#<string>io.tangencylabs.solidcraft</string>#<string>$BUNDLE_ID</string>#" \
    -e "s#<string>SolidCraft design</string>#<string>Projekt MadCAD</string>#g" \
    -e "s#io.tangencylabs.solidcraft.design#$BUNDLE_ID.design#g" \
    -e "s#<key>SolidCraftVersion</key>#<key>MadCADVersion</key>#" \
    -e "s#application/x-solidcraft#application/x-madcad#g" \
    "$ROOT/assets/platforms/macos/Info.plist.in" >"$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
printf 'APPL????' >"$APP/Contents/PkgInfo"

codesign --force --sign - "$APP/Contents/MacOS/madcad-cli"
codesign --force --sign - --entitlements "$ROOT/packaging/macos/entitlements.plist" "$APP"
"$APP/Contents/MacOS/MadCAD" --version

ZIP="$DIST/MadCAD-$VERSION-mac-arm64.zip"
DMG="$DIST/MadCAD-$VERSION-mac-arm64.dmg"
rm -f "$ZIP" "$DMG"
ditto -c -k --keepParent "$APP" "$ZIP"
STAGE="$WORK/dmg"
rm -rf "$STAGE"
mkdir -p "$STAGE"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
# hdiutil sometimes fails right after signing (busy volume); a second try goes through.
for try in 1 2 3; do
  hdiutil create -quiet -volname "MadCAD $VERSION" -srcfolder "$STAGE" -ov -format UDZO "$DMG" && break
  [[ $try == 3 ]] && exit 1
  sleep 3
done
(cd "$DIST" && shasum -a 256 "${ZIP##*/}" "${DMG##*/}" > SHA256SUMS.txt)
echo "$ZIP"
echo "$DMG"
