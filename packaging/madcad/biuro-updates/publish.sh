#!/usr/bin/env bash
# Builds the MadCAD Biuro packages for macOS and Windows and publishes them in the update folder
# served on the home network (README.md).   packaging/madcad/biuro-updates/publish.sh <version>
set -euo pipefail
VERSION="${1:?usage: publish.sh <version>}"
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
KEYS="$HOME/.madcad-biuro"
SERVED="${MADCAD_BIURO_SERVED:-$HOME/MadCAD-Biuro-aktualizacje}"
OUT="$SERVED/madcad-biuro"
[[ -f "$KEYS/klucz.sec" && -f "$KEYS/klucz.pub" ]] || { echo "no signing key in $KEYS (minisign -G -W -p $KEYS/klucz.pub -s $KEYS/klucz.sec)" >&2; exit 1; }
export MADCAD_BIURO_UPDATE_PUBKEY="$(tail -1 "$KEYS/klucz.pub")"
export SOLIDCRAFT_VERSION="$VERSION"

# macOS
bash "$ROOT/packaging/madcad/build-mac.sh" "$VERSION" biuro
MAC="$ROOT/dist/biuro/MadCAD-$VERSION-mac-arm64.dmg"

# Windows: the standalone .exe, cross-built (as the Windows CI builds it: no LTO, no debug info).
(cd "$ROOT" && CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_DEBUG=0 \
  cargo xwin build --locked --release -p solidcraft --features solidcraft/biuro --target x86_64-pc-windows-msvc)
WIN="$ROOT/dist/biuro/MadCAD-$VERSION-windows-x64.exe"
cp "${CARGO_TARGET_DIR:-$ROOT/target}/x86_64-pc-windows-msvc/release/solidcraft.exe" "$WIN"

# The folder: packages, signed list, latest.json; swapped in whole.
STAGE="$SERVED/.staging-$VERSION"
rm -rf "$STAGE"
mkdir -p "$STAGE"
cp "$MAC" "$WIN" "$STAGE/"
(cd "$STAGE" && bash "$ROOT/packaging/madcad/release-sums.sh" MadCAD-* > SHA256SUMS.txt)
minisign -S -s "$KEYS/klucz.sec" -m "$STAGE/SHA256SUMS.txt" -x "$STAGE/SHA256SUMS.txt.minisig" -t "madcad-biuro v$VERSION" -c "MadCAD Biuro v$VERSION" </dev/null
/usr/bin/python3 - "$STAGE" "$VERSION" <<'PY'
import json, os, sys
stage, version = sys.argv[1], sys.argv[2]
assets = [{"name": n, "size": os.path.getsize(os.path.join(stage, n)), "browser_download_url": n}
          for n in sorted(os.listdir(stage)) if not n.startswith(".") and n != "latest.json"]
json.dump({"tag_name": f"v{version}", "name": f"MadCAD {version} Biuro", "body": "", "draft": False,
           "prerelease": False, "html_url": "", "assets": assets}, open(os.path.join(stage, "latest.json"), "w"), indent=1)
PY
rm -rf "$OUT.old"
[[ -d "$OUT" ]] && mv "$OUT" "$OUT.old"
mv "$STAGE" "$OUT"
rm -rf "$OUT.old"
echo "published MadCAD $VERSION Biuro in $OUT"
ls -la "$OUT"
