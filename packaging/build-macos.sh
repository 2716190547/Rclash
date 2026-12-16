#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist/macos"
APP_BUNDLE="${DIST_DIR}/Rclash.app"
DRY_RUN=false
INSTALL=false
NO_DMG=false
LAUNCH=true
CARGO_PROFILE=""
REBUILD_CONCORD=false

for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY_RUN=true ;;
    --install) INSTALL=true ;;
    --no-dmg) NO_DMG=true ;;
    --no-launch) LAUNCH=false ;;
    --fast) CARGO_PROFILE="release-local" ;;
    --full-release) CARGO_PROFILE="release" ;;
    --rebuild-concord) REBUILD_CONCORD=true ;;
  esac
done

if [[ -z "${CARGO_PROFILE}" ]]; then
  if [[ "$INSTALL" == "true" ]]; then
    CARGO_PROFILE="release-local"
  else
    CARGO_PROFILE="release"
  fi
fi

echo "[Rclash macOS] Root: ${ROOT_DIR} (profile: ${CARGO_PROFILE})"
if [[ "$DRY_RUN" == "false" ]]; then
  cargo build --locked --profile "${CARGO_PROFILE}" --manifest-path "${ROOT_DIR}/Cargo.toml" \
    -p rclash_app -p rclash_script_runner -p rclash_service
fi

rm -rf "${APP_BUNDLE}"
mkdir -p "${APP_BUNDLE}/Contents/MacOS" \
         "${APP_BUNDLE}/Contents/Resources/sidecar" \
         "${APP_BUNDLE}/Contents/Resources/geodb"

cp "${ROOT_DIR}/packaging/macos/Info.plist" "${APP_BUNDLE}/Contents/Info.plist"

cp "${ROOT_DIR}/assets/brand/Anton-OFL.txt" "${APP_BUNDLE}/Contents/Resources/"
VERSION="$("${ROOT_DIR}/scripts/version.sh")"
for key in CFBundleShortVersionString CFBundleVersion; do
  plutil -replace "$key" -string "$VERSION" "${APP_BUNDLE}/Contents/Info.plist"
done

ICON_SRC="${ROOT_DIR}/packaging/macos/AppIcon.icon"
FALLBACK_ICNS="${ROOT_DIR}/packaging/macos/AppIcon.icns"
if [[ -d "${ICON_SRC}" ]] && xcrun --find actool >/dev/null 2>&1; then
  PARTIAL_PLIST="${DIST_DIR}/partial-info.plist"
  xcrun actool "${ICON_SRC}" \
    --compile "${APP_BUNDLE}/Contents/Resources" \
    --platform macosx \
    --minimum-deployment-target 13.0 \
    --app-icon AppIcon \
    --include-all-app-icons \
    --output-format human-readable-text \
    --output-partial-info-plist "${PARTIAL_PLIST}" >/dev/null
  rm -f "${PARTIAL_PLIST}"
  echo "[Rclash macOS] Compiled Liquid Glass AppIcon.icon -> Assets.car + AppIcon.icns"
elif [[ -f "${FALLBACK_ICNS}" ]]; then
  cp "${FALLBACK_ICNS}" "${APP_BUNDLE}/Contents/Resources/AppIcon.icns"
  echo "[Rclash macOS] Copied fallback AppIcon.icns"
fi

if [[ "$DRY_RUN" == "false" ]]; then
  cp "${ROOT_DIR}/target/${CARGO_PROFILE}/rclash_app" "${APP_BUNDLE}/Contents/MacOS/rclash_app"
  cp "${ROOT_DIR}/target/${CARGO_PROFILE}/rclash_script_runner" "${APP_BUNDLE}/Contents/MacOS/rclash_script_runner"
  cp "${ROOT_DIR}/target/${CARGO_PROFILE}/rclash_service" "${APP_BUNDLE}/Contents/MacOS/rclash_service"
  chmod +x "${APP_BUNDLE}/Contents/MacOS/rclash_app" \
           "${APP_BUNDLE}/Contents/MacOS/rclash_script_runner" \
           "${APP_BUNDLE}/Contents/MacOS/rclash_service"
fi

RAW_ARCH="$(uname -m)"
case "${RAW_ARCH}" in
  arm64|aarch64) ARCH="arm64" ;;
  x86_64|amd64) ARCH="amd64" ;;
  *) ARCH="arm64" ;;
esac
CACHE_DIR="${ROOT_DIR}/.cache/core-assets/${ARCH}"

