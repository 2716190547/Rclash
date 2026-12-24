#!/usr/bin/env bash
# Render release copies only. The checked-in recipes remain usable between releases.
set -euo pipefail
cd "$(dirname "$0")/../.."
version="$(scripts/version.sh)"
deb="output/Rclash-v$version-linux-x86_64.deb"
[[ "$(dpkg-deb -f "$deb" Package)" == rclash &&
   "$(dpkg-deb -f "$deb" Architecture)" == amd64 &&
   "$(dpkg-deb -f "$deb" Version)" == "${version//-/\~}" ]] ||
  { echo "Unexpected DEB for $version" >&2; exit 1; }

hex="$(sha256sum "$deb" | cut -d' ' -f1)"
sri="sha256-$(openssl dgst -sha256 -binary "$deb" | openssl base64 -A)"
out=dist/linux/recipes
mkdir -p "$out/packaging/aur/rclash-bin" "$out/packaging/nix"
cp "$deb" default.nix "$out/"
sed -e "s/^_version=.*/_version=$version/" \
    -e "s/^sha256sums=.*/sha256sums=('$hex')/" \
    packaging/aur/rclash-bin/PKGBUILD > "$out/packaging/aur/rclash-bin/PKGBUILD"
sed -e "s/^  version = .*/  version = \"$version\";/" \
    -e "s|^    hash = .*|    hash = \"$sri\";|" \
    packaging/nix/package.nix > "$out/packaging/nix/package.nix"
