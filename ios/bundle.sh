#!/usr/bin/env bash
# Builds sympHH for an iPhone and puts it together as an app.
#
#   ios/bundle.sh aarch64-apple-ios        the phone: dist/sympHH.app and
#                                          dist/sympHH-unsigned.ipa
#   ios/bundle.sh aarch64-apple-ios-sim    the simulator on an Apple-silicon
#                                          Mac: dist/sympHH.app
#   ios/bundle.sh x86_64-apple-ios         the simulator on an Intel Mac
#
# Needs a Mac with Xcode and the Rust target named. There is no Xcode
# project: the app is the Rust program, Info.plist and two icon pictures in a
# folder, as GPUI's own iOS example is built.
#
# The IPA is not signed with a developer's certificate. It is for tools that
# sign with one's own Apple ID as they install (iloader, AltStore, SideStore).

set -euo pipefail

target="${1:?give the target: aarch64-apple-ios, aarch64-apple-ios-sim or x86_64-apple-ios}"
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

case "$target" in
    aarch64-apple-ios) platform=iPhoneOS ;;
    aarch64-apple-ios-sim | x86_64-apple-ios) platform=iPhoneSimulator ;;
    *) echo "unknown target: $target" >&2; exit 2 ;;
esac

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
# iOS takes numbers and dots only: 0.1.0 for 0.1.0-beta.
version="${version%%-*}"
build="$(git rev-list --count HEAD 2>/dev/null || echo 1)"

# The oldest iOS the app is built to run on, as GPUI's example has it.
export IPHONEOS_DEPLOYMENT_TARGET=15.0
cargo build --release --locked --target "$target"

app="dist/sympHH.app"
rm -rf dist
mkdir -p "$app"
cp "target/$target/release/symphh" "$app/symphh"
cp ios/AppIcon60x60@2x.png ios/AppIcon60x60@3x.png "$app/"
sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/$build/" -e "s/@PLATFORM@/$platform/" ios/Info.plist > "$app/Info.plist"
plutil -lint "$app/Info.plist"
# What kind of bundle this is, in the eight letters every app carries.
printf 'APPL????' > "$app/PkgInfo"

# Signed "ad hoc", with no identity: enough for the simulator, and a valid
# starting point for the tool that signs it properly on the way to a phone.
codesign --force --sign - "$app"

if [ "$platform" = iPhoneOS ]; then
    rm -rf dist/Payload
    mkdir dist/Payload
    cp -R "$app" dist/Payload/
    (cd dist && zip -qry sympHH-unsigned.ipa Payload && rm -rf Payload)
    echo "Built: $root/dist/sympHH-unsigned.ipa ($(du -h dist/sympHH-unsigned.ipa | cut -f1))"
fi
echo "Built: $root/$app (sympHH $version, build $build, $platform)"
