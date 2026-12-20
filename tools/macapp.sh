#!/bin/sh
# Builds RustManga.app for Apple Silicon Macs and zips it as
# target/RustManga-VERSION-macos-arm64.zip. Cross-compiles with cargo-zigbuild,
# which needs a macOS SDK: set SDKROOT to its MacOSX*.sdk folder.
set -e
cd "$(dirname "$0")/.."
: "${SDKROOT:?set SDKROOT to a MacOSX*.sdk folder}"
export SDKROOT MACOSX_DEPLOYMENT_TARGET=11.0
T=aarch64-apple-darwin
V=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
cargo zigbuild -j2 --release --bin rustmanga --target $T

OUT=$(mktemp -d target/mac.XXXXXX)
trap 'rm -rf "$OUT"' EXIT
APP="$OUT/RustManga.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/$T/release/rustmanga "$APP/Contents/MacOS/"
cp LICENSE NOTICE README.md CHANGELOG.md "$APP/Contents/Resources/"

# The icon: PNG images in an .icns container.
python3 -I tools/icon.py "$OUT/256.png" 256 0.88
python3 -I tools/icon.py "$OUT/512.png" 512 0.88
python3 -I - "$OUT" "$APP/Contents/Resources/RustManga.icns" <<'EOF'
import struct, sys
parts = b"".join(t + struct.pack(">I", 8 + len(d)) + d for t, d in
                 ((b"ic08", open(sys.argv[1] + "/256.png", "rb").read()),
                  (b"ic09", open(sys.argv[1] + "/512.png", "rb").read())))
open(sys.argv[2], "wb").write(b"icns" + struct.pack(">I", 8 + len(parts)) + parts)
EOF

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key><string>RustManga</string>
	<key>CFBundleDisplayName</key><string>RustManga</string>
	<key>CFBundleIdentifier</key><string>com.example.rustmanga</string>
	<key>CFBundleExecutable</key><string>rustmanga</string>
	<key>CFBundleIconFile</key><string>RustManga</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleVersion</key><string>$V</string>
	<key>CFBundleShortVersionString</key><string>$V</string>
	<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
	<key>LSMinimumSystemVersion</key><string>11.0</string>
	<key>LSApplicationCategoryType</key><string>public.app-category.entertainment</string>
	<key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

ZIP="$PWD/target/RustManga-$V-macos-arm64.zip"
rm -f "$ZIP"
(cd "$OUT" && zip -q -r -X "$ZIP" RustManga.app)
ls -la "$ZIP"
