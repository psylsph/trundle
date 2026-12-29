#!/bin/sh
# Rebuild Trundle from this checkout and start it. Uses your real settings,
# maps and rides; set TRUNDLE_DATA to a folder to keep a trial apart.
# To update the desktop icon's copy instead, use install-desktop.sh.
set -eu
cd "$(dirname "$0")/.."

# Only when the packages have changed since last time.
if ! cmp -s ui/package-lock.json ui/node_modules/.run-lock; then
    (cd ui && npm ci --no-audit --no-fund)
    cp ui/package-lock.json ui/node_modules/.run-lock
fi
cargo tauri build --no-bundle
exec target/release/trundle "$@"
