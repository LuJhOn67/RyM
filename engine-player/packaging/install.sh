#!/bin/sh
# Installs what RyM Engine needs from the system (asks for your password) and adds it to the
# applications menu, run from this folder. Keep the folder where it is afterwards.
set -e
here=$(cd "$(dirname "$0")" && pwd)
run() { if [ "$(id -u)" -eq 0 ]; then "$@"; else sudo "$@"; fi; }
if command -v pacman >/dev/null 2>&1; then
  # An old package list makes pacman fail (404): the menu entry is still added.
  run pacman -S --needed --noconfirm alsa-lib pipewire-alsa libxkbcommon-x11 vulkan-icd-loader webkit2gtk-4.1 noto-fonts ||
    echo "Some libraries did not install. Update the system (sudo pacman -Syu), then run ./install.sh again."
elif command -v dnf >/dev/null 2>&1; then
  run dnf install -y alsa-lib pipewire-alsa libxkbcommon-x11 vulkan-loader webkit2gtk4.1 google-noto-sans-arabic-fonts
elif command -v apt-get >/dev/null 2>&1; then
  run apt-get update
  run apt-get install -y pipewire-alsa libxkbcommon-x11-0 libvulkan1 mesa-vulkan-drivers libwebkit2gtk-4.1-0 fonts-noto-core
else
  echo "Unknown package manager: install ALSA, the Vulkan loader, libxkbcommon-x11 and WebKitGTK 4.1 yourself."
fi
apps=${XDG_DATA_HOME:-$HOME/.local/share}/applications
mkdir -p "$apps"
cat > "$apps/rym-engine.desktop" <<END
[Desktop Entry]
Type=Application
Name=RyM Engine
Comment=Music player
Exec="$here/rym-engine"
Icon=$here/rym-engine.png
Categories=AudioVideo;Audio;Player;
StartupWMClass=rym-engine
END
echo "Done. Open RyM Engine from the menu, or run: $here/rym-engine"
