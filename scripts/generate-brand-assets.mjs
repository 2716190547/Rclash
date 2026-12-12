#!/usr/bin/env node
/**
 * Rclash Brand Asset Generator
 * Ported verbatim from /Users/apple/Downloads/rclash.html (Phase 7 · Signal Cobalt).
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');
const BRAND_DIR = path.join(ROOT, 'assets', 'brand');
const ICON_ASSETS_DIR = path.join(ROOT, 'packaging', 'macos', 'AppIcon.icon', 'Assets');

function fmt(n) {
  return Number(n.toFixed(2)).toString();
}

function buildCantileverPaths({
  gap = 20,
  R_in = 66,
  R_head = 44,
  r_dot = 34,
  r_shoulder = 20,
  beamLen = 34,
  r_outer = 26.4,
  f_tip = 9.4,
  f_bridge = 10.75,
  r_foot = 32,
  overshootTarget = 2,
} = {}) {
  const R_out = R_in + gap;
  const R_bay = r_dot + gap;
  const x_shoulder_end = R_out + r_shoulder;
  const cx_right_raw = x_shoulder_end + beamLen;
  const y_mid_raw = 2 * R_head;
  const cy_dot_raw = y_mid_raw + R_bay;

  const drop_foot = Math.max(0, (r_dot - overshootTarget) - r_foot);
  const y_foot_bottom_raw = cy_dot_raw + drop_foot + r_foot;
  const y_dot_bottom_raw = cy_dot_raw + r_dot;

  const rawWidth = Math.max(cx_right_raw + R_head, cx_right_raw + r_dot);
  const rawHeight = Math.max(y_foot_bottom_raw, y_dot_bottom_raw);

  const maxSpan = Math.max(rawWidth, rawHeight);
  const scale = maxSpan > 192 ? 192 / maxSpan : 1;

  const ox = (256 - rawWidth * scale) / 2;
  const oy_top = (250 - rawHeight * scale) / 2;

  const s = (v) => v * scale;
  const R_in_s = s(R_in);
  const R_out_s = s(R_out);
  const R_head_s = s(R_head);
  const r_dot_s = s(r_dot);
  const R_bay_s = s(R_bay);
  const r_shoulder_s = s(r_shoulder);
  const r_outer_s = s(r_outer);
  const f_tip_s = s(f_tip);
  const f_bridge_s = s(f_bridge);
  const r_foot_s = s(r_foot);
  const drop_foot_s = s(drop_foot);

  const oy0 = oy_top + r_shoulder_s;
  const cx_right = ox + s(cx_right_raw);
  const oy_mid = oy_top + 2 * R_head_s;
  const cy_dot = oy_mid + R_bay_s;
  const x_foot_right = cx_right - R_bay_s;
  const y_foot_corner_start = cy_dot + drop_foot_s;
  const y_foot_bottom = y_foot_corner_start + r_foot_s;

  const dx_f = Math.sqrt(Math.max(1, R_in_s * R_in_s - 2 * R_in_s * f_tip_s));
  const r_outer_safe = Math.min(r_outer_s, dx_f - 4);
  const t_arc_x = (dx_f * R_in_s) / (R_in_s - f_tip_s);
  const t_arc_y = (f_tip_s * R_in_s) / (R_in_s - f_tip_s);

  const barrier = [
    `M ${fmt(ox)} ${fmt(oy0 + r_outer_safe)}`,
    `A ${fmt(r_outer_safe)} ${fmt(r_outer_safe)} 0 0 1 ${fmt(ox + r_outer_safe)} ${fmt(oy0)}`,
    `L ${fmt(ox + dx_f)} ${fmt(oy0)}`,
    `A ${fmt(f_tip_s)} ${fmt(f_tip_s)} 0 0 1 ${fmt(ox + t_arc_x)} ${fmt(oy0 + t_arc_y)}`,
    `A ${fmt(R_in_s)} ${fmt(R_in_s)} 0 0 1 ${fmt(ox + t_arc_y)} ${fmt(oy0 + t_arc_x)}`,
    `A ${fmt(f_tip_s)} ${fmt(f_tip_s)} 0 0 1 ${fmt(ox)} ${fmt(oy0 + dx_f)}`,
    'Z',
  ].join(' ');

  const dy_f2 = Math.sqrt(R_out_s * R_out_s + 2 * R_out_s * f_bridge_s);
  const y_entry_start = Math.min(oy0 + dy_f2, y_foot_corner_start - 1);
  const b_arc_x = (f_bridge_s * R_out_s) / (R_out_s + f_bridge_s);
  const b_arc_y = (dy_f2 * R_out_s) / (R_out_s + f_bridge_s);

  const cmds = [
    `M ${fmt(ox)} ${fmt(y_entry_start)}`,
    `A ${fmt(f_bridge_s)} ${fmt(f_bridge_s)} 0 0 1 ${fmt(ox + b_arc_x)} ${fmt(oy0 + b_arc_y)}`,
    `A ${fmt(R_out_s)} ${fmt(R_out_s)} 0 0 0 ${fmt(ox + R_out_s)} ${fmt(oy0)}`,
    `A ${fmt(r_shoulder_s)} ${fmt(r_shoulder_s)} 0 0 1 ${fmt(ox + R_out_s + r_shoulder_s)} ${fmt(oy_top)}`,
    `L ${fmt(cx_right)} ${fmt(oy_top)}`,
    `A ${fmt(R_head_s)} ${fmt(R_head_s)} 0 0 1 ${fmt(cx_right)} ${fmt(oy_mid)}`,
    `A ${fmt(R_bay_s)} ${fmt(R_bay_s)} 0 0 0 ${fmt(x_foot_right)} ${fmt(cy_dot)}`,
  ];
  if (drop_foot_s > 0.05) cmds.push(`L ${fmt(x_foot_right)} ${fmt(y_foot_corner_start)}`);
  cmds.push(`A ${fmt(r_foot_s)} ${fmt(r_foot_s)} 0 0 1 ${fmt(x_foot_right - r_foot_s)} ${fmt(y_foot_bottom)}`);
  if (x_foot_right - r_foot_s > ox + r_foot_s + 0.05) {
    cmds.push(`L ${fmt(ox + r_foot_s)} ${fmt(y_foot_bottom)}`);
  }
  cmds.push(`A ${fmt(r_foot_s)} ${fmt(r_foot_s)} 0 0 1 ${fmt(ox)} ${fmt(y_foot_corner_start)}`, 'Z');
  const bridge = cmds.join(' ');

  const node = [
    `M ${fmt(cx_right + r_dot_s)} ${fmt(cy_dot)}`,
    `A ${fmt(r_dot_s)} ${fmt(r_dot_s)} 0 1 0 ${fmt(cx_right - r_dot_s)} ${fmt(cy_dot)}`,
    `A ${fmt(r_dot_s)} ${fmt(r_dot_s)} 0 1 0 ${fmt(cx_right + r_dot_s)} ${fmt(cy_dot)}`,
    'Z',
  ].join(' ');

  return {
    paths: [
      { d: barrier, role: 'primary' },
      { d: bridge, role: 'accent' },
      { d: node, role: 'primary' },
    ],
  };
}

const SYMBOL_MASTER = buildCantileverPaths({
  gap: 20,
  R_in: 66,
  R_head: 44,
  r_dot: 34,
  r_shoulder: 20,
  beamLen: 34,
  r_outer: 26.4,
  f_tip: 9.4,
  f_bridge: 10.75,
  r_foot: 32,
  overshootTarget: 2,
});

const SYMBOL_SMALL = buildCantileverPaths({
  gap: 23,
  R_in: 64,
  R_head: 44,
  r_dot: 34,
  r_shoulder: 19,
  beamLen: 36,
  r_outer: 22,
  f_tip: 7.5,
  f_bridge: 8.5,
  r_foot: 31,
  overshootTarget: 2,
});

const WORDMARK_PATHS = [
  {
    letter: 'R',
    role: 'lead',
    evenOdd: true,
    d: 'M 0 72 L 42 72 A 33 33 0 0 1 52.8 136.2 L 77 184 L 54.5 184 L 32.5 138 L 20 138 L 20 184 L 0 184 Z M 20 89.5 L 42 89.5 A 15.5 15.5 0 0 1 42 120.5 L 20 120.5 Z',
  },
  {
    letter: 'c',
    role: 'body',
    d: 'M 157.5 114.6 A 40 44.5 0 1 0 157.5 169.4 L 143.3 159.6 A 22 28.5 0 1 1 143.3 124.4 Z',
  },
  {
    letter: 'l',
    role: 'body',
    d: 'M 173 68 L 191 68 L 191 184 L 173 184 Z',
  },
  {
    letter: 'a',
    role: 'body',
    evenOdd: true,
    d: 'M 267 100 L 285 100 L 285 184 L 267 184 L 267 179.5 A 39 44.5 0 1 1 267 104.5 Z M 267 142 A 21 28.5 0 1 0 225 142 A 21 28.5 0 1 0 267 142 Z',
  },
  {
    letter: 's',
    role: 'body',
    d: 'M 361.5 115.5 C 356 103.5, 346 97.5, 332 97.5 C 314 97.5, 302 107.5, 302 122.5 C 302 137.5, 314 144.5, 329 148.5 C 341 151.5, 348 154.5, 348 161.5 C 348 167.5, 342 171, 333 171 C 324 171, 318.5 167.5, 315.5 160.5 L 300 165.5 C 304.5 179.5, 316.5 186.5, 333 186.5 C 353 186.5, 366 176, 366 160.5 C 366 144.5, 353 137.5, 337 133.5 C 325 130.5, 320 128, 320 122 C 320 116.5, 325 113, 332 113 C 340 113, 344.5 115.5, 347 120.5 Z',
  },
  {
    letter: 'h',
    role: 'body',
    d: 'M 382 68 L 400 68 L 400 112 C 405.5 102.5, 414.5 97.5, 425.5 97.5 C 443.5 97.5, 454 110.5, 454 131 L 454 184 L 436 184 L 436 134 C 436 121.5, 429 114, 419 114 C 408 114, 400 122, 400 135 L 400 184 L 382 184 Z',
  },
];

// Default theme from rclash.html: cobalt (信号蓝 · Signal Cobalt)
const th = {
  primary: '#0F172A',
  accent: '#2563EB',
  darkBg: '#0B101B',
  darkPrimary: '#F8FAFC',
  darkAccent: '#3B82F6',
  brandTileBg: '#1D4ED8',
  brandTilePrimary: '#FFFFFF',
  brandTileAccent: '#93C5FD',
  wordLeadLight: '#0F172A',
  wordBodyLight: '#334155',
  wordLeadDark: '#FFFFFF',
  wordBodyDark: '#CBD5E1',
};

function renderSymbolPaths(sourceObj, primaryFill, accentFill) {
  return sourceObj.paths
    .map((item) => {
      const c = item.role === 'accent' ? accentFill : primaryFill;
      return `    <path d="${item.d}" fill="${c}" />`;
    })
    .join('\n');
}

function renderWordmarkPaths(leadFill, bodyFill) {
  return WORDMARK_PATHS.map((item) => {
    const c = item.role === 'lead' ? leadFill : bodyFill;
    const rule = item.evenOdd ? ' fill-rule="evenodd" clip-rule="evenodd"' : '';
    return `    <path d="${item.d}" fill="${c}"${rule} />`;
  }).join('\n');
}

const makeSymbol = ({
  title,
  source = SYMBOL_MASTER,
  primary = th.primary,
  accent = th.accent,
  tileBg = null,
  tileRadius = 58,
  reversedThin = false,
}) => {
  const transforms = [];
  if (reversedThin) {
    transforms.push('translate(128, 125) scale(0.965) translate(-128, -125)');
  }
  const gAttr = transforms.length ? ` transform="${transforms.join(' ')}"` : '';
  const bg = tileBg ? `  <rect width="256" height="256" rx="${tileRadius}" fill="${tileBg}" />\n` : '';
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 256 256" fill="none">
  <title>${title}</title>
${bg}  <g${gAttr}>
${renderSymbolPaths(source, primary, accent)}
  </g>
</svg>
`;
};

const makeHorizontalLockup = ({ title, primary, accent, lead, body, reversedThin = false }) => {
  const symTf = reversedThin
    ? 'translate(10, 4) translate(128, 125) scale(0.965) translate(-128, -125)'
    : 'translate(10, 4)';
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 740 256" fill="none">
  <title>${title}</title>
  <g transform="${symTf}">
${renderSymbolPaths(SYMBOL_MASTER, primary, accent)}
  </g>
  <g transform="translate(262, 0)">
${renderWordmarkPaths(lead, body)}
  </g>
</svg>
`;
};

const makeStackedLockup = ({ title, primary, accent, lead, body }) => {
  const symTf = 'translate(32, 0) translate(128, 125) scale(0.89) translate(-128, -125)';
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 340" fill="none">
  <title>${title}</title>
  <g transform="${symTf}">
${renderSymbolPaths(SYMBOL_MASTER, primary, accent)}
  </g>
  <g transform="translate(33, 210) scale(0.56)">
${renderWordmarkPaths(lead, body)}
  </g>
</svg>
`;
};

const makeWordmark = ({ title, lead, body }) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 480 140" fill="none">
  <title>${title}</title>
  <g transform="translate(13, -58)">
${renderWordmarkPaths(lead, body)}
  </g>
</svg>
`;

fs.mkdirSync(BRAND_DIR, { recursive: true });
fs.mkdirSync(ICON_ASSETS_DIR, { recursive: true });

const brandFiles = {
  'rclash-symbol-color.svg': makeSymbol({ title: 'Rclash Primary Symbol' }),
  'rclash-symbol-dark-color.svg': makeSymbol({
    title: 'Rclash Dark Mode Symbol',
    primary: th.darkPrimary,
    accent: th.darkAccent,
    reversedThin: true,
  }),
  'rclash-symbol-black.svg': makeSymbol({
    title: 'Rclash Symbol Black',
    primary: '#111318',
    accent: '#111318',
  }),
  'rclash-symbol-white-reversed.svg': makeSymbol({
    title: 'Rclash Symbol Reversed White',
    primary: '#FFFFFF',
    accent: '#FFFFFF',
    reversedThin: true,
  }),
  'rclash-lockup-horizontal.svg': makeHorizontalLockup({
    title: 'Rclash Horizontal Lockup',
    primary: th.primary,
    accent: th.accent,
    lead: th.wordLeadLight,
    body: th.wordBodyLight,
  }),
  'rclash-lockup-horizontal-dark.svg': makeHorizontalLockup({
    title: 'Rclash Horizontal Lockup Dark',
    primary: th.darkPrimary,
    accent: th.darkAccent,
    lead: th.wordLeadDark,
    body: th.wordBodyDark,
    reversedThin: true,
  }),
  'rclash-lockup-stacked.svg': makeStackedLockup({
    title: 'Rclash Stacked Lockup',
    primary: th.primary,
    accent: th.accent,
    lead: th.wordLeadLight,
    body: th.wordBodyLight,
  }),
  'rclash-wordmark-pure-path.svg': makeWordmark({
    title: 'Rclash Pure-Path Wordmark',
    lead: th.wordLeadLight,
    body: th.wordBodyLight,
  }),
  'rclash-app-icon-dark.svg': makeSymbol({
    title: 'Rclash App Icon Dark',
    primary: th.darkPrimary,
    accent: th.darkAccent,
    tileBg: th.darkBg,
    reversedThin: true,
  }),
  'rclash-app-icon-light.svg': makeSymbol({
    title: 'Rclash App Icon Light',
    primary: th.primary,
    accent: th.accent,
    tileBg: '#FFFFFF',
  }),
  'rclash-favicon-small-16px.svg': makeSymbol({
    title: 'Rclash Favicon Small Companion',
    source: SYMBOL_SMALL,
    primary: th.primary,
    accent: th.accent,
  }),
  'rclash-tray-template.svg': makeSymbol({
    title: 'Rclash Menu Bar Tray Template',
    source: SYMBOL_SMALL,
    primary: 'currentColor',
    accent: 'currentColor',
    reversedThin: true,
  }),
  // Explicit #000000 variant for native macOS NSImage SVG->PNG rasterization
  'rclash-tray-template-black.svg': makeSymbol({
    title: 'Rclash Menu Bar Tray Template (Black)',
    source: SYMBOL_SMALL,
    primary: '#000000',
    accent: '#000000',
    reversedThin: true,
  }),
};

for (const [name, content] of Object.entries(brandFiles)) {
  fs.writeFileSync(path.join(BRAND_DIR, name), content, 'utf8');
}

// Icon Composer 1024x1024 aligned vector layers
const [barrierPath, bridgePath, nodePath] = SYMBOL_MASTER.paths;

const layerPrimarySvg = `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 256 256" fill="none">
  <title>Rclash Barrier &amp; Node Layer</title>
  <g transform="translate(128, 125) scale(0.965) translate(-128, -125)">
    <path d="${barrierPath.d}" fill="${th.darkPrimary}" />
    <path d="${nodePath.d}" fill="${th.darkPrimary}" />
  </g>
</svg>
`;

const layerBridgeSvg = `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 256 256" fill="none">
  <title>Rclash Cantilever Bridge Layer</title>
  <g transform="translate(128, 125) scale(0.965) translate(-128, -125)">
    <path d="${bridgePath.d}" fill="${th.darkAccent}" />
  </g>
</svg>
`;

fs.writeFileSync(path.join(ICON_ASSETS_DIR, 'layer-primary.svg'), layerPrimarySvg, 'utf8');
fs.writeFileSync(path.join(ICON_ASSETS_DIR, 'layer-bridge.svg'), layerBridgeSvg, 'utf8');

console.log(`Generated ${Object.keys(brandFiles).length} brand SVGs in ${BRAND_DIR}`);
console.log(`Generated 2 Icon Composer layer SVGs in ${ICON_ASSETS_DIR}`);
