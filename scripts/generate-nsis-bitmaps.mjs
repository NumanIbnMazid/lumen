#!/usr/bin/env node
/**
 * Regenerates Windows installer artwork (24-bit BMP):
 *   NSIS: icons/nsis/header.bmp, sidebar.bmp
 *   WiX:  icons/wix/banner.bmp, dialog.bmp
 * Run after changing brand colors: pnpm generate-installer-assets
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const outDir = path.join(__dirname, '../apps/desktop/src-tauri/icons/nsis');

function lerp(a, b, t) {
  return Math.round(a + (b - a) * t);
}

function lerpRgb(a, b, t) {
  return [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)];
}

/** 24-bit BMP, bottom-up rows, BGR pixels */
function writeBmp24(filepath, width, height, getRgb) {
  const rowSize = Math.ceil((width * 3) / 4) * 4;
  const pixelArraySize = rowSize * height;
  const fileSize = 14 + 40 + pixelArraySize;
  const buf = Buffer.alloc(fileSize);

  buf.writeUInt16LE(0x4d42, 0);
  buf.writeUInt32LE(fileSize, 2);
  buf.writeUInt32LE(0, 6);
  buf.writeUInt32LE(54, 10);

  let o = 14;
  buf.writeUInt32LE(40, o);
  o += 4;
  buf.writeInt32LE(width, o);
  o += 4;
  buf.writeInt32LE(height, o);
  o += 4;
  buf.writeUInt16LE(1, o);
  o += 2;
  buf.writeUInt16LE(24, o);
  o += 2;
  buf.writeUInt32LE(0, o);
  o += 4;
  buf.writeUInt32LE(pixelArraySize, o);
  o += 4;
  buf.writeInt32LE(2835, o);
  o += 4;
  buf.writeInt32LE(2835, o);
  o += 4;
  buf.writeUInt32LE(0, o);
  o += 4;
  buf.writeUInt32LE(0, o);
  o += 4;

  for (let y = 0; y < height; y++) {
    const fileRow = height - 1 - y;
    const rowOff = 54 + fileRow * rowSize;
    for (let x = 0; x < width; x++) {
      const [r, g, b] = getRgb(x, y);
      const p = rowOff + x * 3;
      buf[p] = b;
      buf[p + 1] = g;
      buf[p + 2] = r;
    }
    for (let pad = width * 3; pad < rowSize; pad++) {
      buf[rowOff + pad] = 0;
    }
  }

  fs.mkdirSync(path.dirname(filepath), { recursive: true });
  fs.writeFileSync(filepath, buf);
}

/* Brand gradient — indigo → violet (matches in-app Record / accent feel) */
const deepIndigo = [30, 27, 75];
const violet = [91, 33, 182];
const accent = [129, 140, 248];

// Header strip 150×57 — horizontal gradient + subtle vertical vignette
writeBmp24(path.join(outDir, 'header.bmp'), 150, 57, (x, y) => {
  const hx = x / Math.max(1, 149);
  const vy = y / 56;
  const base = lerpRgb(deepIndigo, violet, hx);
  const brighten = 1 - vy * 0.12;
  return [
    Math.min(255, Math.round(base[0] * brighten)),
    Math.min(255, Math.round(base[1] * brighten)),
    Math.min(255, Math.round(base[2] * brighten)),
  ];
});

// Sidebar 164×314 — vertical gradient with soft accent glow on left edge
writeBmp24(path.join(outDir, 'sidebar.bmp'), 164, 314, (x, y) => {
  const ty = y / 313;
  const base = lerpRgb(accent, deepIndigo, ty * ty);
  const edge = Math.exp(-x / 42);
  return lerpRgb(base, violet, edge * 0.35);
});

const wixDir = path.join(__dirname, '../apps/desktop/src-tauri/icons/wix');

// WiX MSI UI — banner 493×58 (top strip on inner pages)
writeBmp24(path.join(wixDir, 'banner.bmp'), 493, 58, (x, y) => {
  const hx = x / 492;
  const vy = y / 57;
  const base = lerpRgb(deepIndigo, violet, hx);
  const brighten = 1 - vy * 0.1;
  return [
    Math.min(255, Math.round(base[0] * brighten)),
    Math.min(255, Math.round(base[1] * brighten)),
    Math.min(255, Math.round(base[2] * brighten)),
  ];
});

// WiX welcome/finish dialog image 493×312
writeBmp24(path.join(wixDir, 'dialog.bmp'), 493, 312, (x, y) => {
  const ty = y / 311;
  const base = lerpRgb(accent, deepIndigo, ty * ty);
  const edge = Math.exp(-x / 120);
  return lerpRgb(base, violet, edge * 0.28);
});

console.log(`Wrote NSIS: ${path.join(outDir, 'header.bmp')}, sidebar.bmp`);
console.log(`Wrote WiX: ${path.join(wixDir, 'banner.bmp')}, dialog.bmp`);
