#!/bin/bash
# Packs the Linux programs into RyM-linux-x86_64.tar.gz (no outside tools).
set -e
cd ~
rm -rf RyM-linux && mkdir RyM-linux
cp ~/RyM/target/release/RymPlayer-GTK ~/RyM/target/release/RyM ~/RyM/target/release/RyM-Login RyM-linux/
# RyM Slint (the same window app as on Windows), when it was built.
[ -f ~/RyM/target/release/RyM-Slint ] && cp ~/RyM/target/release/RyM-Slint RyM-linux/
strip RyM-linux/RymPlayer-GTK RyM-linux/RyM RyM-linux/RyM-Login
[ -f RyM-linux/RyM-Slint ] && strip RyM-linux/RyM-Slint
cp ~/RyM/assets/icons/rym-gui.png RyM-linux/rym.png
# A Japanese font goes with it (systems without a CJK font drew Japanese as boxes).
mkdir -p ~/fonts-cache
[ -s ~/fonts-cache/NotoSansJP.ttf ] || curl -sSfL -o ~/fonts-cache/NotoSansJP.ttf "https://raw.githubusercontent.com/google/fonts/main/ofl/notosansjp/NotoSansJP%5Bwght%5D.ttf"
[ -s ~/fonts-cache/OFL.txt ] || curl -sSfL -o ~/fonts-cache/OFL.txt "https://raw.githubusercontent.com/google/fonts/main/ofl/notosansjp/OFL.txt"
mkdir -p RyM-linux/fonts && cp ~/fonts-cache/NotoSansJP.ttf ~/fonts-cache/OFL.txt RyM-linux/fonts/
cp ~/RyM/ui/fonts/Doto.ttf ~/RyM/ui/fonts/OFL-doto.txt RyM-linux/fonts/
cat > RyM-linux/README.txt <<'EOF'
RyM for Linux (x86_64)

RymPlayer-GTK   the window app (run this)
RyM             the terminal player
RyM-Slint       the window app, the same as on Windows
RyM-Login       the Google sign-in window the others open; keep it in the same folder

Needs GTK 3 and 4. WebKitGTK 4.1 is only for signing in to Google (RyM-Login): without it
everything else works, as a guest. To install them on any
distro in one go:   ./install-deps.sh
Or by hand:
  Arch:           sudo pacman -S gtk4 webkit2gtk-4.1 alsa-lib pipewire-alsa
  Fedora/Nobara:  sudo dnf install gtk4 webkit2gtk4.1 alsa-lib pipewire-alsa
  Ubuntu/PikaOS:  sudo apt install libgtk-4-1 libwebkit2gtk-4.1-0 libasound2t64
Optional: yt-dlp (with Node.js), VLC.

rym:// links and "Play in RyM" from the browser: run ./install-rym-links.sh once.
EOF
cp ~/RyM/LICENSE ~/RyM/THIRD_PARTY_NOTICES.md RyM-linux/
# rym:// links ("Play in RyM"): this sets them up for the unpacked folder.
cp ~/RyM/packaging/install-rym-links.sh RyM-linux/ && chmod +x RyM-linux/install-rym-links.sh
# The system's libraries (WebKitGTK and the rest) on any distro, in one go.
cp ~/RyM/packaging/install-deps.sh RyM-linux/ && chmod +x RyM-linux/install-deps.sh
tar czf RyM-linux-x86_64.tar.gz RyM-linux
# On the PC (WSL), a copy on the Windows desktop.
[ -d /mnt/c/Users/Willy/Desktop ] && cp RyM-linux-x86_64.tar.gz /mnt/c/Users/Willy/Desktop/ || true
ls -la RyM-linux/ RyM-linux-x86_64.tar.gz
echo "== libraries the window app needs:"
ldd RyM-linux/RymPlayer-GTK | grep -E "gtk|glib|asound|ssl|not found" | sed 's/ (0x.*//' | sort -u
