# The tools the phone app is built and tested with (source it: `. tools/android/env.sh`).
# JDK 21 (Homebrew openjdk@21), the Android SDK in ~/Library/Android/sdk, and Rust through rustup
# (Homebrew's Rust has no Android target) — nothing in the shell's own profile changes. The SDK's
# own command-line tools come first (Homebrew's avdmanager looks for images in the wrong place).
export JAVA_HOME=${JAVA_HOME:-${JAVA_HOME_21:-/opt/homebrew/opt/openjdk@21/libexec/openjdk.jdk/Contents/Home}}
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Library/Android/sdk}
export ANDROID_SDK_ROOT=$ANDROID_HOME
export PATH=/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$JAVA_HOME/bin:$PATH
export OMATODO_RUST_TOOLCHAIN=${OMATODO_RUST_TOOLCHAIN:-1.99.0}
