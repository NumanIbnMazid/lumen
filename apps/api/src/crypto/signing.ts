import { Buffer } from 'node:buffer';
import {
  type KeyObject,
  createPrivateKey,
  createPublicKey,
  generateKeyPairSync,
  sign as nodeSign,
  verify as nodeVerify,
} from 'node:crypto';

/**
 * Detached Ed25519 signatures over canonical JSON. The desktop verifies the
 * signature before trusting any cached entitlement/config snapshot, so a user
 * editing local files cannot forge quota or unlock features.
 */

/** Deterministic JSON: object keys sorted recursively so signatures are stable. */
export function canonicalize(value: unknown): string {
  return JSON.stringify(sortDeep(value));
}

function sortDeep(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sortDeep);
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const key of Object.keys(value as Record<string, unknown>).sort()) {
      out[key] = sortDeep((value as Record<string, unknown>)[key]);
    }
    return out;
  }
  return value;
}

export interface SignerKeys {
  privateKey: KeyObject;
  publicKey: KeyObject;
}

export function keysFromPrivatePem(pem: string): SignerKeys {
  const privateKey = createPrivateKey(pem);
  const publicKey = createPublicKey(privateKey);
  return { privateKey, publicKey };
}

/** Generate an ephemeral Ed25519 keypair (used in dev/tests when no PEM set). */
export function generateSignerKeys(): SignerKeys {
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  return { privateKey, publicKey };
}

/** Sign a payload object, returning a base64 signature over its canonical form. */
export function signPayload(payload: unknown, privateKey: KeyObject): string {
  const data = Buffer.from(canonicalize(payload), 'utf8');
  return nodeSign(null, data, privateKey).toString('base64');
}

/** Verify a base64 signature against a payload and public key. */
export function verifyPayload(
  payload: unknown,
  signatureBase64: string,
  publicKey: KeyObject
): boolean {
  try {
    const data = Buffer.from(canonicalize(payload), 'utf8');
    return nodeVerify(null, data, publicKey, Buffer.from(signatureBase64, 'base64'));
  } catch {
    return false;
  }
}

/** Export the public key as PEM so the desktop can be shipped the verifier key. */
export function publicKeyPem(keys: SignerKeys): string {
  return keys.publicKey.export({ type: 'spki', format: 'pem' }).toString();
}
