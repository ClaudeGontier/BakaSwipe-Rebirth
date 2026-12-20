#!/usr/bin/env bash
# Construit l'APK Android sans Gradle : cargo-ndk + javac + d8 + aapt2 + zipalign + apksigner.
#
# Requis : ANDROID_HOME (platform android-37*, build-tools, ndk), JDK (javac/keytool), cargo-ndk,
#          cibles rustup aarch64-linux-android / x86_64-linux-android.
# Options (variables d'environnement) :
#   ABIS="arm64-v8a x86_64"        ABI embarquées
#   OUT=dist/BakaSwipe-vX.Y.Z.apk  fichier produit
#   SIGNING_KEYSTORE, SIGNING_STORE_PASSWORD, SIGNING_KEY_ALIAS, SIGNING_KEY_PASSWORD
#                                  clé de release (sinon clé debug ~/.android/debug.keystore)
#   MAL_CLIENT_ID                  Client ID intégré (sinon saisi au login)
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

: "${ANDROID_HOME:?ANDROID_HOME non défini}"
ABIS=${ABIS:-"arm64-v8a x86_64"}
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version *= *"\(.*\)"/\1/p' Cargo.toml)
IFS=. read -r major minor patch <<<"$version"
version_code=$((major * 10000 + minor * 100 + patch)) # v1 s'arrêtait à 5 : 2.0.0 => 20000
OUT=${OUT:-dist/BakaSwipe-v$version.apk}

platform=$(ls -d "$ANDROID_HOME"/platforms/android-* | sort -V | tail -1)
android_jar=$platform/android.jar
build_tools=$(ls -d "$ANDROID_HOME"/build-tools/* | sort -V | tail -1)
if [ -z "${ANDROID_NDK_HOME:-}" ]; then
    ANDROID_NDK_HOME=$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)
    export ANDROID_NDK_HOME
fi
# Le build script de Slint ne reconnaît pas les plateformes "android-37.0"
export ANDROID_JAR=$android_jar

work=target/apk
rm -rf "$work"
mkdir -p "$work/classes" "$work/dex" "$work/apk/lib" "$(dirname "$OUT")"

echo "==> BakaSwipe $version (versionCode $version_code), $(basename "$platform"), build-tools $(basename "$build_tools")"

# 1. Code natif
targets=()
for abi in $ABIS; do targets+=(-t "$abi"); done
cargo ndk "${targets[@]}" -P 26 -o "$work/apk/lib" build -p bakaswipe-android --release

# 2. Java (OAuthRedirectActivity) -> classes.dex
javac --release 11 -Xlint:-options -classpath "$android_jar" -d "$work/classes" \
    $(find android/java -name '*.java')
"$build_tools/d8" --release --min-api 26 --lib "$android_jar" --output "$work/dex" \
    $(find "$work/classes" -name '*.class')

# 3. Ressources + manifeste
"$build_tools/aapt2" compile --dir android/res -o "$work/res.zip"
"$build_tools/aapt2" link -o "$work/unaligned.apk" -I "$android_jar" \
    --manifest android/AndroidManifest.xml --min-sdk-version 26 --target-sdk-version 37 \
    --version-code "$version_code" --version-name "$version" "$work/res.zip"

# 4. Assemblage
(cd "$work/dex" && zip -q -X "$root/$work/unaligned.apk" classes.dex)
(cd "$work/apk" && zip -q -X -r "$root/$work/unaligned.apk" lib)
"$build_tools/zipalign" -f -P 16 4 "$work/unaligned.apk" "$work/aligned.apk"

# 5. Signature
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
    echo "!! Pas de SIGNING_KEYSTORE : APK signé avec la clé debug (pas de mise à jour d'une version release)"
fi
"$build_tools/apksigner" sign --ks "$ks" --ks-pass "$ks_pass" --key-pass "$key_pass" --ks-key-alias "$alias" \
    --out "$OUT" "$work/aligned.apk"
rm -f "$OUT.idsig"
"$build_tools/apksigner" verify "$OUT"
echo "==> $OUT ($(du -h "$OUT" | cut -f1))"
