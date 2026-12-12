#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RAW_ARCH="$(uname -m)"
case "${RAW_ARCH}" in
  arm64|aarch64) ARCH="arm64" ;;
  x86_64|amd64) ARCH="amd64" ;;
  *) echo "Unsupported host architecture: ${RAW_ARCH}" >&2; exit 1 ;;
esac

TAG=""
CACHE_ROOT="${ROOT_DIR}/.cache/core-assets"
FORCE=false

while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch)
      ARCH="${2:-}"
      shift 2
      ;;
    --tag)
      TAG="${2:-}"
      shift 2
      ;;
    --cache-dir)
      CACHE_ROOT="${2:-}"
      shift 2
      ;;
    --force)
      FORCE=true
      shift
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

if [[ "${ARCH}" != "arm64" && "${ARCH}" != "amd64" ]]; then
  echo "Invalid --arch '${ARCH}' (expected arm64 or amd64)" >&2
  exit 1
fi

ARCH_DIR="${CACHE_ROOT}/${ARCH}"
GEODB_DIR="${ARCH_DIR}/geodb"
MANIFEST_FILE="${ARCH_DIR}/manifest.json"
MIHOMO_OUT="${ARCH_DIR}/mihomo"
MEOW_OUT="${ARCH_DIR}/meow"
CLASH_RS_OUT="${ARCH_DIR}/clash-rs"

mkdir -p "${GEODB_DIR}"

if [[ "${FORCE}" == "false" && -x "${MIHOMO_OUT}" && -x "${MEOW_OUT}" && -x "${CLASH_RS_OUT}" && -f "${GEODB_DIR}/Country.mmdb" && -f "${GEODB_DIR}/geoip.dat" && -f "${GEODB_DIR}/geosite.dat" && -f "${MANIFEST_FILE}" ]]; then
  if python3 - "${MANIFEST_FILE}" "${ARCH}" "${TAG}" "${MIHOMO_OUT}" "${MEOW_OUT}" "${CLASH_RS_OUT}" "${GEODB_DIR}" <<'PY'
import hashlib, json, os, sys
manifest_path, arch, want_tag, mihomo_path, meow_path, clash_rs_path, geodb_dir = sys.argv[1:8]
try:
    with open(manifest_path, "r") as f:
        m = json.load(f)
except Exception:
    sys.exit(1)
if m.get("arch") != arch:
    sys.exit(1)
if want_tag and m.get("mihomo_tag") != want_tag:
    sys.exit(1)
def sha256(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()
if sha256(mihomo_path) != m.get("mihomo_sha256"):
    sys.exit(1)
if not m.get("meow_sha256") or sha256(meow_path) != m.get("meow_sha256"):
    sys.exit(1)
if not m.get("clash_rs_sha256") or sha256(clash_rs_path) != m.get("clash_rs_sha256"):
    sys.exit(1)
for name in ("Country.mmdb", "geoip.dat", "geosite.dat"):
    if sha256(os.path.join(geodb_dir, name)) != m.get("geodb", {}).get(name):
        sys.exit(1)
sys.exit(0)
PY
  then
    echo "[fetch-core-assets] Cache is up-to-date at ${ARCH_DIR}"
    exit 0
  fi
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "${TMP_DIR}"' EXIT

if [[ -n "${TAG}" ]]; then
  MIHOMO_API="https://api.github.com/repos/MetaCubeX/mihomo/releases/tags/${TAG}"
else
  MIHOMO_API="https://api.github.com/repos/MetaCubeX/mihomo/releases/latest"
fi

echo "[fetch-core-assets] Fetching mihomo release metadata (${ARCH})..."
curl -fsSL -H "Accept: application/vnd.github+json" "${MIHOMO_API}" -o "${TMP_DIR}/mihomo_release.json"

MIHOMO_INFO="$(python3 - "${TMP_DIR}/mihomo_release.json" "${ARCH}" <<'PY'
import json, re, sys
with open(sys.argv[1], "r") as f:
    rel = json.load(f)
arch = sys.argv[2]
tag = rel["tag_name"]
prefix = f"mihomo-darwin-{arch}-"
candidates = []
for a in rel.get("assets", []):
    name = a["name"]
    if not (name.startswith(prefix) and name.endswith(".gz")):
        continue
    if "-go" in name or "-compatible" in name:
        continue
    if re.search(r"-v[123]-", name):
        continue
    candidates.append(a)
if not candidates and arch == "amd64":
    for a in rel.get("assets", []):
        name = a["name"]
        if name.startswith(prefix + "v1-") and name.endswith(".gz") and "-go" not in name:
            candidates.append(a)
if not candidates:
    sys.stderr.write(f"No matching darwin-{arch} mihomo asset in release {tag}\n")
    sys.exit(1)
asset = candidates[0]
digest = (asset.get("digest") or "").removeprefix("sha256:")
print(f"{tag}\t{asset['name']}\t{asset['browser_download_url']}\t{digest}")
PY
)"

