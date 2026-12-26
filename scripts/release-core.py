"""Fetch the latest stable Concord release, or explicitly build pinned sources."""
from __future__ import annotations

from functools import lru_cache
import hashlib
import json
import re
import os
from pathlib import Path, PurePosixPath
import platform
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.request
import zipfile

REV = "fcd534e14290150415c52bff02509ad330499105"
SHA256 = "a4b03af317486fc7207457485af77f7c50283320442dbc74a9a990dbf48cffc1"
RELEASES = "https://api.github.com/repos/concord-net/concord/releases"
DESKTOP_TARGETS = {
    f"{arch}-{system}"
    for arch in ("x86_64", "aarch64")
    for system in ("apple-darwin", "pc-windows-msvc", "unknown-linux-gnu")
}
CA_DIGEST = "a41b5d356aea97a529fe27e0f7316d2f9d946d75927476cf9cf1b90637d00505"
ROOT = Path(__file__).resolve().parents[1]
STABLE_TAG = re.compile(r"v[0-9]+[.][0-9]+[.][0-9]+(?:[+][0-9]+)?")
SOURCE = ROOT / ".cache" / (f"concord-{REV[:12]}" if os.name == "nt" else f"concord-{REV}")
PREBUILT_DIR = ROOT / ".cache" / "concord-prebuilt"
EXE = "concord.exe" if os.name == "nt" else "concord"
ORIGIN_FILE = ".origin"
LICENSE_FILES = ("LICENSE", "THIRD_PARTY_NOTICES.md")


def _download_bytes(url: str) -> bytes:
    if shutil.which("curl"):
        return subprocess.check_output(["curl", "-fsSL", "--retry", "3", url])
    with urllib.request.urlopen(url, timeout=60) as resp:
        return resp.read()


def _download_file(url: str, dest: Path) -> None:
    if shutil.which("curl"):
        subprocess.run(["curl", "-fsSL", "--retry", "3", "-o", str(dest), url], check=True)
        return
    dest.write_bytes(_download_bytes(url))


def _safe_extract_stripped(archive: Path, dest_dir: Path) -> None:
    dest_resolved = dest_dir.resolve()
    with tarfile.open(archive, "r:gz") as tf:
        for member in tf.getmembers():
            posix = PurePosixPath(member.name)
            parts = [p for p in posix.parts if p not in ("", ".")]
            if len(parts) <= 1:
                continue
            rel_parts = parts[1:]
            if any(p == ".." for p in rel_parts):
                raise SystemExit(f"Unsafe archive member path: {member.name}")
            relative = Path(*rel_parts)
            if relative.anchor:
                raise SystemExit(f"Absolute archive member path: {member.name}")
            target = dest_dir / relative
            if not target.resolve().is_relative_to(dest_resolved):
                raise SystemExit(f"Archive path escapes destination: {member.name}")

            if member.isdir():
                target.mkdir(parents=True, exist_ok=True)
            elif member.issym():
                link_target = (target.parent / member.linkname).resolve()
                if not link_target.is_relative_to(dest_resolved):
                    raise SystemExit(f"Unsafe symlink in archive: {member.name} -> {member.linkname}")
                target.parent.mkdir(parents=True, exist_ok=True)
                if target.exists() or target.is_symlink():
                    target.unlink()
                os.symlink(member.linkname, target)
            elif member.islnk():
                link_posix = PurePosixPath(member.linkname)
                link_parts = [p for p in link_posix.parts if p not in ("", ".")]
                if len(link_parts) <= 1 or any(p == ".." for p in link_parts[1:]):
                    raise SystemExit(f"Unsafe hardlink in archive: {member.name} -> {member.linkname}")
                link_target = dest_dir.joinpath(*link_parts[1:])
                if not link_target.resolve().is_relative_to(dest_resolved):
                    raise SystemExit(f"Hardlink escapes destination: {member.name}")
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(link_target, target)
            elif member.isfile():
                target.parent.mkdir(parents=True, exist_ok=True)
                src_f = tf.extractfile(member)
                if src_f is None:
                    continue
                with src_f, open(target, "wb") as out_f:
                    shutil.copyfileobj(src_f, out_f)
                if member.mode & 0o111:
                    os.chmod(target, 0o755)


