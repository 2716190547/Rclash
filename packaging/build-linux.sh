#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist/linux"
APP_DIR="${DIST_DIR}/Rclash.AppDir"
DRY_RUN=false
CARGO_PROFILE="release"
REBUILD_CONCORD=false

for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY_RUN=true ;;
    --fast) CARGO_PROFILE="release-local" ;;
    --rebuild-concord) REBUILD_CONCORD=true ;;
  esac
done

echo "[Rclash Linux] Root: ${ROOT_DIR} (profile: ${CARGO_PROFILE})"
if [[ "$DRY_RUN" == "false" ]]; then
  cargo build --locked --profile "${CARGO_PROFILE}" --manifest-path "${ROOT_DIR}/Cargo.toml" \
    -p rclash_app -p rclash_script_runner -p rclash_service
fi

rm -rf "${APP_DIR}"
mkdir -p "${APP_DIR}/usr/lib/rclash" \
         "${APP_DIR}/usr/bin/sidecar" \
         "${APP_DIR}/usr/share/rclash/geodb" \
         "${APP_DIR}/usr/share/applications" \
         "${APP_DIR}/usr/share/icons/hicolor/512x512/apps" \
         "${APP_DIR}/usr/share/icons/hicolor/scalable/apps"

cp "${ROOT_DIR}/assets/brand/Anton-OFL.txt" "${APP_DIR}/usr/bin/"
cp "${ROOT_DIR}/packaging/linux/rclash.desktop" "${APP_DIR}/usr/share/applications/rclash.desktop"
if [[ -f "${ROOT_DIR}/assets/brand/rclash-icon-512.png" ]]; then
  cp "${ROOT_DIR}/assets/brand/rclash-icon-512.png" "${APP_DIR}/usr/share/icons/hicolor/512x512/apps/rclash.png"
fi
if [[ -f "${ROOT_DIR}/assets/brand/rclash-app-icon-dark.svg" ]]; then
  cp "${ROOT_DIR}/assets/brand/rclash-app-icon-dark.svg" "${APP_DIR}/usr/share/icons/hicolor/scalable/apps/rclash.svg"
fi

if [[ "$DRY_RUN" == "false" ]]; then
  cp "${ROOT_DIR}/target/${CARGO_PROFILE}/rclash_app" "${APP_DIR}/usr/bin/rclash_app"
  cp "${ROOT_DIR}/target/${CARGO_PROFILE}/rclash_script_runner" "${APP_DIR}/usr/bin/rclash_script_runner"
  cp "${ROOT_DIR}/target/${CARGO_PROFILE}/rclash_service" "${APP_DIR}/usr/bin/rclash_service"
  chmod +x "${APP_DIR}/usr/bin/rclash_app" \
           "${APP_DIR}/usr/bin/rclash_script_runner" \
           "${APP_DIR}/usr/bin/rclash_service"
  "${APP_DIR}/usr/bin/rclash_service" --print-install-unit > "${APP_DIR}/usr/lib/rclash/rclash-service.service"
fi

if [[ "$DRY_RUN" == "false" ]]; then
  if [[ "$REBUILD_CONCORD" == "true" ]]; then
    python3 "${ROOT_DIR}/scripts/release-core.py" --rebuild "${APP_DIR}/usr/bin/sidecar"
  else
    python3 "${ROOT_DIR}/scripts/release-core.py" "${APP_DIR}/usr/bin/sidecar"
  fi
fi

if [[ -n "${RCLASH_GEODB_DIR:-}" && -d "${RCLASH_GEODB_DIR}" ]]; then
  for f in Country.mmdb geoip.dat geosite.dat ASN.mmdb; do
    if [[ -f "${RCLASH_GEODB_DIR}/${f}" ]]; then
      cp "${RCLASH_GEODB_DIR}/${f}" "${APP_DIR}/usr/share/rclash/geodb/${f}"
    fi
  done
fi

if [[ "$DRY_RUN" == "false" ]]; then
  tar -C "${DIST_DIR}" -czf "${DIST_DIR}/Rclash-linux-x86_64.tar.gz" "Rclash.AppDir"
fi

echo "[Rclash Linux] Staged bundle at ${APP_DIR}"
