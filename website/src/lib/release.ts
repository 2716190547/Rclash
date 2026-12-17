export const REPO_URL = 'https://github.com/2716190547/Rclash';
export const RELEASES_URL = `${REPO_URL}/releases`;
export const RELEASE_TAG = 'v0.2.4';
export const RELEASE_TAG_URL = `${RELEASES_URL}/tag/${RELEASE_TAG}`;
export const RELEASE_API_URL = 'https://api.github.com/repos/2716190547/Rclash/releases/latest';

export const RELEASE_ASSETS = {
	'macos-dmg': `${RELEASES_URL}/download/${RELEASE_TAG}/Rclash-${RELEASE_TAG}-macos-arm64.dmg`,
	'macos-zip': `${RELEASES_URL}/download/${RELEASE_TAG}/Rclash-${RELEASE_TAG}-macos-arm64.zip`,
	'win-setup': `${RELEASES_URL}/download/${RELEASE_TAG}/Rclash-${RELEASE_TAG}-windows-x86_64-setup.exe`,
	'win-zip': `${RELEASES_URL}/download/${RELEASE_TAG}/Rclash-${RELEASE_TAG}-windows-x86_64.zip`,
	'linux-tar': `${RELEASES_URL}/download/${RELEASE_TAG}/Rclash-${RELEASE_TAG}-linux-x86_64.tar.gz`,
	'linux-deb': `${RELEASES_URL}/download/${RELEASE_TAG}/Rclash-${RELEASE_TAG}-linux-x86_64.deb`,
	checksums: `${RELEASES_URL}/download/${RELEASE_TAG}/SHA256SUMS`,
} as const;
