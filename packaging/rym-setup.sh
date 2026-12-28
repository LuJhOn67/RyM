#!/usr/bin/env bash
# RyM Engine for Linux (preview). Run it as your normal user:  bash rym-setup.sh
#   1) player: the few libraries it needs, and the ready-made RyM Engine
#   2) glass only: just the refraction add-on, for a RyM Engine you already have
# To update, download this script again and run it: it names the release it installs.
set -euo pipefail

BASE=https://github.com/LuJhOn67/RyM/releases/download/cachyos-preview-2026-12-28
APP="$HOME/.local/opt/rym-engine"
WORK="$HOME/.cache/rym-engine-build"
PLUGIN=/usr/lib/hyprland/rym-hyprglass.so

say() { printf '%s\n' "$@"; }
die() { say "✗ $*" >&2; exit 1; }
ask() { local answer; printf '%s ' "$1"; read -r answer || answer=; printf -v "$2" '%s' "$answer"; }

[ "$(id -u)" != 0 ] || die "لا تشغّله بـ sudo / do not run as root (it asks for sudo itself)"
[ "$(uname -m)" = x86_64 ] || die "يحتاج x86_64 / needs x86_64"

if command -v pacman >/dev/null; then pm=pacman
elif command -v apt-get >/dev/null; then pm=apt
elif command -v dnf >/dev/null; then pm=dnf
else die "توزيعة ما مدعومة / unsupported: needs pacman, apt or dnf"
fi

# ---- All the questions first, so the long part needs nobody.
say "" "شنو تريد؟ / What do you want?" \
    "  1) تنصيب RyM Engine الجاهز (ويا الزجاج) / install the ready-made player" \
    "  2) الزجاج بس، RyM Engine عندي / glass add-on only"
ask "رقم / number [1]:" mode
mode=${mode:-1}
[[ $mode =~ ^[12]$ ]] || die "اختار 1 أو 2 / pick 1 or 2"

now=${XDG_CURRENT_DESKTOP:-}
[ -z "${HYPRLAND_INSTANCE_SIGNATURE:-}" ] || now=Hyprland
case "${now,,}" in
    *kde*) guess=1 ;;
    *hyprland*) guess=2 ;;
    *gnome*) guess=3 ;;
    *niri*) guess=4 ;;
    *sway*) guess=5 ;;
    *cosmic*) guess=6 ;;
    *) guess=7 ;;
esac
say "" "شنو سطح المكتب؟ / Which desktop?" \
    "  1) KDE Plasma" "  2) Hyprland" "  3) GNOME" "  4) Niri" "  5) Sway / wlroots" "  6) COSMIC" \
    "  7) غيرها / other"
ask "رقم / number [$guess]:" desktop
desktop=${desktop:-$guess}
[[ $desktop =~ ^[1-7]$ ]] || die "اختار رقم من 1 إلى 7 / pick 1-7"

# The refraction add-on exists for KDE and Hyprland, on Arch-based systems.
glass=
if [ "$desktop" -le 2 ] && [ "$pm" = pacman ]; then
    say "" "إضافة الانكسار تنحمل داخل سطح المكتب نفسه، وإذا بيها خلل ممكن توگعه." \
        "The refraction add-on loads inside your desktop; a bug in it can crash the desktop."
    ask "تثبّتها؟ / install it? [y/N]" yes
    [[ ! $yes =~ ^[Yy]$ ]] || glass=$desktop
elif [ "$desktop" -le 2 ]; then
    say "" "إضافة الانكسار حالياً بس لـ Arch و CachyOS / the refraction add-on is Arch and CachyOS only for now"
fi
if [ "$mode" = 2 ] && [ -z "$glass" ]; then
    say "" "ماكو شي ينتصب: على سطح مكتبك البلور (إذا متوفر) يشتغل بدون إضافة." \
        "Nothing to install: without the add-on your desktop's own blur is used, if it has one."
    exit 0
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fetch() { say "⬇ $1"; curl -fL --retry 3 --progress-bar -o "$tmp/$1" "$BASE/$1"; }
verify() { (cd "$tmp" && awk -v f="$1" '$2 == f' SHA256SUMS | sha256sum -c -) || die "البصمة ما تطابق / checksum mismatch: $1"; }

# A command that starts the player: native Wayland, and the Hyprland add-on when it loads.
write_start() { # file player
    mkdir -p "$(dirname "$1")"
    cat > "$1" <<EOF
#!/usr/bin/env bash
if [ -n "\${WAYLAND_DISPLAY:-}" ]; then
    if [ -n "\${HYPRLAND_INSTANCE_SIGNATURE:-}" ] && [ -r $PLUGIN ]; then
        hyprctl plugin load $PLUGIN >/dev/null 2>&1
        # Our build of the add-on only, and only when it is active.
        hyprctl -j hyprglass status 2>/dev/null |
            grep -q '"version": "1\\.3\\.0-rym", "versionCheck": "[^"]*", "active": true' && export RYM_HYPRLAND_REFRACTION=1
    fi
    unset DISPLAY # native Wayland, not XWayland
fi
exec "$2" "\$@"
EOF
    chmod +x "$1"
}

