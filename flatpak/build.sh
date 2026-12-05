#!/bin/bash
# Flatpak (GNOME 49): build + bundle gsubtitler.flatpak; with --install also installs it for the user.
# Usage: ./flatpak/build.sh [--install]
set -euo pipefail
cd "$(dirname "$0")"

# Rust dependencies for the offline build — only when Cargo.lock changes.
# stderr must not go into the JSON (flatpak-builder would silently drop all sources).
if [[ ! -f cargo-sources.json || ../Cargo.lock -nt cargo-sources.json ]]; then
    (cd .. && python3 flatpak/generate-cargo-sources.py 2>/dev/null) > cargo-sources.json.tmp
    mv cargo-sources.json.tmp cargo-sources.json
fi

flatpak-builder --force-clean --repo=repo builddir io.github.m110s.gSubtitler.json
# --runtime-repo: on install, flatpak offers the GNOME runtime from Flathub.
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo repo gsubtitler.flatpak io.github.m110s.gSubtitler

if [[ "${1:-}" == "--install" ]]; then
    flatpak install -y --user --reinstall gsubtitler.flatpak
fi
echo "Done: flatpak/gsubtitler.flatpak"
