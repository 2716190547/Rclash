#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist/linux"
APP_DIR="${DIST_DIR}/Rclash.AppDir"
DRY_RUN=false

for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY_RUN=true ;;
  esac
done

echo "[Rclash Linux] Root: ${ROOT_DIR}"
if [[ "$DRY_RUN" == "false" ]]; then
  cargo build --release --manifest-path "${ROOT_DIR}/Cargo.toml" \
    -p rclash_app -p rclash_script_runner -p rclash_service
fi

rm -rf "${APP_DIR}"
mkdir -p "${APP_DIR}/usr/bin" \
         "${APP_DIR}/usr/lib/rclash/sidecar" \
         "${APP_DIR}/usr/share/rclash/geodb" \
         "${APP_DIR}/usr/share/applications" \
         "${APP_DIR}/usr/share/icons/hicolor/512x512/apps" \
         "${APP_DIR}/usr/share/icons/hicolor/scalable/apps"

cp "${ROOT_DIR}/packaging/linux/rclash.desktop" "${APP_DIR}/usr/share/applications/rclash.desktop"
if [[ -f "${ROOT_DIR}/assets/brand/rclash-icon-512.png" ]]; then
  cp "${ROOT_DIR}/assets/brand/rclash-icon-512.png" "${APP_DIR}/usr/share/icons/hicolor/512x512/apps/rclash.png"
fi
if [[ -f "${ROOT_DIR}/assets/brand/rclash-app-icon-dark.svg" ]]; then
  cp "${ROOT_DIR}/assets/brand/rclash-app-icon-dark.svg" "${APP_DIR}/usr/share/icons/hicolor/scalable/apps/rclash.svg"
fi

if [[ "$DRY_RUN" == "false" ]]; then
  cp "${ROOT_DIR}/target/release/rclash_app" "${APP_DIR}/usr/bin/rclash_app"
  cp "${ROOT_DIR}/target/release/rclash_script_runner" "${APP_DIR}/usr/bin/rclash_script_runner"
  cp "${ROOT_DIR}/target/release/rclash_service" "${APP_DIR}/usr/bin/rclash_service"
  chmod +x "${APP_DIR}/usr/bin/rclash_app" \
           "${APP_DIR}/usr/bin/rclash_script_runner" \
           "${APP_DIR}/usr/bin/rclash_service"
  "${APP_DIR}/usr/bin/rclash_service" --print-install-unit > "${APP_DIR}/usr/lib/rclash/rclash-service.service"
fi

if [[ -n "${RCLASH_SIDECAR_MIHOMO:-}" && -f "${RCLASH_SIDECAR_MIHOMO}" ]]; then
  cp "${RCLASH_SIDECAR_MIHOMO}" "${APP_DIR}/usr/lib/rclash/sidecar/mihomo"
  chmod +x "${APP_DIR}/usr/lib/rclash/sidecar/mihomo"
fi

if [[ -n "${RCLASH_SIDECAR_CLASH_RS:-}" && -f "${RCLASH_SIDECAR_CLASH_RS}" ]]; then
  cp "${RCLASH_SIDECAR_CLASH_RS}" "${APP_DIR}/usr/lib/rclash/sidecar/clash-rs"
  chmod +x "${APP_DIR}/usr/lib/rclash/sidecar/clash-rs"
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
