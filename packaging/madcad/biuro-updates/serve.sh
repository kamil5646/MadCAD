#!/usr/bin/env bash
# The LaunchAgent that serves the MadCAD Biuro update folder on the home network, port 8798.
#   serve.sh install | uninstall | status
set -euo pipefail
LABEL=pl.madcad.biuro-aktualizacje
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"
SERVED="${MADCAD_BIURO_SERVED:-$HOME/MadCAD-Biuro-aktualizacje}"
case "${1:-status}" in
  install)
    mkdir -p "$SERVED/madcad-biuro" "$HOME/Library/LaunchAgents"
    cat > "$PLIST" <<PL
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key><array>
    <string>/usr/bin/python3</string><string>-m</string><string>http.server</string><string>8798</string>
    <string>--bind</string><string>0.0.0.0</string><string>--directory</string><string>$SERVED</string>
  </array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardErrorPath</key><string>$HOME/Library/Logs/$LABEL.log</string>
</dict></plist>
PL
    launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
    launchctl bootstrap "gui/$(id -u)" "$PLIST"
    echo "serving $SERVED on port 8798" ;;
  uninstall)
    launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
    rm -f "$PLIST"; echo "stopped" ;;
  status)
    launchctl list | grep "$LABEL" || echo "not running" ;;
esac
