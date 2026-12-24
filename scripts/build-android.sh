#!/usr/bin/env bash
# Assemble and align on a Linux runner. Only the local release machine signs for distribution.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/preview-common.sh
rune_root="$(resolve_rune_root aarch64-linux-android)"
out="$PWD/target/apk"
mkdir -p "$out/res/mipmap-xxxhdpi"
cp assets/brand/rclash-icon-512.png "$out/res/mipmap-xxxhdpi/ic_launcher.png"
cargo build --locked --manifest-path "$rune_root/crates/rune-cli/Cargo.toml" --target-dir target/rune-cli --bin rune
target/rune-cli/debug/rune android build --release --abi arm64-v8a --split-per-abi \
  --manifest-path "$PWD/packaging/android/Cargo.toml" --android-manifest "$PWD/$manifest" \
  --res "$out/res" --rune-kotlin-dir "$rune_root/crates/rune/android/src/main/java/dev/rune" --out-dir "$out"
preview_metadata "$out/assets"
align=$(find "$ANDROID_HOME/build-tools" -name zipalign | sort -V | tail -1)
cd "$out"
apk=rclash_android-arm64-v8a.apk
"$(dirname "$align")/aapt" dump badging "$apk" > badging.txt
grep -F "package: name='com.rclash.remote' versionCode='$build_number' versionName='$version'" badging.txt
# Rewriting the ZIP removes the CLI's temporary signing block.
zip -q -d "$apk" 'META-INF/*' || [[ $? == 12 ]]
zip -q "$apk" assets/*
"$align" -f -P 16 4 "$apk" unsigned.apk
