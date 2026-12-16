"""Copy an immutable GitHub stable release to Gitee, resuming missing assets."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

SOURCE = "2716190547/Rclash"
TARGET = "zeng_sc/rclash-releases"
API = f"https://gitee.com/api/v5/repos/{TARGET}"
HEADERS = {
    "Authorization": "Bearer " + os.environ.pop("GITEE_TOKEN"),
    "User-Agent": "Rclash-release-mirror",
}


def api(path, payload=None):
    req = urllib.request.Request(
        API + path,
        headers={**HEADERS, "Content-Type": "application/json"},
        data=json.dumps(payload).encode() if payload else None,
    )
    with urllib.request.urlopen(req, timeout=60) as response:
        return json.load(response)


def present(release, name):
    tag = release["tag_name"]
    expected = f"https://gitee.com/{TARGET}/releases/download/{tag}/{name}"
    for asset in release.get("assets") or []:
        if asset["name"] == name:
            if asset["browser_download_url"] != expected:
                raise ValueError(f"Unexpected mirror URL for {name}")
            return True
    return False


def upload(release, path):
    config = "".join(f"header = {json.dumps(k + ': ' + v)}\n" for k, v in HEADERS.items())
    for attempt in range(1, 4):
        print(f"Uploading {path.name} (attempt {attempt})")
        started = time.monotonic()
        result = subprocess.run([
            "curl", "--silent", "--show-error", "--fail", "--config", "-",
            "--connect-timeout", "20", "--max-time", "900",
            "--speed-limit", "1024", "--speed-time", "90",
            "--form", f"file=@{path};type=application/octet-stream",
            f"{API}/releases/{release['id']}/attach_files",
        ], text=True, input=config, stdout=subprocess.DEVNULL)
        # The server may have completed the upload even if curl timed out.
        if present(api("/releases/tags/" + release["tag_name"]), path.name):
            print(f"Uploaded {path.name} in {time.monotonic() - started:.1f}s")
            return
        print(f"Missing {path.name} after curl exit {result.returncode}")
        if attempt < 3:
            time.sleep(5 * attempt)
    raise RuntimeError(f"Upload failed for {path.name}")


def mirror(requested=None):
    if requested and not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", requested):
        raise ValueError("Expected vX.Y.Z")
    source = json.loads(subprocess.check_output([
        "gh", "release", "view", *([requested] if requested else []), "--repo", SOURCE,
        "--json", "tagName,body,isDraft,isPrerelease,assets",
    ]))
    tag = source["tagName"]
    if source["isDraft"] or source["isPrerelease"] or not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
        raise ValueError("Only published stable releases can be mirrored")
    assets = {asset["name"]: asset["digest"] for asset in source["assets"]}
    packages = [f"Rclash-{tag}-{suffix}" for suffix in (
        "macos-arm64.zip", "windows-x86_64-setup.exe", "linux-x86_64.deb",
        "macos-arm64.dmg", "windows-x86_64.zip", "linux-x86_64.tar.gz",
    )]
    metadata = ["SHA256SUMS", "Rclash-update.json"]
    names = packages + metadata
    if not all(assets.get(name) for name in names):
        raise ValueError("Incomplete GitHub release or missing digests")

    endpoint = "/releases/tags/" + tag
    try:
        release = api(endpoint)
    except urllib.error.HTTPError as error:
        if error.code != 404:
            raise
        release = None
    # Gitee can return HTTP 200 with JSON null before a repository's first release.
    if release is None:
        release = api("/releases", {
            "tag_name": tag, "target_commitish": "master", "name": "Rclash " + tag,
            "body": source["body"] or f"https://github.com/{SOURCE}/releases/tag/{tag}",
        })
    missing = [name for name in names if not present(release, name)]
    if not missing:
        print(f"{tag} is already complete")
        return

    with tempfile.TemporaryDirectory() as tmp:
        args = ["gh", "release", "download", tag, "--repo", SOURCE, "--dir", tmp]
        for name in missing:
            args.extend(["--pattern", name])
        subprocess.run(args, check=True)
        for name in missing:
            with (Path(tmp) / name).open("rb") as f:
                digest = hashlib.sha256()
                for chunk in iter(lambda: f.read(1024 * 1024), b""):
                    digest.update(chunk)
                if "sha256:" + digest.hexdigest() != assets[name]:
                    raise ValueError(f"GitHub digest mismatch for {name}")

        with ThreadPoolExecutor(max_workers=2) as pool:
            list(pool.map(lambda name: upload(release, Path(tmp) / name),
                          (name for name in packages if name in missing)))
        current = api(endpoint)
        if not all(present(current, name) for name in packages):
            raise RuntimeError("Incomplete Gitee packages")
        for name in metadata:
            if name in missing:
                upload(release, Path(tmp) / name)
    current = api(endpoint)
    if not all(present(current, name) for name in names):
        raise RuntimeError("Incomplete Gitee mirror")
    print(f"Verified all {len(names)} Gitee assets for {tag}")


if __name__ == "__main__":
    mirror(*sys.argv[1:])
