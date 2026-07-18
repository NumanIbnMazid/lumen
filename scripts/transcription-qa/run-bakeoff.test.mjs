import assert from 'node:assert/strict';
import { createCipheriv, randomBytes } from 'node:crypto';
import { test } from 'node:test';
import { decryptBlob } from './lib/decrypt.mjs';
import { aggregate, cacheKey, renderReport, scoreClip } from './run-bakeoff.mjs';

test('cacheKey is filesystem-safe and stable', () => {
  const k = cacheKey('meet-1', 'soniox', 'stt-async-v3 (bn)');
  assert.match(k, /^[A-Za-z0-9_.-]+$/);
  assert.equal(k, cacheKey('meet-1', 'soniox', 'stt-async-v3 (bn)'));
});

test('scoreClip with no reference is unscored', () => {
  const r = scoreClip(
    { meetingId: 'm' },
    [{ vendor: 'fake', status: 'ran', transcript: 'x', turns: [] }],
    null
  );
  assert.equal(r.scored, false);
});

test('scoreClip computes WER/CER/DER against a reference', () => {
  const clip = { meetingId: 'm', language: 'en' };
  const results = [
    {
      vendor: 'fake',
      status: 'ran',
      model: 'fake-1',
      transcript: 'hello world',
      turns: [{ speaker: 'S1', startMs: 0, endMs: 1000 }],
      costUsd: 0,
      latencyMs: 0,
    },
  ];
  const reference = {
    transcript: 'hello world',
    turns: [{ speaker: 'A', startMs: 0, endMs: 1000 }],
  };
  const r = scoreClip(clip, results, reference);
  assert.equal(r.scored, true);
  assert.equal(r.vendors[0].wer, 0); // perfect transcript
  assert.equal(r.vendors[0].der, 0); // single speaker, mapping recovers
});

test('scoreClip penalizes a wrong transcript', () => {
  const results = [{ vendor: 'fake', status: 'ran', model: 'm', transcript: 'goodbye', turns: [] }];
  const reference = { transcript: 'hello world', turns: null };
  const r = scoreClip({ meetingId: 'm' }, results, reference);
  assert.ok(r.vendors[0].wer > 0);
});

test('aggregate means only over scored clips', () => {
  const clipScores = [
    { scored: true, vendors: [{ vendor: 'a', wer: 0.1, cer: 0.05, der: 0.2 }] },
    { scored: true, vendors: [{ vendor: 'a', wer: 0.3, cer: 0.15, der: 0.4 }] },
    { scored: false, vendors: [] },
  ];
  const agg = aggregate(clipScores);
  assert.equal(agg.length, 1);
  assert.equal(agg[0].n, 2);
  assert.ok(Math.abs(agg[0].meanWer - 0.2) < 1e-9);
});

test('renderReport announces when nothing is scored yet', () => {
  const report = renderReport([], [{ scored: false }, { scored: false }]);
  assert.match(report, /No clips scored yet/);
  assert.match(report, /0 scored/);
});

test('decrypt round-trips AES-256-GCM in the [nonce|ct|tag] layout', () => {
  const key = randomBytes(32);
  const nonce = randomBytes(12);
  const plain = Buffer.from('the quick brown fox বাংলা');
  const cipher = createCipheriv('aes-256-gcm', key, nonce);
  const ct = Buffer.concat([cipher.update(plain), cipher.final()]);
  const tag = cipher.getAuthTag();
  const blob = Buffer.concat([nonce, ct, tag]);
  assert.deepEqual(decryptBlob(blob, key), plain);
});

test('decrypt rejects a tampered tag', () => {
  const key = randomBytes(32);
  const nonce = randomBytes(12);
  const cipher = createCipheriv('aes-256-gcm', key, nonce);
  const ct = Buffer.concat([cipher.update(Buffer.from('hi')), cipher.final()]);
  const tag = cipher.getAuthTag();
  tag[0] ^= 0xff; // corrupt
  const blob = Buffer.concat([nonce, ct, tag]);
  assert.throws(() => decryptBlob(blob, key));
});
