export const REPO_URL = 'https://github.com/2716190547/Rclash';
export const RELEASES_URL = `${REPO_URL}/releases`;
export const RELEASE_API_URL = 'https://api.github.com/repos/2716190547/Rclash/releases/latest';
export const FALLBACK_RELEASE_TAG = 'v0.2.5';

export type ReleaseAssetKey =
	| 'macos-dmg'
	| 'macos-zip'
	| 'win-setup'
	| 'win-zip'
	| 'linux-tar'
	| 'linux-deb'
	| 'checksums';

export interface ResolvedRelease {
	tag: string;
	tagUrl: string;
	assets: Record<ReleaseAssetKey, string>;
}

const ASSET_SUFFIXES: Record<Exclude<ReleaseAssetKey, 'checksums'>, string> = {
	'macos-dmg': '-macos-arm64.dmg',
	'macos-zip': '-macos-arm64.zip',
	'win-setup': '-windows-x86_64-setup.exe',
	'win-zip': '-windows-x86_64.zip',
	'linux-tar': '-linux-x86_64.tar.gz',
	'linux-deb': '-linux-x86_64.deb',
};

const SEMVER_TAG_RE = /^v?(\d+)\.(\d+)\.(\d+)$/;

function parseSemver(tag: string): [number, number, number] | null {
	const match = SEMVER_TAG_RE.exec(tag.trim());
	if (!match) return null;
	return [Number(match[1]), Number(match[2]), Number(match[3])];
}

export function compareSemver(a: string, b: string): -1 | 0 | 1 | null {
	const pa = parseSemver(a);
	const pb = parseSemver(b);
	if (!pa || !pb) return null;
	for (let i = 0; i < 3; i += 1) {
		if (pa[i] > pb[i]) return 1;
		if (pa[i] < pb[i]) return -1;
	}
	return 0;
}

function buildReleaseForTag(
	tag: string,
	overrides?: Partial<Record<ReleaseAssetKey, string>>
): ResolvedRelease {
	const baseDownload = `${RELEASES_URL}/download/${tag}`;
	return {
		tag,
		tagUrl: `${RELEASES_URL}/tag/${tag}`,
		assets: {
			'macos-dmg': overrides?.['macos-dmg'] ?? `${baseDownload}/Rclash-${tag}${ASSET_SUFFIXES['macos-dmg']}`,
			'macos-zip': overrides?.['macos-zip'] ?? `${baseDownload}/Rclash-${tag}${ASSET_SUFFIXES['macos-zip']}`,
			'win-setup': overrides?.['win-setup'] ?? `${baseDownload}/Rclash-${tag}${ASSET_SUFFIXES['win-setup']}`,
			'win-zip': overrides?.['win-zip'] ?? `${baseDownload}/Rclash-${tag}${ASSET_SUFFIXES['win-zip']}`,
			'linux-tar': overrides?.['linux-tar'] ?? `${baseDownload}/Rclash-${tag}${ASSET_SUFFIXES['linux-tar']}`,
			'linux-deb': overrides?.['linux-deb'] ?? `${baseDownload}/Rclash-${tag}${ASSET_SUFFIXES['linux-deb']}`,
			checksums: overrides?.checksums ?? `${baseDownload}/SHA256SUMS`,
		},
	};
}

let cachedReleasePromise: Promise<ResolvedRelease> | null = null;

async function fetchLatestRelease(): Promise<ResolvedRelease> {
	const envTag = process.env.RCLASH_RELEASE_TAG?.trim();
	if (envTag && /^v\d+\.\d+\.\d+$/.test(envTag)) {
		return buildReleaseForTag(envTag);
	}

	const headers: Record<string, string> = {
		Accept: 'application/vnd.github+json',
		'User-Agent': 'rclash-website-build',
	};
	const token = process.env.GITHUB_TOKEN?.trim();
	if (token) {
		headers.Authorization = `Bearer ${token}`;
	}

	try {
		const res = await fetch(RELEASE_API_URL, {
			headers,
			signal: AbortSignal.timeout(8000),
		});
		if (!res.ok) {
			console.warn(`[release] GitHub API returned ${res.status}, using fallback ${FALLBACK_RELEASE_TAG}`);
			return buildReleaseForTag(FALLBACK_RELEASE_TAG);
		}
		const data = (await res.json()) as {
			tag_name?: string;
			assets?: Array<{ name?: string; browser_download_url?: string }>;
		};
		const tag = typeof data?.tag_name === 'string' ? data.tag_name.trim() : '';
		const cmp = compareSemver(tag, FALLBACK_RELEASE_TAG);
		if (!/^v\d+\.\d+\.\d+$/.test(tag) || cmp === null || cmp < 0) {
			console.warn(`[release] Ignoring unexpected tag "${tag}", using fallback ${FALLBACK_RELEASE_TAG}`);
			return buildReleaseForTag(FALLBACK_RELEASE_TAG);
		}

		const assets = Array.isArray(data.assets) ? data.assets : [];
		const overrides: Partial<Record<ReleaseAssetKey, string>> = {};
		const shaAsset = assets.find((a) => a.name === 'SHA256SUMS' && a.browser_download_url);
		if (!shaAsset?.browser_download_url) {
			console.warn(`[release] Release ${tag} missing SHA256SUMS, using fallback ${FALLBACK_RELEASE_TAG}`);
			return buildReleaseForTag(FALLBACK_RELEASE_TAG);
		}
		overrides.checksums = shaAsset.browser_download_url;

		for (const [key, suffix] of Object.entries(ASSET_SUFFIXES) as Array<[
			Exclude<ReleaseAssetKey, 'checksums'>,
			string,
		]>) {
			const found = assets.find((a) => a.name?.endsWith(suffix) && a.browser_download_url);
			if (!found?.browser_download_url) {
				console.warn(`[release] Release ${tag} missing asset ${suffix}, using fallback ${FALLBACK_RELEASE_TAG}`);
				return buildReleaseForTag(FALLBACK_RELEASE_TAG);
			}
			overrides[key] = found.browser_download_url;
		}

		return buildReleaseForTag(tag, overrides);
	} catch (err) {
		const message = err instanceof Error ? err.message : String(err);
		console.warn(`[release] Failed to fetch latest release (${message}), using fallback ${FALLBACK_RELEASE_TAG}`);
		return buildReleaseForTag(FALLBACK_RELEASE_TAG);
	}
}

export function getLatestRelease(): Promise<ResolvedRelease> {
	if (!cachedReleasePromise) {
		cachedReleasePromise = fetchLatestRelease();
	}
	return cachedReleasePromise;
}