IFS=$'\t' read -r RESOLVED_TAG ASSET_NAME ASSET_URL ASSET_DIGEST <<< "${MIHOMO_INFO}"
echo "[fetch-core-assets] Downloading ${ASSET_NAME} (${RESOLVED_TAG})..."
curl -fL "${ASSET_URL}" -o "${TMP_DIR}/${ASSET_NAME}"

if [[ -n "${ASSET_DIGEST}" ]]; then
  ACTUAL_GZ_SHA="$(shasum -a 256 "${TMP_DIR}/${ASSET_NAME}" | awk '{print $1}')"
  if [[ "${ACTUAL_GZ_SHA}" != "${ASSET_DIGEST}" ]]; then
    echo "[fetch-core-assets] SHA-256 mismatch for ${ASSET_NAME}: expected ${ASSET_DIGEST}, got ${ACTUAL_GZ_SHA}" >&2
    exit 1
  fi
  echo "[fetch-core-assets] Verified ${ASSET_NAME} SHA-256"
fi

gzip -dc "${TMP_DIR}/${ASSET_NAME}" > "${TMP_DIR}/mihomo.bin"
chmod 755 "${TMP_DIR}/mihomo.bin"
mv "${TMP_DIR}/mihomo.bin" "${MIHOMO_OUT}"
MIHOMO_BIN_SHA="$(shasum -a 256 "${MIHOMO_OUT}" | awk '{print $1}')"

echo "[fetch-core-assets] Fetching meow-rs release metadata (${ARCH})..."
MEOW_API="https://api.github.com/repos/meow-rs/meow-rs/releases/latest"
curl -fsSL -H "Accept: application/vnd.github+json" "${MEOW_API}" -o "${TMP_DIR}/meow_release.json"

MEOW_INFO="$(python3 - "${TMP_DIR}/meow_release.json" "${ARCH}" <<'PY'
import json, sys
with open(sys.argv[1], "r") as f:
    rel = json.load(f)
arch = sys.argv[2]
triple = "aarch64-apple-darwin" if arch == "arm64" else "x86_64-apple-darwin"
tag = rel["tag_name"]
candidates = [
    a for a in rel.get("assets", [])
    if a["name"].startswith("meow-") and triple in a["name"] and a["name"].endswith(".tar.gz")
]
if not candidates:
    sys.stderr.write(f"No matching {triple} meow asset in release {tag}\n")
    sys.exit(1)
asset = candidates[0]
digest = (asset.get("digest") or "").removeprefix("sha256:")
sha_name = asset["name"] + ".sha256"
sha_asset = next((a for a in rel.get("assets", []) if a["name"] == sha_name), None)
sha_url = sha_asset["browser_download_url"] if sha_asset else ""
print(f"{tag}\t{asset['name']}\t{asset['browser_download_url']}\t{digest}\t{sha_url}")
PY
)"

IFS=$'\t' read -r MEOW_TAG MEOW_ASSET MEOW_URL MEOW_DIGEST MEOW_SHA_URL <<< "${MEOW_INFO}"
echo "[fetch-core-assets] Downloading ${MEOW_ASSET} (${MEOW_TAG})..."
curl -fL "${MEOW_URL}" -o "${TMP_DIR}/${MEOW_ASSET}"
if [[ -z "${MEOW_DIGEST}" && -n "${MEOW_SHA_URL}" ]]; then
  MEOW_DIGEST="$(curl -fsSL "${MEOW_SHA_URL}" | awk '{print $1}')"
