import { type JWTPayload, createRemoteJWKSet, jwtVerify } from 'jose';

/**
 * Authenticates a bearer token to a user. The API trusts nothing else: every
 * non-webhook route runs through a verifier. Production uses Supabase JWTs
 * (verified against the project JWKS); tests use a static map.
 */
export interface AuthedUser {
  userId: string;
  isAdmin: boolean;
  email?: string | null;
}

export interface AuthVerifier {
  verify(bearerToken: string): Promise<AuthedUser | null>;
}

/** Non-admin token used only by a configured local live-replay harness. */
export const DEV_LIVE_TEST_TOKEN = 'tok-live-test';

function configuredDevLiveTestUserId(): string | null {
  const userId = process.env.LUMEN_DEV_LIVE_TEST_USER_ID?.trim();
  // Local Postgres mirrors Supabase's UUID foreign keys. Never map the replay
  // token to a made-up id: doing so turns a normal trial/session failure into a
  // misleading runtime 500 instead of leaving the harness explicitly unready.
  return userId &&
    /^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i.test(userId)
    ? userId
    : null;
}

/** Static verifier for tests/dev: maps opaque tokens to users. */
export class StaticAuthVerifier implements AuthVerifier {
  constructor(private readonly tokens: ReadonlyMap<string, AuthedUser>) {}
  async verify(bearerToken: string): Promise<AuthedUser | null> {
    return this.tokens.get(bearerToken) ?? null;
  }
}

/** Fail-closed verifier used when production auth is misconfigured. */
export class RejectAllAuthVerifier implements AuthVerifier {
  async verify(_bearerToken: string): Promise<AuthedUser | null> {
    return null;
  }
}

/** Try verifiers in order — used so local dev tokens work alongside Supabase JWTs. */
export class CompositeAuthVerifier implements AuthVerifier {
  constructor(private readonly chain: readonly AuthVerifier[]) {}
  async verify(bearerToken: string): Promise<AuthedUser | null> {
    for (const verifier of this.chain) {
      const user = await verifier.verify(bearerToken);
      if (user) return user;
    }
    return null;
  }
}

/** Opaque bearer tokens for local dev + Vitest (dashboard admin, sample users). */
export function devStaticAuthTokens(): Map<string, AuthedUser> {
  const adminToken = process.env.LUMEN_DEV_ADMIN_TOKEN?.trim() || 'tok-admin';
  const tokens = new Map([
    [adminToken, { userId: 'admin_user', isAdmin: true }],
    ['tok-pro', { userId: 'pro_user', isAdmin: false }],
    ['tok-free', { userId: 'free_user', isAdmin: false }],
  ]);
  const liveTestUserId = configuredDevLiveTestUserId();
  if (liveTestUserId) {
    tokens.set(DEV_LIVE_TEST_TOKEN, { userId: liveTestUserId, isAdmin: false });
  }
  return tokens;
}

export function buildAuthVerifier(
  supabaseJwksUrl: string | null,
  supabaseJwtIssuer: string | null
): AuthVerifier {
  const allowDevStatic =
    process.env.NODE_ENV !== 'production' || process.env.LUMEN_ALLOW_DEV_AUTH === '1';
  const verifiers: AuthVerifier[] = [];
  if (allowDevStatic) {
    verifiers.push(new StaticAuthVerifier(devStaticAuthTokens()));
  }
  if (supabaseJwksUrl) {
    verifiers.push(new SupabaseJwtVerifier(supabaseJwksUrl, supabaseJwtIssuer));
  }
  if (verifiers.length === 0) {
    return new RejectAllAuthVerifier();
  }
  if (verifiers.length === 1) {
    const single = verifiers.at(0);
    if (single) return single;
  }
  return new CompositeAuthVerifier(verifiers);
}

/**
 * Verifies Supabase access tokens against the project JWKS. The admin claim is
 * read from an `app_metadata.role === 'admin'` style custom claim.
 */
export class SupabaseJwtVerifier implements AuthVerifier {
  private readonly jwks: ReturnType<typeof createRemoteJWKSet>;
  constructor(
    jwksUrl: string,
    private readonly issuer: string | null
  ) {
    this.jwks = createRemoteJWKSet(new URL(jwksUrl));
  }

  async verify(bearerToken: string): Promise<AuthedUser | null> {
    try {
      const { payload } = await jwtVerify(bearerToken, this.jwks, {
        ...(this.issuer ? { issuer: this.issuer } : {}),
      });
      const userId = typeof payload.sub === 'string' ? payload.sub : null;
      if (!userId) return null;
      const email = typeof payload.email === 'string' ? payload.email : null;
      return { userId, isAdmin: readAdminClaim(payload), email };
    } catch {
      return null;
    }
  }
}

function readAdminClaim(payload: JWTPayload): boolean {
  const appMeta = payload.app_metadata;
  if (appMeta && typeof appMeta === 'object' && 'role' in appMeta) {
    return (appMeta as { role?: unknown }).role === 'admin';
  }
  return false;
}

/** Extract a bearer token from an Authorization header. */
export function bearerFromHeader(header: string | null | undefined): string | null {
  if (!header) return null;
  const match = /^Bearer\s+(.+)$/i.exec(header);
  return match?.[1] ?? null;
}
