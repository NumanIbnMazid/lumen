// Decrypt a Lumen recording (.wav.enc) in memory. Layout matches
// apps/desktop/src-tauri/src/crypto/mod.rs and scripts/decrypt-recording.mjs:
//   [12-byte nonce][ciphertext + 16-byte AES-256-GCM auth tag]
import { createDecipheriv } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { resolve } from 'node:path';

const NONCE_LEN = 12;
const TAG_LEN = 16;

export function defaultKeyPath() {
  return resolve(homedir(), '.lumen', 'dev.key');
}

export function loadKey(keyPath = defaultKeyPath()) {
  if (!existsSync(keyPath)) {
    throw new Error(`recording key not found at ${keyPath} (created on first record in the app)`);
  }
  const key = readFileSync(keyPath);
  if (key.length !== 32) throw new Error(`key length ${key.length}, expected 32 bytes`);
  return key;
}

/** Decrypt an .enc blob buffer → plaintext Buffer. Throws on auth-tag failure. */
export function decryptBlob(blob, key) {
  if (blob.length < NONCE_LEN + TAG_LEN) throw new Error('ciphertext too short');
  const nonce = blob.subarray(0, NONCE_LEN);
  const ciphertext = blob.subarray(NONCE_LEN, blob.length - TAG_LEN);
  const tag = blob.subarray(blob.length - TAG_LEN);
  const decipher = createDecipheriv('aes-256-gcm', key, nonce);
  decipher.setAuthTag(tag);
  return Buffer.concat([decipher.update(ciphertext), decipher.final()]);
}

/** Decrypt a file path → plaintext Buffer. */
export function decryptFile(encPath, key = loadKey()) {
  return decryptBlob(readFileSync(encPath), key);
}
