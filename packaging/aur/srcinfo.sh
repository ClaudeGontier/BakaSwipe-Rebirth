#!/usr/bin/env bash
# Generates .SRCINFO from the PKGBUILD (without makepkg, for the Ubuntu CI).
# Usage: packaging/aur/srcinfo.sh PKGBUILD > .SRCINFO
set -eu
. "$1"
list() { local k=$1; shift; for v in "$@"; do printf '\t%s = %s\n' "$k" "$v"; done; }
printf 'pkgbase = %s\n' "$pkgname"
printf '\tpkgdesc = %s\n\tpkgver = %s\n\tpkgrel = %s\n\turl = %s\n' "$pkgdesc" "$pkgver" "$pkgrel" "$url"
list arch "${arch[@]}"
list license "${license[@]}"
list makedepends ${makedepends[@]+"${makedepends[@]}"}
list depends ${depends[@]+"${depends[@]}"}
list optdepends ${optdepends[@]+"${optdepends[@]}"}
list provides ${provides[@]+"${provides[@]}"}
list conflicts ${conflicts[@]+"${conflicts[@]}"}
list options ${options[@]+"${options[@]}"}
list source ${source[@]+"${source[@]}"}
list sha256sums ${sha256sums[@]+"${sha256sums[@]}"}
for a in "${arch[@]}"; do
    eval "list source_$a \${source_$a[@]+\"\${source_$a[@]}\"}"
    eval "list sha256sums_$a \${sha256sums_$a[@]+\"\${sha256sums_$a[@]}\"}"
done
printf '\npkgname = %s\n' "$pkgname"
