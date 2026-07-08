import { test } from 'node:test';
import assert from 'node:assert/strict';
import { normalizeMultilingual, foldDecimalDigits, diarizationErrorRate } from './scorer.mjs';

// ── normalization spec ───────────────────────────────────────────────────────

test('NFC-normalizes so composed and decomposed forms compare equal', () => {
  const composed = 'café'; // é as single code point
  const decomposed = 'café'; // e + combining acute
  assert.equal(normalizeMultilingual(composed), normalizeMultilingual(decomposed));
});

test('strips zero-width joiners without changing the word', () => {
  const withZwnj = 'বাং‌লা';
  const clean = 'বাংলা';
  assert.equal(normalizeMultilingual(withZwnj), normalizeMultilingual(clean));
});

test('folds non-ASCII numerals to ASCII by default', () => {
  assert.equal(foldDecimalDigits('১২৩'), '123'); // Bengali digits
  assert.equal(foldDecimalDigits('٤٥٦'), '456'); // Arabic-Indic digits
  assert.equal(normalizeMultilingual('মিটিং ১২৩'), normalizeMultilingual('মিটিং 123'));
});

test('numeral folding is off when disabled', () => {
  assert.equal(normalizeMultilingual('১২৩', { foldNumerals: false }), '১২৩');
});

test('lowercases Latin but leaves caseless scripts (code-switch safe)', () => {
  assert.equal(normalizeMultilingual('Hello বাংলা WORLD'), 'hello বাংলা world');
});

test('strips punctuation but keeps apostrophes and collapses whitespace', () => {
  assert.equal(normalizeMultilingual("It's   a   test!!!"), "it's a test");
});

// ── diarization error rate ───────────────────────────────────────────────────

test('DER is 0 for a perfect match (labels differ, mapping recovers)', () => {
  const ref = [
    { speaker: 'A', startMs: 0, endMs: 2000 },
    { speaker: 'B', startMs: 2000, endMs: 4000 },
  ];
  // hypothesis uses different label names but the same timeline
  const hyp = [
    { speaker: 'S1', startMs: 0, endMs: 2000 },
    { speaker: 'S2', startMs: 2000, endMs: 4000 },
  ];
  const { der } = diarizationErrorRate(ref, hyp, { collarMs: 100 });
  assert.equal(der, 0);
});

test('DER penalizes a merge of two distinct speakers into one', () => {
  const ref = [
    { speaker: 'A', startMs: 0, endMs: 2000 },
    { speaker: 'B', startMs: 2000, endMs: 4000 },
  ];
  // hypothesis calls everyone the same speaker → the B half is a speaker error
  const hyp = [{ speaker: 'S1', startMs: 0, endMs: 4000 }];
  const { der, speakerError } = diarizationErrorRate(ref, hyp, { collarMs: 100 });
  assert.ok(der > 0.4 && der <= 0.6, `expected ~0.5 der, got ${der}`);
  assert.ok(speakerError > 0);
});

test('DER counts missed speech when hypothesis is silent', () => {
  const ref = [{ speaker: 'A', startMs: 0, endMs: 2000 }];
  const hyp = [];
  const { der, missed } = diarizationErrorRate(ref, hyp, { collarMs: 100 });
  assert.ok(der > 0.9, `expected near-total miss, got ${der}`);
  assert.ok(missed > 0);
});

test('DER counts false alarm when hypothesis invents speech', () => {
  const ref = [{ speaker: 'A', startMs: 0, endMs: 1000 }];
  const hyp = [
    { speaker: 'A', startMs: 0, endMs: 1000 },
    { speaker: 'X', startMs: 2000, endMs: 3000 }, // ref is silent here
  ];
  const { falseAlarm } = diarizationErrorRate(ref, hyp, { collarMs: 100 });
  assert.ok(falseAlarm > 0);
});

test('collar forgives sub-collar boundary disagreement', () => {
  const ref = [
    { speaker: 'A', startMs: 0, endMs: 2000 },
    { speaker: 'B', startMs: 2000, endMs: 4000 },
  ];
  // hyp boundary is 150ms early — inside a 250ms collar it should not count.
  const hyp = [
    { speaker: 'S1', startMs: 0, endMs: 1850 },
    { speaker: 'S2', startMs: 1850, endMs: 4000 },
  ];
  const { der } = diarizationErrorRate(ref, hyp, { collarMs: 250 });
  assert.equal(der, 0);
});
