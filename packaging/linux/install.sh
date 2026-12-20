#!/bin/sh
# Installe BakaSwipe depuis l'archive Linux de la release (PREFIX=/usr/local par défaut).
# Usage : ./install.sh            (ou PREFIX=$HOME/.local ./install.sh, sans sudo)
set -eu
cd "$(dirname "$0")"
PREFIX=${PREFIX:-/usr/local}
install -Dm755 bakaswipe "$PREFIX/bin/bakaswipe"
install -Dm644 bakaswipe.desktop "$PREFIX/share/applications/bakaswipe.desktop"
install -Dm644 bakaswipe.png "$PREFIX/share/icons/hicolor/512x512/apps/bakaswipe.png"
command -v update-desktop-database >/dev/null && update-desktop-database -q "$PREFIX/share/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$PREFIX/share/icons/hicolor" || true
echo "BakaSwipe installé dans $PREFIX"
