#!/bin/sh
# Packs dist/maia (tools/build.sh makes it) for Linux distributions, into OUT:
#   maia-VERSION-linux-ARCH.tar.gz   the program, launcher entry, icon and an install.sh
#   maia_VERSION_DEBARCH.deb         Debian, Ubuntu, Mint, Pop!_OS and the like
#   maia-VERSION-1.ARCH.rpm          Fedora, openSUSE, RHEL and the like (needs rpmbuild)
#   maia-VERSION-1-ARCH.pkg.tar.zst  Arch Linux and the like (needs zstd and bsdtar)
#   Maia-VERSION-ARCH.AppImage       runs anywhere with FUSE (needs appimagetool, and in
#                                    APPIMAGE_RUNTIME the runtime that is named below)
# Usage: tools/package.sh VERSION ARCH [OUT]   ARCH is x86_64 or aarch64.
# A format whose tool is missing is left out with a note; the release workflow has them all and fails
# when one is missing.
set -eu
V=$1; A=$2; OUT=${3:-out}
# pacman versions can't hold a hyphen (1.0.0-rc1 is 1.0.0_rc1); file names keep the tag's.
PV=$(printf '%s' "$V" | tr - _)
C=$(dirname "$(dirname "$(readlink -f "$0")")")
BIN=$C/dist/maia
ID=io.github.yappologistic.Maia
[ -x "$BIN" ] || { echo "no $BIN: run tools/build.sh first" >&2; exit 1; }
case "$A" in
  x86_64) DEB=amd64 ;;
  aarch64) DEB=arm64 ;;
  *) echo "unknown arch $A" >&2; exit 1 ;;
esac
mkdir -p "$OUT"
OUT=$(readlink -f "$OUT")
W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT

# The tree every package installs, under a prefix.
tree() {
  install -Dm755 "$BIN" "$1/bin/maia"
  install -Dm644 "$C/packaging/$ID.desktop" "$1/share/applications/$ID.desktop"
  install -Dm644 "$C/assets/maia.png" "$1/share/icons/hicolor/256x256/apps/$ID.png"
  install -Dm644 "$C/packaging/$ID.metainfo.xml" "$1/share/metainfo/$ID.metainfo.xml"
  install -Dm644 "$C/LICENSE" "$1/share/licenses/maia/LICENSE"
  install -Dm644 "$C/assets/THIRD-PARTY-NOTICES.txt" "$1/share/licenses/maia/THIRD-PARTY-NOTICES.txt"
}

# The Open and Save dialog's backend, for the system packages: xdg-desktop-portal before
# 1.20.1 reads backends only from /usr/share. It is used once portals.conf names it
# (maia --set-picker, or the Options row).
portal_files() {
  mkdir -p "$1/share/xdg-desktop-portal/portals" "$1/share/dbus-1/services"
  printf '[portal]\nDBusName=org.freedesktop.impl.portal.desktop.maia\nInterfaces=org.freedesktop.impl.portal.FileChooser;\n' > "$1/share/xdg-desktop-portal/portals/maia.portal"
  printf '[D-BUS Service]\nName=org.freedesktop.impl.portal.desktop.maia\nExec=/usr/bin/maia --portal\n' > "$1/share/dbus-1/services/org.freedesktop.impl.portal.desktop.maia.service"
  chmod 644 "$1/share/xdg-desktop-portal/portals/maia.portal" "$1/share/dbus-1/services/org.freedesktop.impl.portal.desktop.maia.service"
}

# ---------------------------------------------------------------- tarball
T=$W/tar/maia-$V-linux-$A
tree "$T"
install -Dm644 "$C/README.md" "$T/README.md"
cat > "$T/install.sh" <<'SH'
#!/bin/sh
# Install Maia for this user (~/.local) or, as root, for everyone (/usr/local).
set -eu
ID=io.github.yappologistic.Maia
D=$(dirname "$(readlink -f "$0")")
if [ "$(id -u)" = 0 ]; then P=${PREFIX:-/usr/local}; else P=${PREFIX:-$HOME/.local}; fi
# Others have a program of this name too. Every Maia has its id in it.
if [ -e "$P/bin/maia" ] && ! grep -q "$ID" "$P/bin/maia"; then
  echo "$P/bin/maia is another program and was left as it is" >&2
  exit 1
fi
for f in "share/applications/$ID.desktop" "share/icons/hicolor/256x256/apps/$ID.png" "share/metainfo/$ID.metainfo.xml" bin/maia; do
  mkdir -p "$P/$(dirname "$f")"
  # Beside it, then over it: what is there stays whole when the disk is full.
  new=$(mktemp "$P/$f.XXXXXX")
  trap 'rm -f "$new"' EXIT
  cp "$D/$f" "$new"
  if [ "$f" = bin/maia ]; then chmod 755 "$new"; else chmod 644 "$new"; fi
  mv -f "$new" "$P/$f"
