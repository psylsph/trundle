#!/bin/sh
# Build the app and add it to the Linux desktop: program, icon, menu entry and
# desktop shortcut. Run again after pulling changes to update it.
# Settings and map data stay in ~/.local/share/dev.psylsph.local-ride (the old name,
# kept so nothing saved is lost).
set -eu
cd "$(dirname "$0")/.."

(cd ui && npm ci --no-audit --no-fund)
cargo tauri build --no-bundle

install -Dm755 target/release/trundle "$HOME/.local/bin/trundle"
icons="$HOME/.local/share/icons/hicolor"
install -Dm644 src-tauri/icons/32x32.png "$icons/32x32/apps/trundle.png"
install -Dm644 src-tauri/icons/128x128.png "$icons/128x128/apps/trundle.png"
install -Dm644 src-tauri/icons/128x128@2x.png "$icons/256x256/apps/trundle.png"

entry="$HOME/.local/share/applications/trundle.desktop"
mkdir -p "$(dirname "$entry")"
cat > "$entry" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Trundle
Comment=Ride the roads round home on the turbo trainer
Exec="$HOME/.local/bin/trundle"
Icon=trundle
Terminal=false
Categories=Game;Sports;
StartupWMClass=trundle
DESKTOP

desktop="$(xdg-user-dir DESKTOP 2>/dev/null || echo "$HOME/Desktop")"
if [ -d "$desktop" ]; then
    install -m755 "$entry" "$desktop/trundle.desktop"
    # Newer file managers only launch shortcuts marked as trusted.
    gio set "$desktop/trundle.desktop" metadata::trusted true 2>/dev/null || true
fi
# What earlier versions installed under the old name.
rm -f "$HOME/.local/bin/local-ride" "$HOME/.local/share/applications/local-ride.desktop" \
    "$desktop/local-ride.desktop" "$icons"/*/apps/local-ride.png
echo "Installed. Look for Trundle on the desktop and in the menu."
