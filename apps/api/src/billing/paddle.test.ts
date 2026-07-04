import { createHmac } from 'node:crypto';
import { describe, expect, it } from 'vitest';
import {
  type PaddleEvent,
  mapPaddleEvent,
  parsePaddleSignature,
  verifyPaddleSignature,
} from './paddle.js';

const SECRET = 'test_paddle_webhook_secret';

function sign(rawBody: string, ts: number): string {
  const h1 = createHmac('sha256', SECRET).update(`${ts}:${rawBody}`).digest('hex');
  return `ts=${ts};h1=${h1}`;
}

describe('parsePaddleSignature', () => {
  it('parses ts and h1', () => {
    expect(parsePaddleSignature('ts=123;h1=abc')).toEqual({ ts: 123, h1: 'abc' });
  });
  it('returns null for malformed header', () => {
    expect(parsePaddleSignature('garbage')).toBeNull();
    expect(parsePaddleSignature(null)).toBeNull();
  });
});

describe('verifyPaddleSignature', () => {
  const body = '{"event_id":"evt_1"}';
  const ts = Math.floor(Date.now() / 1000);

  it('accepts a valid, fresh signature', () => {
    expect(
      verifyPaddleSignature({ rawBody: body, signatureHeader: sign(body, ts), secret: SECRET })
    ).toBe(true);
  });

  it('rejects a tampered body', () => {
    expect(
      verifyPaddleSignature({
        rawBody: '{"event_id":"evil"}',
        signatureHeader: sign(body, ts),
        secret: SECRET,
      })
    ).toBe(false);
  });

  it('rejects a stale timestamp (replay)', () => {
    const old = ts - 3600;
    expect(
      verifyPaddleSignature({ rawBody: body, signatureHeader: sign(body, old), secret: SECRET })
    ).toBe(false);
  });

  it('rejects the wrong secret', () => {
    expect(
      verifyPaddleSignature({ rawBody: body, signatureHeader: sign(body, ts), secret: 'nope' })
    ).toBe(false);
  });
});

describe('mapPaddleEvent', () => {
  const now = 1_700_000_000_000;

  it('maps an activated subscription with custom_data', () => {
    const event: PaddleEvent = {
      event_id: 'evt_1',
      event_type: 'subscription.activated',
      data: {
        id: 'sub_pad_1',
        status: 'active',
        custom_data: { user_id: 'user_1', plan_revision_id: 'rev_pro_1' },
        customer_id: 'ctm_pad_1',
        current_billing_period: { ends_at: '2026-08-01T00:00:00Z' },
      },
    };
    const sub = mapPaddleEvent(event, now);
    expect(sub?.userId).toBe('user_1');
    expect(sub?.planRevisionId).toBe('rev_pro_1');
    expect(sub?.status).toBe('active');
    expect(sub?.paddleSubscriptionId).toBe('sub_pad_1');
    expect(sub?.paddleCustomerId).toBe('ctm_pad_1');
  });

  it('marks canceled subscriptions', () => {
    const event: PaddleEvent = {
      event_id: 'evt_2',
      event_type: 'subscription.canceled',
      data: {
        id: 'sub_pad_1',
        status: 'canceled',
        custom_data: { user_id: 'u', plan_revision_id: 'r' },
      },
    };
    const sub = mapPaddleEvent(event, now);
    expect(sub?.status).toBe('canceled');
    expect(sub?.canceledAt).toBe(now);
  });

  it('ignores non-subscription events', () => {
    const event: PaddleEvent = {
      event_id: 'evt_3',
      event_type: 'transaction.completed',
      data: { id: 'txn_1' },
    };
    expect(mapPaddleEvent(event, now)).toBeNull();
  });

  it('ignores subscription events missing custom_data', () => {
    const event: PaddleEvent = {
      event_id: 'evt_4',
      event_type: 'subscription.updated',
      data: { id: 'sub_1', status: 'active' },
    };
    expect(mapPaddleEvent(event, now)).toBeNull();
  });
});