if [[ "$DRY_RUN" == "false" ]]; then
  if [[ "$REBUILD_CONCORD" == "true" ]]; then
    python3 "${ROOT_DIR}/scripts/release-core.py" --rebuild "${APP_BUNDLE}/Contents/Resources/sidecar"
  else
    python3 "${ROOT_DIR}/scripts/release-core.py" "${APP_BUNDLE}/Contents/Resources/sidecar"
  fi
fi

GEODB_SRC="${RCLASH_GEODB_DIR:-${CACHE_DIR}/geodb}"
if [[ -n "${GEODB_SRC}" && -d "${GEODB_SRC}" ]]; then
  for f in Country.mmdb geoip.dat geosite.dat ASN.mmdb; do
    if [[ -f "${GEODB_SRC}/${f}" ]]; then
      cp "${GEODB_SRC}/${f}" "${APP_BUNDLE}/Contents/Resources/geodb/${f}"
    fi
  done
  echo "[Rclash macOS] Bundled GeoDB from ${GEODB_SRC}"
fi

if [[ "$DRY_RUN" == "false" ]]; then
  codesign --force --sign - "${APP_BUNDLE}/Contents/Resources/sidecar/concord"
  codesign --force --deep --sign - "${APP_BUNDLE}"
  echo "[Rclash macOS] Ad-hoc signed ${APP_BUNDLE}"
  if [[ "$INSTALL" == "false" || "$NO_DMG" == "false" ]]; then
    ditto -c -k --sequesterRsrc --keepParent "${APP_BUNDLE}" "${DIST_DIR}/Rclash-macos.zip"
  fi
fi

if [[ "$DRY_RUN" == "false" && "$NO_DMG" == "false" ]] && command -v hdiutil >/dev/null 2>&1; then
  hdiutil create -volname "Rclash" -srcfolder "${APP_BUNDLE}" -ov -format UDZO "${DIST_DIR}/Rclash-macos.dmg"
fi

if [[ "$DRY_RUN" == "false" && "$INSTALL" == "true" ]]; then
  TARGET_APP="/Applications/Rclash.app"
  PREFS_FILE="${HOME}/Library/Application Support/Rclash/preferences.toml"
  ACTIVE_PORT=""
  if [[ -r "$PREFS_FILE" ]] && pgrep -x rclash_app >/dev/null && grep -q '^managed_mode_enabled = true$' "$PREFS_FILE"; then
    port="$(awk '$1 == "managed_mixed_port" {print $3; exit}' "$PREFS_FILE")"
    if [[ "$port" =~ ^[0-9]+$ ]] && nc -z -w 1 127.0.0.1 "$port" 2>/dev/null; then
      ACTIVE_PORT="$port"
    fi
  fi
  osascript -e 'quit app "Rclash"' 2>/dev/null || true
  for _ in $(seq 1 10); do
    pgrep -x rclash_app >/dev/null 2>&1 || break
    sleep 0.2
  done
  if pgrep -x rclash_app >/dev/null 2>&1; then
    pkill -x rclash_app 2>/dev/null || true
    sleep 0.3
  fi
  rm -rf "${TARGET_APP}"
  ditto "${APP_BUNDLE}" "${TARGET_APP}"
  xattr -cr "${TARGET_APP}" 2>/dev/null || true
  LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
  if [[ -x "${LSREGISTER}" ]]; then
    "${LSREGISTER}" -f "${TARGET_APP}"
  fi
  touch "${TARGET_APP}"
  echo "[Rclash macOS] Installed ${TARGET_APP}"
  if [[ "$LAUNCH" == "true" ]]; then
    # Launch Services can still reference the previous process just after replacement.
    for attempt in 1 2 3; do
      if open -a "${TARGET_APP}"; then
        break
      fi
      sleep 0.3
    done
    for attempt in $(seq 1 80); do
      if pgrep -x rclash_app >/dev/null; then
        if [[ -z "$ACTIVE_PORT" ]] || nc -z -w 1 127.0.0.1 "$ACTIVE_PORT" 2>/dev/null; then
          echo "[Rclash macOS] Relaunched ${TARGET_APP}${ACTIVE_PORT:+ on 127.0.0.1:$ACTIVE_PORT}"
          break
        fi
      elif [[ "$attempt" == 10 ]]; then
        open -a "${TARGET_APP}"
      fi
      if [[ "$attempt" == 80 ]]; then
        echo "[Rclash macOS] Relaunch check failed${ACTIVE_PORT:+ on 127.0.0.1:$ACTIVE_PORT}" >&2
        exit 1
      fi
      sleep 0.2
    done
  fi
fi

echo "[Rclash macOS] Staged bundle at ${APP_BUNDLE}"
