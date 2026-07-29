#!/usr/bin/env node
/**
 * Decrypt a Lumen recording (.wav.enc) so you can play it outside the app.
 *
 * Usage:
 *   node scripts/decrypt-recording.mjs ~/.lumen/recordings/<meeting>/<file>.wav.enc
 *
 * Output: <file>.wav next to the encrypted file. Open it with any audio player.
 *
 * Uses Node's built-in `crypto` module (Node 20+) — no extra dependencies.
 *
 * The encryption layout matches `apps/desktop/src-tauri/src/crypto.rs`:
 *   [12 bytes nonce][N bytes ciphertext + 16-byte GCM auth tag]
 */

import { createDecipheriv } from 'node:crypto';
import { chmodSync, existsSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir, platform } from 'node:os';
import { extname, resolve } from 'node:path';

const NONCE_LEN = 12;
const TAG_LEN = 16;

function main() {
  const args = process.argv.slice(2);
  if (args.length !== 1) {
    process.stderr.write('usage: node scripts/decrypt-recording.mjs <path/to/file.wav.enc>\n');
    process.exit(1);
  }

  const encPath = resolve(args[0].replace(/^~/, homedir()));
  if (!existsSync(encPath)) {
    process.stderr.write(`error: file not found: ${encPath}\n`);
    process.exit(1);
  }

  const keyPath = resolve(homedir(), '.lumen', 'dev.key');
  if (!existsSync(keyPath)) {
    process.stderr.write(`error: key not found at ${keyPath}\n`);
    process.stderr.write('(the key is created the first time you record in the app)\n');
    process.exit(1);
  }

  const key = readFileSync(keyPath);
  if (key.length !== 32) {
    process.stderr.write(`error: key length is ${key.length}, expected 32 bytes\n`);
    process.exit(1);
  }

  const blob = readFileSync(encPath);
  if (blob.length < NONCE_LEN + TAG_LEN) {
    process.stderr.write('error: ciphertext too short\n');
    process.exit(1);
  }

  const nonce = blob.subarray(0, NONCE_LEN);
  const ciphertext = blob.subarray(NONCE_LEN, blob.length - TAG_LEN);
  const tag = blob.subarray(blob.length - TAG_LEN);

  let plaintext;
  try {
    const decipher = createDecipheriv('aes-256-gcm', key, nonce);
    decipher.setAuthTag(tag);
    plaintext = Buffer.concat([decipher.update(ciphertext), decipher.final()]);
  } catch (e) {
    process.stderr.write(
      `error: decryption failed: ${e instanceof Error ? e.message : String(e)}\n`
    );
    process.exit(1);
  }

  // Strip `.enc` → `.wav` (matching the original suffix logic).
  let outPath = encPath;
  if (extname(outPath) === '.enc') outPath = outPath.slice(0, -4);
  if (extname(outPath) !== '.wav') outPath = `${outPath}.wav`;

  // LUM-0148. This writes a full plaintext copy of somebody's meeting to disk
  // and leaves it there forever. `writeFileSync` without `mode` uses the
  // process umask — 0644 on a stock macOS account — so the copy was
  // world-readable while every other artifact in the directory is 0600.
  //
  // `mode` is passed to open(2), so a newly created file is never briefly
  // readable; the explicit chmod only covers re-running over an existing file,
  // whose mode open(2) leaves alone.
  writeFileSync(outPath, plaintext, { mode: 0o600 });
  chmodSync(outPath, 0o600);

  process.stdout.write(`decrypted → ${outPath}\n`);
  process.stdout.write(`  size: ${plaintext.length.toLocaleString()} bytes\n`);
  const opener = platform() === 'darwin' ? 'open' : 'xdg-open';
  process.stdout.write(`  open: ${opener} '${outPath}'\n`);
  process.stderr.write(
    `\nnote: that is an unencrypted copy of the meeting, written at 0600 and\n      NOT cleaned up automatically. Delete it when you are done:\n      rm '${outPath}'\n`
  );
}

main();
