#!/usr/bin/env bash
# Install blut for the current user, from a source checkout (builds it) or
# from an unpacked release tarball (uses the prebuilt binary next to it).
#   ~/.local/bin/blut                          binary
#   ~/.local/share/applications/blut.desktop   app launcher entry
#   ~/.local/share/bash-completion/completions/blut   tab completion (bash)
# Re-run after every change; restarts the tray if it was running.
set -euo pipefail
cd "$(dirname "$0")"
if [ -f Cargo.toml ]; then
  cargo build --release
  bin=target/release/blut
else
  bin=./blut
fi
install -Dm755 "$bin" "$HOME/.local/bin/blut.new"
mv -f "$HOME/.local/bin/blut.new" "$HOME/.local/bin/blut"   # atomic, safe while running
# Tab completion for commands and device names, loaded by bash-completion.
completions="${XDG_DATA_HOME:-$HOME/.local/share}/bash-completion/completions"
mkdir -p "$completions"
COMPLETE=bash "$HOME/.local/bin/blut" > "$completions/blut"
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
tray='(^|/)blut tray$'   # however it was started: blut, ~/.local/bin/blut, ...
if pgrep -f "$tray" >/dev/null; then
  pkill -f "$tray" || true
  # Wait for it to exit, or the new tray would find its socket and quit.
  for _ in $(seq 50); do pgrep -f "$tray" >/dev/null || break; sleep 0.1; done
  setsid -f "$HOME/.local/bin/blut" tray >/dev/null 2>&1
  echo "tray restarted"
fi
echo "installed $HOME/.local/bin/blut"
