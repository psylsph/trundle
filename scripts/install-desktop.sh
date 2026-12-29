#!/bin/sh
# Build the app and add it to the Linux desktop: program, icon, menu entry and
# desktop shortcut. Run again after pulling changes to update it.
# Settings and map data stay in ~/.local/share/dev.psylsph.local-ride.
set -eu
cd "$(dirname "$0")/.."

(cd ui && npm ci --no-audit --no-fund)
cargo tauri build --no-bundle

install -Dm755 target/release/ride-desktop "$HOME/.local/bin/local-ride"
icons="$HOME/.local/share/icons/hicolor"
install -Dm644 src-tauri/icons/32x32.png "$icons/32x32/apps/local-ride.png"
install -Dm644 src-tauri/icons/128x128.png "$icons/128x128/apps/local-ride.png"
install -Dm644 src-tauri/icons/128x128@2x.png "$icons/256x256/apps/local-ride.png"

entry="$HOME/.local/share/applications/local-ride.desktop"
mkdir -p "$(dirname "$entry")"
cat > "$entry" <<DESKTOP
[Desktop Entry]
Type=Application
Name=local-ride
Comment=Ride the roads round home on the turbo trainer
Exec="$HOME/.local/bin/local-ride"
Icon=local-ride
Terminal=false
Categories=Game;Sports;
StartupWMClass=ride-desktop
DESKTOP

desktop="$(xdg-user-dir DESKTOP 2>/dev/null || echo "$HOME/Desktop")"
if [ -d "$desktop" ]; then
    install -m755 "$entry" "$desktop/local-ride.desktop"
    # Newer file managers only launch shortcuts marked as trusted.
    gio set "$desktop/local-ride.desktop" metadata::trusted true 2>/dev/null || true
fi
echo "Installed. Look for local-ride on the desktop and in the menu."
