# Updates on the home network (transition only)

MadCAD updates from its GitHub releases. Builds made with the `local-updates` feature (MadCAD
8.1.0 and 8.1.1 for one office) read instead a folder served from the MAD-MAG Biuro computer:

    http://<that computer>:8798/madcad-biuro/latest.json

The folder holds the packages, `SHA256SUMS.txt`, its minisign signature `SHA256SUMS.txt.minisig`
and `latest.json` (GitHub's release answer, file names relative to the folder). Those builds
install nothing that isn't signed by the key in `~/.madcad-biuro` (never in the repository).

- `publish.sh <version>` puts MadCAD's ordinary macOS (`.dmg`) and Windows (standalone `.exe`)
  packages there, signed. Once installed they update from GitHub.
- `serve.sh install | uninstall | status`: the LaunchAgent serving the folder on port 8798.
