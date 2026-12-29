#!/bin/bash
# Builds and signs the Android app, target/rustmanga.apk. Run inside the Ubuntu environment.
set -euo pipefail
cd "$(dirname "$0")"
T=aarch64-linux-android
JAR=/usr/lib/android-sdk/platforms/android-23/android.jar
KEY=android/debug.keystore
# The TLS library has some C in it.
export CC_aarch64_linux_android=${CC_aarch64_linux_android:-/data/data/com.termux/files/usr/bin/clang}
export AR_aarch64_linux_android=${AR_aarch64_linux_android:-/data/data/com.termux/files/usr/bin/llvm-ar}
export CFLAGS_aarch64_linux_android=${CFLAGS_aarch64_linux_android:---target=aarch64-linux-android26}
cargo rustc -j2 --release --lib --crate-type cdylib --target $T
OUT=$(mktemp -d target/apk.XXXXXX)
trap 'rm -rf "$OUT"' EXIT
mkdir -p "$OUT/stage/lib/arm64-v8a"
cp target/$T/release/librustmanga.so "$OUT/stage/lib/arm64-v8a/"
python3 -I tools/icon.py android/res/mipmap-xxxhdpi/ic_launcher.png
aapt package -f -M android/AndroidManifest.xml -S android/res -I "$JAR" -F "$OUT/raw.apk"
mkdir -p "$OUT/stage/assets"
cp LICENSE NOTICE "$OUT/stage/assets/"
(cd "$OUT/stage" && zip -q -r ../raw.apk lib assets)
zipalign -f 4 "$OUT/raw.apk" "$OUT/aligned.apk"
# Local debug key. Keep it: updates must be signed with the same key.
[ -f $KEY ] || keytool -genkeypair -keystore $KEY -storepass android -keypass android \
  -alias debug -dname "CN=Android Debug" -keyalg RSA -keysize 2048 -validity 10000
apksigner sign --ks $KEY --ks-pass pass:android --min-sdk-version 30 --out target/rustmanga.apk "$OUT/aligned.apk"
apksigner verify --verbose --min-sdk-version 30 target/rustmanga.apk
ls -la target/rustmanga.apk
