#!/usr/bin/env bash
# Builds the Android APK without Gradle: cargo-ndk + javac + d8 + aapt2 + zipalign + apksigner.
#
# Requires: ANDROID_HOME (platform android-37*, build-tools, ndk), JDK (javac/keytool), cargo-ndk,
#           rustup targets aarch64-linux-android / x86_64-linux-android.
# Options (environment variables):
#   ABIS="arm64-v8a x86_64"        bundled ABIs
#   OUT=dist/BakaSwipe-vX.Y.Z.apk  output file
#   SIGNING_KEYSTORE, SIGNING_STORE_PASSWORD, SIGNING_KEY_ALIAS, SIGNING_KEY_PASSWORD
#                                  release key (otherwise debug key ~/.android/debug.keystore)
#   MAL_CLIENT_ID                  built-in Client ID (otherwise entered at login)
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

: "${ANDROID_HOME:?ANDROID_HOME is not set}"
ABIS=${ABIS:-"arm64-v8a x86_64"}
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)
IFS=. read -r major minor patch <<<"$version"
version_code=$((major * 10000 + minor * 100 + patch)) # v1 stopped at 5: 2.0.0 => 20000
OUT=${OUT:-dist/BakaSwipe-v$version.apk}

platform=$(ls -d "$ANDROID_HOME"/platforms/android-* | sort -V | tail -1)
android_jar=$platform/android.jar
build_tools=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
    ANDROID_NDK_HOME=$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)
    export ANDROID_NDK_HOME
fi
# Slint's build script doesn't recognize "android-37.0" style platforms
export ANDROID_JAR=$android_jar

work=target/apk
rm -rf "$work"
mkdir -p "$work/classes" "$work/dex" "$work/apk/lib" "$(dirname "$OUT")"

echo "==> BakaSwipe $version (versionCode $version_code), $(basename "$platform"), build-tools $(basename "$build_tools")"

# 1. Native code
targets=()
for abi in $ABIS; do targets+=(-t "$abi"); done
cargo ndk "${targets[@]}" -P 26 -o "$work/apk/lib" build -p bakaswipe-android --release

# 2. Java (OAuthRedirectActivity) -> classes.dex
javac --release 11 -Xlint:-options -classpath "$android_jar" -d "$work/classes" \
    $(find android/java -name '*.java')
"$build_tools/d8" --release --min-api 26 --lib "$android_jar" --output "$work/dex" \
    $(find "$work/classes" -name '*.class')

# 3. Resources + manifest
"$build_tools/aapt2" compile --dir android/res -o "$work/res.zip"
"$build_tools/aapt2" link -o "$work/unaligned.apk" -I "$android_jar" \
    --manifest android/AndroidManifest.xml --min-sdk-version 26 --target-sdk-version 37 \
    --version-code "$version_code" --version-name "$version" "$work/res.zip"

# 4. Packaging
(cd "$work/dex" && zip -q -X "$root/$work/unaligned.apk" classes.dex)
(cd "$work/apk" && zip -q -X -r "$root/$work/unaligned.apk" lib)
"$build_tools/zipalign" -f -P 16 4 "$work/unaligned.apk" "$work/aligned.apk"

# 5. Signing
if [ -n "${SIGNING_KEYSTORE:-}" ]; then
    ks=$SIGNING_KEYSTORE
    ks_pass=pass:$SIGNING_STORE_PASSWORD
    key_pass=pass:${SIGNING_KEY_PASSWORD:-$SIGNING_STORE_PASSWORD}
    alias=$SIGNING_KEY_ALIAS
else
    ks=$HOME/.android/debug.keystore
    ks_pass=pass:android
    key_pass=pass:android
    alias=androiddebugkey
    if [ ! -f "$ks" ]; then
        mkdir -p "$(dirname "$ks")"
        keytool -genkeypair -keystore "$ks" -storepass android -keypass android -alias "$alias" \
            -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US" >/dev/null
    fi
    echo "!! No SIGNING_KEYSTORE: APK signed with the debug key (can't update a release build)"
fi
"$build_tools/apksigner" sign --ks "$ks" --ks-pass "$ks_pass" --key-pass "$key_pass" --ks-key-alias "$alias" \
    --out "$OUT" "$work/aligned.apk"
rm -f "$OUT.idsig"
"$build_tools/apksigner" verify "$OUT"
echo "==> $OUT ($(du -h "$OUT" | cut -f1))"
