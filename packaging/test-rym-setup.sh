#!/usr/bin/env bash
# Runs rym-setup.sh with stand-in sudo, pacman, makepkg and curl, in a throwaway HOME.
set -euo pipefail
script=$(cd "$(dirname "$0")" && pwd)/rym-setup.sh
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
bin=$t/bin fix=$t/fix log=$t/log
mkdir -p "$bin" "$fix/rym-engine-cachyos-preview"

fake() { printf '#!/usr/bin/env bash\n%s\n' "$2" > "$bin/$1"; chmod +x "$bin/$1"; }
fake id 'echo 1000'
fake getconf 'echo "glibc 2.39"'
fake pacman 'exit 0'
fake sudo "echo \"sudo \$*\" >> $log"
fake makepkg "echo \"makepkg \$* \$(basename \"\$PWD\")\" >> $log"
fake curl "while [ \$# -gt 1 ]; do [ \"\$1\" != -o ] || { out=\$2; shift; }; shift; done; cp \"$fix/\${1##*/}\" \"\$out\""
fake hyprctl 'case "$*" in *status*) printf "%s\n" "$FAKE_STATUS" ;; esac'

printf '#!/bin/sh\necho "refraction=${RYM_HYPRLAND_REFRACTION:-0}"\n' > "$fix/rym-engine-cachyos-preview/rym-engine"
chmod +x "$fix/rym-engine-cachyos-preview/rym-engine"
: > "$fix/rym-engine-cachyos-preview/rym-engine.png"
(cd "$fix" && tar czf rym-engine-cachyos-preview-x86_64.tar.gz rym-engine-cachyos-preview)
for f in KWin.PKGBUILD kwin-rym-glass-source.tar.gz Hyprland.PKGBUILD rym-hyprglass-source.tar.gz; do echo "$f" > "$fix/$f"; done
(cd "$fix" && sha256sum *.tar.gz *.PKGBUILD > SHA256SUMS)

run() { # home answers
    mkdir -p "$t/$1"
    printf "$2" | env -u XDG_CURRENT_DESKTOP -u HYPRLAND_INSTANCE_SIGNATURE HOME="$t/$1" PATH="$bin:$PATH" bash "$script"
}
fail() { echo "FAIL: $*"; exit 1; }

out=$(run a '1\n2\ny\n') || fail "install on Hyprland: $out"
grep -qx 'makepkg -sifC Hyprland' "$log" || fail "the add-on is not rebuilt clean: $(grep makepkg "$log")"
[[ $out == *"download it again"* ]] || fail "the last message does not say how to update"
entry=$t/a/.local/share/applications/rym-engine.desktop
icon=$(sed -n 's/^Icon=//p' "$entry")
[ -n "$icon" ] && [ -f "$icon" ] || fail "the menu entry has no icon"

run k '2\n1\ny\n' >/dev/null || fail "KWin add-on only"
grep -qx 'makepkg -sifC KWin' "$log" || fail "the KWin add-on is not rebuilt clean"

# The start command turns refraction on only for our own add-on, and only when it is active.
: > "$t/plugin.so"
start=$t/a/.local/bin/rym-engine
sed -i "s|/usr/lib/hyprland/rym-hyprglass.so|$t/plugin.so|g" "$start"
status() { # version active; the layout hyprglass prints
    printf '{\n  "schema": 1, "version": "%s", "versionCheck": "match", "active": %s, "shaders": "ready", "itemProtocol": true,\n  "features": {\n    "windows": {"enabled": true, "active": %s, "reason": null}\n  }\n}' "$1" "$2" "$2"
}
starts() { FAKE_STATUS=$1 WAYLAND_DISPLAY=w HYPRLAND_INSTANCE_SIGNATURE=h PATH="$bin:$PATH" "$start"; }
[ "$(starts "$(status 1.3.0-rym true)")" = refraction=1 ] || fail "our add-on, active: refraction stays off"
[ "$(starts "$(status 1.3.0 true)")" = refraction=0 ] || fail "another HyprGlass counts as ours"
[ "$(starts "$(status 1.3.0-rym false)")" = refraction=0 ] || fail "an inactive add-on counts as active"

# A download that does not match its checksum installs nothing.
echo damaged >> "$fix/rym-engine-cachyos-preview-x86_64.tar.gz"
if run b '1\n3\n' >/dev/null 2>&1; then fail "a damaged download was installed"; fi
[ ! -e "$t/b/.local/opt/rym-engine/rym-engine" ] || fail "files left from a damaged download"
echo "rym-setup.sh: all checks passed"
