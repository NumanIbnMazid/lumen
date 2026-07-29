// Explicit transcript-convention normalization for natural-meeting WER/CER.
//
// This layer removes annotation-style disfluency conventions that ASR vendors
// do not render consistently. It is always reported beside raw WER/CER, never
// instead of it. Content-bearing "right" and "okay" are deliberately retained.

const SMALL = new Map([
  ['zero', 0],
  ['one', 1],
  ['two', 2],
  ['three', 3],
  ['four', 4],
  ['five', 5],
  ['six', 6],
  ['seven', 7],
  ['eight', 8],
  ['nine', 9],
  ['ten', 10],
  ['eleven', 11],
  ['twelve', 12],
  ['thirteen', 13],
  ['fourteen', 14],
  ['fifteen', 15],
  ['sixteen', 16],
  ['seventeen', 17],
  ['eighteen', 18],
  ['nineteen', 19],
]);

const TENS = new Map([
  ['twenty', 20],
  ['thirty', 30],
  ['forty', 40],
  ['fifty', 50],
  ['sixty', 60],
  ['seventy', 70],
  ['eighty', 80],
  ['ninety', 90],
]);

const SCALES = new Map([
  ['thousand', 1_000],
  ['million', 1_000_000],
  ['billion', 1_000_000_000],
]);

const FILLERS_AND_BACKCHANNELS = new Set([
  'ah',
  'eh',
  'er',
  'erm',
  'hm',
  'hmm',
  'mhm',
  'mm',
  'mm-hmm',
  'mmhmm',
  'uh',
  'um',
  'yeah',
  'yep',
]);

function parseNumberPhrase(tokens, start) {
  let index = start;
  let current = 0;
  let total = 0;
  let consumed = 0;
  let lastKind = null;

  while (index < tokens.length) {
    const token = tokens[index];
    if (token === 'and' && consumed > 0) {
      const next = tokens[index + 1];
      if (SMALL.has(next) || TENS.has(next)) {
        index += 1;
        consumed += 1;
        continue;
      }
      break;
    }
    if (SMALL.has(token)) {
      if (lastKind === 'small') break;
      current += SMALL.get(token);
      lastKind = 'small';
    } else if (TENS.has(token)) {
      if (lastKind === 'small' || lastKind === 'tens') break;
      current += TENS.get(token);
      lastKind = 'tens';
    } else if (token === 'hundred') {
      if (lastKind === 'hundred' || lastKind === 'scale') break;
      current = Math.max(1, current) * 100;
      lastKind = 'hundred';
    } else if (SCALES.has(token)) {
      total += Math.max(1, current) * SCALES.get(token);
      current = 0;
      lastKind = 'scale';
    } else {
      break;
    }
    index += 1;
    consumed += 1;
  }

  return consumed > 0 ? { value: total + current, next: start + consumed } : null;
}

export function foldSpokenNumbers(text) {
  const tokens = String(text ?? '')
    .split(/\s+/)
    .filter(Boolean);
  const out = [];
  for (let index = 0; index < tokens.length; ) {
    const parsed = parseNumberPhrase(tokens, index);
    if (!parsed) {
      out.push(tokens[index]);
      index += 1;
    } else {
      out.push(String(parsed.value));
      index = parsed.next;
    }
  }
  return out.join(' ');
}

export function normalizeMeetingConventions(text) {
  const tokens = String(text ?? '')
    .toLowerCase()
    .replace(/[\u2018\u2019]/g, "'")
    .replace(/\{[^}]*\}/g, ' ')
    .replace(/[^\p{L}\p{N}\s'-]/gu, ' ')
    .split(/\s+/)
    .filter(Boolean)
    .filter((token) => !/^\p{L}+-$/u.test(token))
    .filter((token) => !FILLERS_AND_BACKCHANNELS.has(token));
  return foldSpokenNumbers(tokens.join(' '));
}
