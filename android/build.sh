#!/usr/bin/env bash
# Build the Android app: the web app bundled in an APK. Only the shared space
# uses the network.
#   android/build.sh [output.apk]
# DEBUG=1 makes a build that android/test.mjs can drive; not for real use.
# Needs the Android SDK (platform + build-tools), a JDK, trunk. No Gradle.
# Signing key: LEADSHEET_KEYSTORE, and its password in the file "<keystore>.pass".
# It is created on first use. KEEP IT: Android refuses an update signed by
# another key, and uninstalling the app erases its songs.
set -euo pipefail
cd "$(dirname "$0")/.."

SDK=${ANDROID_HOME:-$HOME/Android/Sdk}
TOOLS=$(ls -d "$SDK"/build-tools/* | sort -V | tail -1)
JAR=$(ls -d "$SDK"/platforms/android-*/android.jar | sort -V | tail -1)
KEY=${LEADSHEET_KEYSTORE:-$HOME/.config/leadsheet-player/android.p12}
OUT=$(realpath -m "${1:-dist/leadsheet-player.apk}")
VERSION=$(git describe --tags --always --dirty)
CODE=$(git rev-list --count HEAD)
PATH=$PATH:$HOME/.cargo/bin

W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
mkdir -p "$W/assets" "$W/classes" "$W/dex" "$(dirname "$OUT")"

(cd web && BUILD_INFO="$VERSION (appli) · $(date -u +%Y-%m-%d)" \
  trunk build --release --locked --public-url / --dist "$W/assets/www")
rm -f "$W/assets/www/service-worker.js" "$W/assets/www/manifest.json"

"$TOOLS/aapt2" compile --dir android/res -o "$W/res.zip"
"$TOOLS/aapt2" link ${DEBUG:+--debug-mode} -o "$W/app.apk" -I "$JAR" --manifest android/AndroidManifest.xml \
  --min-sdk-version 26 --target-sdk-version 34 \
  --version-code "$CODE" --version-name "$VERSION" -A "$W/assets" "$W/res.zip"
javac --release 17 -Xlint:-options -cp "$JAR" -d "$W/classes" $(find android/src -name '*.java')
"$TOOLS/d8" --release --min-api 26 --lib "$JAR" --output "$W/dex" $(find "$W/classes" -name '*.class')
jar --update --no-manifest --file "$W/app.apk" -C "$W/dex" classes.dex
"$TOOLS/zipalign" -f 4 "$W/app.apk" "$W/aligned.apk"

if [ ! -e "$KEY" ]; then
  mkdir -p "$(dirname "$KEY")"
  (umask 077; head -c 24 /dev/urandom | base64 | tr -d '/+=\n' > "$KEY.pass"
   keytool -genkeypair -keystore "$KEY" -storetype PKCS12 -storepass:file "$KEY.pass" \
     -alias app -keyalg RSA -keysize 3072 -validity 20000 -dname "CN=leadsheet-player")
  echo "New signing key: $KEY (keep a copy, with $KEY.pass)"
fi
"$TOOLS/apksigner" sign --ks "$KEY" --ks-pass "file:$KEY.pass" --out "$OUT" "$W/aligned.apk"
rm -f "$OUT.idsig"
"$TOOLS/apksigner" verify "$OUT"
echo "$OUT ($VERSION, code $CODE)"
