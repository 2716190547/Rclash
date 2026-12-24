# Source from the repository root. Resolve the CLI and UIKit template from Cargo.lock.
version="$(scripts/version.sh)"
tag="v$version"
sha="$(git rev-parse HEAD)"
[[ "$version" == *-beta.* && -z "$(git status --porcelain)" ]] || { echo "Expected a clean beta checkout" >&2; exit 1; }
resolve_rune_root() {
  cargo metadata --locked --format-version 1 --filter-platform "$1" | python3 -c '
import json, pathlib, sys
print(next(pathlib.Path(p["manifest_path"]).parents[2] for p in json.load(sys.stdin)["packages"] if p["name"] == "rune"))'
}
manifest=packaging/android/AndroidManifest.xml
grep -Fq "android:versionName=\"$version\"" "$manifest"
build_number="$(awk -F'"' '/android:versionCode=/ {print $2}' "$manifest")"
[[ "$build_number" =~ ^[1-9][0-9]*$ ]]
preview_metadata() {
  mkdir -p "$1"
  printf '{"tag":"%s","commit":"%s","ui":"rune"}\n' "$tag" "$sha" > "$1/rclash-build.json"
  cp assets/emoji/Twemoji-NOTICE.txt assets/brand/Anton-OFL.txt "$1/"
}
