#!/usr/bin/env node
// LUM-0056 — measurement instrument for the multilingual vendor bakeoff.
//
// Two net-new pieces the old metrics.mjs lacks:
//   1. normalizeMultilingual — a committed, code-switch-safe text normalization
//      spec applied IDENTICALLY to every vendor. Without one, multilingual WER
//      deltas are normalization noise (Unicode form, ZWNJ, numeral systems).
//   2. diarizationErrorRate — pragmatic DER over speaker turns with a boundary
//      collar and optimal hyp→ref speaker mapping. Scores "who spoke when",
//      which is what the merge/wrong-label speaker defects live in.
//
// Dependency-free (repo invariant: tests must not need install).

// ── 1. Multilingual normalization spec ───────────────────────────────────────
//
// Rules, applied in order:
//  - Unicode NFC (canonical composition) so visually identical strings compare
//    equal regardless of how a vendor encoded combining marks.
//  - Strip zero-width joiners/non-joiners (U+200C/U+200D) and the BOM — vendors
//    disagree on whether to emit them in Indic/Arabic scripts; they never change
//    the spoken word.
//  - Optionally fold decimal digits from any script to ASCII 0-9 (foldNumerals),
//    so "১২৩" and "123" score equal when the words were the same number.
//  - Lowercase (Unicode-aware): only affects cased scripts (Latin/Greek/
//    Cyrillic); scripts without case (Bengali, CJK, Arabic) are untouched, so
//    code-switched lines normalize correctly on both sides.
//  - Replace anything that is not a letter, number, or apostrophe with a space,
//    then collapse whitespace.
// U+200B zero-width space, U+200C ZWNJ, U+200D ZWJ, U+FEFF BOM.
const ZERO_WIDTH = /(?:\u200B|\u200C|\u200D|\uFEFF)/g;

export function foldDecimalDigits(text) {
  // Map any Unicode decimal digit (Nd) to ASCII 0-9. Nd digits are laid out in
  // contiguous 0..9 runs per script, so a digit's value is its distance from its
  // own script-zero.
  return text.replace(/\p{Nd}/gu, (d) => {
    const v = digitValue(d);
    return v === null ? d : String(v);
  });
}

function digitValue(ch) {
  if (!/^\p{Nd}$/u.test(ch)) return null;
  const cp = ch.codePointAt(0);
  // Walk downward until the previous code point is no longer a decimal digit —
  // that boundary is this script's zero, and the steps taken is the value.
  for (let v = 0; v <= 9; v += 1) {
    if (!/^\p{Nd}$/u.test(String.fromCodePoint(cp - v - 1))) return v;
  }
  return null;
}

export function normalizeMultilingual(text, { foldNumerals = true } = {}) {
  let out = String(text ?? '').normalize('NFC');
  out = out.replace(ZERO_WIDTH, '');
  if (foldNumerals) out = foldDecimalDigits(out);
  out = out.toLowerCase();
  out = out
    .replace(/[‘’]/g, "'")
    .replace(/[“”]/g, '"')
    // Keep letters, COMBINING MARKS (\p{M} — Indic matras, Arabic diacritics;
    // stripping these mangles the word), numbers, whitespace, apostrophe.
    .replace(/[^\p{L}\p{M}\p{N}\s']/gu, ' ')
    .replace(/\s+/g, ' ')
    .trim();
  return out;
}

// ── 2. Pragmatic diarization error rate ──────────────────────────────────────
//
// Turns: [{ speaker, startMs, endMs }]. DER over a frame grid:
//   - a frame is SCORED unless it lies within `collarMs` of any reference turn
//     boundary (forgives sub-collar timing disagreement at turn edges);
//   - hyp speaker labels are mapped to ref labels by the assignment that
//     maximizes agreement (brute force over matchings; fine for meeting-scale
//     speaker counts);
//   - error = missed speech + false alarm + speaker confusion, over scored
//     reference-speech frames.
// Returns { der, missed, falseAlarm, speakerError, scoredRefMs, mapping }.

function activeSpeakerAt(turns, tMs) {
  for (const turn of turns) {
    if (tMs >= turn.startMs && tMs < turn.endMs) return turn.speaker;
  }
  return null;
}

function boundaries(turns) {
  const b = [];
  for (const t of turns) {
    b.push(t.startMs, t.endMs);
  }
  return b;
}

function permutations(arr) {
  if (arr.length <= 1) return [arr];
  const out = [];
  for (let i = 0; i < arr.length; i += 1) {
    const rest = [...arr.slice(0, i), ...arr.slice(i + 1)];
    for (const p of permutations(rest)) out.push([arr[i], ...p]);
  }
  return out;
}

export function diarizationErrorRate(refTurns, hypTurns, { frameMs = 10, collarMs = 250 } = {}) {
  const ref = refTurns ?? [];
  const hyp = hypTurns ?? [];
  const endMs = Math.max(0, ...ref.map((t) => t.endMs), ...hyp.map((t) => t.endMs));
  const refBounds = boundaries(ref);

  const inCollar = (t) => refBounds.some((b) => Math.abs(t - b) < collarMs);

  const refSpeakers = [...new Set(ref.map((t) => t.speaker))];
  const hypSpeakers = [...new Set(hyp.map((t) => t.speaker))];

  // Frame samples at the centre of each frame.
  const frames = [];
  for (let t = frameMs / 2; t < endMs; t += frameMs) {
    if (inCollar(t)) continue;
    frames.push({ ref: activeSpeakerAt(ref, t), hyp: activeSpeakerAt(hyp, t) });
  }

  // Choose the hyp→ref mapping that maximizes matched frames. Pad the smaller
  // speaker set so every hyp speaker can also map to "unmatched" (null).
  const targets = [
    ...refSpeakers,
    ...Array(Math.max(0, hypSpeakers.length - refSpeakers.length)).fill(null),
  ];
  let best = null;
  const perms = permutations(targets);
  for (const perm of perms) {
    const map = new Map();
    hypSpeakers.forEach((h, i) => map.set(h, perm[i] ?? null));
    let matched = 0;
    for (const f of frames) {
      if (f.ref != null && f.hyp != null && map.get(f.hyp) === f.ref) matched += 1;
    }
    if (best == null || matched > best.matched) best = { matched, map };
  }
  const map = best ? best.map : new Map();

  let missed = 0;
  let falseAlarm = 0;
  let speakerError = 0;
  let scoredRefFrames = 0;
  for (const f of frames) {
    if (f.ref != null) scoredRefFrames += 1;
    if (f.ref != null && f.hyp == null) missed += 1;
    else if (f.ref == null && f.hyp != null) falseAlarm += 1;
    else if (f.ref != null && f.hyp != null && map.get(f.hyp) !== f.ref) speakerError += 1;
  }

  const der = scoredRefFrames === 0 ? 0 : (missed + falseAlarm + speakerError) / scoredRefFrames;
  return {
    der,
    missed: missed * frameMs,
    falseAlarm: falseAlarm * frameMs,
    speakerError: speakerError * frameMs,
    scoredRefMs: scoredRefFrames * frameMs,
    mapping: Object.fromEntries(map),
  };
}
