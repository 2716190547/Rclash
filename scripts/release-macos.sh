#!/usr/bin/env bash
# Stage both macOS architectures and the beta client packages. No installation, restart or signing secret.
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-}" in
  ""|--stage-only|--parallel) ;;
  *) echo "usage: $0 [--stage-only | --parallel]" >&2; exit 2 ;;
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

# Keep the build outputs and Cargo cache on this Mac. A developer's auxiliary
# files, alternative core or target directory must not enter the release.
unset RCLASH_UPDATE_PRIVATE_KEY RCLASH_CONCORD_BIN RCLASH_GEODB_DIR CARGO_TARGET_DIR CARGO_BUILD_TARGET
RCLASH_UPDATE_PUBLIC_KEY="$(gh variable get RCLASH_UPDATE_PUBLIC_KEY --repo "$repo")"
[[ "$RCLASH_UPDATE_PUBLIC_KEY" =~ ^[0-9a-fA-F]{64}$ ]] || { echo "Invalid update public key." >&2; exit 1; }
export RCLASH_UPDATE_PUBLIC_KEY
command -v hdiutil >/dev/null

# Dispatch build-only runs. Never guess a run ID from the latest run on main.
dispatch_build() {
  local url
  url="$(gh workflow run "$@" --repo "$repo" --ref main)" || return 1
  echo "$url" >&2
  [[ "$url" =~ /actions/runs/([0-9]+)$ ]] ||
    { echo "Expected gh workflow run to return a run URL. Update gh or use staged release." >&2; exit 1; }
  echo "${BASH_REMATCH[1]}"
}

read_clients() {
  client_names="$(python3 -B scripts/release_assets.py "$tag" "$sha")"
  if [[ -n "$client_names" ]]; then
    client_sums="$(cat "target/packages/$sha/SHA256SUMS")"
  fi
}

desktop_id=""
android_id=""
if [[ "${1:-}" == --parallel ]]; then
  if [[ "$tag" == *-beta.* ]]; then
    if [[ -n "${APKSIGNER_JAR:-}" ]]; then
      [[ -r "$APKSIGNER_JAR" ]] && command -v java >/dev/null ||
        { echo "Require a readable APKSIGNER_JAR and Java." >&2; exit 1; }
    elif ! command -v apksigner >/dev/null; then
      echo "Set APKSIGNER_JAR or install apksigner before starting a beta." >&2
      exit 1
    fi
  fi
  desktop_id="$(dispatch_build release.yml -f platform=all)"
  if [[ "$tag" == *-beta.* ]]; then
    android_id="$(dispatch_build android.yml)"
    ./scripts/package-previews.sh local
  fi
else
  # Preserve the early input check for manual and stage-only invocations.
  read_clients
fi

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
if [[ -n "$android_id" ]]; then
  gh run watch "$android_id" --repo "$repo" --interval 20 --exit-status
  ./scripts/package-previews.sh android "$android_id"
  check_source
fi
if [[ -n "$desktop_id" ]]; then read_clients; fi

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
    # Check the actual copies that will be uploaded.
    shasum -a 256 -c - <<< "$client_sums"
  fi
  notes="$(printf '%s\n' "$RCLASH_UPDATE_PUBLIC_KEY"; shasum -a 256 "${assets[@]}")"
  gh release create "$tag" --repo "$repo" --draft --target "$sha" --title "Rclash $tag" \
    --notes "$notes" "${assets[@]}"
)
if [[ "${1:-}" == --stage-only ]]; then exit 0; fi
publish_args=(-f "publish_tag=$tag")
if [[ -n "$desktop_id" ]]; then
  gh run watch "$desktop_id" --repo "$repo" --interval 20 --exit-status
  publish_args+=(-f "desktop_run_id=$desktop_id")
fi
check_source
gh workflow run release.yml --repo "$repo" --ref main "${publish_args[@]}"
