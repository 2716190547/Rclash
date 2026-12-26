#!/usr/bin/env bash
# Assemble and align on a Linux runner. Only the local release machine signs for distribution.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/preview-common.sh
out="$PWD/target/apk"
case "${1:-}" in
  --assemble-only|--client-only) ;;
  "") bash scripts/build-android-core.sh ;;
  *) echo "Usage: $0 [--client-only|--assemble-only]" >&2; exit 2 ;;
esac
if [[ ${1:-} != --assemble-only ]]; then
  rune_root="$(resolve_rune_root aarch64-linux-android)"
  mkdir -p "$out/res/mipmap-xxxhdpi"
  cp assets/brand/rclash-icon-512.png "$out/res/mipmap-xxxhdpi/ic_launcher.png"
  ndk="${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:?Android NDK required}}"
  bin=("$ndk"/toolchains/llvm/prebuilt/*/bin)
  export CC_aarch64_linux_android="${bin[0]}/aarch64-linux-android26-clang"
  export AR_aarch64_linux_android="${bin[0]}/llvm-ar"
  export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
  export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
  cargo build --locked --release -p rclash_android --target aarch64-linux-android --target-dir target
  mkdir -p "$out/jniLibs/arm64-v8a"
  cp target/aarch64-linux-android/release/librclash_android.so "$out/jniLibs/arm64-v8a/"
  # Gradle merges the scanner's AAR resources and manifest with the pinned Rune host.
  gradle -p packaging/android -PruneHost="$rune_root/crates/rune/android/src/main/java" assembleRelease
  cp "$out/build/outputs/apk/release/"*-release-unsigned.apk "$out/rclash_android-arm64-v8a.apk"
  [[ ${1:-} != --client-only ]] || exit 0
fi
(cd target/android-core; sha256sum -c SHA256SUMS)
preview_metadata "$out/assets"
cp target/android-core/Concord-version "$out/assets/"
mkdir -p "$out/lib/arm64-v8a"
cp target/android-core/libconcord.so "$out/lib/arm64-v8a/"
cp LICENSE-APACHE "$out/assets/Android-LICENSE"
cp packaging/android/Android-NOTICE.txt "$out/assets/"
cp target/android-core/LICENSE "$out/assets/Concord-LICENSE"
cp target/android-core/THIRD_PARTY_NOTICES.md "$out/assets/Concord-THIRD_PARTY_NOTICES.md"
align=$(find "$ANDROID_HOME/build-tools" -name zipalign | sort -V | tail -1)
cd "$out"
apk=rclash_android-arm64-v8a.apk
"$(dirname "$align")/aapt" dump badging "$apk" > badging.txt
grep -F "package: name='com.rclash.remote' versionCode='$build_number' versionName='$version'" badging.txt
zip -q "$apk" assets/{rclash-build.json,Twemoji-NOTICE.txt,Anton-OFL.txt,Android-LICENSE,Android-NOTICE.txt,Concord-version,Concord-LICENSE,Concord-THIRD_PARTY_NOTICES.md}
zip -q -9 "$apk" lib/arm64-v8a/libconcord.so
"$align" -f -P 16 4 "$apk" unsigned.apk
"$align" -c -P 16 4 unsigned.apk
wc -c < unsigned.apk | awk '{printf "Android arm64 unsigned.apk %.2f MiB\n", $1 / 1048576}'
