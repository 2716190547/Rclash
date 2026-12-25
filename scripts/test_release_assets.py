import json
from pathlib import Path
import plistlib
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from release_assets import verify_preview


class PreviewTests(unittest.TestCase):
    @patch("release_assets.mobile_build_number", return_value="3")
    def test_ios_rejects_prior_beta_and_missing_notices(self, _number):
        tag = "v0.2.8-beta.7"
        sha = "a" * 40
        metadata = json.dumps({"tag": tag, "commit": sha, "ui": "rune"})
        with TemporaryDirectory() as directory:
            path = Path(directory) / "ios.ipa"
            for build, notice, error in (("2", True, "build number"),
                                         ("3", False, "Twemoji-NOTICE"),
                                         ("3", True, None)):
                with self.subTest(build=build, notice=notice):
                    root = "Payload/Rclash.app/"
                    with ZipFile(path, "w") as archive:
                        archive.writestr(root + "Info.plist", plistlib.dumps({
                            "CFBundleExecutable": "Rclash",
                            "CFBundleVersion": build,
                            "CFBundleShortVersionString": "0.2.8",
                            "CFBundleSupportedPlatforms": ["iPhoneOS"],
                        }))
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
