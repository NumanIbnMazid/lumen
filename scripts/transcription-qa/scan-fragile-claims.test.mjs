import assert from 'node:assert/strict';
import { test } from 'node:test';
import { normalizeClaimEvidence, scanFragileClaims } from './scan-fragile-claims.mjs';

const fixture = {
  fixtureId: 'test-fixture',
  claims: [
    {
      id: 'price',
      category: 'money',
      importance: 'critical',
      expectedDownstreamUse: 'recap_and_assistant',
      sourceTurnIndices: [1],
      acceptedVariants: ['25 Euros', '€25'],
    },
    {
      id: 'name',
      category: 'name',
      importance: 'low',
      expectedDownstreamUse: 'transcript_only',
      sourceTurnIndices: [2],
      acceptedVariants: ['Paul'],
    },
  ],
};

test('normalizes euro forms and non-ASCII numerals without fuzzy guessing', () => {
  assert.equal(normalizeClaimEvidence('Price: €۲۵!'), 'price euro 25');
  assert.equal(normalizeClaimEvidence('25 EUROS'), '25 euro');
});

test('canonicalizes spoken and digit cardinals for frozen variant matching', () => {
  assert.equal(normalizeClaimEvidence('another thirty minutes'), 'another 30 minutes');
  assert.equal(normalizeClaimEvidence('another 30 minutes'), 'another 30 minutes');
});

test('reports only frozen accepted-variant lexical evidence', () => {
  const scan = scanFragileClaims({
    report: {
      meeting: { id: 'meeting-1' },
      hypothesis: 'The price is 25 euros. The contact is Pauline.',
    },
    fixture,
  });

  assert.deepEqual(scan.counts, {
    total: 2,
    acceptedVariantPresent: 1,
    notFound: 1,
    criticalTotal: 1,
    criticalAcceptedVariantPresent: 1,
  });
  assert.equal(scan.claims[0].status, 'accepted_variant_present');
  assert.deepEqual(scan.claims[0].matchedVariants, ['25 Euros']);
  assert.equal(scan.claims[1].status, 'not_found');
  assert.match(scan.limitation, /not a semantic/);
});

test('falls back to ordered segment text', () => {
  const scan = scanFragileClaims({
    report: { segments: [{ text: 'Paul' }] },
    fixture,
  });
  assert.equal(scan.claims[1].status, 'accepted_variant_present');
});

test('rejects empty fixtures and empty terminal hypotheses', () => {
  assert.throws(
    () => scanFragileClaims({ report: { hypothesis: 'text' }, fixture: { claims: [] } }),
    /fixture claims/
  );
  assert.throws(
    () => scanFragileClaims({ report: { hypothesis: '' }, fixture }),
    /terminal hypothesis/
  );
});
