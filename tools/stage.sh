#!/bin/sh
# Lays out what every Linux package holds: tools/stage.sh PROGRAM FOLDER
set -e
PROGRAM=$(realpath "$1")
D=$(realpath "$2")
cd "$(dirname "$0")/.."
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
umask 022
install -Dm755 "$PROGRAM" "$D/usr/bin/rustmanga"
install -Dm644 packaging/rustmanga.desktop "$D/usr/share/applications/rustmanga.desktop"
META=usr/share/metainfo/io.github.maximumsw.RustManga.metainfo.xml
install -Dm644 packaging/metainfo.xml "$D/$META"
sed -i "s/@VERSION@/$V/; s/@DATE@/$(date -u +%F)/" "$D/$META"
for n in 48 64 128 256 512; do
  mkdir -p "$D/usr/share/icons/hicolor/${n}x$n/apps"
  python3 -I tools/icon.py "$D/usr/share/icons/hicolor/${n}x$n/apps/rustmanga.png" "$n"
done
install -Dm644 README.md "$D/usr/share/doc/rustmanga/README.md"
install -Dm644 NOTICE "$D/usr/share/doc/rustmanga/NOTICE"
