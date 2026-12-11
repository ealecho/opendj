#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
ANDROID_DIR="$ROOT/crates/tablet/android"

export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
    ANDROID_NDK_HOME="$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -n 1)"
    export ANDROID_NDK_HOME
fi
export ANDROID_PLATFORM="${ANDROID_PLATFORM:-36}"
export ANDROID_JAR="${ANDROID_JAR:-$ANDROID_HOME/platforms/android-$ANDROID_PLATFORM/android.jar}"
export BINDGEN_EXTRA_CLANG_ARGS="--sysroot=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/sysroot"

# Default to openDJ's `fast` profile (opt-level 2..3 for dependencies & tablet
# waveform renderer, debug=false for fast 60fps UI & compact APK).
PROFILE_ARGS=(--profile fast)
GRADLE_TASK="assembleDebug"
if [[ "${1:-}" == "--release" ]]; then
    PROFILE_ARGS=(--release)
    GRADLE_TASK="assembleRelease"
elif [[ "${1:-}" == "--debug" ]]; then
    PROFILE_ARGS=()
    GRADLE_TASK="assembleDebug"
fi

echo "==> Building libopendj_tablet.so (arm64-v8a)..."
cd "$ROOT"
cargo ndk \
    -t arm64-v8a \
    -P 29 \
    --link-libcxx-shared \
    -o "$ANDROID_DIR/app/src/main/jniLibs" \
    build -p opendj-tablet --lib "${PROFILE_ARGS[@]}"

# Remove stray rten dylib artifact (libopendj_tablet.so links rten statically).
rm -f "$ANDROID_DIR"/app/src/main/jniLibs/*/librten-*.so

echo "==> Packaging APK ($GRADLE_TASK)..."
cd "$ANDROID_DIR"
./gradlew "$GRADLE_TASK" --no-daemon

echo "==> Done! APKs:"
ls -lh "$ANDROID_DIR"/app/build/outputs/apk/*/*.apk
