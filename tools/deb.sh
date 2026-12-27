#!/bin/sh
# Packs a built program for Debian, Ubuntu and their relatives:
#   tools/deb.sh PROGRAM OUT.deb [ARCHITECTURE]
# Needs dpkg-deb, objdump and python3.
set -e
PROGRAM=$(realpath "$1")
DEB=$(realpath -m "$2")
ARCH=${3:-amd64}
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
umask 022
D=$(mktemp -d)
trap 'rm -rf "$D"' EXIT
chmod 755 "$D"
install -Dm755 "$PROGRAM" "$D/usr/bin/rustmanga"
install -Dm644 packaging/rustmanga.desktop "$D/usr/share/applications/rustmanga.desktop"
META=usr/share/metainfo/io.github.maximumsw.RustManga.metainfo.xml
install -Dm644 packaging/metainfo.xml "$D/$META"
sed -i "s/@VERSION@/$V/; s/@DATE@/$(date -u +%F)/" "$D/$META"
for n in 48 64 128 256 512; do
  mkdir -p "$D/usr/share/icons/hicolor/${n}x$n/apps"
  python3 -I tools/icon.py "$D/usr/share/icons/hicolor/${n}x$n/apps/rustmanga.png" "$n"
done
DOC="$D/usr/share/doc/rustmanga"
install -Dm644 README.md "$DOC/README.md"
install -Dm644 NOTICE "$DOC/NOTICE"
gzip -9nc CHANGELOG.md > "$DOC/changelog.gz"
cat > "$DOC/copyright" <<'EOF'
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: RustManga
Source: https://github.com/maximumsw/RustManga

Files: *
Copyright: The RustManga authors
License: Apache-2.0
 On Debian systems, the full text of the Apache License 2.0 is in
 /usr/share/common-licenses/Apache-2.0.
EOF

# The newest glibc the program asks for. The libraries of windows are opened
# as it runs, so only this list knows of them.
GLIBC=$(objdump -T "$PROGRAM" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1 | cut -d_ -f2)
GCC=
if objdump -p "$PROGRAM" | grep -q 'NEEDED.*libgcc_s'; then GCC=" libgcc-s1,"; fi
mkdir "$D/DEBIAN"
cat > "$D/DEBIAN/control" <<EOF
Package: rustmanga
Version: $V
Architecture: $ARCH
Maintainer: maximumsw <maximumsw@users.noreply.github.com>
Installed-Size: $(du -sk --apparent-size "$D/usr" | cut -f1)
Section: graphics
Priority: optional
Homepage: https://github.com/maximumsw/RustManga
Depends: libc6 (>= $GLIBC),$GCC libwayland-client0, libxkbcommon0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon-x11-0
Recommends: fonts-dejavu-core | fonts-noto-core, xdg-utils, xdg-desktop-portal, pkexec | policykit-1
Suggests: fonts-noto-cjk
Description: fast native manga reader
 Reads manga from folders, CBZ, CBR, CB7, CBT and EPUB files, from the
 folders of Mihon, and from online sites that are added as lists.
 .
 It has right-to-left, left-to-right and long strip modes, two pages side by
 side, categories, downloads, backups and statistics.
EOF
(cd "$D" && find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums)
mkdir -p "$(dirname "$DEB")"
dpkg-deb --root-owner-group -Zxz --build "$D" "$DEB"
