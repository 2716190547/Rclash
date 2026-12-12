"""Fetch the release-only Mihomo sidecar and verify the upstream archive."""
import gzip
import hashlib
import io
import os
from pathlib import Path
import platform
import subprocess
import zipfile

VERSION = "v1.19.34"
ASSETS = {
    ("Darwin", "arm64"): ("darwin-arm64", "1a7a20eca63fbbaec90137717465bfde488d0db2a3a79b8fadebf9b2545b6e4c"),
    ("Linux", "x86_64"): ("linux-amd64-compatible", "2763f5b414527f7baf6dc57e3f82f3ab561eedf34bfd7c2f2cde1f7e592efe06"),
    ("Windows", "amd64"): ("windows-amd64-compatible", "cd6738d4648cc1a5f48049a1343b697ab510889d648f045c5c780fc1ab443a79"),
}
target, digest = ASSETS[platform.system(), platform.machine().lower()]
windows = platform.system() == "Windows"
name = f"mihomo-{target}-{VERSION}." + ("zip" if windows else "gz")
url = f"https://github.com/MetaCubeX/mihomo/releases/download/{VERSION}/{name}"
archive = subprocess.check_output(["curl", "-fsSL", "--retry", "3", url])
if hashlib.sha256(archive).hexdigest() != digest:
    raise SystemExit("Mihomo archive checksum mismatch")
out = Path(os.environ["RUNNER_TEMP"]) / ("mihomo.exe" if windows else "mihomo")
if windows:
    with zipfile.ZipFile(io.BytesIO(archive)) as bundle:
        exe, = [entry for entry in bundle.namelist() if entry.endswith(".exe")]
        out.write_bytes(bundle.read(exe))
else:
    out.write_bytes(gzip.decompress(archive))
    out.chmod(0o755)
with open(os.environ["GITHUB_ENV"], "a", encoding="utf8") as env:
    print(f"RCLASH_SIDECAR_MIHOMO={out}", file=env)
