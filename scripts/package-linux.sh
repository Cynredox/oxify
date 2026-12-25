#!/bin/bash
# Builds Linux release assets (deb, rpm, Arch package, AppImage, tar.gz and a
# raw binary for the in-app updater). Works on Ubuntu/Debian runners.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${VERSION:-$(grep '^version = "' "$ROOT/Cargo.toml" | head -1 | cut -d'"' -f2)}"
# Debian, RPM and Arch package metadata do not accept Cargo's hyphen prerelease form.
DEB_VERSION="${VERSION//-/\~}"
RPM_VERSION="${VERSION%%-*}"
RPM_RELEASE=1
if [[ "$VERSION" == *-* ]]; then
    RPM_RELEASE="0.${VERSION#*-}"
    RPM_RELEASE="${RPM_RELEASE//-/.}"
fi
# pacman takes 0.2.0alpha.1 for older than 0.2.0, but 0.2.0.alpha.1 for newer.
ARCH_VERSION="${VERSION/-/}"
ARCH_VERSION="${ARCH_VERSION//-/.}"
GLIBC_MIN="${GLIBC_MIN:-2.39}"
TARGET="${CARGO_TARGET_DIR:-$ROOT/target}"
BIN="${1:-$TARGET/release/Oxify}"
CLI="${2:-$TARGET/release/oxify-cli}"
OUT="${OUT:-$ROOT/dist/linux}"

test -f "$BIN" || { echo "missing binary: $BIN"; exit 1; }
test -f "$CLI" || { echo "missing CLI: $CLI"; exit 1; }
mkdir -p "$OUT"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
COMMON="$WORK/common"
mkdir -p "$COMMON/usr/bin" "$COMMON/usr/share/applications" \
         "$COMMON/usr/share/icons/hicolor/512x512/apps" \
         "$COMMON/usr/share/metainfo" \
         "$COMMON/usr/share/doc/oxify"

install -m 755 "$BIN" "$COMMON/usr/bin/Oxify"
install -m 755 "$CLI" "$COMMON/usr/bin/oxify-cli"
strip --strip-unneeded "$COMMON/usr/bin/Oxify" "$COMMON/usr/bin/oxify-cli" 2>/dev/null || true
install -m 755 "$COMMON/usr/bin/Oxify" "$OUT/Oxify-${VERSION}-linux-x86_64"
install -m 644 "$ROOT/assets/oxify_logo_512.png" "$COMMON/usr/share/icons/hicolor/512x512/apps/io.github.cynredox.Oxify.png"
install -m 644 "$ROOT/packaging/linux/io.github.cynredox.Oxify.desktop" "$COMMON/usr/share/applications/io.github.cynredox.Oxify.desktop"
install -m 644 "$ROOT/packaging/linux/io.github.cynredox.Oxify.metainfo.xml" "$COMMON/usr/share/metainfo/io.github.cynredox.Oxify.metainfo.xml"
KIND=""
if [[ "$VERSION" == *-* ]]; then
    KIND=' type="development"'
fi
sed -i -E "s|<release version=\"[^\"]*\" date=\"[^\"]*\"( type=\"[^\"]*\")?|<release version=\"$VERSION\" date=\"$(date -u +%F)\"$KIND|" \
    "$COMMON/usr/share/metainfo/io.github.cynredox.Oxify.metainfo.xml"
install -m 644 "$ROOT/README.md" "$COMMON/usr/share/doc/oxify/README.md"
install -m 644 "$ROOT/LINUX.md" "$COMMON/usr/share/doc/oxify/LINUX.md"
install -m 644 "$ROOT/LICENSE" "$COMMON/usr/share/doc/oxify/LICENSE"
if [ -f "$ROOT/crates/oxify-core/src/playplay/data/NOTICE.md" ]; then
    install -m 644 "$ROOT/crates/oxify-core/src/playplay/data/NOTICE.md" "$COMMON/usr/share/doc/oxify/PLAYPLAY_NOTICE.md"
fi

cat > "$COMMON/usr/share/doc/oxify/copyright" <<EOF
Oxify ${VERSION}
Copyright (c) 2026 Oxify contributors

MIT License (full text in /usr/share/doc/oxify/LICENSE)

