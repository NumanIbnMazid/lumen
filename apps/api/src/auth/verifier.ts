import { type JWTPayload, createRemoteJWKSet, jwtVerify } from 'jose';

/**
 * Authenticates a bearer token to a user. The API trusts nothing else: every
 * non-webhook route runs through a verifier. Production uses Supabase JWTs
 * (verified against the project JWKS); tests use a static map.
 */
export interface AuthedUser {
  userId: string;
  isAdmin: boolean;
}

export interface AuthVerifier {
  verify(bearerToken: string): Promise<AuthedUser | null>;
}

/** Static verifier for tests/dev: maps opaque tokens to users. */
export class StaticAuthVerifier implements AuthVerifier {
  constructor(private readonly tokens: ReadonlyMap<string, AuthedUser>) {}
  async verify(bearerToken: string): Promise<AuthedUser | null> {
    return this.tokens.get(bearerToken) ?? null;
  }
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
      return { userId, isAdmin: readAdminClaim(payload) };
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