fi
if [[ -n "${MEOW_DIGEST}" ]]; then
  ACTUAL_MEOW_TGZ_SHA="$(shasum -a 256 "${TMP_DIR}/${MEOW_ASSET}" | awk '{print $1}')"
  if [[ "${ACTUAL_MEOW_TGZ_SHA}" != "${MEOW_DIGEST}" ]]; then
    echo "[fetch-core-assets] SHA-256 mismatch for ${MEOW_ASSET}: expected ${MEOW_DIGEST}, got ${ACTUAL_MEOW_TGZ_SHA}" >&2
    exit 1
  fi
  echo "[fetch-core-assets] Verified ${MEOW_ASSET} SHA-256"
fi
mkdir -p "${TMP_DIR}/meow_extract"
tar -xzf "${TMP_DIR}/${MEOW_ASSET}" -C "${TMP_DIR}/meow_extract"
MEOW_FOUND="$(find "${TMP_DIR}/meow_extract" -type f -name "meow" | head -n 1)"
if [[ -z "${MEOW_FOUND}" || ! -f "${MEOW_FOUND}" ]]; then
  echo "[fetch-core-assets] Could not locate 'meow' binary in ${MEOW_ASSET}" >&2
  exit 1
fi
chmod 755 "${MEOW_FOUND}"
mv "${MEOW_FOUND}" "${MEOW_OUT}"
MEOW_BIN_SHA="$(shasum -a 256 "${MEOW_OUT}" | awk '{print $1}')"

echo "[fetch-core-assets] Fetching clash-rs release metadata (${ARCH})..."
CLASH_RS_API="https://api.github.com/repos/ibigbug/clash-rs/releases/tags/latest"
curl -fsSL -H "Accept: application/vnd.github+json" "${CLASH_RS_API}" -o "${TMP_DIR}/clash_rs_release.json"

CLASH_RS_INFO="$(python3 - "${TMP_DIR}/clash_rs_release.json" "${ARCH}" <<'PY'
import json, sys
with open(sys.argv[1], "r") as f:
    rel = json.load(f)
arch = sys.argv[2]
triple = "aarch64-apple-darwin" if arch == "arm64" else "x86_64-apple-darwin"
expected_name = f"clash-rs-{triple}"
tag = rel["tag_name"]
asset = next((a for a in rel.get("assets", []) if a["name"] == expected_name), None)
if not asset:
    sys.stderr.write(f"No matching {expected_name} asset in release {tag}\n")
    sys.exit(1)
digest = (asset.get("digest") or "").removeprefix("sha256:")
print(f"{tag}\t{asset['name']}\t{asset['browser_download_url']}\t{digest}")
PY
)"

IFS=$'\t' read -r CLASH_RS_TAG CLASH_RS_ASSET CLASH_RS_URL CLASH_RS_DIGEST <<< "${CLASH_RS_INFO}"
echo "[fetch-core-assets] Downloading ${CLASH_RS_ASSET} (${CLASH_RS_TAG})..."
curl -fL "${CLASH_RS_URL}" -o "${TMP_DIR}/${CLASH_RS_ASSET}"
if [[ -n "${CLASH_RS_DIGEST}" ]]; then
  ACTUAL_CRS_SHA="$(shasum -a 256 "${TMP_DIR}/${CLASH_RS_ASSET}" | awk '{print $1}')"
  if [[ "${ACTUAL_CRS_SHA}" != "${CLASH_RS_DIGEST}" ]]; then
    echo "[fetch-core-assets] SHA-256 mismatch for ${CLASH_RS_ASSET}: expected ${CLASH_RS_DIGEST}, got ${ACTUAL_CRS_SHA}" >&2
    exit 1
  fi
  echo "[fetch-core-assets] Verified ${CLASH_RS_ASSET} SHA-256"
fi
chmod 755 "${TMP_DIR}/${CLASH_RS_ASSET}"
mv "${TMP_DIR}/${CLASH_RS_ASSET}" "${CLASH_RS_OUT}"
CLASH_RS_BIN_SHA="$(shasum -a 256 "${CLASH_RS_OUT}" | awk '{print $1}')"

