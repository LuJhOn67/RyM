#!/bin/sh
# Installs what RyM needs from the system, on Arch / CachyOS / Manjaro, Fedora / Nobara,
# Ubuntu / Debian / Mint and openSUSE: GTK 3 and 4, WebKitGTK 4.1 (the Google sign-in window),
# ALSA (sound) and the X11 keyboard library. Run it once from the RyM-linux folder:
#   ./install-deps.sh
# (The .deb, .rpm and Arch packages install all this by themselves.)
set -e
run() { if [ "$(id -u)" -eq 0 ]; then "$@"; else sudo "$@"; fi; }
if command -v pacman >/dev/null 2>&1; then
  run pacman -Sy --needed --noconfirm gtk3 gtk4 webkit2gtk-4.1 alsa-lib libxkbcommon-x11 fontconfig
  echo "Optional: sudo pacman -S libayatana-appindicator (tray icon) pipewire-alsa yt-dlp"
elif command -v dnf >/dev/null 2>&1; then
  run dnf install -y gtk3 gtk4 webkit2gtk4.1 alsa-lib libxkbcommon-x11 fontconfig
  echo "Optional: sudo dnf install libayatana-appindicator-gtk3 (tray icon) pipewire-alsa yt-dlp"
elif command -v apt-get >/dev/null 2>&1; then
  run apt-get update
  run apt-get install -y libgtk-3-0t64 libgtk-4-1 libwebkit2gtk-4.1-0 libasound2t64 libxkbcommon-x11-0 libfontconfig1 \
    || run apt-get install -y libgtk-3-0 libgtk-4-1 libwebkit2gtk-4.1-0 libasound2 libxkbcommon-x11-0 libfontconfig1
  echo "Optional: sudo apt install libayatana-appindicator3-1 (tray icon) yt-dlp"
elif command -v zypper >/dev/null 2>&1; then
  run zypper install -y libgtk-3-0 libgtk-4-1 libwebkit2gtk-4_1-0 libasound2 libxkbcommon-x11-0 fontconfig
else
  echo "Unknown package manager: install GTK 3 and 4, WebKitGTK 4.1 and ALSA with your system's tools."
  exit 1
fi
echo "Done: RyM's libraries are installed. Run ./RyM-Slint"
