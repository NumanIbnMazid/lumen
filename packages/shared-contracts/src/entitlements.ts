import { z } from 'zod';
import { EffectiveManagedConfig } from './config.js';
import { PlanFeatureFlags } from './plans.js';
import { Count, EpochMs } from './primitives.js';
import { SubscriptionStatus } from './subscription.js';

/**
 * The authoritative, server-computed entitlement the desktop caches. It is
 * delivered inside a {@link SignedEnvelope} so a user editing local files
 * cannot grant themselves quota: the client verifies the signature first.
 */
export const EntitlementSnapshot = z.object({
  userId: z.string().min(1),
  planSlug: z.string().min(1),
  planRevisionId: z.string().min(1),
  status: SubscriptionStatus,
  includedMinutes: Count,
  minutesUsed: Count,
  minutesRemaining: Count,
  aiCredits: Count,
  aiCreditsUsed: Count,
  aiCreditsRemaining: Count,
  concurrencyLimit: z.number().int().positive(),
  features: PlanFeatureFlags,
  /** End of the current paid/trial period. */
  periodEnd: EpochMs,
  issuedAt: EpochMs,
  /** Offline grace cutoff: client must refuse cloud spend after this. */
  expiresAt: EpochMs,
});
export type EntitlementSnapshot = z.infer<typeof EntitlementSnapshot>;

/**
 * Generic detached-signature envelope. `payload` is the canonical JSON object
 * that was signed; `signature` is base64; `alg`/`keyId` allow rotation.
 */
export function signedEnvelope<T extends z.ZodTypeAny>(payload: T) {
  return z.object({
    payload,
    signature: z.string().min(1),
    alg: z.literal('ed25519'),
    keyId: z.string().min(1),
  });
}

export const SignedEntitlement = signedEnvelope(EntitlementSnapshot);
export type SignedEntitlement = z.infer<typeof SignedEntitlement>;

export const SignedConfig = signedEnvelope(EffectiveManagedConfig);
export type SignedConfig = z.infer<typeof SignedConfig>;
