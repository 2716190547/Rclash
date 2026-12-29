export const REPO_URL = 'https://github.com/2716190547/Rclash';
export const RELEASES_URL = `${REPO_URL}/releases`;
export const RELEASE_API_URL = 'https://api.github.com/repos/2716190547/Rclash/releases/latest';
export const FALLBACK_RELEASE_TAG = 'v0.2.8';

export const ASSET_SUFFIXES = {
	'macos-dmg': '-macos-arm64.dmg',
	'macos-zip': '-macos-arm64.zip',
	'intel-dmg': '-macos-x86_64.dmg',
	'intel-zip': '-macos-x86_64.zip',
	'win-setup': '-windows-x86_64-setup.exe',
	'win-zip': '-windows-x86_64.zip',
	'linux-tar': '-linux-x86_64.tar.gz',
	'linux-deb': '-linux-x86_64.deb',
	'arch-pkg': '-arch-x86_64.pkg.tar.zst',
	'arch-aur': '-aur.tar.gz',
	'nix-recipe': '-nixpkgs.tar.gz',
	'android-apk': '-android-arm64-v8a-test.apk',
	'ios-ipa': '-ios-arm64-unsigned.ipa',
	'ios-sim': '-ios-simulator-arm64.zip',
	'web-zip': '-web-wasm.zip',
} as const;

type PackageKey = keyof typeof ASSET_SUFFIXES;
const packageKeys = Object.keys(ASSET_SUFFIXES) as PackageKey[];
export type ReleaseAssetKey = PackageKey | 'checksums';

export interface ResolvedRelease {
	tag: string;
	tagUrl: string;
	assets: Record<ReleaseAssetKey, string>;
}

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
	const assets = {} as ResolvedRelease['assets'];
	for (const key of packageKeys) {
		assets[key] = overrides?.[key] ?? `${baseDownload}/Rclash-${tag}${ASSET_SUFFIXES[key]}`;
	}
	assets.checksums = overrides?.checksums ?? `${baseDownload}/SHA256SUMS`;
	return { tag, tagUrl: `${RELEASES_URL}/tag/${tag}`, assets };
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

		for (const key of packageKeys) {
			const suffix = ASSET_SUFFIXES[key];
			const found = assets.find((a) => a.name === `Rclash-${tag}${suffix}` && a.browser_download_url);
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