echo "[fetch-core-assets] Fetching GeoDB release metadata..."
GEODB_API="https://api.github.com/repos/MetaCubeX/meta-rules-dat/releases/tags/latest"
curl -fsSL -H "Accept: application/vnd.github+json" "${GEODB_API}" -o "${TMP_DIR}/geodb_release.json"

GEODB_LIST="$(python3 - "${TMP_DIR}/geodb_release.json" <<'PY'
import json, sys
with open(sys.argv[1], "r") as f:
    rel = json.load(f)
assets = {a["name"]: a for a in rel.get("assets", [])}
mapping = [
    ("country.mmdb", "Country.mmdb"),
    ("geoip.dat", "geoip.dat"),
    ("geosite.dat", "geosite.dat"),
]
for remote_name, local_name in mapping:
    a = assets.get(remote_name)
    if not a:
        sys.stderr.write(f"Missing GeoDB asset {remote_name}\n")
        sys.exit(1)
    digest = (a.get("digest") or "").removeprefix("sha256:")
    sum_asset = assets.get(remote_name + ".sha256sum")
    sum_url = sum_asset["browser_download_url"] if sum_asset else ""
    print(f"{local_name}\t{a['browser_download_url']}\t{digest}\t{sum_url}")
PY
)"

SHA_COUNTRY=""
SHA_GEOIP=""
SHA_GEOSITE=""
while IFS=$'\t' read -r LOCAL_NAME URL DIGEST SUM_URL; do
  echo "[fetch-core-assets] Downloading ${LOCAL_NAME}..."
  curl -fL "${URL}" -o "${TMP_DIR}/${LOCAL_NAME}"
  EXPECTED="${DIGEST}"
  if [[ -z "${EXPECTED}" && -n "${SUM_URL}" ]]; then
    EXPECTED="$(curl -fsSL "${SUM_URL}" | awk '{print $1}')"
  fi
  if [[ -z "${EXPECTED}" ]]; then
    echo "[fetch-core-assets] Missing SHA-256 digest for ${LOCAL_NAME}" >&2
    exit 1
  fi
  ACTUAL="$(shasum -a 256 "${TMP_DIR}/${LOCAL_NAME}" | awk '{print $1}')"
  if [[ "${ACTUAL}" != "${EXPECTED}" ]]; then
    echo "[fetch-core-assets] SHA-256 mismatch for ${LOCAL_NAME}: expected ${EXPECTED}, got ${ACTUAL}" >&2
    exit 1
  fi
  mv "${TMP_DIR}/${LOCAL_NAME}" "${GEODB_DIR}/${LOCAL_NAME}"
  case "${LOCAL_NAME}" in
    Country.mmdb) SHA_COUNTRY="${ACTUAL}" ;;
    geoip.dat) SHA_GEOIP="${ACTUAL}" ;;
    geosite.dat) SHA_GEOSITE="${ACTUAL}" ;;
  esac
done <<< "${GEODB_LIST}"

python3 - "${MANIFEST_FILE}" "${ARCH}" "${RESOLVED_TAG}" "${MIHOMO_BIN_SHA}" \
  "${MEOW_TAG}" "${MEOW_BIN_SHA}" "${CLASH_RS_TAG}" "${CLASH_RS_BIN_SHA}" "${SHA_COUNTRY}" "${SHA_GEOIP}" "${SHA_GEOSITE}" <<'PY'
import json, sys
out, arch, tag, m_sha, meow_tag, meow_sha, crs_tag, crs_sha, c_sha, gi_sha, gs_sha = sys.argv[1:12]
with open(out, "w") as f:
    json.dump({
        "arch": arch,
        "mihomo_tag": tag,
        "mihomo_sha256": m_sha,
        "meow_tag": meow_tag,
        "meow_sha256": meow_sha,
        "clash_rs_tag": crs_tag,
        "clash_rs_sha256": crs_sha,
        "geodb": {
            "Country.mmdb": c_sha,
            "geoip.dat": gi_sha,
            "geosite.dat": gs_sha,
        },
    }, f, indent=2)
PY

echo "[fetch-core-assets] Ready at ${ARCH_DIR} (mihomo ${RESOLVED_TAG}, meow ${MEOW_TAG}, clash-rs ${CLASH_RS_TAG})"