def _rename_with_retry(src: Path, dst: Path) -> None:
    last_err: OSError | None = None
    for attempt in range(10):
        try:
            src.rename(dst)
            return
        except (PermissionError, OSError) as err:
            last_err = err
            if attempt < 9:
                time.sleep(0.3)
    if last_err is not None:
        raise last_err


def prepare_source() -> None:
    if (SOURCE / "Cargo.lock").is_file():
        return
    SOURCE.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=SOURCE.parent) as tmp:
        src = Path(tmp) / "src"
        src.mkdir()
        archive = Path(tmp) / "source.tar.gz"
        _download_file(f"https://codeload.github.com/concord-net/concord/tar.gz/{REV}", archive)
        if hashlib.sha256(archive.read_bytes()).hexdigest() != SHA256:
            raise SystemExit("Concord archive checksum mismatch")
        _safe_extract_stripped(archive, src)
        _rename_with_retry(src, SOURCE)


def _skip_optional_tsnet(root: Path) -> None:
    # This Concord revision has no opt-out for the Go library we don't ship.
    # Keep upstream pin validation, stale output cleanup and required builds.
    script = root / "crates/tsnet/build.rs"
    source = script.read_bytes()
    call = b"    match build(&cargo, required) {"
    guarded = b"    if !required { return; }\n" + call
    if guarded in source:
        return
    if source.count(call) != 1:
        raise SystemExit("Concord TSNET build script changed. Review the optional build guard.")
    with tempfile.TemporaryDirectory(dir=script.parent) as tmp:
        patched = Path(tmp) / script.name
        patched.write_bytes(source.replace(call, guarded))
        patched.replace(script)


def prepare() -> None:
    prepare_source()
    prepare_build(SOURCE)


def prepare_build(root: Path) -> None:
    _skip_optional_tsnet(root)
    # Same trust bundle as Concord's release build.
    ca = root / "assets/ca-certificates.crt"
    if hashlib.sha256(ca.read_bytes()).hexdigest() != CA_DIGEST:
        pem = _download_bytes("https://curl.se/ca/cacert-2026-09-25.pem")
        if hashlib.sha256(pem).hexdigest() != CA_DIGEST:
            raise SystemExit("Concord CA bundle checksum mismatch")
        ca.write_bytes(pem)


def _file_sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with open(path, "rb") as f:
        while chunk := f.read(1024 * 1024):
            digest.update(chunk)
    return digest.hexdigest()


def resolve_target(target: str | None = None) -> str | None:
    if target:
        return target
    system = platform.system()
    machine = platform.machine().lower()
    if system == "Darwin":
        if machine in ("arm64", "aarch64"):
            return "aarch64-apple-darwin"
        if machine in ("x86_64", "amd64"):
            return "x86_64-apple-darwin"
    elif system == "Linux":
        if machine in ("x86_64", "amd64"):
            return "x86_64-unknown-linux-gnu"
        if machine in ("aarch64", "arm64"):
            return "aarch64-unknown-linux-gnu"
    elif system == "Windows":
        if machine in ("amd64", "x86_64"):
            return "x86_64-pc-windows-msvc"
        if machine in ("arm64", "aarch64"):
            return "aarch64-pc-windows-msvc"
    return None


