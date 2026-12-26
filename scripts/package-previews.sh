#!/usr/bin/env bash
# Like Rplayer, use the locked Rune templates, not a separately installed SDK.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/preview-common.sh
out="$PWD/target/packages/$sha"
prefix="$out/Rclash-$tag"
mkdir -p "$out"
work="$(mktemp -d "$PWD/target/preview.XXXXXX")"
trap 'wait; rm -rf "$work"' EXIT

package_web() {
  local web="$work/web"
  "$bindgen" target/wasm32-unknown-unknown/release/rclash_rune.wasm --target web --no-typescript --out-dir "$web"
  cp packaging/web/index.html assets/brand/rclash-favicon-small-16px.svg "$web/"
  preview_metadata "$web"
  (cd "$web"; zip -qr "$work/web.zip" *)
  mv "$work/web.zip" "$prefix-web-wasm.zip"
}

package_ios() {
  local mode="$1" target=aarch64-apple-ios platform=iPhoneOS dest="$work/Payload"
  if [[ "$mode" == sim ]]; then
    target=aarch64-apple-ios-sim
    platform=iPhoneSimulator
    dest="$work/sim"
  fi
  bash "$rune_root/scripts/ios-app" --manifest-path "$PWD/Cargo.toml" --package rclash_rune --name Rclash \
    --version "${version%%-*}" --build-number "$build_number" --bundle-id com.rclash.remote \
    --binary "$PWD/target/$target/release/rclash_rune" --out "$dest" --target "$mode" \
    --icon "$PWD/assets/brand/rclash-app-icon-light-1024.png" --release --no-sign
  local app="$dest/Rclash.app" plist="$dest/Rclash.app/Info.plist"
  plutil -insert CFBundleSupportedPlatforms -json "[\"$platform\"]" "$plist"
  plutil -insert NSLocalNetworkUsageDescription -string '访问你指定的局域网订阅和代理控制器。' "$plist"
  plutil -insert NSCameraUsageDescription -string '在本机识别订阅二维码，自动下载并添加订阅。' "$plist"
  preview_metadata "$app"
  if [[ "$mode" == sim ]]; then
    codesign --force --sign - "$app"
    (cd "$dest"; zip -qry "$work/simulator.zip" Rclash.app)
    mv "$work/simulator.zip" "$prefix-ios-simulator-arm64.zip"
  else
    bash scripts/build-ios-tunnel.sh "$app"
    (cd "$work"; zip -qry device.ipa Payload)
    mv "$work/device.ipa" "$prefix-ios-arm64-unsigned.ipa"
  fi
}

sign_android() {
  local id="$1" keys="${RCLASH_ANDROID_KEYS:-$HOME/.config/rclash-release}" apk="$work/signed.apk"
  local cert=da7a2c68c2e43ad6c4113f238ffbe0eaeb0b951535cdbfd22348002529a78269
  local signer=(apksigner)
  if [[ -n "${APKSIGNER_JAR:-}" ]]; then signer=(java -jar "$APKSIGNER_JAR"); fi
  [[ "$id" =~ ^[0-9]+$ ]]
  local repo
  repo="$(gh repo view --json nameWithOwner --jq .nameWithOwner)"
  [[ "$(gh api "repos/$repo/actions/runs/$id" --jq '[.path,.head_branch,.head_sha,.conclusion,.event]|join(" ")')" == ".github/workflows/android.yml main $sha success workflow_dispatch" ]] || { echo "Wrong Android build" >&2; exit 1; }
  gh run download "$id" --repo "$repo" -n android-arm64 -D "$work/android"
  python3 -B -c 'import sys; from pathlib import Path; from scripts.release_assets import verify_preview; verify_preview(Path(sys.argv[1]),*sys.argv[2:])' "$work/android/unsigned.apk" "$tag" "$sha"
  "${signer[@]}" sign --ks "$keys/android-beta.p12" --ks-pass "file:$keys/android-beta.pass" \
    --v4-signing-enabled false --out "$apk" "$work/android/unsigned.apk"
  [[ "$("${signer[@]}" verify --print-certs "$apk" | awk '/ certificate SHA-256 digest: / {print tolower($NF)}' | sort -u)" == "$cert" ]]
  mv "$apk" "$prefix-android-arm64-v8a-test.apk"
  (cd "$out"; shasum -a 256 "Rclash-$tag-"{web-wasm.zip,android-arm64-v8a-test.apk,ios-arm64-unsigned.ipa,ios-simulator-arm64.zip} > SHA256SUMS)
  python3 -B scripts/release_assets.py "$tag" "$sha"
}

case "${1:-}" in
  local)
    bindgen="${WASM_BINDGEN:-wasm-bindgen}"
    [[ "$("$bindgen" --version)" == "wasm-bindgen 0.2.130" ]] || { echo "Require wasm-bindgen 0.2.130" >&2; exit 1; }
    rune_root="$(resolve_rune_root aarch64-apple-ios)"
    cargo build --locked --release --target wasm32-unknown-unknown -p rclash_rune --bin rclash_rune
    package_web &
    web_pid=$!
    # One Cargo process owns the shared target directory and job budget.
    export IPHONEOS_DEPLOYMENT_TARGET=15.0
    RCLASH_UPDATE_PUBLIC_KEY="$(gh variable get RCLASH_UPDATE_PUBLIC_KEY)"
    [[ "$RCLASH_UPDATE_PUBLIC_KEY" =~ ^[0-9a-fA-F]{64}$ ]]
    export RCLASH_UPDATE_PUBLIC_KEY
    cargo build --locked --release -p rclash_rune --bin rclash_rune \
      --target aarch64-apple-ios --target aarch64-apple-ios-sim
    wait "$web_pid"
    package_ios device &
    device_pid=$!
    package_ios sim
    wait "$device_pid"
    echo "[Rclash] Web and iOS packages ready after ${SECONDS}s"
    ;;
  android) sign_android "${2:?Android workflow run id required}" ;;
  *) echo "usage: $0 local | android RUN_ID" >&2; exit 2 ;;
esac
