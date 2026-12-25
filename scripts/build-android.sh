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
  cargo build --locked --manifest-path "$rune_root/crates/rune-cli/Cargo.toml" --target-dir target/rune-cli --bin rune
  # Rune compresses the client and DEX and enables install-time extraction in the staged manifest.
  target/rune-cli/debug/rune android build --release --abi arm64-v8a --split-per-abi --compress-native-libs \
    --manifest-path "$PWD/packaging/android/Cargo.toml" --android-manifest "$PWD/$manifest" \
    --source "$PWD/packaging/android/kotlin" --res "$out/res" --rune-kotlin-dir "$rune_root/crates/rune/android/src/main/java/dev/rune" --out-dir "$out"
  [[ ${1:-} != --client-only ]] || exit 0
fi
preview_metadata "$out/assets"
mkdir -p "$out/lib/arm64-v8a"
cp target/android-core/libconcord.so "$out/lib/arm64-v8a/"
cp target/android-core/LICENSE "$out/assets/Concord-LICENSE"
cp target/android-core/THIRD_PARTY_NOTICES.md "$out/assets/Concord-THIRD_PARTY_NOTICES.md"
align=$(find "$ANDROID_HOME/build-tools" -name zipalign | sort -V | tail -1)
cd "$out"
apk=rclash_android-arm64-v8a.apk
"$(dirname "$align")/aapt" dump badging "$apk" > badging.txt
grep -F "package: name='com.rclash.remote' versionCode='$build_number' versionName='$version'" badging.txt
# Rewriting the ZIP removes the CLI's temporary signing block.
zip -q -d "$apk" 'META-INF/*' || [[ $? == 12 ]]
zip -q "$apk" assets/{rclash-build.json,Twemoji-NOTICE.txt,Anton-OFL.txt,Concord-LICENSE,Concord-THIRD_PARTY_NOTICES.md}
zip -q -9 "$apk" lib/arm64-v8a/libconcord.so
"$align" -f -P 16 4 "$apk" unsigned.apk
"$align" -c -P 16 4 unsigned.apk
wc -c < unsigned.apk | awk '{printf "Android arm64 unsigned.apk %.2f MiB\n", $1 / 1048576}'
