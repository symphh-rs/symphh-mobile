#!/usr/bin/env bash
# Builds sympHH for Android and puts it together as an APK.
#
#   android/apk.sh                 for phones (arm64-v8a)
#   android/apk.sh x86_64          for the emulator on a computer
#
# The result is dist/sympHH-<abi>.apk. There is no Gradle: the app is the Rust
# library, three Java classes, a few resources and the manifest, put together
# with the tools Gradle would call.
#
# Needs the Rust target, cargo-ndk, an NDK (ANDROID_NDK_HOME), a JDK, and an
# SDK (ANDROID_HOME) with a platform and build-tools, 35 or later.
#
# Android installs an update only over an app signed with the same key. Name
# yours with ANDROID_KEYSTORE and ANDROID_KEYSTORE_PASSWORD. Without them the
# APK is signed with a key made for it alone, and goes on a phone only where
# no other sympHH is.

set -euo pipefail

abi="${1:-arm64-v8a}"
case "$abi" in
    arm64-v8a) target=aarch64-linux-android ;;
    x86_64) target=x86_64-linux-android ;;
    *) echo "unknown ABI: $abi (arm64-v8a or x86_64)" >&2; exit 2 ;;
esac
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

sdk="${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
ndk="${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to the NDK}"
newest() { find "$1" -mindepth 1 -maxdepth 1 -name "$2" | sort -V | tail -1; }
tools="$(newest "$sdk/build-tools" '[0-9]*')"
platform="$(newest "$sdk/platforms" 'android-[0-9]*')/android.jar"
llvm="$(newest "$ndk/toolchains/llvm/prebuilt" '*')/bin"
for needed in "$tools/aapt2" "$tools/d8" "$tools/zipalign" "$tools/apksigner" "$platform" "$llvm/llvm-strip"; do
    [ -e "$needed" ] || { echo "missing: $needed" >&2; exit 1; }
done

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
build="$(git rev-list --count HEAD 2>/dev/null || echo 1)"

# The app as a library, which is how Android loads it.
cargo ndk --target "$abi" --platform 26 rustc --lib --crate-type cdylib --release --locked

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p dist "$work/classes" "$work/gen" "$work/apk/lib/$abi"
library="$work/apk/lib/$abi/libsymphh_mobile.so"
"$llvm/llvm-strip" --strip-unneeded -o "$library" "target/$target/release/libsymphh_mobile.so"
# The one function Android looks for when it has loaded it.
"$llvm/llvm-nm" --dynamic --defined-only "$library" | grep ' ANativeActivity_onCreate$' > /dev/null \
    || { echo "the library has no ANativeActivity_onCreate, so Android could not start it" >&2; exit 1; }

"$tools/aapt2" compile --dir android/res -o "$work/res.zip"
"$tools/aapt2" link -o "$work/app.apk" --manifest android/AndroidManifest.xml -I "$platform" \
    --java "$work/gen" --version-code "$build" --version-name "$version" "$work/res.zip"

find android/java android/backend/java "$work/gen" -name '*.java' > "$work/sources"
javac --release 11 -Xlint:all,-options -classpath "$platform" -d "$work/classes" "@$work/sources"
find "$work/classes" -name '*.class' > "$work/compiled"
"$tools/d8" --release --min-api 26 --lib "$platform" --output "$work/apk" "@$work/compiled"

# Stored and not packed, so that Android maps the library straight from the
# APK. Its pages have to lie at 16 KB for phones whose memory does.
(cd "$work/apk" && zip -q -X -0 "$work/app.apk" classes.dex "lib/$abi/libsymphh_mobile.so")
"$tools/zipalign" -f -P 16 4 "$work/app.apk" "$work/aligned.apk"

keystore="${ANDROID_KEYSTORE:-}"
export KEY_PASSWORD="${ANDROID_KEYSTORE_PASSWORD:-android}"
if [ -z "$keystore" ]; then
    keystore="$work/throwaway.keystore"
    keytool -genkeypair -keystore "$keystore" -storepass "$KEY_PASSWORD" -alias symphh \
        -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=sympHH test build" 2>/dev/null
fi
apk="dist/sympHH-$abi.apk"
"$tools/apksigner" sign --ks "$keystore" --ks-pass env:KEY_PASSWORD --out "$apk" "$work/aligned.apk"
"$tools/apksigner" verify "$apk"
rm -f "$apk.idsig"
echo "Built: $root/$apk ($(du -h "$apk" | cut -f1), sympHH $version, build $build)"
