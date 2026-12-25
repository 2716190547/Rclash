#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST_DIR="${ROOT_DIR}/dist/macos"
TARGET=""
DRY_RUN=false
INSTALL=false
NO_DMG=false
LAUNCH=true
CARGO_PROFILE=""
REBUILD_CONCORD=false

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) DRY_RUN=true ;;
    --install) INSTALL=true ;;
    --no-dmg) NO_DMG=true ;;
    --no-launch) LAUNCH=false ;;
    --fast) CARGO_PROFILE="release-local" ;;
    --full-release) CARGO_PROFILE="release" ;;
    --rebuild-concord) REBUILD_CONCORD=true ;;
    --target)
      [[ $# -ge 2 ]] || { echo "[Rclash macOS] Missing value for --target" >&2; exit 2; }
      TARGET="$2"
      shift
      ;;
    --target=*) TARGET="${1#*=}" ;;
    *) echo "[Rclash macOS] Unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

ARCH=""
HOST_ARCH="$(uname -m)"
if [[ -n "$TARGET" ]]; then
  case "$TARGET" in
    aarch64-apple-darwin) ARCH="arm64" ;;
    x86_64-apple-darwin) ARCH="x86_64" ;;
    *) echo "[Rclash macOS] Unsupported macOS target: ${TARGET}" >&2; exit 2 ;;
  esac
  if [[ "$INSTALL" == "true" && "$ARCH" != "$HOST_ARCH" ]]; then
    echo "[Rclash macOS] Refusing to install cross-built ${ARCH} app on ${HOST_ARCH} host." >&2
    exit 2
  fi
  export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-13.0}"
  APP_BUNDLE="${DIST_DIR}/${ARCH}/Rclash.app"
  BIN_DIR="${ROOT_DIR}/target/${TARGET}"
  ARCHIVE_PREFIX="${DIST_DIR}/Rclash-macos-${ARCH}"
  CARGO_TARGET_ARGS=(--target "$TARGET")
  CONCORD_TARGET_ARGS=(--target "$TARGET")
else
  APP_BUNDLE="${DIST_DIR}/Rclash.app"
  BIN_DIR="${ROOT_DIR}/target"
  ARCHIVE_PREFIX="${DIST_DIR}/Rclash-macos"
  CARGO_TARGET_ARGS=()
  CONCORD_TARGET_ARGS=()
fi

if [[ -z "${CARGO_PROFILE}" ]]; then
  if [[ "$INSTALL" == "true" ]]; then
    CARGO_PROFILE="release-local"
  else
    CARGO_PROFILE="release"
  fi
fi

