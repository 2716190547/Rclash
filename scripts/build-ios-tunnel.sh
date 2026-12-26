#!/usr/bin/env bash
# The device application embeds a separate Packet Tunnel process, never the simulator.
set -euo pipefail
cd "$(dirname "$0")/.."
app="${1:?Rclash.app required}"
plugin="$app/PlugIns/PacketTunnel.appex"
mkdir -p "$plugin" target/ios-core
work="$(mktemp -d "$PWD/target/ios-core/build.XXXXXX")"
trap 'rm -rf "$work"' EXIT
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-15.0}"
python3 -B scripts/release-core.py --mobile-release > "$work/Concord-version"
key="$({
  cat "$work/Concord-version" scripts/release-core.py scripts/concord-mobile-abi.rs "$0" rust-toolchain.toml
  echo "$IPHONEOS_DEPLOYMENT_TARGET"
  xcrun --sdk iphoneos --show-sdk-version
} | shasum -a 256 | cut -d' ' -f1)"
cache="$PWD/target/ios-core/$key"
if ! (cd "$cache" && shasum -a 256 -c SHA256SUMS && cmp Concord-version "$work/Concord-version") 2>/dev/null; then
  python3 -B scripts/release-core.py --prepare-mobile "$work/Concord-version" ios "$work/source"
  mkdir -p "$cache"
  (
    cd "$work/source"
    export CARGO_TARGET_DIR="$work/target"
    export CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=4
    # Build on its own so desktop/Android features cannot enable scripts on iOS.
    cargo +1.100.0 build --locked --release --target aarch64-apple-ios -p concord-ios
    cp "$CARGO_TARGET_DIR/aarch64-apple-ios/release/libconcord_ios.a" LICENSE THIRD_PARTY_NOTICES.md "$cache/"
    cp "$work/Concord-version" "$cache/"
    cd "$cache"
    shasum -a 256 libconcord_ios.a LICENSE THIRD_PARTY_NOTICES.md Concord-version > SHA256SUMS
  )
fi
cp "$cache/Concord-version" "$app/"
cp "$cache/LICENSE" "$app/Concord-LICENSE"
cp "$cache/THIRD_PARTY_NOTICES.md" "$app/Concord-THIRD_PARTY_NOTICES.md"
xcrun --sdk iphoneos clang -target "arm64-apple-ios$IPHONEOS_DEPLOYMENT_TARGET" \
  -isysroot "$(xcrun --sdk iphoneos --show-sdk-path)" -Oz -fobjc-arc -fblocks -fapplication-extension \
  -Wl,-e,_NSExtensionMain -Wl,-dead_strip packaging/ios/PacketTunnel.m "$cache/libconcord_ios.a" \
  -framework Foundation -framework NetworkExtension -framework Network -framework Security \
  -framework SystemConfiguration -framework CoreFoundation -lextension -lc++ -lresolv -lz -liconv \
  -o "$plugin/PacketTunnel"
python3 - "$app" <<'PY'
from pathlib import Path
import plistlib, sys
app = Path(sys.argv[1])
parent = plistlib.loads((app / "Info.plist").read_bytes())
info = {k: parent[k] for k in ("CFBundleVersion", "CFBundleShortVersionString", "MinimumOSVersion",
                              "CFBundleSupportedPlatforms")}
info.update(CFBundleIdentifier=parent["CFBundleIdentifier"] + ".PacketTunnel",
            CFBundleExecutable="PacketTunnel", CFBundleName="PacketTunnel",
            CFBundleDisplayName="Rclash VPN", CFBundlePackageType="XPC!",
            CFBundleInfoDictionaryVersion="6.0", UIDeviceFamily=parent.get("UIDeviceFamily", [1, 2]),
            NSExtension={"NSExtensionPointIdentifier": "com.apple.networkextension.packet-tunnel",
                         "NSExtensionPrincipalClass": "PacketTunnel"})
(app / "PlugIns/PacketTunnel.appex/Info.plist").write_bytes(plistlib.dumps(info))
PY
