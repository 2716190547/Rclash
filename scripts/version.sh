#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
version=$(awk '/^\[workspace.package\]/{found=1;next} /^\[/{found=0} found && /^version *=/{print $3}' "$root/Cargo.toml" | tr -d '"')
[[ "$version" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$ ]] || exit 1
if [[ $# -gt 0 && "$1" != "v$version" ]]; then
  echo "Expected v$version, got $1" >&2
  exit 1
fi
echo "$version"