@lru_cache(maxsize=1)
def latest_release() -> tuple[str, dict[str, str]]:
    data = json.loads(_download_bytes(f"{RELEASES}/latest"))
    tag = data["tag_name"]
    if (data["draft"] or data["prerelease"]
            or not STABLE_TAG.fullmatch(tag)):
        raise SystemExit("Expected a stable Concord release")
    hashes = {}
    for asset in data["assets"]:
        digest = asset.get("digest") or ""
        if re.fullmatch("sha256:[a-f0-9]{64}", digest):
            hashes[asset["name"]] = digest[7:]
    print(f"Concord release: {tag}", file=sys.stderr)
    return tag, hashes


def mobile_release() -> None:
    # Resolve once before cache lookup. A moving tag cannot change the build mid-job.
    tag, _ = latest_release()
    url = RELEASES.removesuffix("/releases") + "/commits/" + tag.replace("+", "%2B")
    revision = json.loads(_download_bytes(url))["sha"]
    if not re.fullmatch("[0-9a-f]{40}", revision):
        raise SystemExit("Invalid Concord release revision")
    print(tag, revision)


def prepare_mobile(manifest: Path, platform_name: str, root: Path) -> None:
    tag, revision = manifest.read_text(encoding="ascii").split()
    if (not STABLE_TAG.fullmatch(tag) or not re.fullmatch("[0-9a-f]{40}", revision)
            or platform_name not in ("android", "ios") or root.exists()):
        raise SystemExit("Invalid Concord mobile source request")
    # GitHub's auto-generated source tarballs have no release asset digest.
    # Verify the fetched tag (including annotated tags) against the resolved commit.
    subprocess.run(["git", "init", "--quiet", str(root)], check=True)
    git = ["git", "-C", str(root), "-c", "fetch.fsckObjects=true"]
    subprocess.run(git + ["fetch", "--quiet", "--depth=1", "--no-tags",
                          "https://github.com/concord-net/concord.git", f"refs/tags/{tag}"], check=True)
    actual = subprocess.check_output(git + ["rev-parse", "FETCH_HEAD^{commit}"], text=True).strip()
    if actual != revision:
        raise SystemExit("Concord release tag changed during the build")
    subprocess.run(git + ["checkout", "--quiet", "--detach", revision], check=True)
    prepare_build(root)
    # Type-check the exact host ABI as part of the upstream library build.
    entry = root / "bins" / platform_name / "src/lib.rs"
    with entry.open("ab") as out:
        out.write(b"\n" + (ROOT / "scripts/concord-mobile-abi.rs").read_bytes())


def release_asset(target: str | None = None) -> tuple[str, str, str] | None:
    resolved = resolve_target(target)
    if resolved not in DESKTOP_TARGETS:
        return None
    tag, hashes = latest_release()
    stem = f"concord-{tag.replace('+', '.')}-{resolved}"
    windows = resolved.endswith("-windows-msvc")
    archive = stem + (".zip" if windows else ".tar.gz")
    binary = stem + (".exe" if windows else "")
    if archive not in hashes or binary not in hashes:
        raise SystemExit(f"Missing Concord release assets or SHA256 digests for {stem}")
    return archive, hashes[archive], hashes[binary]


def _extract_release_members(archive: Path, out_dir: Path, mapping: dict[str, str]) -> None:
    seen: set[str] = set()
    if archive.name.endswith(".zip"):
        with zipfile.ZipFile(archive, "r") as zf:
            for info in zf.infolist():
                if info.filename not in mapping:
                    continue
                if info.is_dir() or stat.S_ISLNK(info.external_attr >> 16):
                    raise SystemExit(f"Unsafe archive entry: {info.filename}")
                if info.filename in seen:
                    raise SystemExit(f"Duplicate archive entry: {info.filename}")
                seen.add(info.filename)
                with zf.open(info, "r") as src_f, open(out_dir / mapping[info.filename], "wb") as dst_f:
                    shutil.copyfileobj(src_f, dst_f)
    else:
        with tarfile.open(archive, "r:gz") as tf:
            for member in tf.getmembers():
                if member.name not in mapping:
                    continue
                if not member.isfile():
                    raise SystemExit(f"Unsafe archive entry: {member.name}")
                if member.name in seen:
                    raise SystemExit(f"Duplicate archive entry: {member.name}")
                seen.add(member.name)
                src_f = tf.extractfile(member)
                if src_f is None:
                    raise SystemExit(f"Unreadable archive entry: {member.name}")
                with src_f, open(out_dir / mapping[member.name], "wb") as dst_f:
                    shutil.copyfileobj(src_f, dst_f)
    missing = set(mapping) - seen
    if missing:
        raise SystemExit(f"Concord release archive missing files: {', '.join(sorted(missing))}")


