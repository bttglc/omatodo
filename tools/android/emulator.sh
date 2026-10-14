#!/usr/bin/env bash
# Starts the test phone: Android 16 without Google services (as on GrapheneOS), created once.
# `--window` shows it; otherwise it runs without a window.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
. "$root/tools/android/env.sh"
image="system-images;android-36;default;arm64-v8a"
if ! avdmanager list avd -c 2>/dev/null | grep -qx omatodo; then
  echo no | avdmanager create avd -n omatodo -k "$image" -d pixel_7 --force >/dev/null
  avdmanager list avd -c 2>/dev/null | grep -qx omatodo || { echo "Could not create the emulator (is $image installed?)" >&2; exit 1; }
  config="$HOME/.android/avd/omatodo.avd/config.ini"
  sed -i '' -e 's/^disk.dataPartition.size=.*/disk.dataPartition.size=4G/' -e 's/^hw.keyboard=.*/hw.keyboard=yes/' "$config"
fi
if adb devices | grep -q "emulator-"; then
  echo "The emulator is running."
  exit 0
fi
window=(-no-window)
[[ "${1:-}" == --window ]] && window=()
nohup emulator -avd omatodo -no-snapshot-save -no-boot-anim -no-audio ${window[@]+"${window[@]}"} >/tmp/omatodo-emulator.log 2>&1 &
for _ in $(seq 1 150); do
  [[ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] && break
  sleep 2
done
[[ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" == 1 ]] || { echo "The emulator didn't boot (see /tmp/omatodo-emulator.log)" >&2; exit 1; }
adb shell settings put global window_animation_scale 0
adb shell settings put global transition_animation_scale 0
adb shell settings put global animator_duration_scale 0
echo "The emulator is ready."
