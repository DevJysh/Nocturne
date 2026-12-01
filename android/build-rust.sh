#!/usr/bin/env bash
set -euo pipefail

# Build Rust native libraries for Android arm64-v8a (and optional x86_64) via cargo-ndk.
# Usage: ./android/build-rust.sh [debug|release] [arm64-only|all]

PROFILE="${1:-release}"
ABIS="${2:-arm64-only}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${REPO_ROOT}/android/app/src/main/jniLibs"

export PATH="${HOME}/.cargo/bin:${PATH}"
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_SDK_ROOT="${ANDROID_SDK_ROOT:-$ANDROID_HOME}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/30.0.16248370}"
export ANDROID_JAR="${ANDROID_JAR:-$ANDROID_HOME/platforms/android-35/android.jar}"

if ! command -v cargo-ndk >/dev/null 2>&1; then
    echo "error: cargo-ndk not found. Install with: cargo install cargo-ndk" >&2
    exit 1
fi

ARGS=(-P 28 -t arm64-v8a)
if [[ "${ABIS}" == "all" ]]; then
    ARGS+=(-t x86_64)
fi
ARGS+=(-o "${OUT_DIR}" build -p nocturne-app)
if [[ "${PROFILE}" == "release" ]]; then
    ARGS+=(--release)
fi

cd "${REPO_ROOT}"
exec cargo ndk "${ARGS[@]}"