def download_prebuilt(target: str | None = None) -> None:
    asset = release_asset(target)
    if asset is None:
        raise SystemExit(f"No prebuilt Concord release asset for target: {resolve_target(target)}")
    filename, archive_sha256, binary_sha256 = asset
    exe_name = "concord.exe" if filename.endswith(".zip") else "concord"
    cache = prebuilt_dir(target)
    cache.mkdir(parents=True, exist_ok=True)
    url = f"https://github.com/concord-net/concord/releases/download/{latest_release()[0]}/{filename}"
    mapping = {exe_name: exe_name, **{name: f"Concord-{name}" for name in LICENSE_FILES}}
    with tempfile.TemporaryDirectory(dir=cache) as tmp:
        tmp_dir = Path(tmp)
        archive = tmp_dir / filename
        _download_file(url, archive)
        if _file_sha256(archive) != archive_sha256:
            raise SystemExit(f"Concord release archive checksum mismatch: {filename}")
        staged = tmp_dir / "extracted"
        staged.mkdir()
        _extract_release_members(archive, staged, mapping)
        staged_exe = staged / exe_name
        if _file_sha256(staged_exe) != binary_sha256:
            raise SystemExit(f"Concord binary checksum mismatch: {exe_name}")
        if exe_name != "concord.exe":
            os.chmod(staged_exe, 0o755)
        for dest_name in mapping.values():
            os.replace(staged / dest_name, cache / dest_name)
        origin_tmp = tmp_dir / ORIGIN_FILE
        origin_tmp.write_text(f"prebuilt:{archive_sha256}\n", encoding="ascii")
        os.replace(origin_tmp, cache / ORIGIN_FILE)


def prebuilt_dir(target: str | None = None) -> Path:
    resolved = resolve_target(target)
    if resolved in DESKTOP_TARGETS:
        return PREBUILT_DIR / latest_release()[0] / resolved
    return PREBUILT_DIR / REV[:12] / (resolved or "native")


def prebuilt_ready(target: str | None = None) -> bool:
    cache = prebuilt_dir(target)
    if not (
        (cache / EXE).is_file()
        and all((cache / f"Concord-{name}").is_file() for name in LICENSE_FILES)
    ):
        return False
    asset = release_asset(target)
    if asset is None:
        return True
    origin_file = cache / ORIGIN_FILE
    return (origin_file.is_file()
            and origin_file.read_text(encoding="ascii").strip() == f"prebuilt:{asset[1]}"
            and _file_sha256(cache / EXE) == asset[2])


def stage_source(binary: Path, dest: Path) -> None:
    if not all((SOURCE / name).is_file() for name in LICENSE_FILES):
        prepare_source()
    _stage_files(binary, dest, [(SOURCE / name, dest.parent / f"Concord-{name}")
                               for name in LICENSE_FILES])


def _stage_files(bin_path: Path, dest: Path, license_pairs: list[tuple[Path, Path]]) -> None:
    dest.mkdir(parents=True, exist_ok=True)
    shutil.copy2(bin_path, dest / EXE)
    for src, dst in license_pairs:
        shutil.copyfile(src, dst)
    if [p.name for p in dest.iterdir()] != [EXE]:
        raise SystemExit("Expected exactly one Concord engine")


