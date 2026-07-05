import type { EntitlementSnapshot, PlanFeatureFlags } from '@lumen/shared-contracts';
import { secondsToMinutes } from './credits.js';

/**
 * Server-authoritative enforcement decisions. The desktop runs the SAME checks
 * for fast/offline UX, but the server's answer is final. Decisions are
 * three-level so the UI can warn before it blocks.
 */
export type EnforcementLevel = 'ok' | 'warn' | 'blocked';

export interface EnforcementDecision {
  allow: boolean;
  level: EnforcementLevel;
  /** Stable machine-readable reason for telemetry + UI copy mapping. */
  reason:
    | 'ok'
    | 'near_minutes_cap'
    | 'minutes_exhausted'
    | 'near_credit_cap'
    | 'credits_exhausted'
    | 'subscription_inactive'
    | 'concurrency_limit'
    | 'feature_not_in_plan'
    | 'snapshot_expired';
}

const ok: EnforcementDecision = { allow: true, level: 'ok', reason: 'ok' };
/** Warn when this fraction of an allowance has been consumed. */
export const WARN_FRACTION = 0.85;

function isBillable(status: EntitlementSnapshot['status']): boolean {
  return status === 'active' || status === 'trialing';
}

/** A cached snapshot is only trustworthy until its offline grace `expiresAt`. */
export function isSnapshotUsable(snapshot: EntitlementSnapshot, nowMs: number): boolean {
  return nowMs <= snapshot.expiresAt;
}

/** May the tenant open a NEW live transcription session right now? */
export function canStartLiveSession(
  snapshot: EntitlementSnapshot,
  activeSessions: number,
  nowMs: number
): EnforcementDecision {
  if (!isSnapshotUsable(snapshot, nowMs))
    return { allow: false, level: 'blocked', reason: 'snapshot_expired' };
  if (!isBillable(snapshot.status))
    return { allow: false, level: 'blocked', reason: 'subscription_inactive' };
  if (snapshot.minutesRemaining <= 0)
    return { allow: false, level: 'blocked', reason: 'minutes_exhausted' };
  if (activeSessions >= snapshot.concurrencyLimit)
    return { allow: false, level: 'blocked', reason: 'concurrency_limit' };
  if (snapshot.minutesRemaining <= snapshot.includedMinutes * (1 - WARN_FRACTION))
    return { allow: true, level: 'warn', reason: 'near_minutes_cap' };
  return ok;
}

/** May an already-open live session continue after `elapsedBillableSeconds`? */
export function canContinueLiveSession(
  snapshot: EntitlementSnapshot,
  elapsedBillableSeconds: number,
  nowMs: number
): EnforcementDecision {
  if (!isSnapshotUsable(snapshot, nowMs))
    return { allow: false, level: 'blocked', reason: 'snapshot_expired' };
  if (!isBillable(snapshot.status))
    return { allow: false, level: 'blocked', reason: 'subscription_inactive' };
  const consumedMinutes = secondsToMinutes(elapsedBillableSeconds);
  const remainingAfter = snapshot.minutesRemaining - consumedMinutes;
  if (remainingAfter <= 0) return { allow: false, level: 'blocked', reason: 'minutes_exhausted' };
  if (remainingAfter <= snapshot.includedMinutes * (1 - WARN_FRACTION))
    return { allow: true, level: 'warn', reason: 'near_minutes_cap' };
  return ok;
}

/** May the tenant spend `creditsNeeded` AI credits (chat / recap regen)? */
export function canConsumeAiCredits(
  snapshot: EntitlementSnapshot,
  creditsNeeded: number,
  nowMs: number
): EnforcementDecision {
  if (!isSnapshotUsable(snapshot, nowMs))
    return { allow: false, level: 'blocked', reason: 'snapshot_expired' };
  if (!isBillable(snapshot.status))
    return { allow: false, level: 'blocked', reason: 'subscription_inactive' };
  if (snapshot.aiCreditsRemaining < creditsNeeded)
    return { allow: false, level: 'blocked', reason: 'credits_exhausted' };
  if (snapshot.aiCreditsRemaining - creditsNeeded <= snapshot.aiCredits * (1 - WARN_FRACTION))
    return { allow: true, level: 'warn', reason: 'near_credit_cap' };
  return ok;
}

/** Is a plan feature available to this tenant? */
export function checkFeature(
  snapshot: EntitlementSnapshot,
  feature: keyof PlanFeatureFlags
): EnforcementDecision {
  return snapshot.features[feature]
    ? ok
    : { allow: false, level: 'blocked', reason: 'feature_not_in_plan' };
}

/** Combine gates: first blocked wins, else first warn, else ok. */
function worst(...decisions: EnforcementDecision[]): EnforcementDecision {
  return (
    decisions.find((d) => d.level === 'blocked') ?? decisions.find((d) => d.level === 'warn') ?? ok
  );
}

export interface PaidPathStatusOptions {
  activeSessions: number;
  nowMs: number;
}

export interface PaidPathCapabilityStatus {
  key: 'capture' | 'transcript.batch' | 'transcript.ai' | 'correction.sync';
  label: string;
  enabled: boolean;
  level: EnforcementLevel;
  reason: EnforcementDecision['reason'];
}

/**
 * Compose the real enforcement gates into a per-capability readiness view of the
 * ONE paid path. Reuses canStartLiveSession / canConsumeAiCredits / checkFeature
 * so the diagnostic can never drift from what the endpoints actually enforce.
 * `canConsumeAiCredits(snapshot, 0, now)` is an "is the account live" probe
 * (checks snapshot-usable + billable without requiring any credits).
 */
export function paidPathCapabilities(
  snapshot: EntitlementSnapshot,
  opts: PaidPathStatusOptions
): PaidPathCapabilityStatus[] {
  const accountLive = canConsumeAiCredits(snapshot, 0, opts.nowMs);
  const rows: Array<{
    key: PaidPathCapabilityStatus['key'];
    label: string;
    d: EnforcementDecision;
  }> = [
    {
      key: 'capture',
      label: 'Live capture & transcription',
      d: canStartLiveSession(snapshot, opts.activeSessions, opts.nowMs),
    },
    {
      key: 'transcript.batch',
      label: 'High-accuracy batch re-transcription',
      d: worst(
        checkFeature(snapshot, 'batchReprocess'),
        canConsumeAiCredits(snapshot, 1, opts.nowMs)
      ),
    },
    {
      key: 'transcript.ai',
      label: 'AI recap & chat',
      d: worst(checkFeature(snapshot, 'aiAssistant'), canConsumeAiCredits(snapshot, 1, opts.nowMs)),
    },
    {
      key: 'correction.sync',
      label: 'Speaker corrections cloud sync',
      d: worst(checkFeature(snapshot, 'cloudSync'), accountLive),
    },
  ];
  return rows.map(({ key, label, d }) => ({
    key,
    label,
    enabled: d.allow,
    level: d.level,
    reason: d.reason,
  }));
}
