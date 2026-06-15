import { describe, expect, it } from 'vitest';
import { buildAuthVerifier } from './verifier.js';

describe('buildAuthVerifier', () => {
  it('accepts tok-admin via static map when Supabase JWKS is also configured', async () => {
    const verifier = buildAuthVerifier('https://example.com/.well-known/jwks.json', null);
    const user = await verifier.verify('tok-admin');
    expect(user).toEqual({ userId: 'admin_user', isAdmin: true });
  });

  it('rejects unknown opaque tokens', async () => {
    const verifier = buildAuthVerifier(null, null);
    expect(await verifier.verify('not-a-real-token')).toBeNull();
  });
});