# ---- The ready-made player and the few libraries it can't run without.
install_player() {
    local glibc
    glibc=$(getconf GNU_LIBC_VERSION 2>/dev/null | awk '{print $2}')
    [ "$(printf '%s\n' "${glibc:-0}" 2.39 | sort -V | head -1)" = 2.39 ] ||
        die "يحتاج توزيعة أحدث (glibc 2.39) / distribution too old: glibc ${glibc:-unknown}"

    case $pm in
        pacman)
            local pkgs=(alsa-lib pipewire-alsa vulkan-icd-loader wayland libxkbcommon libxkbcommon-x11 libglvnd dbus
                noto-fonts curl sqlite)
            local vendor
            for vendor in /sys/class/drm/card*/device/vendor; do
                [ -r "$vendor" ] || continue
                case $(cat "$vendor") in
                    0x1002) pkgs+=(vulkan-radeon) ;;
                    0x8086) pkgs+=(vulkan-intel) ;;
                    0x10de) say "NVIDIA: السكربت ما يلمس التعريف / the script leaves your NVIDIA driver alone" ;;
                esac
            done
            say "" "إذا ما محدّث الجهاز من فترة، سوي أول: sudo pacman -Syu / update first if it has been a while"
            sudo pacman -S --needed "${pkgs[@]}"
            ;;
        apt)
            sudo apt-get update
            sudo apt-get install libasound2t64 pipewire-alsa libvulkan1 mesa-vulkan-drivers libwayland-client0 \
                libwayland-egl1 libxkbcommon0 libxkbcommon-x11-0 libegl1 libdbus-1-3 fonts-noto-core curl sqlite3
            ;;
        dnf)
            sudo dnf install alsa-lib pipewire-alsa vulkan-loader mesa-vulkan-drivers libwayland-client \
                libwayland-egl libxkbcommon libxkbcommon-x11 libglvnd-egl dbus-libs google-noto-sans-arabic-fonts curl sqlite
            ;;
    esac

    local player=rym-engine-cachyos-preview-x86_64.tar.gz
    fetch SHA256SUMS
    fetch "$player"
    verify "$player"
    tar xzf "$tmp/$player" -C "$tmp"
    mkdir -p "$APP" "$HOME/.local/share/applications"
    # --remove-destination: works even while the old copy is running.
    cp -a --remove-destination "$tmp/rym-engine-cachyos-preview/." "$APP/"
    write_start "$HOME/.local/bin/rym-engine" "$APP/rym-engine"
    cat > "$HOME/.local/share/applications/rym-engine.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=RyM Engine
Comment=RyM liquid glass player (preview)
Icon=$APP/rym-engine.png
Exec="$HOME/.local/bin/rym-engine"
Categories=AudioVideo;Audio;Player;
Terminal=false
EOF
}

# ---- The add-on, built here against your KWin or Hyprland.
addon() { # recipe source
    fetch SHA256SUMS
    fetch "$1"
    fetch "$2"
    verify "$1"
    verify "$2"
    local dir="$WORK/${1%.PKGBUILD}"
    mkdir -p "$dir"
    cp "$tmp/$1" "$dir/PKGBUILD"
    cp "$tmp/$2" "$dir/$2"
    (cd "$dir" && makepkg -sifC) # -C: a kept build folder is not rebuilt after a desktop update
}

[ "$mode" != 1 ] || install_player

added=
if [ -n "$glass" ]; then
    sudo pacman -S --needed base-devel curl
    if [ "$glass" = 1 ]; then
        if addon KWin.PKGBUILD kwin-rym-glass-source.tar.gz; then added=kde; fi
    elif addon Hyprland.PKGBUILD rym-hyprglass-source.tar.gz; then added=hyprland
    fi
    [ -n "$added" ] || say "⚠ الإضافة ما انبنت؛ البرنامج يشتغل بدونها / add-on failed to build; the player works without it"
fi

# Glass only on Hyprland: a player this script did not install still needs a start command.
if [ "$mode" = 2 ] && [ "$added" = hyprland ] && [ ! -x "$APP/rym-engine" ]; then
    ask "وين ملف rym-engine؟ المسار الكامل / full path of your rym-engine:" bin
    bin=${bin/#\~/$HOME}
    if [ -f "$bin" ] && [ -x "$bin" ]; then
        write_start "$HOME/.local/bin/rym-engine-glass" "$(realpath "$bin")"
        say "شغّله هيج حتى يشتغل الانكسار / start it with: ~/.local/bin/rym-engine-glass"
    else
        say "⚠ ما لكيت الملف. شغّل السكربت مرة ثانية ويا المسار الصحيح / file not found, run the script again"
    fi
fi

say ""
[ "$mode" != 1 ] || say "✓ خلص. شغّله من القائمة (RyM Engine) أو: ~/.local/bin/rym-engine" "✓ Done. Start it from your menu or with that command."
case $added in
    kde) say "الانكسار: System Settings ← Desktop Effects ← فعّل RyM Desktop Refraction (enable it there)." ;;
    hyprland) say "✓ إضافة الانكسار انتصبت / refraction add-on installed." ;;
esac
case $desktop in
    1) say "KDE: بلور الخلفية يشتغل وحده / background blur works by itself." ;;
    2) [ -n "$added" ] || say "Hyprland: بدون الإضافة ماكو انكسار / no refraction without the add-on." ;;
    3) say "GNOME: ما ينطي بلور للتطبيقات، فالبرنامج يرسم خلفيته بدل الزجاج الشفاف." \
        "GNOME has no app background blur, so the player paints its own background." ;;
    *) say "إذا سطح مكتبك يدعم بلور للتطبيقات يشتغل وحده، وإلا خلفية مرسومة. ما مجرب." \
        "Uses your compositor's background blur if it offers it, otherwise a painted background. Untested." ;;
esac
say "للتحديث، أو بعد تحديث KWin أو Hyprland: نزّل السكربت من جديد وشغّله." \
    "To update, or after a KWin or Hyprland update: download it again and run it."