done
# Earlier versions' SVG icon would win over the PNG at every size.
rm -f "$P/share/icons/hicolor/scalable/apps/$ID.svg"
touch "$P/share/icons/hicolor"
command -v update-desktop-database >/dev/null && update-desktop-database "$P/share/applications" 2>/dev/null || true
echo "Installed to $P/bin/maia"
SH
chmod 755 "$T/install.sh"
tar -C "$W/tar" --owner=0 --group=0 --numeric-owner -czf "$OUT/maia-$V-linux-$A.tar.gz" "maia-$V-linux-$A"
echo "tarball: maia-$V-linux-$A.tar.gz"

# Every package requires what a window on X11 cannot open without: some desktops do not bring it.
# ---------------------------------------------------------------- .deb
if command -v dpkg-deb >/dev/null; then
  R=$W/deb
  tree "$R/usr"
  portal_files "$R/usr"
  # Debian keeps licences under /usr/share/doc.
  mkdir -p "$R/usr/share/doc/maia"
  mv "$R/usr/share/licenses/maia/LICENSE" "$R/usr/share/doc/maia/copyright"
  mv "$R/usr/share/licenses/maia/THIRD-PARTY-NOTICES.txt" "$R/usr/share/doc/maia/"
  rm -r "$R/usr/share/licenses"
  mkdir -p "$R/DEBIAN"
  KB=$(du -sk "$R/usr" | cut -f1)
  cat > "$R/DEBIAN/control" <<EOF
Package: maia
Version: $V
Architecture: $DEB
Maintainer: yappologistic <yappologistic@users.noreply.github.com>
Installed-Size: $KB
Depends: libc6 (>= 2.35), libgcc-s1, libxkbcommon0, libxcb1, libxkbcommon-x11-0
Recommends: libvulkan1, mesa-vulkan-drivers | vulkan-icd, libwayland-client0, libx11-6, xdg-utils, libarchive-tools, git, gvfs-backends, gvfs-fuse
Suggests: ffmpeg, poppler-utils, imagemagick, 7zip | p7zip-full, udisks2, libreoffice-core
Section: utils
Priority: optional
Homepage: https://github.com/yappologistic/Maia
Description: Fast, keyboard-first file manager
 A file manager with split panels, tabs, live filtering,
 previews, git history and staging, and background file operations.
EOF
  dpkg-deb --root-owner-group -Zxz --build "$R" "$OUT/maia_${V}_$DEB.deb" >/dev/null
  echo "deb: maia_${V}_$DEB.deb"
else
  echo "deb: skipped (no dpkg-deb)"
fi

# ---------------------------------------------------------------- .rpm
if command -v rpmbuild >/dev/null; then
  R=$W/rpm
  mkdir -p "$R/SOURCES" "$R/SPECS" "$R/BUILD" "$R/RPMS" "$R/SRPMS"
  tree "$R/SOURCES/usr"
  portal_files "$R/SOURCES/usr"
  # Libraries by the file they provide, so the names Fedora and openSUSE give their
  # packages don't matter; the rest Maia uses when it finds it. The version of the C library is
  # named, or a system that is too old takes the package and cannot start what is in it. By libm:
  # RHEL 9 says of its libc that it has 2.35, which is true of a part of it.
  L="()(64bit)"
  cat > "$R/SPECS/maia.spec" <<EOF
%global debug_package %{nil}
%global __os_install_post %{nil}
%define _build_id_links none
Name: maia
Version: $V
Release: 1
Summary: Fast, keyboard-first file manager
License: GPL-3.0-or-later
URL: https://github.com/yappologistic/Maia
AutoReqProv: no
Requires: libc.so.6$L, libm.so.6(GLIBC_2.35)(64bit), libgcc_s.so.1$L, libxkbcommon.so.0$L, libxcb.so.1$L, libxkbcommon-x11.so.0$L
Recommends: libvulkan.so.1$L, libwayland-client.so.0$L, /usr/bin/xdg-open, /usr/bin/bsdtar, /usr/bin/git, (gvfs-mtp or gvfs-backends), (gvfs-gphoto2 or gvfs-backends), gvfs-fuse
Suggests: /usr/bin/ffmpeg, /usr/bin/pdftoppm, /usr/bin/udisksctl

%description
A file manager with split panels, tabs, live filtering,
previews, git history and staging, and background file operations.

%install
mkdir -p %{buildroot}
cp -a %{_sourcedir}/usr %{buildroot}/

