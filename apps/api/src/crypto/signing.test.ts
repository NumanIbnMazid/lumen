import { describe, expect, it } from 'vitest';
import {
  canonicalize,
  generateSignerKeys,
  keysFromPrivatePem,
  publicKeyPem,
  signPayload,
  verifyPayload,
} from './signing.js';

describe('canonicalize', () => {
  it('orders keys deterministically regardless of insertion order', () => {
    expect(canonicalize({ b: 1, a: { d: 4, c: 3 } })).toBe(
      canonicalize({ a: { c: 3, d: 4 }, b: 1 })
    );
  });

  it('preserves array order', () => {
    expect(canonicalize([3, 1, 2])).toBe('[3,1,2]');
  });
});

describe('ed25519 sign/verify', () => {
  it('verifies a genuine signature', () => {
    const keys = generateSignerKeys();
    const payload = { userId: 'u1', minutesRemaining: 100 };
    const sig = signPayload(payload, keys.privateKey);
    expect(verifyPayload(payload, sig, keys.publicKey)).toBe(true);
  });

  it('rejects a tampered payload', () => {
    const keys = generateSignerKeys();
    const sig = signPayload({ minutesRemaining: 100 }, keys.privateKey);
    expect(verifyPayload({ minutesRemaining: 999999 }, sig, keys.publicKey)).toBe(false);
  });

  it('rejects a signature from a different key', () => {
    const a = generateSignerKeys();
    const b = generateSignerKeys();
    const sig = signPayload({ x: 1 }, a.privateKey);
    expect(verifyPayload({ x: 1 }, sig, b.publicKey)).toBe(false);
  });

  it('round-trips keys through PEM export/import', () => {
    const keys = generateSignerKeys();
    const pem = keys.privateKey.export({ type: 'pkcs8', format: 'pem' }).toString();
    const reimported = keysFromPrivatePem(pem);
    const sig = signPayload({ x: 1 }, reimported.privateKey);
    expect(verifyPayload({ x: 1 }, sig, reimported.publicKey)).toBe(true);
    expect(publicKeyPem(keys)).toContain('BEGIN PUBLIC KEY');
  });
});
