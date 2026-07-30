import { describe, expect, it } from 'vitest';
import { redactMetadata } from './redact.js';

describe('redactMetadata — key-based redaction', () => {
  it('redacts secret-bearing keys, keeps safe context', () => {
    const out = redactMetadata({
      apiKey: 'sk-live-abc',
      authorization: 'Bearer xyz',
      region: 'eu1',
      provider: 'speechmatics',
      status: 'ok',
      durationMs: 812,
    });
    expect(out.apiKey).toBe('[redacted]');
    expect(out.authorization).toBe('[redacted]');
    expect(out.region).toBe('eu1');
    expect(out.provider).toBe('speechmatics');
    expect(out.status).toBe('ok');
    expect(out.durationMs).toBe(812);
  });

  it('redacts content/PII keys even when the value looks innocuous', () => {
    const out = redactMetadata({
      transcript: 'hello',
      name: 'Alice',
      email: 'x',
      caption: 'hi',
      speaker: 'S1',
    });
    expect(out.transcript).toBe('[redacted]');
    expect(out.name).toBe('[redacted]');
    expect(out.email).toBe('[redacted]');
    expect(out.caption).toBe('[redacted]');
    expect(out.speaker).toBe('[redacted]');
  });
});

describe('redactMetadata — value-based redaction (default-deny)', () => {
  it('redacts an email under an innocent key', () => {
    const out = redactMetadata({ note: 'contact me at alice@example.com please' });
    expect(out.note).toBe('[redacted]');
  });

  it('redacts a JWT and a bearer token under innocent keys', () => {
    const out = redactMetadata({
      ctx: 'eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abc123',
      header: 'Bearer sk_test_51H',
    });
    expect(out.ctx).toBe('[redacted]');
    expect(out.header).toBe('[redacted]');
  });

  it('redacts a filesystem path that could embed a username', () => {
    const out = redactMetadata({ file: '/Users/alice/Workspace/lumen/rec.wav' });
    expect(out.file).toBe('[redacted]');
  });

  it('redacts a long opaque token under an innocent key', () => {
    const out = redactMetadata({ ref: 'AbCd1234EfGh5678IjKl9012MnOp3456QrSt' });
    expect(out.ref).toBe('[redacted]');
  });

  it('redacts free text long enough to carry a transcript sentence', () => {
    const out = redactMetadata({ label: 'x'.repeat(201) });
    expect(out.label).toBe('[redacted]');
  });

  it('keeps short, non-sensitive strings and numbers', () => {
    const out = redactMetadata({ code: 'SYNC-402', attempt: 3, ok: false });
    expect(out.code).toBe('SYNC-402');
    expect(out.attempt).toBe(3);
    expect(out.ok).toBe(false);
  });
});

describe('redactMetadata — nested structures', () => {
  it('deep-sanitizes a nested transcript before serializing (no leak via stringify)', () => {
    const out = redactMetadata({
      event: { kind: 'caption', text: 'the secret meeting transcript', ts: 12 },
    });
    const serialized = String(out.event);
    expect(serialized).not.toContain('secret meeting transcript');
    expect(serialized).toContain('[redacted]');
    // Safe sibling survives.
    expect(serialized).toContain('12');
  });

  it('deep-sanitizes values inside arrays', () => {
    const out = redactMetadata({ items: ['ok', 'alice@example.com', 'fine'] });
    const serialized = String(out.items);
    expect(serialized).not.toContain('alice@example.com');
    expect(serialized).toContain('[redacted]');
    expect(serialized).toContain('ok');
  });

  it('never emits functions or symbols', () => {
    const out = redactMetadata({ cb: () => 42, sym: Symbol('x') as unknown as string });
    expect(out.cb).toBe('[redacted]');
    expect(out.sym).toBe('[redacted]');
  });
});

describe('redactMetadata — edges', () => {
  it('returns {} for nullish input', () => {
    expect(redactMetadata(undefined)).toEqual({});
    expect(redactMetadata(null)).toEqual({});
  });

  it('preserves null values', () => {
    expect(redactMetadata({ maybe: null }).maybe).toBeNull();
  });

  it('redacts financial / government-ID PII keys (LUM-0060 defense-in-depth)', () => {
    const out = redactMetadata({
      ssn: '123-45-6789',
      passport: 'X1234567',
      iban: 'DE89370400440532013000',
      creditCard: '4111 1111 1111 1111',
      cvv: '123',
      pin: '4821',
      dob: '1990-01-01',
      region: 'eu1', // safe context still passes through
    });
    for (const k of ['ssn', 'passport', 'iban', 'creditCard', 'cvv', 'pin', 'dob']) {
      expect(out[k]).toBe('[redacted]');
    }
    expect(out.region).toBe('eu1');
  });

  it('redacts a raw IPv4 value even under an innocent key', () => {
    const out = redactMetadata({ client: '192.168.1.42', status: 'ok', durationMs: 12 });
    expect(out.client).toBe('[redacted]');
    expect(out.status).toBe('ok');
    expect(out.durationMs).toBe(12);
  });

  it('redacts a formatted phone-number value under an innocent key', () => {
    expect(redactMetadata({ contact: '+1 415-555-0132' }).contact).toBe('[redacted]');
    expect(redactMetadata({ note: '(415) 555-0132' }).note).toBe('[redacted]');
  });

  it('does not over-redact innocent keys/values (no false positives)', () => {
    const out = redactMetadata({
      rateCard: 'rt_enhanced', // contains "card" but not a card-number key
      japan: 'tokyo', // contains "pan" — word boundary spares it
      shipping: 'express', // contains "pin"
      version: '2.1.0', // not a dotted-quad
      orderId: '4155550132', // bare digits — no separators, so not a phone match
      count: 1234567890, // numeric, not a phone
    });
    expect(out.rateCard).toBe('rt_enhanced');
    expect(out.japan).toBe('tokyo');
    expect(out.shipping).toBe('express');
    expect(out.version).toBe('2.1.0');
    expect(out.orderId).toBe('4155550132');
    expect(out.count).toBe(1234567890);
  });
});
