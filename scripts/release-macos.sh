#!/usr/bin/env bash
# Stage both macOS architectures and the beta client packages. No installation, restart or signing secret.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-}" in
  ""|--stage-only) ;;
  *) echo "usage: $0 [--stage-only]" >&2; exit 2 ;;
esac
[[ $# -le 1 && "$(uname -s)-$(uname -m)" == Darwin-arm64 ]] || { echo "Use an Apple Silicon Mac and at most one option." >&2; exit 1; }
repo="$(gh repo view --json nameWithOwner --jq .nameWithOwner)"
sha="$(git rev-parse HEAD)"
tag="v$(scripts/version.sh)"
check_source() {
  [[ -z "$(git status --porcelain)" && "$(git rev-parse HEAD)" == "$sha" &&
     "$(gh api "repos/$repo/commits/main" --jq .sha)" == "$sha" ]] ||
    { echo "Use a clean checkout of the pushed main commit." >&2; exit 1; }
}
check_source
existing="$(git ls-remote origin "refs/tags/$tag")"
if [[ -n "$existing" ]]; then
  echo "Tag $tag already exists." >&2; exit 1
fi
if gh release view "$tag" --repo "$repo" >/dev/null 2>&1; then
  echo "Release or draft $tag already exists. Resume it in Rune release." >&2; exit 1
fi

# A beta is a single release. Refuse incomplete inputs before building macOS.
client_names="$(python3 -B scripts/release_assets.py "$tag" "$sha")"
if [[ -n "$client_names" ]]; then
  client_sums="$(cat "target/packages/$sha/SHA256SUMS")"
fi

# Keep the build outputs and Cargo cache on this Mac. A developer's auxiliary
# files, alternative core or target directory must not enter the release.
unset RCLASH_UPDATE_PRIVATE_KEY RCLASH_CONCORD_BIN RCLASH_GEODB_DIR CARGO_TARGET_DIR CARGO_BUILD_TARGET
RCLASH_UPDATE_PUBLIC_KEY="$(gh variable get RCLASH_UPDATE_PUBLIC_KEY --repo "$repo")"
[[ "$RCLASH_UPDATE_PUBLIC_KEY" =~ ^[0-9a-fA-F]{64}$ ]] || { echo "Invalid update public key." >&2; exit 1; }
export RCLASH_UPDATE_PUBLIC_KEY
export RCLASH_CONCORD_FAST=1
command -v hdiutil >/dev/null

verify_bundle() {
  local app="$1" arch="$2" bin
  codesign --verify --deep --strict "$app"
  for bin in MacOS/{rclash_app,rclash_service,rclash_script_runner} Resources/sidecar/concord; do
    lipo -verify_arch "$arch" "$app/Contents/$bin"
  done
}

./packaging/build-macos.sh --full-release
verify_bundle dist/macos/Rclash.app arm64

./packaging/build-macos.sh --full-release --target x86_64-apple-darwin
verify_bundle dist/macos/x86_64/Rclash.app x86_64

check_source

(
  cd dist/macos
  assets=()
  for spec in arm64:Rclash-macos x86_64:Rclash-macos-x86_64; do
    arch="${spec%%:*}"
    src="${spec#*:}"
    prefix="Rclash-$tag-macos-$arch"
    for ext in dmg zip; do
      test -s "$src.$ext"
      cp "$src.$ext" "$prefix.$ext"
      assets+=("$prefix.$ext")
    done
  done
  if [[ -n "$client_names" ]]; then
    while IFS= read -r name; do
      cp "../../target/packages/$sha/$name" "$name"
      assets+=("$name")
    done <<< "$client_names"
    # The preview directory can change during the two macOS builds.
    shasum -a 256 -c - <<< "$client_sums"
  fi
  notes="$(printf '%s\n' "$RCLASH_UPDATE_PUBLIC_KEY"; shasum -a 256 "${assets[@]}")"
  gh release create "$tag" --repo "$repo" --draft --target "$sha" --title "Rclash $tag" \
    --notes "$notes" "${assets[@]}"
)
if [[ "${1:-}" != --stage-only ]]; then
  gh workflow run release.yml --repo "$repo" --ref main -f "publish_tag=$tag"
fi
