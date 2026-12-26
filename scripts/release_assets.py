"""The beta ships four Rune previews alongside the eight desktop packages."""
import hashlib
import json
from pathlib import Path, PurePosixPath
import plistlib
import re
import sys
import xml.etree.ElementTree as ET
from zipfile import ZipFile


MAC = ("macos-arm64.dmg", "macos-arm64.zip", "macos-x86_64.dmg", "macos-x86_64.zip")
DESKTOP = MAC + (
    "windows-x86_64-setup.exe", "windows-x86_64.zip",
    "linux-x86_64.tar.gz", "linux-x86_64.deb",
)
MOBILE = ("android-arm64-v8a-test.apk", "ios-arm64-unsigned.ipa")
PREVIEWS = ("web-wasm.zip", *MOBILE, "ios-simulator-arm64.zip")
DISTRIBUTIONS = ("arch-x86_64.pkg.tar.zst", "aur.tar.gz", "nixpkgs.tar.gz")


def previews(tag):
    return PREVIEWS if "-beta." in tag else ()


def mobile_build_number(tag):
    manifest = Path(__file__).resolve().parents[1] / "packaging/android/AndroidManifest.xml"
    root = ET.parse(manifest).getroot()
    android = "{http://schemas.android.com/apk/res/android}"
    number = root.get(android + "versionCode", "")
    if (root.get(android + "versionName") != tag[1:]
            or not number.isascii() or not number.isdecimal() or number.startswith("0")
            or int(number) > 2_100_000_000):
        raise SystemExit(f"Invalid mobile version for {tag} in {manifest}")
    return number


def digest(path):
    sha = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            sha.update(chunk)
    return sha.hexdigest()


def update_payload(tag, directory=Path(".")):
    assets = {}
    payload = {"version": tag[1:], "assets": assets}
    mobile = MOBILE if previews(tag) else ()
    if mobile:
        payload["mobile_build"] = int(mobile_build_number(tag))
    for suffix in DESKTOP + mobile:
        path = directory / f"Rclash-{tag}-{suffix}"
        assets[path.name] = {"size": path.stat().st_size, "sha256": digest(path)}
    return payload


def verify_preview(path, tag, sha):
    """Inspect without extracting or executing untrusted package contents."""
    with ZipFile(path) as archive:
        members = archive.infolist()
        names = {entry.filename for entry in members if entry.file_size}
        if (len({entry.filename for entry in members}) != len(members)
                or any(PurePosixPath(entry.filename).is_absolute()
                       or ".." in PurePosixPath(entry.filename).parts
                       or "\\" in entry.filename for entry in members)):
            raise SystemExit(f"Unexpected paths in {path.name}")
        if path.name.endswith("-web-wasm.zip"):
            metadata = "rclash-build.json"
            required = {"index.html", "rclash_rune.js", "rclash_rune_bg.wasm"}
        elif path.suffix == ".apk":
            metadata = "assets/rclash-build.json"
            required = {"AndroidManifest.xml", "classes.dex", "lib/arm64-v8a/librclash_android.so",
                        "lib/arm64-v8a/libconcord.so"}
        else:
            root = "Payload/Rclash.app/" if path.suffix == ".ipa" else "Rclash.app/"
            metadata = root + "rclash-build.json"
            plist = root + "Info.plist"
            if plist not in names or archive.getinfo(plist).file_size > 1024 * 1024:
                raise SystemExit(f"Missing or oversized {plist}")
            info = plistlib.loads(archive.read(plist))
            platform = "iPhoneOS" if path.suffix == ".ipa" else "iPhoneSimulator"
            if (info.get("CFBundleShortVersionString") != tag[1:].split("-")[0]
                    or info.get("CFBundleVersion") != mobile_build_number(tag)
                    or platform not in info.get("CFBundleSupportedPlatforms", [])):
                raise SystemExit(f"Wrong iOS version, build number or platform in {path.name}")
            required = {root + info["CFBundleExecutable"]}
            if path.suffix == ".ipa":
                plugin = root + "PlugIns/PacketTunnel.appex/"
                ext_plist = plugin + "Info.plist"
                if ext_plist not in names or archive.getinfo(ext_plist).file_size > 1024 * 1024:
                    raise SystemExit("Missing or oversized Packet Tunnel Info.plist")
                ext = plistlib.loads(archive.read(ext_plist))
                if (ext.get("CFBundleIdentifier") != info["CFBundleIdentifier"] + ".PacketTunnel"
                        or ext.get("CFBundleExecutable") != "PacketTunnel"
                        or any(ext.get(k) != info[k] for k in ("CFBundleVersion", "CFBundleShortVersionString",
                                                               "CFBundleSupportedPlatforms"))
                        or ext.get("NSExtension") != {
                            "NSExtensionPointIdentifier": "com.apple.networkextension.packet-tunnel",
                            "NSExtensionPrincipalClass": "PacketTunnel"}):
                    raise SystemExit("Invalid iOS Packet Tunnel extension")
                required.add(plugin + "PacketTunnel")
        if path.suffix in (".ipa", ".apk"):
            base = str(PurePosixPath(metadata).parent) + "/"
            required.update(base + name for name in ("Concord-LICENSE", "Concord-THIRD_PARTY_NOTICES.md"))
            version_file = base + "Concord-version"
            if (version_file not in names or archive.getinfo(version_file).file_size > 256
                    or not re.fullmatch(rb"v[0-9]+[.][0-9]+[.][0-9]+(?:[+][0-9]+)? [a-f0-9]{40}\n",
                                        archive.read(version_file))):
                raise SystemExit("Missing or invalid mobile Concord release")
        required.update(str(PurePosixPath(metadata).with_name(notice))
                        for notice in ("Anton-OFL.txt", "Twemoji-NOTICE.txt"))
        if metadata not in names or archive.getinfo(metadata).file_size > 4096:
            raise SystemExit(f"Missing or oversized build metadata in {path.name}")
        build = json.loads(archive.read(metadata))
        if build != {"tag": tag, "commit": sha, "ui": "rune"}:
            raise SystemExit(f"Wrong build metadata in {path.name}")
        if required - names:
            raise SystemExit(f"Missing files in {path.name}: {sorted(required - names)}")
        if archive.testzip() is not None:
            raise SystemExit(f"Archive CRC mismatch in {path.name}")


def staged_clients(tag, sha):
    if not previews(tag):
        return
    folder = Path("target/packages") / sha
    files = [folder / f"Rclash-{tag}-{suffix}" for suffix in previews(tag)]
    checksums = folder / "SHA256SUMS"
    missing = [p.name for p in [*files, checksums] if not p.is_file() or p.is_symlink()]
    if missing:
        raise SystemExit(f"Missing Rune previews in {folder}: {', '.join(missing)}")
    expected = sorted(f"{digest(p)}  {p.name}" for p in files)
    if sorted(checksums.read_text(encoding="ascii").splitlines()) != expected:
        raise SystemExit("Preview SHA256SUMS does not match the four expected files")
    for path in files:
        verify_preview(path, tag, sha)
        print(path.name)


if __name__ == "__main__":
    staged_clients(*sys.argv[1:])
