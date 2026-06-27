import { Buffer } from 'node:buffer';
import { createHmac, timingSafeEqual } from 'node:crypto';
import type { Subscription, SubscriptionStatus } from '@lumen/shared-contracts';

/**
 * Paddle Billing webhook handling. Signatures use HMAC-SHA256 over
 * `${timestamp}:${rawBody}`; the header looks like `ts=...;h1=...`. We verify
 * with a constant-time compare and reject stale timestamps to prevent replay.
 */

export interface PaddleSignatureParts {
  ts: number;
  h1: string;
}

export function parsePaddleSignature(
  header: string | null | undefined
): PaddleSignatureParts | null {
  if (!header) return null;
  let ts: number | null = null;
  let h1: string | null = null;
  for (const part of header.split(';')) {
    const [k, v] = part.split('=');
    if (k === 'ts' && v) ts = Number.parseInt(v, 10);
    if (k === 'h1' && v) h1 = v;
  }
  if (ts === null || !Number.isFinite(ts) || !h1) return null;
  return { ts, h1 };
}

export function verifyPaddleSignature(args: {
  rawBody: string;
  signatureHeader: string | null | undefined;
  secret: string;
  nowMs?: number;
  toleranceMs?: number;
}): boolean {
  const parts = parsePaddleSignature(args.signatureHeader);
  if (!parts) return false;
  const now = args.nowMs ?? Date.now();
  const tolerance = args.toleranceMs ?? 5 * 60_000;
  if (Math.abs(now - parts.ts * 1000) > tolerance) return false;

  const expected = createHmac('sha256', args.secret)
    .update(`${parts.ts}:${args.rawBody}`)
    .digest('hex');
  const a = Buffer.from(expected, 'utf8');
  const b = Buffer.from(parts.h1, 'utf8');
  if (a.length !== b.length) return false;
  return timingSafeEqual(a, b);
}

const STATUS_MAP: Record<string, SubscriptionStatus> = {
  active: 'active',
  trialing: 'trialing',
  past_due: 'past_due',
  paused: 'past_due',
  canceled: 'canceled',
};

/** Build a control-plane subscription row from Paddle subscription fields. */
export function mapPaddleSubscriptionRecord(args: {
  paddleSubscriptionId: string;
  paddleCustomerId?: string | null;
  status?: string;
  userId: string;
  planRevisionId: string;
  periodEndMs: number;
  nowMs: number;
}): Subscription {
  const status = STATUS_MAP[args.status ?? ''] ?? 'past_due';
  return {
    id: `sub_${args.paddleSubscriptionId}`,
    userId: args.userId,
    orgId: null,
    paddleSubscriptionId: args.paddleSubscriptionId,
    paddleCustomerId: args.paddleCustomerId ?? null,
    status,
    planRevisionId: args.planRevisionId,
    currentPeriodEnd: args.periodEndMs,
    createdAt: args.nowMs,
    canceledAt: status === 'canceled' ? args.nowMs : null,
  };
}

export interface PaddleEvent {
  event_id: string;
  event_type: string;
  data: {
    id: string;
    status?: string;
    customer_id?: string;
    custom_data?: { user_id?: string; plan_revision_id?: string };
    current_billing_period?: { ends_at?: string };
  };
}

/**
 * Map a Paddle subscription event to a Subscription upsert. Returns null for
 * events we don't act on. `user_id` and `plan_revision_id` are passed through
 * Paddle `custom_data` set at checkout time.
 */
export function mapPaddleEvent(event: PaddleEvent, nowMs: number): Subscription | null {
  if (!event.event_type.startsWith('subscription.')) return null;
  const userId = event.data.custom_data?.user_id;
  const planRevisionId = event.data.custom_data?.plan_revision_id;
  if (!userId || !planRevisionId) return null;

  const periodEnd = event.data.current_billing_period?.ends_at
    ? Date.parse(event.data.current_billing_period.ends_at)
    : nowMs;

  return mapPaddleSubscriptionRecord({
    paddleSubscriptionId: event.data.id,
    paddleCustomerId: event.data.customer_id ?? null,
    userId,
    planRevisionId,
    periodEndMs: Number.isFinite(periodEnd) ? periodEnd : nowMs,
    nowMs,
    ...(event.data.status ? { status: event.data.status } : {}),
  });
}
