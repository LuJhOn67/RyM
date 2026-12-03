#!/bin/bash
# Makes RyM-x86_64.deb, RyM-x86_64.rpm and RyM-x86_64.pkg.tar.zst in ~ from the folder
# linux-tar.sh fills (~/RyM-linux: the programs, stripped, and the fonts). Needs nfpm on PATH.
# VERSION is the app's version (Cargo.toml's when not given).
set -e
cd ~
ROOT="${ROOT:-$HOME/RyM}"
# The unpacked programs (linux-tar.sh's folder).
TAR="${TAR:-$HOME/RyM-linux}"
VERSION="${VERSION:-$(grep -m1 '^version' "$ROOT/Cargo.toml" | cut -d'"' -f2)}"
# Arch's versions can't hold a dash ("7.5.0-rev.2" -> "7.5.0_rev.2"); the others take it.
export VERSION
export STAGE=~/rym-pkgstage
rm -rf "$STAGE" && mkdir -p "$STAGE"
cp "$TAR/RyM-Slint" "$TAR/RymPlayer-GTK" "$TAR/RyM" "$TAR/RyM-Login" "$STAGE/"
cp -r "$TAR/fonts" "$STAGE/fonts"
cp "$ROOT/assets/icons/rym-slint.png" "$STAGE/rym.png"
cp "$ROOT/assets/icons/rym-gui.png" "$STAGE/rym-gtk.png"
cp "$ROOT/LICENSE" "$ROOT/THIRD_PARTY_NOTICES.md" "$STAGE/"
for k in deb rpm arch; do echo "$k" > "$STAGE/packaged-$k"; done

# RyM in the app menu, and the handler of rym:// links ("Play in RyM" in the browser).
cat > "$STAGE/rym.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=RyM
GenericName=Music Player
Comment=Ad-free YouTube Music player
Comment[ar]=مشغّل YouTube Music بلا إعلانات
Exec=rym-slint %u
Icon=rym
Terminal=false
Categories=AudioVideo;Audio;Player;
Keywords=music;youtube;player;lyrics;
MimeType=x-scheme-handler/rym;
StartupWMClass=RyM-Slint
EOF
cat > "$STAGE/rym-gtk.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=RyM GTK
GenericName=Music Player
Comment=Ad-free YouTube Music player (GTK 4)
Comment[ar]=مشغّل YouTube Music بلا إعلانات (GTK 4)
Exec=rym-gtk
Icon=rym-gtk
Terminal=false
Categories=AudioVideo;Audio;Player;
EOF
# After installing or removing: the menu and the icons are read again (where the tools exist).
cat > "$STAGE/refresh.sh" <<'EOF'
#!/bin/sh
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t /usr/share/icons/hicolor || true
exit 0
EOF
chmod +x "$STAGE/refresh.sh"

# nfpm reads the files relative to where it runs: the staging folder.
cd "$STAGE"
nfpm package --config "$ROOT/packaging/nfpm.yaml" --packager deb --target ~/RyM-x86_64.deb
nfpm package --config "$ROOT/packaging/nfpm.yaml" --packager rpm --target ~/RyM-x86_64.rpm
VERSION="${VERSION//-/_}" nfpm package --config "$ROOT/packaging/nfpm.yaml" --packager archlinux --target ~/RyM-x86_64.pkg.tar.zst
ls -la ~/RyM-x86_64.deb ~/RyM-x86_64.rpm ~/RyM-x86_64.pkg.tar.zst
