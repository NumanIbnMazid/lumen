import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  clearCheckoutPending,
  readCheckoutAuth,
  readPendingTxn,
  stashCheckoutAuth,
  stashPendingTxn,
} from './checkout-pending.js';

// A faithful in-memory sessionStorage stub. Backing the module against a stub
// (rather than a real DOM one) lets us also exercise the private-mode branch
// where every storage call throws — the module must degrade to no-op / null so
// a blocked-storage browser can't crash the checkout-resume flow.
function installStorage(opts: { throwing?: boolean } = {}) {
  const map = new Map<string, string>();
  const store = {
    getItem: (k: string) => (opts.throwing ? raise() : (map.get(k) ?? null)),
    setItem: (k: string, v: string) => (opts.throwing ? raise() : void map.set(k, v)),
    removeItem: (k: string) => (opts.throwing ? raise() : void map.delete(k)),
  };
  vi.stubGlobal('sessionStorage', store);
  return map;
}
function raise(): never {
  throw new DOMException('storage blocked', 'SecurityError');
}

describe('checkout-pending (landing, LUM-0042 coverage)', () => {
  beforeEach(() => installStorage());
  afterEach(() => vi.unstubAllGlobals());

  it('round-trips the checkout auth snapshot', () => {
    stashCheckoutAuth({ accessToken: 'tok_1', userId: 'u1' });
    expect(readCheckoutAuth()).toEqual({ accessToken: 'tok_1', userId: 'u1' });
  });

  it('rejects an auth snapshot missing accessToken or userId', () => {
    sessionStorage.setItem('lumen_pending_checkout_auth', JSON.stringify({ userId: 'u1' }));
    expect(readCheckoutAuth()).toBeNull();
    sessionStorage.setItem('lumen_pending_checkout_auth', JSON.stringify({ accessToken: 't' }));
    expect(readCheckoutAuth()).toBeNull();
  });

  it('returns null for a malformed auth blob rather than throwing', () => {
    sessionStorage.setItem('lumen_pending_checkout_auth', '{not json');
    expect(readCheckoutAuth()).toBeNull();
  });

  it('round-trips the pending transaction id', () => {
    expect(readPendingTxn()).toBeNull();
    stashPendingTxn('txn_42');
    expect(readPendingTxn()).toBe('txn_42');
  });

  it('clearCheckoutPending drops both the txn and the auth snapshot', () => {
    stashPendingTxn('txn_42');
    stashCheckoutAuth({ accessToken: 'tok_1', userId: 'u1' });
    clearCheckoutPending();
    expect(readPendingTxn()).toBeNull();
    expect(readCheckoutAuth()).toBeNull();
  });

  it('degrades to no-op / null when storage is blocked (private mode)', () => {
    installStorage({ throwing: true });
    // None of these may throw, even though every storage call does.
    expect(() => stashPendingTxn('txn_42')).not.toThrow();
    expect(() => stashCheckoutAuth({ accessToken: 't', userId: 'u' })).not.toThrow();
    expect(readPendingTxn()).toBeNull();
    expect(readCheckoutAuth()).toBeNull();
    expect(() => clearCheckoutPending()).not.toThrow();
  });
});
