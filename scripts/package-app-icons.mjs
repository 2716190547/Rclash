// Desktop builds consume the committed icons. Generating icons requires `sharp`
// (either installed locally or pointed to by RCLASH_WEBSITE_DIR).
import { execFileSync } from 'node:child_process';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const require = createRequire(import.meta.url);
let sharp;
try {
  sharp = require('sharp');
} catch {
  const websiteDir = process.env.RCLASH_WEBSITE_DIR;
  if (websiteDir) {
    sharp = createRequire(join(websiteDir, 'package.json'))('sharp');
  } else {
    console.error('Missing `sharp`. Install it or set RCLASH_WEBSITE_DIR to a checkout of the `website` branch.');
    process.exit(1);
  }
}
const icon = sharp(join(root, 'assets/brand/rclash-app-icon-light.svg'), { density: 288 });
const png = (size) => icon.clone().resize(size).png().toBuffer();

await writeFile(join(root, 'assets/brand/rclash-icon-512.png'), await png(512));

// ICONDIR followed by one ICONDIRENTRY for each PNG. A zero dimension encodes 256.
const sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
const images = await Promise.all(sizes.map(png));
const directory = Buffer.alloc(6 + sizes.length * 16);
directory.writeUInt16LE(1, 2);
directory.writeUInt16LE(sizes.length, 4);
let offset = directory.length;
for (const [index, image] of images.entries()) {
  const entry = 6 + index * 16;
  directory[entry] = directory[entry + 1] = sizes[index] % 256;
  directory.writeUInt16LE(1, entry + 4);
  directory.writeUInt16LE(32, entry + 6);
  directory.writeUInt32LE(image.length, entry + 8);
  directory.writeUInt32LE(offset, entry + 12);
  offset += image.length;
}
await writeFile(join(root, 'packaging/windows/rclash.ico'), Buffer.concat([directory, ...images]));

// The legacy ICNS needs its own Dock margins. Icon Composer handles these for Assets.car.
if (process.platform === 'darwin') {
  const dir = await mkdtemp(join(tmpdir(), 'rclash-'));
  try {
    const set = join(dir, 'AppIcon.iconset');
    await mkdir(set);
    for (const points of [16, 32, 128, 256, 512]) {
      for (const scale of [1, 2]) {
        const size = points * scale;
        const inset = Math.round(size * 100 / 1024);
        const name = `icon_${points}x${points}${scale === 2 ? '@2x' : ''}.png`;
        await icon.clone().resize(size - 2 * inset)
          .extend({ top: inset, bottom: inset, left: inset, right: inset, background: '#0000' })
          .png().toFile(join(set, name));
      }
    }
    execFileSync('iconutil', ['-c', 'icns', '-o', join(root, 'packaging/macos/AppIcon.icns'), set]);
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}
