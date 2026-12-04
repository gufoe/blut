#!/usr/bin/env bash
# Build blut and install it for the current user.
#   ~/.local/bin/blut                          binary
#   ~/.local/share/applications/blut.desktop   app launcher entry
# Re-run after every change; restarts the tray if it was running.
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release
install -Dm755 target/release/blut "$HOME/.local/bin/blut.new"
mv -f "$HOME/.local/bin/blut.new" "$HOME/.local/bin/blut"   # atomic, safe while running
install -Dm644 /dev/stdin "$HOME/.local/share/applications/blut.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=blut
GenericName=Bluetooth Manager
Comment=Manage Bluetooth devices
Exec=$HOME/.local/bin/blut
Icon=bluetooth
Terminal=false
Categories=Settings;HardwareSettings;
StartupWMClass=blut
DESKTOP
if pgrep -xf "$HOME/.local/bin/blut tray" >/dev/null; then
  pkill -xf "$HOME/.local/bin/blut tray" || true
  setsid -f "$HOME/.local/bin/blut" tray >/dev/null 2>&1
  echo "tray restarted"
fi
echo "installed $HOME/.local/bin/blut"
