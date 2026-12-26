import json
from pathlib import Path
import plistlib
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from release_assets import DESKTOP, MOBILE, PREVIEWS, digest, update_payload, verify_preview


class PreviewTests(unittest.TestCase):
    @patch("release_assets.mobile_build_number", return_value="4")
    def test_updates_sign_only_device_previews_and_keep_stable_desktop_only(self, number):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            for tag in ("v0.2.8", "v0.2.8-beta.8"):
                for suffix in DESKTOP + PREVIEWS:
                    (root / f"Rclash-{tag}-{suffix}").write_bytes(suffix.encode())
                payload = update_payload(tag, root)
                if tag == "v0.2.8":
                    self.assertNotIn("mobile_build", payload)
                    self.assertEqual(len(payload["assets"]), len(DESKTOP))
                    continue
                self.assertEqual(payload["mobile_build"], 4)
                self.assertEqual(len(payload["assets"]), len(DESKTOP + MOBILE))
                for suffix in MOBILE:
                    name = f"Rclash-{tag}-{suffix}"
                    self.assertEqual(payload["assets"][name],
                                     {"size": len(suffix), "sha256": digest(root / name)})
            number.assert_called_once_with("v0.2.8-beta.8")

    @patch("release_assets.mobile_build_number", return_value="3")
    def test_ios_rejects_prior_beta_and_missing_notices(self, _number):
        tag = "v0.2.8-beta.7"
        sha = "a" * 40
        metadata = json.dumps({"tag": tag, "commit": sha, "ui": "rune"})
        with TemporaryDirectory() as directory:
            path = Path(directory) / "ios.ipa"
            for build, notice, error in (("2", True, "build number"),
                                         ("3", False, "Twemoji-NOTICE"),
                                         ("3", True, "Invalid iOS Packet Tunnel"),
                                         ("3", True, "PacketTunnel.appex/PacketTunnel"),
                                         ("3", True, None)):
                with self.subTest(build=build, notice=notice):
                    root = "Payload/Rclash.app/"
                    with ZipFile(path, "w") as archive:
                        archive.writestr(root + "Info.plist", plistlib.dumps({
                            "CFBundleIdentifier": "com.rclash.remote",
                            "CFBundleExecutable": "Rclash",
                            "CFBundleVersion": build,
                            "CFBundleShortVersionString": "0.2.8",
                            "CFBundleSupportedPlatforms": ["iPhoneOS"],
                        }))
                        plugin = root + "PlugIns/PacketTunnel.appex/"
                        archive.writestr(plugin + "Info.plist", plistlib.dumps({
                            "CFBundleIdentifier": ("wrong.extension" if error == "Invalid iOS Packet Tunnel"
                                                   else "com.rclash.remote.PacketTunnel"),
                            "CFBundleExecutable": "PacketTunnel",
                            "CFBundleVersion": build,
                            "CFBundleShortVersionString": "0.2.8",
                            "CFBundleSupportedPlatforms": ["iPhoneOS"],
                            "NSExtension": {"NSExtensionPointIdentifier": "com.apple.networkextension.packet-tunnel",
                                            "NSExtensionPrincipalClass": "PacketTunnel"},
                        }))
                        if error != "PacketTunnel.appex/PacketTunnel":
                            archive.writestr(plugin + "PacketTunnel", "binary")
                        archive.writestr(root + "Concord-version", f"v0.1.1+3 {sha}\n")
                        archive.writestr(root + "Concord-LICENSE", "license")
                        archive.writestr(root + "Concord-THIRD_PARTY_NOTICES.md", "notice")
                        archive.writestr(root + "Rclash", "binary")
                        archive.writestr(root + "rclash-build.json", metadata)
                        archive.writestr(root + "Anton-OFL.txt", "license")
                        if notice:
                            archive.writestr(root + "Twemoji-NOTICE.txt", "notice")
                    if error:
                        with self.assertRaisesRegex(SystemExit, error):
                            verify_preview(path, tag, sha)
                    else:
                        verify_preview(path, tag, sha)
