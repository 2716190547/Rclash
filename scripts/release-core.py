"""Download or build the pinned Concord desktop engine for the native host."""
from __future__ import annotations

import hashlib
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
RELEASE_TAG = "v0.1.1+3"
ASSET_VERSION = "0.1.1.3"
# (archive_name, archive_sha256, binary_sha256) from upstream SHA256SUMS.
PREBUILT_ASSETS = {
    "aarch64-apple-darwin": (
        f"concord-v{ASSET_VERSION}-aarch64-apple-darwin.tar.gz",
        "a4c83393613c041dc7f157412319b4b63158e3cb8af8f3c922b78b63aed6dda7",
        "63ce5f73edd5478e2ff8ca7e78c97e0e240a9b616a718733059dbdf00830b794",
    ),
    "x86_64-apple-darwin": (
        f"concord-v{ASSET_VERSION}-x86_64-apple-darwin.tar.gz",
        "20820e713e6bf90a99aee0a209d8f54f655b10b817466548f9b867061337356a",
        "c5d2b139020c4d396a6fe09dbe576999c4ad122b89bb4a5cdf856fd9fb8",
    ),
    "x86_64-pc-windows-msvc": (
        f"concord-v{ASSET_VERSION}-x86_64-pc-windows-msvc.zip",
        "3618d6bbd71a27e94e6a42f20c8380a73c7e1ebf645b842fb8c2bbeb53881394",
        "f1f4bdc92fa0b06cf4cd639998fe8493a400c2288c431529c981d642d58d674b",
    ),
    "aarch64-pc-windows-msvc": (
        f"concord-v{ASSET_VERSION}-aarch64-pc-windows-msvc.zip",
        "c43ee106b5871b54690944d5a02ad4c927ae315d7df02b1741342f966df4909a",
        "2f728d214400885da74f040e6cc7a5c3ba019fb9d0cea5b4b2c5351d14a7951a",
    ),
    "x86_64-unknown-linux-gnu": (
        f"concord-v{ASSET_VERSION}-x86_64-unknown-linux-gnu.tar.gz",
        "2715bc68651ac544b02f5d8c10c9fc4aeac22cd1a024a0367e26f8e483614811",
        "99494c8e2e63b7ffae1751477dd5ea1575e3290777be8824089998cd4cac9369",
    ),
    "aarch64-unknown-linux-gnu": (
        f"concord-v{ASSET_VERSION}-aarch64-unknown-linux-gnu.tar.gz",
        "7af21d566a705929b4e764288dcf3e52af14a5df19b38899d77230e7579c5fec",
        "68c0c905060d3ecab303d8a3766e3943fb374873e6f6f5607a98e0e6d923e1a4",
    ),
}
CA_DIGEST = "a41b5d356aea97a529fe27e0f7316d2f9d946d75927476cf9cf1b90637d00505"
ROOT = Path(__file__).resolve().parents[1]
CACHE_KEY_FILE = ROOT / "scripts" / "concord-build-cache-key"
SOURCE = ROOT / ".cache" / (f"concord-{REV[:12]}" if os.name == "nt" else f"concord-{REV}")
PREBUILT_DIR = ROOT / ".cache" / "concord-prebuilt" / REV[:12]
EXE = "concord.exe" if os.name == "nt" else "concord"
ORIGIN_FILE = ".origin"
LICENSE_FILES = ("LICENSE", "THIRD_PARTY_NOTICES.md")


def validate_cache_key() -> None:
    value = CACHE_KEY_FILE.read_text(encoding="ascii").strip()
    revision, separator, version = value.partition("-v")
    if (revision != REV or not separator or not version.isascii() or not version.isdecimal()
            or version.startswith("0")):
        raise SystemExit(f"Invalid Concord build cache key in {CACHE_KEY_FILE}")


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


def _skip_optional_tsnet() -> None:
    # This Concord revision has no opt-out for the Go library we don't ship.
    # Keep upstream pin validation, stale output cleanup and required builds.
    script = SOURCE / "crates/tsnet/build.rs"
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
    _skip_optional_tsnet()
    # Same trust bundle as Concord's release build.
    ca = SOURCE / "assets/ca-certificates.crt"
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


def release_asset(target: str | None = None) -> tuple[str, str, str] | None:
    if not RELEASE_TAG:
        return None
    resolved = resolve_target(target)
    return PREBUILT_ASSETS.get(resolved) if resolved else None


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
    url = f"https://github.com/concord-net/concord/releases/download/{RELEASE_TAG}/{filename}"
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
    return PREBUILT_DIR / target if target else PREBUILT_DIR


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
    if origin_file.is_file():
        return origin_file.read_text(encoding="ascii").strip() in (f"prebuilt:{asset[1]}", "source")
    return _file_sha256(cache / EXE) == asset[2]


def copy_to_prebuilt(
    bin_path: Path, license_dir: Path, target: str | None = None, origin: str = "source"
) -> None:
    cache = prebuilt_dir(target)
    cache.mkdir(parents=True, exist_ok=True)
    shutil.copy2(bin_path, cache / EXE)
    for name in LICENSE_FILES:
        shutil.copyfile(license_dir / name, cache / f"Concord-{name}")
    (cache / ORIGIN_FILE).write_text(f"{origin}\n", encoding="ascii")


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
    cache = prebuilt_dir(target)
    if not rebuild:
        env_bin = os.environ.get("RCLASH_CONCORD_BIN")
        if env_bin:
            bin_path = Path(env_bin)
            if not bin_path.is_file():
                raise SystemExit(f"RCLASH_CONCORD_BIN does not exist: {bin_path}")
            if all((cache / f"Concord-{name}").is_file() for name in LICENSE_FILES):
                lic_pairs = [
                    (cache / f"Concord-{name}", dest.parent / f"Concord-{name}")
                    for name in LICENSE_FILES
                ]
            else:
                if not all((SOURCE / name).is_file() for name in LICENSE_FILES):
                    prepare_source()
                lic_pairs = [
                    (SOURCE / name, dest.parent / f"Concord-{name}")
                    for name in LICENSE_FILES
                ]
            _stage_files(bin_path, dest, lic_pairs)
            return

        if prebuilt_ready(target):
            stage_from_prebuilt(dest, target)
            return

        if release_asset(target) is not None:
            download_prebuilt(target)
            stage_from_prebuilt(dest, target)
            return

        cached_bin = (
            SOURCE / "target" / target / "release" / EXE
            if target
            else SOURCE / "target" / "release" / EXE
        )
        if cached_bin.is_file() and all((SOURCE / name).is_file() for name in LICENSE_FILES):
            copy_to_prebuilt(cached_bin, SOURCE, target)
            stage_from_prebuilt(dest, target)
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
    copy_to_prebuilt(built_bin, SOURCE, target)
    stage_from_prebuilt(dest, target)


def main(argv: list[str]) -> None:
    validate_cache_key()
    usage = (
        "Usage: release-core.py [--target <triple>] "
        "[--check-prebuilt | --check-release-asset | --prepare [--force] | [--rebuild] <dest>]"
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
    if args[0] == "--check-prebuilt":
        sys.exit(0 if prebuilt_ready(target) else 1)
    if args[0] == "--check-release-asset":
        sys.exit(0 if release_asset(target) is not None else 1)
    if args[0] == "--prepare":
        force = "--force" in args[1:]
        if not force and prebuilt_ready(target):
            return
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
