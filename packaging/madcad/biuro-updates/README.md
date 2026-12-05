# MadCAD Biuro: updates on the home network

The build with Send to job in MAD-MAG Biuro (`--features biuro`) never reads GitHub. It reads one
folder served from the computer MAD-MAG Biuro runs on (the host of the Biuro address set in the
File view's Send to job page; empty: this computer):

    http://<that computer>:8798/madcad-biuro/latest.json

The folder holds the packages, `SHA256SUMS.txt`, its minisign signature `SHA256SUMS.txt.minisig`
and `latest.json` (GitHub's release answer, with file names relative to the folder). The Biuro
build carries the public key and installs nothing that isn't signed by it.

- Signing key: `~/.madcad-biuro/klucz.sec` (never in the repository), public key
  `~/.madcad-biuro/klucz.pub`. `build-mac.sh <version> biuro` and `publish.sh` read it.
- `publish.sh <version>`: builds the macOS (`.dmg`) and Windows (standalone `.exe`) Biuro packages,
  signs the list and puts them in the served folder (`~/MadCAD-Biuro-aktualizacje`).
- `serve.sh install`: a LaunchAgent serving that folder on port 8798 (Python's http.server).
