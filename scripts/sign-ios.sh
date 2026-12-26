#!/usr/bin/env bash
# Sign a local device build. The distributed IPA remains unsigned.
set -euo pipefail
if [[ $# != 5 ]]; then
  echo "usage: $0 unsigned.ipa app.mobileprovision tunnel.mobileprovision 'Apple Development: ...' signed.ipa" >&2
  exit 2
fi
input="$1"
identity="$4"
output="$5"
[[ "$output" == /* ]] || output="$PWD/$output"
[[ ! -e "$output" && "$identity" != "-" ]] || { echo "Use an unused output path and a real signing identity." >&2; exit 1; }
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
ditto -x -k "$input" "$work"
app="$work/Payload/Rclash.app"
tunnel="$app/PlugIns/PacketTunnel.appex"
test -x "$tunnel/PacketTunnel"
security cms -D -i "$2" -o "$work/app.plist"
security cms -D -i "$3" -o "$work/tunnel.plist"
python3 - "$work" <<'PY'
import datetime, pathlib, plistlib, sys

work = pathlib.Path(sys.argv[1])
app = work / "Payload/Rclash.app"
for name, bundle in [("app", app), ("tunnel", app / "PlugIns/PacketTunnel.appex")]:
    profile = plistlib.loads((work / (name + ".plist")).read_bytes())
    grants = profile["Entitlements"]
    team = profile["TeamIdentifier"][0]
    prefix = profile["ApplicationIdentifierPrefix"][0] + "."
    identifier = grants["application-identifier"]
    if (not identifier.startswith(prefix) or "*" in identifier
            or profile["ExpirationDate"] <= datetime.datetime.utcnow()):
        raise SystemExit(f"{name}: expected an unexpired explicit App ID profile")
    bundle_id = identifier[len(prefix):]
    if name == "app":
        parent = bundle_id
        app_team = team
    elif team != app_team or bundle_id != parent + ".PacketTunnel":
        raise SystemExit("Expected the same team and <app-id>.PacketTunnel")
    group = "group." + parent
    network = "com.apple.developer.networking.networkextension"
    groups = "com.apple.security.application-groups"
    if "packet-tunnel-provider" not in grants.get(network, []) or group not in grants.get(groups, []):
        raise SystemExit(f"{name}: enable Packet Tunnel and {group} in the provisioning profile")
    entitlements = {"application-identifier": identifier,
                    "com.apple.developer.team-identifier": team,
                    groups: [group], network: ["packet-tunnel-provider"]}
    (work / (name + ".entitlements")).write_bytes(plistlib.dumps(entitlements))
    plist = bundle / "Info.plist"
    info = plistlib.loads(plist.read_bytes())
    info["CFBundleIdentifier"] = bundle_id
    plist.write_bytes(plistlib.dumps(info, fmt=plistlib.FMT_BINARY))
PY
cp "$2" "$app/embedded.mobileprovision"
cp "$3" "$tunnel/embedded.mobileprovision"
codesign --force --sign "$identity" --entitlements "$work/tunnel.entitlements" --generate-entitlement-der "$tunnel"
codesign --force --sign "$identity" --entitlements "$work/app.entitlements" --generate-entitlement-der "$app"
codesign --verify --deep --strict "$app"
(cd "$work"; zip -qry "$output" Payload)
