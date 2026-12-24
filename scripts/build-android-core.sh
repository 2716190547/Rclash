#!/usr/bin/env bash
# Build the pinned Android C ABI independently of the Rune workspace.
set -euo pipefail
cd "$(dirname "$0")/.."
out="$PWD/target/android-core"
mkdir -p "$out"
python3 -B scripts/release-core.py --target aarch64-linux-android --prepare
source_dir="$(python3 -B -c 'import runpy; print(runpy.run_path("scripts/release-core.py")["SOURCE"])')"
ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:?Android NDK required}}"
host=("$ndk"/toolchains/llvm/prebuilt/*)
bin="${host[0]}/bin"
export ANDROID_NDK_HOME="$ndk" ANDROID_NDK_ROOT="$ndk"
export CC_aarch64_linux_android="$bin/aarch64-linux-android26-clang"
export CXX_aarch64_linux_android="$CC_aarch64_linux_android++"
export AR_aarch64_linux_android="$bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
export CMAKE_TOOLCHAIN_FILE_aarch64_linux_android="$out/android.toolchain.cmake"
printf 'set(ANDROID_ABI "arm64-v8a")\nset(ANDROID_PLATFORM "android-26")\ninclude("%s")\n' \
  "$ndk/build/cmake/android.toolchain.cmake" > "$CMAKE_TOOLCHAIN_FILE_aarch64_linux_android"
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android="--sysroot=${host[0]}/sysroot --target=aarch64-linux-android26"
export BORING_BSSL_RUST_CPPLIB=c++_static CFLAGS=-DNDEBUG CXXFLAGS=-DNDEBUG
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
export CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=4
cd "$source_dir"
cargo +1.100.0 build --locked --release --target aarch64-linux-android -p concord-android
cp target/aarch64-linux-android/release/libconcord.so "$out/"
cp LICENSE THIRD_PARTY_NOTICES.md "$out/"