def stage_from_prebuilt(dest: Path, target: str | None = None) -> None:
    cache = prebuilt_dir(target)
    _stage_files(
        cache / EXE,
        dest,
        [(cache / f"Concord-{name}", dest.parent / f"Concord-{name}") for name in LICENSE_FILES],
    )


def stage(dest: Path, rebuild: bool = False, target: str | None = None) -> None:
    marker = dest.parent / "Concord-version"
    marker.unlink(missing_ok=True)
    if not rebuild:
        env_bin = os.environ.get("RCLASH_CONCORD_BIN")
        if env_bin:
            bin_path = Path(env_bin)
            if not bin_path.is_file():
                raise SystemExit(f"RCLASH_CONCORD_BIN does not exist: {bin_path}")
            stage_source(bin_path, dest)
            return

        if release_asset(target) is not None:
            if not prebuilt_ready(target):
                download_prebuilt(target)
            stage_from_prebuilt(dest, target)
            marker.write_text(latest_release()[0] + "\n", encoding="ascii")
            return

        cached_bin = (
            SOURCE / "target" / target / "release" / EXE
            if target
            else SOURCE / "target" / "release" / EXE
        )
        if cached_bin.is_file() and all((SOURCE / name).is_file() for name in LICENSE_FILES):
            stage_source(cached_bin, dest)
            return

    prepare()
    target_dir = SOURCE / "target"
    cmd = ["cargo"]
    if shutil.which("rustup"):
        cmd.append("+1.100.0")
    cmd.extend(["build", "--locked", "--release"])
    if target:
        cmd.extend(["--target", target])
    cmd.extend(["-p", "concord-desktop"])

    env = dict(os.environ)
    env["CARGO_TARGET_DIR"] = str(target_dir)
    if env.get("RCLASH_CONCORD_FAST") == "1" or env.get("CI") == "true":
        env.setdefault("CARGO_PROFILE_RELEASE_LTO", "thin")
        env.setdefault("CARGO_PROFILE_RELEASE_CODEGEN_UNITS", "4")

    subprocess.run(cmd, cwd=SOURCE, env=env, check=True)
    built_bin = target_dir / target / "release" / EXE if target else target_dir / "release" / EXE
    stage_source(built_bin, dest)


def main(argv: list[str]) -> None:
    usage = (
        "Usage: release-core.py [--target <triple>] "
        "[--check-prebuilt | --check-release-asset | --prepare | --mobile-release | "
        "--prepare-mobile <manifest> <android|ios> <dest> | [--rebuild] <dest>]"
    )
    args = argv[1:]
    target: str | None = None
    filtered: list[str] = []
    i = 0
    while i < len(args):
        arg = args[i]
        if arg == "--target":
            if i + 1 >= len(args):
                raise SystemExit(usage)
            target = args[i + 1]
            i += 2
        elif arg.startswith("--target="):
            target = arg.split("=", 1)[1]
            i += 1
        else:
            filtered.append(arg)
            i += 1
    if target == "":
        raise SystemExit(usage)
    args = filtered
    if not args:
        raise SystemExit(usage)
    if args == ["--mobile-release"]:
        mobile_release()
        return
    if args[0] == "--prepare-mobile" and len(args) == 4:
        prepare_mobile(Path(args[1]), args[2], Path(args[3]))
        return
    if args[0] == "--check-prebuilt":
        sys.exit(0 if prebuilt_ready(target) else 1)
    if args[0] == "--check-release-asset":
        sys.exit(0 if resolve_target(target) in DESKTOP_TARGETS else 1)
    if args[0] == "--prepare":
        prepare()
        return

    rebuild = False
    if args[0] == "--rebuild":
        rebuild = True
        args = args[1:]
    if len(args) != 1:
        raise SystemExit(usage)
    stage(Path(args[0]), rebuild=rebuild, target=target)


if __name__ == "__main__":
    main(sys.argv)
