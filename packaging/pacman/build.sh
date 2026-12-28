#!/usr/bin/env bash
# Builds and signs the [rym] pacman repository. Not as root (makepkg refuses).
# Use: GPGKEY=<id> bash build.sh <out folder> [state file of the published repository]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=$(mkdir -p "${1:?out folder}" && cd "$1" && pwd)
old=${2:-}
: "${GPGKEY:?the signing key id}"
cd "$here/../.."

# What a build depends on: our code, and the libraries Hyprland checks a plugin against.
state=$(git log -1 --format=%H -- engine-player src assets Cargo.toml Cargo.lock packaging/pacman
    pacman -Q hyprland aquamarine hyprutils hyprgraphics hyprcursor hyprlang)
if [ -n "$old" ] && [ "$(cat "$old" 2>/dev/null)" = "$state" ]; then
    echo "unchanged"
    exit 0
fi

export RYM_PKGVER="0.1.0.r$(git rev-list --count HEAD)" RYM_PKGREL="$(date -u +%y%m%d%H%M)"
export PKGDEST="$out" SRCDEST="$out/.sources" BUILDDIR="$out/.build" GPGKEY
for p in rym-hyprglass rym-engine; do
    (cd "$here/$p" && makepkg -d -C -f --sign)
done
rm -rf "$out/.build" "$out/.sources"
cd "$out"
repo-add --sign --key "$GPGKEY" rym.db.tar.gz ./*.pkg.tar.zst
# A release holds files, not links: the names pacman asks for become copies.
for f in rym.db rym.db.sig rym.files rym.files.sig; do cp --remove-destination "$(readlink -f "$f")" "$f"; done
rm -f ./*.tar.gz ./*.tar.gz.sig ./*.old ./*.old.sig
gpg --armor --export "$GPGKEY" > rym.gpg
printf '%s\n' "$state" > state.txt
