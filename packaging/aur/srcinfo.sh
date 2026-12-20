#!/usr/bin/env bash
# Génère .SRCINFO depuis le PKGBUILD (sans makepkg, pour la CI Ubuntu).
# Usage : packaging/aur/srcinfo.sh PKGBUILD > .SRCINFO
set -eu
. "$1"
printf 'pkgbase = %s\n' "$pkgname"
printf '\tpkgdesc = %s\n\tpkgver = %s\n\tpkgrel = %s\n\turl = %s\n' "$pkgdesc" "$pkgver" "$pkgrel" "$url"
for a in "${arch[@]}"; do printf '\tarch = %s\n' "$a"; done
for l in "${license[@]}"; do printf '\tlicense = %s\n' "$l"; done
for d in "${makedepends[@]}"; do printf '\tmakedepends = %s\n' "$d"; done
for d in "${depends[@]}"; do printf '\tdepends = %s\n' "$d"; done
for d in "${optdepends[@]}"; do printf '\toptdepends = %s\n' "$d"; done
for o in "${options[@]}"; do printf '\toptions = %s\n' "$o"; done
for s in "${source[@]}"; do printf '\tsource = %s\n' "$s"; done
for s in "${sha256sums[@]}"; do printf '\tsha256sums = %s\n' "$s"; done
printf '\npkgname = %s\n' "$pkgname"