geodb_files=()
if [[ -n "${RCLASH_GEODB_DIR:-}" ]]; then
  for name in Country.mmdb geoip.dat geosite.dat ASN.mmdb; do
    file="${RCLASH_GEODB_DIR}/${name}"
    if [[ -f "$file" && -s "$file" ]]; then
      geodb_files+=("$file")
    fi
  done
  if [[ ${#geodb_files[@]} -eq 0 ]]; then
    echo "[Rclash macOS] No supported non-empty GeoDB files in RCLASH_GEODB_DIR: ${RCLASH_GEODB_DIR}" >&2
    exit 1
  fi
fi

echo "[Rclash macOS] Root: ${ROOT_DIR} (profile: ${CARGO_PROFILE}${TARGET:+, target: ${TARGET}})"
mkdir -p "$(dirname "$APP_BUNDLE")"
work="$(mktemp -d "$DIST_DIR/.bundle.XXXXXX")"
stage="$work/Rclash.app"
trap 'wait; rm -rf "$work"' EXIT

prepare_resources() {
  # An empty geodb directory stops runtime discovery at the bundle boundary.
  mkdir -p "${stage}/Contents/MacOS" \
           "${stage}/Contents/Resources/sidecar" \
           "${stage}/Contents/Resources/geodb"
  if [[ ${#geodb_files[@]} -gt 0 ]]; then
    cp -- "${geodb_files[@]}" "${stage}/Contents/Resources/geodb/"
    echo "[Rclash macOS] Bundled ${#geodb_files[@]} GeoDB files from ${RCLASH_GEODB_DIR}"
  fi

  cp "${ROOT_DIR}/packaging/macos/Info.plist" "${stage}/Contents/Info.plist"

  cp "${ROOT_DIR}/assets/brand/Anton-OFL.txt" "${stage}/Contents/Resources/"
  cp "${ROOT_DIR}/assets/emoji/Twemoji-NOTICE.txt" "${stage}/Contents/Resources/"
  VERSION="$("${ROOT_DIR}/scripts/version.sh")"
  for key in CFBundleShortVersionString CFBundleVersion; do
    plutil -replace "$key" -string "$VERSION" "${stage}/Contents/Info.plist"
  done

  ICON_SRC="${ROOT_DIR}/packaging/macos/AppIcon.icon"
  FALLBACK_ICNS="${ROOT_DIR}/packaging/macos/AppIcon.icns"
  if [[ -d "${ICON_SRC}" ]] && xcrun --find actool >/dev/null 2>&1; then
    PARTIAL_PLIST="${work}/partial-info.plist"
    xcrun actool "${ICON_SRC}" \
      --compile "${stage}/Contents/Resources" \
      --platform macosx \
      --minimum-deployment-target 13.0 \
      --app-icon AppIcon \
      --include-all-app-icons \
      --output-format human-readable-text \
      --output-partial-info-plist "${PARTIAL_PLIST}" >/dev/null
    rm -f "${PARTIAL_PLIST}"
    echo "[Rclash macOS] Compiled Liquid Glass AppIcon.icon -> Assets.car + AppIcon.icns"
  elif [[ -f "${FALLBACK_ICNS}" ]]; then
    cp "${FALLBACK_ICNS}" "${stage}/Contents/Resources/AppIcon.icns"
    echo "[Rclash macOS] Copied fallback AppIcon.icns"
  fi
}

# Keep the previous bundle intact if Cargo or actool fails.
prepare_resources &
resources_pid=$!
if [[ "$DRY_RUN" == "false" ]]; then
  cargo build --locked --bins --profile "${CARGO_PROFILE}" ${CARGO_TARGET_ARGS[@]+"${CARGO_TARGET_ARGS[@]}"} --manifest-path "${ROOT_DIR}/Cargo.toml" \
    -p rclash_rune -p rclash_script_runner -p rclash_service
fi
wait "$resources_pid"
echo "[Rclash macOS] Compilation and resources: ${SECONDS}s"
rm -rf "$APP_BUNDLE"
mv "$stage" "$APP_BUNDLE"
rm -rf "$work"
trap - EXIT

if [[ "$DRY_RUN" == "false" ]]; then
  for bin in rclash_app rclash_script_runner rclash_service; do
    # Keep the executable name expected by existing shortcuts and update helpers.
    src="${BIN_DIR}/${CARGO_PROFILE}/${bin/rclash_app/rclash_rune}"
    dst="${APP_BUNDLE}/Contents/MacOS/${bin}"
    if [[ "$CARGO_PROFILE" == "release-local" ]]; then
      # Keep Cargo's symbols for debugging. The bundle is re-signed below.
      /usr/bin/strip -x -no_code_signature_warning -o "$dst" "$src"
    else
      cp "$src" "$dst"
    fi
    chmod +x "$dst"
  done

  if [[ "$REBUILD_CONCORD" == "true" ]]; then
    python3 "${ROOT_DIR}/scripts/release-core.py" ${CONCORD_TARGET_ARGS[@]+"${CONCORD_TARGET_ARGS[@]}"} --rebuild "${APP_BUNDLE}/Contents/Resources/sidecar"
  else
    python3 "${ROOT_DIR}/scripts/release-core.py" ${CONCORD_TARGET_ARGS[@]+"${CONCORD_TARGET_ARGS[@]}"} "${APP_BUNDLE}/Contents/Resources/sidecar"
  fi

  codesign --force --sign - "${APP_BUNDLE}/Contents/Resources/sidecar/concord"
  codesign --force --deep --sign - "${APP_BUNDLE}"
  echo "[Rclash macOS] Ad-hoc signed ${APP_BUNDLE}"
  echo "[Rclash macOS] Bundle ready after ${SECONDS}s"
  if [[ "$INSTALL" == "false" || "$NO_DMG" == "false" ]]; then
    # Both archives only read the signed bundle. Join before any installation.
    rm -f "${ARCHIVE_PREFIX}.zip"
    ditto -c -k --sequesterRsrc --keepParent "${APP_BUNDLE}" "${ARCHIVE_PREFIX}.zip" &
    zip_pid=$!
    trap 'wait' EXIT
    if [[ "$NO_DMG" == "false" ]] && command -v hdiutil >/dev/null 2>&1; then
      hdiutil create -volname "Rclash" -srcfolder "${APP_BUNDLE}" -ov -format ULMO "${ARCHIVE_PREFIX}.dmg"
    fi
    wait "$zip_pid"
    trap - EXIT
    echo "[Rclash macOS] Archives ready after ${SECONDS}s"
  fi
fi

if [[ "$DRY_RUN" == "false" && "$INSTALL" == "true" ]]; then
  TARGET_APP="/Applications/Rclash.app"
  APP_DISPLAY_NAME="Rclash"
  APP_PROCESS="rclash_app"
  RUNE_APP="/Applications/Rclash Rune.app"
  LAUNCH_AGENT="${HOME}/Library/LaunchAgents/io.rclash.desktop.plist"
  LEGACY_LAUNCH_AGENT="${HOME}/Library/LaunchAgents/dev.rclash.app.plist"
  if [[ -d "$RUNE_APP" && -x "$RUNE_APP/Contents/MacOS/rclash_rune" ]] && {
    pgrep -x rclash_rune >/dev/null 2>&1 ||
      { [[ -r "$LAUNCH_AGENT" ]] && grep -Fq "$RUNE_APP/Contents/MacOS/rclash_rune" "$LAUNCH_AGENT"; } ||
      { [[ -r "$LEGACY_LAUNCH_AGENT" ]] && grep -Fq "$RUNE_APP/Contents/MacOS/rclash_rune" "$LEGACY_LAUNCH_AGENT"; }
  }; then
    TARGET_APP="$RUNE_APP"
    APP_DISPLAY_NAME="Rclash Rune"
    APP_PROCESS="rclash_rune"
  fi
  TARGET_NAME="$(basename "$TARGET_APP")"
  PREFS_FILE="${HOME}/Library/Application Support/Rclash/preferences.toml"
  ACTIVE_PORT=""
  if [[ -r "$PREFS_FILE" ]] && pgrep -x "$APP_PROCESS" >/dev/null && grep -q '^managed_mode_enabled = true$' "$PREFS_FILE"; then
    port="$(awk '$1 == "managed_mixed_port" {print $3; exit}' "$PREFS_FILE")"
    if [[ "$port" =~ ^[0-9]+$ ]] && nc -z -w 1 127.0.0.1 "$port" 2>/dev/null; then
      ACTIVE_PORT="$port"
    fi
  fi

  INSTALL_WORK="$(mktemp -d /Applications/.rclash-install.XXXXXX)"
  INSTALL_STAGE="${INSTALL_WORK}/${TARGET_NAME}"
  trap 'rm -rf "$INSTALL_WORK"' EXIT
  ditto "${APP_BUNDLE}" "${INSTALL_STAGE}"
  if [[ "$APP_PROCESS" == "rclash_rune" ]]; then
    mv "${INSTALL_STAGE}/Contents/MacOS/rclash_app" "${INSTALL_STAGE}/Contents/MacOS/rclash_rune"
    for pair in \
      'CFBundleExecutable:rclash_rune' \
      'CFBundleIdentifier:com.rclash.Rune' \
      'CFBundleName:Rclash Rune' \
      'CFBundleDisplayName:Rclash Rune'; do
      key="${pair%%:*}"
      value="${pair#*:}"
      /usr/libexec/PlistBuddy -c "Set :${key} \"${value}\"" "${INSTALL_STAGE}/Contents/Info.plist"
    done
    codesign --force --deep --sign - "${INSTALL_STAGE}"
  fi
  codesign --verify --deep --strict "${INSTALL_STAGE}"

  osascript -e "quit app \"${APP_DISPLAY_NAME}\"" 2>/dev/null || true
  for _ in $(seq 1 10); do
    pgrep -x "$APP_PROCESS" >/dev/null 2>&1 || break
    sleep 0.2
  done
  if pgrep -x "$APP_PROCESS" >/dev/null 2>&1; then
    pkill -x "$APP_PROCESS" 2>/dev/null || true
    sleep 0.3
  fi

  BACKUP_APP="${TARGET_APP}.previous.$$"
  if [[ -e "$TARGET_APP" ]]; then
    mv "$TARGET_APP" "$BACKUP_APP"
  fi
  if ! mv "$INSTALL_STAGE" "$TARGET_APP"; then
    [[ ! -e "$BACKUP_APP" ]] || mv "$BACKUP_APP" "$TARGET_APP"
    echo "[Rclash macOS] Could not place staged bundle at ${TARGET_APP}" >&2
    exit 1
  fi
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
      if pgrep -x "$APP_PROCESS" >/dev/null; then
        if [[ -z "$ACTIVE_PORT" ]] || nc -z -w 1 127.0.0.1 "$ACTIVE_PORT" 2>/dev/null; then
          echo "[Rclash macOS] Relaunched ${TARGET_APP}${ACTIVE_PORT:+ on 127.0.0.1:$ACTIVE_PORT}"
          break
        fi
      elif [[ "$attempt" == 10 ]]; then
        open -a "${TARGET_APP}"
      fi
      if [[ "$attempt" == 80 ]]; then
        echo "[Rclash macOS] Relaunch check failed${ACTIVE_PORT:+ on 127.0.0.1:$ACTIVE_PORT}" >&2
        if [[ -e "$BACKUP_APP" ]]; then
          osascript -e "quit app \"${APP_DISPLAY_NAME}\"" 2>/dev/null || true
          pkill -x "$APP_PROCESS" 2>/dev/null || true
          for _ in $(seq 1 10); do
            pgrep -x "$APP_PROCESS" >/dev/null 2>&1 || break
            sleep 0.2
          done
          rm -rf "${TARGET_APP}"
          mv "$BACKUP_APP" "$TARGET_APP"
          open -a "${TARGET_APP}" || true
          for _ in $(seq 1 80); do
            if pgrep -x "$APP_PROCESS" >/dev/null && { [[ -z "$ACTIVE_PORT" ]] || nc -z -w 1 127.0.0.1 "$ACTIVE_PORT" 2>/dev/null; }; then
              echo "[Rclash macOS] Restored previous bundle and proxy" >&2
              break
            fi
            sleep 0.2
          done
        fi
        exit 1
      fi
      sleep 0.2
    done
  fi
  if [[ -e "$BACKUP_APP" ]]; then
    rm -rf "$BACKUP_APP"
  fi
fi

echo "[Rclash macOS] Staged bundle at ${APP_BUNDLE}"
