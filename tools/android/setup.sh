#!/usr/bin/env bash
# Installs the Android SDK pieces the phone app is built and tested with. Accept the SDK licenses
# yourself first (they are yours to read):
#   JAVA_HOME=/opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home sdkmanager --sdk_root="$HOME/Library/Android/sdk" --licenses
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
. "$root/tools/android/env.sh"
if [[ ! -d "$ANDROID_HOME/licenses" ]]; then
  echo "Accept the Android SDK licenses first (see the top of this script)." >&2
  exit 1
fi
sdkmanager --sdk_root="$ANDROID_HOME" --install \
  "platform-tools" "emulator" "platforms;android-36" "build-tools;36.0.0" \
  "system-images;android-36;default;arm64-v8a" "ndk;30.0.16248370"
