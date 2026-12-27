#!/bin/sh
# Packs a built program for Fedora, openSUSE and their relatives:
#   tools/rpm.sh PROGRAM OUT.rpm [ARCHITECTURE]
# Needs rpmbuild and python3.
set -e
PROGRAM=$(realpath "$1")
RPM=$(realpath -m "$2")
ARCH=${3:-x86_64}
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
umask 022
D=$(mktemp -d)
trap 'rm -rf "$D"' EXIT
mkdir "$D/tree"
tools/stage.sh "$PROGRAM" "$D/tree"
install -Dm644 CHANGELOG.md "$D/tree/usr/share/doc/rustmanga/CHANGELOG.md"
install -Dm644 LICENSE "$D/tree/usr/share/licenses/rustmanga/LICENSE"

# The libraries of windows are opened as the program runs, so rpmbuild cannot
# find them. They go by file name, as distributions name the packages
# differently; the rest, glibc included, rpmbuild reads from the program.
cat > "$D/rustmanga.spec" <<EOF
%global debug_package %{nil}
%global __os_install_post %{nil}
%global _build_id_links none
%global _binary_payload w7.xzdio
%global _rpmformat 4
Name: rustmanga
Version: $V
Release: 1
Summary: Fast native manga reader
License: Apache-2.0
URL: https://github.com/maximumsw/RustManga
Requires: libwayland-client.so.0()(64bit)
Requires: libxkbcommon.so.0()(64bit)
Requires: libxkbcommon-x11.so.0()(64bit)
Requires: libX11.so.6()(64bit)
Requires: libX11-xcb.so.1()(64bit)
Requires: libxcb.so.1()(64bit)
Requires: libXcursor.so.1()(64bit)
Requires: libXi.so.6()(64bit)
Requires: hicolor-icon-theme
Recommends: xdg-utils
Recommends: xdg-desktop-portal
Recommends: /usr/bin/pkexec

%description
Reads manga from folders, CBZ, CBR, CB7, CBT and EPUB files, from the
folders of Mihon, and from online sites that are added as lists.

It has right-to-left, left-to-right and long strip modes, two pages side by
side, categories, downloads, backups and statistics.

%install
mkdir -p %{buildroot}
cp -a $D/tree/. %{buildroot}/

%files
%defattr(-,root,root,-)
/usr/bin/rustmanga
/usr/share/applications/rustmanga.desktop
/usr/share/metainfo/io.github.maximumsw.RustManga.metainfo.xml
/usr/share/icons/hicolor/*/apps/rustmanga.png
%dir /usr/share/doc/rustmanga
%doc /usr/share/doc/rustmanga/*
%dir /usr/share/licenses/rustmanga
%license /usr/share/licenses/rustmanga/LICENSE
EOF
rpmbuild -bb --quiet --target "$ARCH-linux" --define "_topdir $D/build" --define "_rpmdir $D/out" "$D/rustmanga.spec"
mkdir -p "$(dirname "$RPM")"
cp "$D"/out/*/rustmanga-*.rpm "$RPM"