%files
/usr/bin/maia
/usr/share/applications/$ID.desktop
/usr/share/icons/hicolor/256x256/apps/$ID.png
/usr/share/metainfo/$ID.metainfo.xml
/usr/share/xdg-desktop-portal/portals/maia.portal
/usr/share/dbus-1/services/org.freedesktop.impl.portal.desktop.maia.service
%license /usr/share/licenses/maia/LICENSE
%license /usr/share/licenses/maia/THIRD-PARTY-NOTICES.txt
EOF
  rpmbuild --quiet -bb --define "_topdir $R" --target "$A-linux" "$R/SPECS/maia.spec"
  cp "$R"/RPMS/*/maia-*.rpm "$OUT/maia-$V-1.$A.rpm"
  echo "rpm: maia-$V-1.$A.rpm"
else
  echo "rpm: skipped (no rpmbuild)"
fi

# ---------------------------------------------------------------- Arch
# A pacman package is a tar of the tree, a .PKGINFO and the .MTREE that pacman -Qkk
# checks the installed files against (written as makepkg writes it).
if command -v zstd >/dev/null && command -v bsdtar >/dev/null; then
  R=$W/arch
  tree "$R/usr"
  portal_files "$R/usr"
  SZ=$(du -sb "$R/usr" | cut -f1)
  cat > "$R/.PKGINFO" <<EOF
pkgname = maia
pkgbase = maia
pkgver = $PV-1
pkgdesc = Fast, keyboard-first file manager
url = https://github.com/yappologistic/Maia
builddate = ${SOURCE_DATE_EPOCH:-$(date +%s)}
packager = Unknown Packager
size = $SZ
arch = $A
license = GPL-3.0-or-later
depend = glibc>=2.35
depend = gcc-libs
depend = libxkbcommon
depend = libxkbcommon-x11
depend = libxcb
optdepend = vulkan-icd-loader: draw on the GPU
optdepend = vulkan-driver: draw on the GPU
optdepend = wayland: Wayland
optdepend = libx11: typing in scripts that need an input method, on X11
optdepend = xdg-utils: open files with other programs
optdepend = libarchive: more archive formats
optdepend = git: git history and staging
optdepend = ffmpeg: convert sound and video
optdepend = imagemagick: convert pictures
optdepend = poppler: PDF previews
optdepend = udisks2: mount and format drives
optdepend = gvfs: network places
optdepend = gvfs-mtp: phones
optdepend = gvfs-gphoto2: cameras
optdepend = libreoffice-fresh: Office document previews
EOF
  (cd "$R" && LANG=C bsdtar -czf .MTREE --format=mtree --uid 0 --gid 0 \
    --options='!all,use-set,type,uid,gid,mode,time,size,md5,sha256,link' .PKGINFO usr)
  (cd "$R" && tar --owner=0 --group=0 --numeric-owner --sort=name -cf - .MTREE .PKGINFO usr) \
    | zstd -q -f -19 -o "$OUT/maia-$V-1-$A.pkg.tar.zst"
  echo "pacman: maia-$V-1-$A.pkg.tar.zst"
else
  echo "pacman: skipped (no zstd or bsdtar)"
fi

# ---------------------------------------------------------------- AppImage
# The runtime is the first code that runs in an AppImage. Left alone, appimagetool downloads
# whatever is newest at that moment, so it is given a fixed one: release 20251108 of
# github.com/AppImage/type2-runtime.
case "$A" in
  x86_64) RUNTIME=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  aarch64) RUNTIME=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
esac
AIT=${APPIMAGETOOL:-$(command -v appimagetool || true)}
[ -z "$AIT" ] || AIT=$(readlink -f "$AIT")
if [ -n "$AIT" ] && [ -n "${APPIMAGE_RUNTIME:-}" ]; then
  # A copy, so that what was checked is what is used.
  cp "$APPIMAGE_RUNTIME" "$W/runtime"
  echo "$RUNTIME  $W/runtime" | sha256sum -c - >/dev/null || { echo "$APPIMAGE_RUNTIME is another runtime" >&2; exit 1; }
  R=$W/Maia.AppDir
  tree "$R/usr"
  cp "$C/packaging/$ID.desktop" "$R/$ID.desktop"
  cp "$C/assets/maia.png" "$R/$ID.png"
  ln -s "$ID.png" "$R/.DirIcon"
  ln -s usr/bin/maia "$R/AppRun"
  # Without FUSE (a CI runner) appimagetool, itself an AppImage, unpacks and runs.
  # What programs that keep AppImages look for: the version, and where the newest one is. With
  # the .zsync beside it they fetch only what has changed.
  image=Maia-$V-$A.AppImage
  (cd "$OUT" && ARCH=$A VERSION=$V APPIMAGE_EXTRACT_AND_RUN=1 "$AIT" --no-appstream \
    --updateinformation "gh-releases-zsync|yappologistic|Maia|latest|Maia-*-$A.AppImage.zsync" \
    --runtime-file "$W/runtime" "$R" "$image" >/dev/null)
  [ -s "$OUT/$image.zsync" ] || { echo "appimagetool made no $image.zsync" >&2; exit 1; }
  chmod 755 "$OUT/$image"
  echo "AppImage: Maia-$V-$A.AppImage"
else
  echo "AppImage: skipped (no appimagetool, or no APPIMAGE_RUNTIME)"
fi
