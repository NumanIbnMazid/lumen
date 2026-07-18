import { afterEach, describe, expect, it } from 'vitest';
import { DEV_LIVE_TEST_TOKEN, buildAuthVerifier } from './verifier.js';

describe('buildAuthVerifier', () => {
  const originalNodeEnv = process.env.NODE_ENV;
  const originalAllowDevAuth = process.env.LUMEN_ALLOW_DEV_AUTH;
  const originalLiveTestUserId = process.env.LUMEN_DEV_LIVE_TEST_USER_ID;

  afterEach(() => {
    if (originalNodeEnv === undefined) process.env.NODE_ENV = undefined;
    else process.env.NODE_ENV = originalNodeEnv;
    if (originalAllowDevAuth === undefined) process.env.LUMEN_ALLOW_DEV_AUTH = undefined;
    else process.env.LUMEN_ALLOW_DEV_AUTH = originalAllowDevAuth;
    if (originalLiveTestUserId === undefined) process.env.LUMEN_DEV_LIVE_TEST_USER_ID = undefined;
    else process.env.LUMEN_DEV_LIVE_TEST_USER_ID = originalLiveTestUserId;
  });

  it('accepts tok-admin via static map when Supabase JWKS is also configured', async () => {
    process.env.NODE_ENV = 'test';
    const verifier = buildAuthVerifier('https://example.com/.well-known/jwks.json', null);
    const user = await verifier.verify('tok-admin');
    expect(user).toEqual({ userId: 'admin_user', isAdmin: true });
  });

  it('uses a UUID-backed non-admin principal for the local live replay token', async () => {
    process.env.NODE_ENV = 'test';
    process.env.LUMEN_DEV_LIVE_TEST_USER_ID = '8f970184-3d42-4c5d-8e1a-6c5c1526e175';
    const verifier = buildAuthVerifier(null, null);
    expect(await verifier.verify(DEV_LIVE_TEST_TOKEN)).toEqual({
      userId: '8f970184-3d42-4c5d-8e1a-6c5c1526e175',
      isAdmin: false,
    });
  });

  it('does not invent a database identity when local replay user configuration is absent', async () => {
    process.env.NODE_ENV = 'test';
    process.env.LUMEN_DEV_LIVE_TEST_USER_ID = undefined;
    const verifier = buildAuthVerifier(null, null);
    expect(await verifier.verify(DEV_LIVE_TEST_TOKEN)).toBeNull();
  });

  it('rejects unknown opaque tokens', async () => {
    process.env.NODE_ENV = 'test';
    const verifier = buildAuthVerifier(null, null);
    expect(await verifier.verify('not-a-real-token')).toBeNull();
  });

  it('rejects dev admin token in production when JWKS is missing', async () => {
    process.env.NODE_ENV = 'production';
    process.env.LUMEN_ALLOW_DEV_AUTH = undefined;
    const verifier = buildAuthVerifier(null, null);
    expect(await verifier.verify('tok-admin')).toBeNull();
  });

  it('allows explicit dev auth override in production', async () => {
    process.env.NODE_ENV = 'production';
    process.env.LUMEN_ALLOW_DEV_AUTH = '1';
    const verifier = buildAuthVerifier(null, null);
    expect(await verifier.verify('tok-admin')).toEqual({ userId: 'admin_user', isAdmin: true });
  });
});
