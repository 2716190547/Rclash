"""Build only the pinned Concord desktop engine for the native host."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

REV = "b7828ab388e230a3cb85219d937a35a52be93cb7"
SHA256 = "d8db79f9a0d8ec8e1cd31661c5e7cef900cd53baa024958f119ecd332c5dc5cc"
ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / ".cache" / f"concord-{REV}"
EXE = "concord.exe" if os.name == "nt" else "concord"


def prepare_source():
    if (SOURCE / "Cargo.lock").is_file():
        return
    SOURCE.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=SOURCE.parent) as tmp:
        src = Path(tmp) / "src"
        src.mkdir()
        archive = Path(tmp) / "source.tar.gz"
        subprocess.run(["curl", "-fsSL", "--retry", "3", "-o", str(archive),
                        f"https://codeload.github.com/concord-net/concord/tar.gz/{REV}"], check=True)
        if hashlib.sha256(archive.read_bytes()).hexdigest() != SHA256:
            raise SystemExit("Concord archive checksum mismatch")
        subprocess.run(["tar", "-xzf", "../source.tar.gz", "--strip-components=1"], cwd=src, check=True)
        src.rename(SOURCE)


def prepare():
    prepare_source()
    # Same trust bundle as Concord's release build.
    ca = SOURCE / "assets/ca-certificates.crt"
    digest = "a41b5d356aea97a529fe27e0f7316d2f9d946d75927476cf9cf1b90637d00505"
    if hashlib.sha256(ca.read_bytes()).hexdigest() != digest:
        pem = subprocess.check_output(["curl", "-fsSL", "--retry", "3",
                                       "https://curl.se/ca/cacert-2026-09-25.pem"])
        if hashlib.sha256(pem).hexdigest() != digest:
            raise SystemExit("Concord CA bundle checksum mismatch")
        ca.write_bytes(pem)


def stage(dest):
    prepare()
    target = SOURCE / "target"
    subprocess.run(["cargo", "+1.100.0", "build", "--locked", "--release", "-p", "concord-desktop"],
                   cwd=SOURCE, env=dict(os.environ, CARGO_TARGET_DIR=str(target)), check=True)
    dest.mkdir(parents=True, exist_ok=True)
    shutil.copy2(target / "release" / EXE, dest / EXE)
    for name in ("LICENSE", "THIRD_PARTY_NOTICES.md"):
        shutil.copyfile(SOURCE / name, dest.parent / ("Concord-" + name))
    if [p.name for p in dest.iterdir()] != [EXE]:
        raise SystemExit("Expected exactly one Concord engine")


if __name__ == "__main__":
    if sys.argv[1] == "--prepare":
        prepare()
    else:
        stage(Path(sys.argv[1]))