Third-party notices:
The compiled binary embeds PlayPlay clean-room resources derived from
SpotiRip-Lossless (https://github.com/mcbabel/SpotiRip-Lossless), licensed
CC BY-NC-SA 4.0 (https://creativecommons.org/licenses/by-nc-sa/4.0/).
See PLAYPLAY_NOTICE.md.
EOF

# Debian / Ubuntu
cp -a "$COMMON" "$WORK/deb"
mkdir -p "$WORK/deb/DEBIAN"
SIZE=$(du -sk "$COMMON" | cut -f1)
cat > "$WORK/deb/DEBIAN/control" <<EOF
Package: oxify
Version: ${DEB_VERSION}
Section: sound
Priority: optional
Architecture: amd64
Maintainer: Oxify <oxify@localhost>
Installed-Size: ${SIZE}
Depends: libc6 (>= ${GLIBC_MIN}), libasound2t64, libssl3t64, libgcc-s1, libzstd1, zlib1g, libxkbcommon0, libx11-6, libwayland-client0, libvulkan1
Recommends: xdg-utils, zenity | kdialog, mesa-vulkan-drivers
Description: Independent Spotify client with Liquid Glass UI
 Oxify is a native Spotify client built in Rust with its own playback engine.
 It supports browsing, search, library, playlists, queue/autoplay, lyrics,
 equalizer with effects, local files and Discord Rich Presence.
EOF
dpkg-deb --build --root-owner-group "$WORK/deb" "$OUT/oxify_${VERSION}_amd64.deb" >/dev/null

# RPM
mkdir -p "$WORK/rpm-src/oxify-${VERSION}" "$WORK/rpmbuild/SPECS" "$WORK/rpmbuild/SOURCES"
cp -a "$COMMON/." "$WORK/rpm-src/oxify-${VERSION}/"
tar -C "$WORK/rpm-src" -czf "$WORK/rpmbuild/SOURCES/oxify-${VERSION}.tar.gz" "oxify-${VERSION}"
cat > "$WORK/rpmbuild/SPECS/oxify.spec" <<EOF
%global debug_package %{nil}
Name: oxify
Version: ${RPM_VERSION}
Release: ${RPM_RELEASE}
Summary: Independent Spotify client with Liquid Glass UI
License: MIT AND CC-BY-NC-SA-4.0
BuildArch: x86_64
Source0: oxify-${VERSION}.tar.gz
Requires: glibc >= ${GLIBC_MIN}, alsa-lib, openssl-libs, libgcc, zstd, zlib, libxkbcommon, libX11, wayland-client, vulkan-loader
%description
Oxify is a native Spotify client built in Rust with its own playback engine.
It supports browsing, search, library, playlists, queue/autoplay, lyrics,
equalizer with effects, local files and Discord Rich Presence.
%prep
%setup -q -n oxify-${VERSION}
%build
%install
mkdir -p %{buildroot}/usr/bin %{buildroot}/usr/share/applications %{buildroot}/usr/share/metainfo %{buildroot}/usr/share/icons/hicolor/512x512/apps %{buildroot}/usr/share/doc/oxify
install -m 0755 usr/bin/Oxify %{buildroot}/usr/bin/Oxify
install -m 0755 usr/bin/oxify-cli %{buildroot}/usr/bin/oxify-cli
install -m 0644 usr/share/applications/io.github.cynredox.Oxify.desktop %{buildroot}/usr/share/applications/io.github.cynredox.Oxify.desktop
install -m 0644 usr/share/metainfo/io.github.cynredox.Oxify.metainfo.xml %{buildroot}/usr/share/metainfo/io.github.cynredox.Oxify.metainfo.xml
install -m 0644 usr/share/icons/hicolor/512x512/apps/io.github.cynredox.Oxify.png %{buildroot}/usr/share/icons/hicolor/512x512/apps/io.github.cynredox.Oxify.png
cp -a usr/share/doc/oxify/. %{buildroot}/usr/share/doc/oxify/
%files
/usr/bin/Oxify
/usr/bin/oxify-cli
/usr/share/applications/io.github.cynredox.Oxify.desktop
/usr/share/metainfo/io.github.cynredox.Oxify.metainfo.xml
/usr/share/icons/hicolor/512x512/apps/io.github.cynredox.Oxify.png
/usr/share/doc/oxify
%changelog
* Sun Dec 20 2026 Oxify <oxify@localhost> - ${RPM_VERSION}-${RPM_RELEASE}
- Oxify ${VERSION}
EOF
rpmbuild --define "_topdir $WORK/rpmbuild" -bb "$WORK/rpmbuild/SPECS/oxify.spec" > "$WORK/rpmbuild.log" 2>&1 || { tail -60 "$WORK/rpmbuild.log"; exit 1; }
cp "$(find "$WORK/rpmbuild/RPMS" -name '*.rpm' | head -1)" "$OUT/oxify-${VERSION}-1.x86_64.rpm"

# Portable tar.gz
mkdir -p "$WORK/tar/oxify-${VERSION}-linux-x86_64"
cp "$COMMON/usr/bin/Oxify" "$COMMON/usr/bin/oxify-cli" "$ROOT/assets/oxify_logo_512.png" \
   "$COMMON/usr/share/metainfo/io.github.cynredox.Oxify.metainfo.xml" \
   "$ROOT/README.md" "$ROOT/LINUX.md" "$ROOT/LICENSE" "$COMMON/usr/share/doc/oxify/copyright" \
   "$WORK/tar/oxify-${VERSION}-linux-x86_64/"
if [ -f "$COMMON/usr/share/doc/oxify/PLAYPLAY_NOTICE.md" ]; then
    cp "$COMMON/usr/share/doc/oxify/PLAYPLAY_NOTICE.md" "$WORK/tar/oxify-${VERSION}-linux-x86_64/"
fi
cat > "$WORK/tar/oxify-${VERSION}-linux-x86_64/install.sh" <<'EOF'
#!/bin/sh
set -eu
DIR="$(cd "$(dirname "$0")" && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
BIN="$PREFIX/bin"
case "${XDG_DATA_HOME:-}" in
    /*) DATA="$XDG_DATA_HOME" ;;
    *) DATA="$PREFIX/share" ;;
esac
# A backslash is needed once for the quotes of Exec and once more for the value they are in.
EXEC="$(printf '%s' "$BIN/Oxify" | sed -e 's/\\/\\\\\\\\/g' -e 's/["`$]/\\\\&/g' -e 's/%/%%/g')"
mkdir -p "$BIN" "$DATA/applications" "$DATA/metainfo" "$DATA/icons/hicolor/512x512/apps"
install -m 755 "$DIR/Oxify" "$BIN/Oxify"
install -m 755 "$DIR/oxify-cli" "$BIN/oxify-cli"
install -m 644 "$DIR/oxify_logo_512.png" "$DATA/icons/hicolor/512x512/apps/io.github.cynredox.Oxify.png"
install -m 644 "$DIR/io.github.cynredox.Oxify.metainfo.xml" "$DATA/metainfo/io.github.cynredox.Oxify.metainfo.xml"
cat > "$DATA/applications/io.github.cynredox.Oxify.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Oxify
GenericName=Music Player
Comment=Independent Spotify client
Exec="$EXEC"
Icon=io.github.cynredox.Oxify
Terminal=false
Categories=AudioVideo;Audio;Player;
Keywords=music;spotify;player;streaming;
StartupNotify=true
StartupWMClass=io.github.cynredox.Oxify
DESKTOP
chmod 644 "$DATA/applications/io.github.cynredox.Oxify.desktop"
echo "Installed: $BIN/Oxify"
EOF
chmod 755 "$WORK/tar/oxify-${VERSION}-linux-x86_64/Oxify" "$WORK/tar/oxify-${VERSION}-linux-x86_64/oxify-cli" "$WORK/tar/oxify-${VERSION}-linux-x86_64/install.sh"
tar -C "$WORK/tar" -czf "$OUT/oxify-${VERSION}-linux-x86_64.tar.gz" "oxify-${VERSION}-linux-x86_64"

# AppImage
APPDIR="$WORK/AppDir"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/icons/hicolor/512x512/apps" "$APPDIR/usr/share/metainfo" "$APPDIR/usr/share/doc/oxify"
cp -a "$COMMON/." "$APPDIR/"
cp "$COMMON/usr/share/applications/io.github.cynredox.Oxify.desktop" "$APPDIR/io.github.cynredox.Oxify.desktop"
cp "$ROOT/assets/oxify_logo_512.png" "$APPDIR/io.github.cynredox.Oxify.png"
cp "$ROOT/assets/oxify_logo_512.png" "$APPDIR/.DirIcon"
printf '#!/bin/sh\nset -e\nHERE="$(dirname "$(readlink -f "$0")")"\nexec "$HERE/usr/bin/Oxify" "$@"\n' > "$APPDIR/AppRun"
chmod 755 "$APPDIR/AppRun"
TOOLS="${TOOLS:-$ROOT/dist/.cache-tools}"
mkdir -p "$TOOLS"
APPIMAGETOOL="${APPIMAGETOOL:-$TOOLS/appimagetool-x86_64.AppImage}"
if [ ! -x "$APPIMAGETOOL" ]; then
    curl -L --fail --retry 3 -m 180 -o "$APPIMAGETOOL" \
        "https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage"
    chmod +x "$APPIMAGETOOL"
fi
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$APPIMAGETOOL" --no-appstream "$APPDIR" "$OUT/Oxify-${VERSION}-x86_64.AppImage" > "$WORK/appimagetool.log" 2>&1 || { cat "$WORK/appimagetool.log"; exit 1; }

# Arch Linux
AROOT="$WORK/arch"
mkdir -p "$AROOT/usr/bin" "$AROOT/usr/share/applications" "$AROOT/usr/share/metainfo" "$AROOT/usr/share/icons/hicolor/512x512/apps" "$AROOT/usr/share/doc/oxify"
cp "$COMMON/usr/bin/Oxify" "$COMMON/usr/bin/oxify-cli" "$AROOT/usr/bin/"
cp "$COMMON/usr/share/applications/io.github.cynredox.Oxify.desktop" "$AROOT/usr/share/applications/"
cp "$COMMON/usr/share/metainfo/io.github.cynredox.Oxify.metainfo.xml" "$AROOT/usr/share/metainfo/"
cp "$COMMON/usr/share/icons/hicolor/512x512/apps/io.github.cynredox.Oxify.png" "$AROOT/usr/share/icons/hicolor/512x512/apps/"
cp -a "$COMMON/usr/share/doc/oxify/." "$AROOT/usr/share/doc/oxify/"
BUILDDATE=$(date +%s)
SIZE=$(du -sb "$AROOT" | cut -f1)
cat > "$AROOT/.PKGINFO" <<EOF
# Generated by package script
pkgname = oxify
pkgbase = oxify
pkgver = ${ARCH_VERSION}-1
pkgdesc = Independent Spotify client with Liquid Glass UI
builddate = ${BUILDDATE}
packager = Oxify <oxify@localhost>
size = ${SIZE}
arch = x86_64
license = MIT
license = CC-BY-NC-SA-4.0
depend = glibc>=${GLIBC_MIN}
depend = alsa-lib
depend = openssl
depend = gcc-libs
depend = zstd
depend = zlib
depend = libxkbcommon
depend = libx11
depend = wayland
depend = vulkan-icd-loader
optdepend = xdg-utils: open links in browser
optdepend = zenity: folder picker
optdepend = kdialog: folder picker
optdepend = mesa: software Vulkan fallback
EOF
cat > "$AROOT/.BUILDINFO" <<EOF
format = 2
pkgname = oxify
pkgbase = oxify
pkgver = ${ARCH_VERSION}-1
pkgarch = x86_64
packager = Oxify <oxify@localhost>
builddate = ${BUILDDATE}
builddir = /build
EOF
(cd "$AROOT" && LC_ALL=C.UTF-8 bsdtar --format=mtree --options='!all,use-set,type,uid,gid,mode,time,size,md5,sha256,link' --uid 0 --gid 0 -czf "$WORK/mtree" .)
mv "$WORK/mtree" "$AROOT/.MTREE"
tar --zstd --numeric-owner --owner=0 --group=0 -cf "$OUT/oxify-${VERSION}-1-x86_64.pkg.tar.zst" -C "$AROOT" .PKGINFO .BUILDINFO .MTREE usr

(
  cd "$OUT"
  sha256sum "oxify_${VERSION}_amd64.deb" \
            "oxify-${VERSION}-1.x86_64.rpm" \
            "oxify-${VERSION}-1-x86_64.pkg.tar.zst" \
            "oxify-${VERSION}-linux-x86_64.tar.gz" \
            "Oxify-${VERSION}-x86_64.AppImage" \
            "Oxify-${VERSION}-linux-x86_64" > SHA256SUMS.txt
)
ls -lh "$OUT" | tail -12
