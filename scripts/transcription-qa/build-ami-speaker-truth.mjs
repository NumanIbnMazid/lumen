#!/usr/bin/env node
// LUM-0119 — build speaker truth from the AMI manual annotations' WORDS layer.
//
// Why this script exists at all: the previous `ami-*.speaker-truth.json` files
// were produced ad-hoc, the generator was lost, and they were built from the
// SEGMENTS layer (`transcriber_start`/`transcriber_end`). An AMI segment is a
// transcriber's convenience block — up to 43 s long — that folds every one of
// that speaker's internal pauses into a single "speaking" span. Scored as
// truth, those pauses become phantom speech, and a short interjection that
// lands in one of them is scored as OVERLAP instead of a speaker change. Every
// attribution number measured against the segment layer inherits that bias.
//
// The words layer (`words/<meeting>.<A-D>.words.xml`) carries per-word
// start/end times, which is the honest timing source. This script emits:
//   - `<out>/ami-<meeting>.word-truth.json` — one `{speaker,start,end}` per
//     real word token, sorted. The finest truth the corpus supports.
//   - `<out>/ami-<meeting>.turn-truth.json` — the same words merged per speaker
//     across gaps shorter than `--max-gap` (default 0.5 s). This is an honest
//     turn layer: the merge rule is stated, deterministic, and reproducible,
//     unlike the annotation's 43 s blocks.
// It never writes `ami-*.speaker-truth.json`; published numbers reference those
// files and they are kept for side-by-side comparison.
//
// Provenance is printed (and optionally written with `--report`), including
// SHA-256 of every input, token skip reasons, duration distributions, how much
// of each old segment-layer span is actually silence, and how much annotated
// "overlap" survives at word level. That last figure is the size of the bias.
//
// PRIVACY: AMI participants consented to corpus release for research. That is
// NOT consent for voiceprint enrollment or biometric matching. Offline timing
// truth only — same boundary as LibriSpeech and FLEURS.
//
// Usage:
//   node scripts/transcription-qa/build-ami-speaker-truth.mjs \
//     --words .qa-fixtures/corpora/ami-annotations/words \
//     --out .qa-fixtures/generated \
//     [--meeting ES2002a] [--max-gap 0.5] \
//     [--old-truth-dir .qa-fixtures/generated] [--report path.json]
//
// Dependency-free (repo invariant: scripts and tests must not need install).

import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';

// ── time base ────────────────────────────────────────────────────────────────
//
// AMI times carry at most 3 decimals (e.g. "1042.624"). Everything internal is
// integer milliseconds so sums are exact and two runs on the same input produce
// byte-identical output; seconds are only reconstituted on the way out.

const MS = 1000;

export function toMs(seconds) {
  return Math.round(seconds * MS);
}

export function toSec(ms) {
  return Math.round(ms) / MS;
}

// ── XML reading ──────────────────────────────────────────────────────────────

// The AMI files declare `encoding="ISO-8859-1"`. Node has no ISO-8859-1 label,
// but 'latin1' IS ISO-8859-1 for decoding purposes, so honour the declaration
// rather than assuming UTF-8 (which would mangle any high byte). If a file ever
// declares UTF-8 instead, re-decode accordingly.
export function readXml(path) {
  const buf = readFileSync(path);
  const head = buf.subarray(0, 200).toString('latin1');
  const declared = /encoding\s*=\s*"([^"]+)"/i.exec(head)?.[1]?.toLowerCase() ?? 'iso-8859-1';
  const utf8 = declared === 'utf-8' || declared === 'utf8';
  const nonAscii = buf.some((b) => b > 0x7f);
  return { text: buf.toString(utf8 ? 'utf8' : 'latin1'), declaredEncoding: declared, nonAscii };
}

const ATTR_RE = /([\w:.-]+)\s*=\s*"([^"]*)"/g;

function parseAttrs(raw) {
  const out = {};
  ATTR_RE.lastIndex = 0;
  let m = ATTR_RE.exec(raw);
  while (m) {
    out[m[1]] = m[2];
    m = ATTR_RE.exec(raw);
  }
  return out;
}

// Matches any element OPEN or self-closing tag. `</w>` and `<?xml …?>` do not
// match because the name must start with a letter.
const TAG_RE = /<([A-Za-z][\w:.-]*)((?:\s[^>]*?)?)(\/?)>/g;

const NUMBER_RE = /^-?\d+(?:\.\d+)?$/;

function parseTime(raw) {
  if (raw == null || !NUMBER_RE.test(raw.trim())) return null;
  const n = Number(raw);
  return Number.isFinite(n) ? n : null;
}

/**
 * Extract real word tokens from one speaker's words.xml.
 *
 * Kept: `<w>` elements with parseable start/end and a strictly positive
 * duration. `trunc="true"` (cut-off word) and `mispronounced="true"` are real
 * speech and are kept deliberately.
 *
 * Dropped, each counted so the summary can show what was thrown away:
 *  - `punc="true"` — punctuation carries a zero-width timestamp, not speech.
 *  - missing / non-numeric / NaN times.
 *  - duration <= 0.
 *  - every non-`<w>` element (`<vocalsound>`, `<disfmarker>`, `<gap>`,
 *    `<nite:root>`, …). Those are annotation markers, not lexical speech; the
 *    tag histogram is reported so a reviewer can see exactly what occurred in
 *    this corpus rather than trusting an assumed list.
 */
export function parseWordsXml(text, speaker) {
  const words = [];
  const skipped = { punctuation: 0, badTime: 0, nonPositiveDuration: 0, emptyText: 0 };
  const otherTags = {};
  TAG_RE.lastIndex = 0;
  let m = TAG_RE.exec(text);
  while (m) {
    const [, name, rawAttrs, selfClose] = m;
    if (name !== 'w') {
      otherTags[name] = (otherTags[name] ?? 0) + 1;
      m = TAG_RE.exec(text);
      continue;
    }
    const attrs = parseAttrs(rawAttrs);
    let content = '';
    if (!selfClose) {
      const close = text.indexOf('</w>', TAG_RE.lastIndex);
      content = close === -1 ? '' : text.slice(TAG_RE.lastIndex, close);
    }
    if (attrs.punc === 'true') skipped.punctuation += 1;
    else if (content.trim() === '') skipped.emptyText += 1;
    else {
      const start = parseTime(attrs.starttime);
      const end = parseTime(attrs.endtime);
      if (start === null || end === null) skipped.badTime += 1;
      else if (end - start <= 0) skipped.nonPositiveDuration += 1;
      else words.push({ speaker, start: toMs(start), end: toMs(end) });
    }
    m = TAG_RE.exec(text);
  }
  return { words, skipped, otherTags };
}

// ── interval algebra (integer ms) ────────────────────────────────────────────

function bySpeakerName(a, b) {
  if (a === b) return 0;
  return a < b ? -1 : 1;
}

export function sortIntervals(intervals) {
  return [...intervals].sort(
    (a, b) => a.start - b.start || a.end - b.end || bySpeakerName(a.speaker, b.speaker)
  );
}

/** Merge overlapping/touching intervals of a SINGLE speaker into disjoint spans. */
export function mergeSpans(intervals) {
  const sorted = [...intervals].sort((a, b) => a.start - b.start || a.end - b.end);
  const out = [];
  for (const iv of sorted) {
    const last = out[out.length - 1];
    if (last && iv.start <= last.end) last.end = Math.max(last.end, iv.end);
    else out.push({ start: iv.start, end: iv.end });
  }
  return out;
}

export function totalDuration(spans) {
  return spans.reduce((sum, s) => sum + (s.end - s.start), 0);
}

export function groupBySpeaker(intervals) {
  const by = new Map();
  for (const iv of intervals) {
    if (!by.has(iv.speaker)) by.set(iv.speaker, []);
    by.get(iv.speaker).push(iv);
  }
  return new Map([...by.entries()].sort(([a], [b]) => bySpeakerName(a, b)));
}

/**
 * Step function of "how many DISTINCT speakers are active" over time.
 * Each speaker is merged to disjoint spans first, so a speaker whose own
 * intervals touch never inflates the count. Returns disjoint, sorted
 * `{start,end,count}` with count >= 1.
 */
export function speakerCountSteps(intervals) {
  const events = [];
  for (const [, ivs] of groupBySpeaker(intervals)) {
    for (const span of mergeSpans(ivs)) {
      events.push({ t: span.start, d: 1 });
      events.push({ t: span.end, d: -1 });
    }
  }
  events.sort((a, b) => a.t - b.t || a.d - b.d);
  const steps = [];
  let count = 0;
  let prev = null;
  for (const e of events) {
    if (prev !== null && e.t > prev && count > 0) steps.push({ start: prev, end: e.t, count });
    count += e.d;
    prev = e.t;
  }
  return steps;
}

function countAt(steps, t) {
  let lo = 0;
  let hi = steps.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (t < steps[mid].start) hi = mid - 1;
    else if (t >= steps[mid].end) lo = mid + 1;
    else return steps[mid].count;
  }
  return 0;
}

/**
 * Walk two step functions over their common breakpoints and accumulate the
 * duration where `predicate(countA, countB)` holds.
 */
export function measureWhere(stepsA, stepsB, predicate) {
  const points = new Set();
  for (const s of [...stepsA, ...stepsB]) {
    points.add(s.start);
    points.add(s.end);
  }
  const sorted = [...points].sort((a, b) => a - b);
  let total = 0;
  for (let i = 0; i + 1 < sorted.length; i += 1) {
    const a = sorted[i];
    const b = sorted[i + 1];
    if (b <= a) continue;
    const mid = (a + b) / 2;
    if (predicate(countAt(stepsA, mid), countAt(stepsB, mid))) total += b - a;
  }
  return total;
}

/** Duration of `span` covered by the disjoint, sorted `spans`. */
export function coveredWithin(span, spans) {
  let covered = 0;
  for (const s of spans) {
    if (s.end <= span.start) continue;
    if (s.start >= span.end) break;
    covered += Math.min(s.end, span.end) - Math.max(s.start, span.start);
  }
  return covered;
}

// ── turn merge ───────────────────────────────────────────────────────────────

/**
 * Merge a speaker's consecutive words separated by less than `maxGapMs` into a
 * turn. A gap >= maxGapMs ends the turn. This is the honest turn layer: the
 * only pauses folded into a turn are ones shorter than a stated threshold.
 */
export function mergeIntoTurns(words, maxGapMs) {
  const turns = [];
  for (const [speaker, ivs] of groupBySpeaker(words)) {
    const sorted = [...ivs].sort((a, b) => a.start - b.start || a.end - b.end);
    let cur = null;
    for (const w of sorted) {
      if (cur && w.start - cur.end < maxGapMs) cur.end = Math.max(cur.end, w.end);
      else {
        cur = { speaker, start: w.start, end: w.end };
        turns.push(cur);
      }
    }
  }
  return sortIntervals(turns);
}

// ── stats ────────────────────────────────────────────────────────────────────

export function quantile(sortedValues, q) {
  if (!sortedValues.length) return null;
  const idx = (sortedValues.length - 1) * q;
  const lo = Math.floor(idx);
  const hi = Math.ceil(idx);
  if (lo === hi) return sortedValues[lo];
  return sortedValues[lo] + (sortedValues[hi] - sortedValues[lo]) * (idx - lo);
}

function durationStats(intervals) {
  const d = intervals.map((i) => i.end - i.start).sort((a, b) => a - b);
  return {
    count: d.length,
    minSec: d.length ? toSec(d[0]) : null,
    medianSec: d.length ? toSec(quantile(d, 0.5)) : null,
    p95Sec: d.length ? toSec(quantile(d, 0.95)) : null,
    maxSec: d.length ? toSec(d[d.length - 1]) : null,
    meanSec: d.length ? toSec(d.reduce((s, x) => s + x, 0) / d.length) : null,
  };
}

function speakerBreakdown(intervals) {
  const out = {};
  for (const [speaker, ivs] of groupBySpeaker(intervals)) {
    out[speaker] = { count: ivs.length, speechSec: toSec(totalDuration(mergeSpans(ivs))) };
  }
  return out;
}

// ── the bias measurement ─────────────────────────────────────────────────────

/**
 * Compare the old segment-layer truth against the new word-level truth.
 *
 *  - `silence`: for every old segment, the part of its span NOT covered by any
 *    word from the SAME speaker. The segment asserts that speaker is talking;
 *    anything uncovered is a pause the annotation swallowed.
 *  - `overlap`: wall-clock time where >= 2 distinct speakers are simultaneously
 *    active. `spuriousOverlapSec` is the part of the old layer's overlap that
 *    is NOT overlap once measured at word level — i.e. the interjection that
 *    actually fell inside somebody's pause. That is the size of the bias.
 */
export function compareAgainstOldTruth(oldSegments, words) {
  const wordsBySpeaker = new Map(
    [...groupBySpeaker(words)].map(([speaker, ivs]) => [speaker, mergeSpans(ivs)])
  );
  let spanTotal = 0;
  let coveredTotal = 0;
  const perSpeaker = {};
  for (const seg of oldSegments) {
    const dur = seg.end - seg.start;
    if (dur <= 0) continue;
    const covered = coveredWithin(seg, wordsBySpeaker.get(seg.speaker) ?? []);
    spanTotal += dur;
    coveredTotal += covered;
    if (!perSpeaker[seg.speaker]) perSpeaker[seg.speaker] = { spanSec: 0, silenceSec: 0 };
    const p = perSpeaker[seg.speaker];
    p.spanSec += dur;
    p.silenceSec += dur - covered;
  }
  for (const p of Object.values(perSpeaker)) {
    p.silenceShare = p.spanSec ? p.silenceSec / p.spanSec : 0;
    p.spanSec = toSec(p.spanSec);
    p.silenceSec = toSec(p.silenceSec);
  }

  const oldSteps = speakerCountSteps(oldSegments);
  const wordSteps = speakerCountSteps(words);
  const oldOverlapMs = measureWhere(oldSteps, wordSteps, (o) => o >= 2);
  const wordOverlapMs = measureWhere(oldSteps, wordSteps, (_o, w) => w >= 2);
  const spuriousMs = measureWhere(oldSteps, wordSteps, (o, w) => o >= 2 && w < 2);

  return {
    segmentCount: oldSegments.length,
    segmentSpanSec: toSec(spanTotal),
    segmentSpeechSec: toSec(coveredTotal),
    segmentSilenceSec: toSec(spanTotal - coveredTotal),
    segmentSilenceShare: spanTotal ? (spanTotal - coveredTotal) / spanTotal : 0,
    segmentDurations: durationStats(oldSegments),
    perSpeaker,
    overlap: {
      turnLevelSec: toSec(oldOverlapMs),
      wordLevelSec: toSec(wordOverlapMs),
      spuriousSec: toSec(spuriousMs),
      spuriousShare: oldOverlapMs ? spuriousMs / oldOverlapMs : 0,
    },
  };
}

// ── I/O helpers ──────────────────────────────────────────────────────────────

function sha256(path) {
  return createHash('sha256').update(readFileSync(path)).digest('hex');
}

/** One record per line: valid JSON, but reviewable as a diff. */
function serializeIntervals(intervals) {
  const lines = intervals.map(
    (iv) => `  {"speaker": "${iv.speaker}", "start": ${toSec(iv.start)}, "end": ${toSec(iv.end)}}`
  );
  return `[\n${lines.join(',\n')}\n]\n`;
}

function discoverMeetings(wordsDir) {
  const meetings = new Map();
  for (const name of readdirSync(wordsDir).sort()) {
    const m = /^(.+)\.([A-Z])\.words\.xml$/.exec(name);
    if (!m) continue;
    const [, meeting, speaker] = m;
    if (!meetings.has(meeting)) meetings.set(meeting, []);
    meetings.get(meeting).push({ speaker, path: join(wordsDir, name) });
  }
  for (const files of meetings.values()) files.sort((a, b) => bySpeakerName(a.speaker, b.speaker));
  return new Map([...meetings.entries()].sort(([a], [b]) => bySpeakerName(a, b)));
}

function parseArgs(argv) {
  const args = {
    words: null,
    out: null,
    meetings: [],
    maxGapSec: 0.5,
    oldTruthDir: null,
    report: null,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i];
    if (a === '--words') args.words = argv[++i];
    else if (a === '--out') args.out = argv[++i];
    else if (a === '--meeting') args.meetings.push(argv[++i]);
    else if (a === '--max-gap') args.maxGapSec = Number(argv[++i]);
    else if (a === '--old-truth-dir') args.oldTruthDir = argv[++i];
    else if (a === '--report') args.report = argv[++i];
    else if (a === '--help' || a === '-h') args.help = true;
    else throw new Error(`unknown argument: ${a}`);
  }
  return args;
}

const USAGE = `usage: build-ami-speaker-truth.mjs --words <dir> --out <dir>
                 [--meeting ES2002a]... [--max-gap 0.5]
                 [--old-truth-dir <dir>] [--report <file.json>]

  --words          directory of <meeting>.<A-D>.words.xml (AMI manual 1.6.2)
  --out            directory for ami-<meeting>.{word,turn}-truth.json
  --meeting        restrict to a meeting id (repeatable; default: all found)
  --max-gap        seconds of silence that ENDS a turn (default 0.5)
  --old-truth-dir  directory holding ami-<meeting>.speaker-truth.json, for the
                   silence/overlap bias comparison (never written to)
  --report         also write the provenance summary as JSON
`;

// ── per-meeting build ────────────────────────────────────────────────────────

function buildMeeting(meeting, files, { maxGapSec, oldTruthDir }) {
  const maxGapMs = toMs(maxGapSec);
  const sources = [];
  let words = [];
  const skipped = { punctuation: 0, badTime: 0, nonPositiveDuration: 0, emptyText: 0 };
  const otherTags = {};
  let nonAsciiFiles = 0;

  for (const { speaker, path } of files) {
    const { text, declaredEncoding, nonAscii } = readXml(path);
    if (nonAscii) nonAsciiFiles += 1;
    const parsed = parseWordsXml(text, speaker);
    words = words.concat(parsed.words);
    for (const k of Object.keys(skipped)) skipped[k] += parsed.skipped[k];
    for (const [tag, n] of Object.entries(parsed.otherTags)) {
      otherTags[tag] = (otherTags[tag] ?? 0) + n;
    }
    sources.push({
      file: basename(path),
      speaker,
      encoding: declaredEncoding,
      sha256: sha256(path),
      wordsKept: parsed.words.length,
      skipped: parsed.skipped,
    });
  }

  words = sortIntervals(words);
  const turns = mergeIntoTurns(words, maxGapMs);

  const wordSpans = [...groupBySpeaker(words)].flatMap(([, ivs]) => mergeSpans(ivs));
  const unionSec = toSec(totalDuration(mergeSpans(wordSpans)));
  const speakerTimeSec = toSec(totalDuration(wordSpans));
  const wordSteps = speakerCountSteps(words);
  const wordOverlapSec = toSec(measureWhere(wordSteps, wordSteps, (c) => c >= 2));

  const summary = {
    meeting,
    generator: 'scripts/transcription-qa/build-ami-speaker-truth.mjs',
    source: 'AMI manual annotations 1.6.2, words layer (CC BY 4.0)',
    maxGapSec,
    sources,
    nonAsciiFiles,
    otherTags,
    skipped,
    words: {
      count: words.length,
      speakers: speakerBreakdown(words),
      speakerTimeSec,
      unionSpeechSec: unionSec,
      overlapSec: wordOverlapSec,
      durations: durationStats(words),
      spanSec: words.length
        ? [toSec(words[0].start), toSec(words.reduce((mx, w) => Math.max(mx, w.end), 0))]
        : null,
    },
    turns: {
      count: turns.length,
      speakers: speakerBreakdown(turns),
      speakerTimeSec: toSec(
        totalDuration([...groupBySpeaker(turns)].flatMap(([, i]) => mergeSpans(i)))
      ),
      durations: durationStats(turns),
    },
  };

  if (oldTruthDir) {
    const oldPath = join(oldTruthDir, `ami-${meeting.toLowerCase()}.speaker-truth.json`);
    if (existsSync(oldPath)) {
      const raw = JSON.parse(readFileSync(oldPath, 'utf8'));
      const oldSegments = raw.map((s) => ({
        speaker: s.speaker,
        start: toMs(s.start),
        end: toMs(s.end),
      }));
      summary.oldSegmentTruth = { file: basename(oldPath), sha256: sha256(oldPath) };
      summary.bias = compareAgainstOldTruth(oldSegments, words);
    } else {
      summary.oldSegmentTruth = { file: basename(oldPath), missing: true };
    }
  }

  return { words, turns, summary };
}

// ── reporting ────────────────────────────────────────────────────────────────

function pct(x) {
  return x == null ? '—' : `${(x * 100).toFixed(1)}%`;
}

function sec(x) {
  return x == null ? '—' : `${x.toFixed(2)}s`;
}

function renderSummary(s) {
  const lines = [];
  lines.push(`── ${s.meeting} ──────────────────────────────────────────────`);
  lines.push(`source: ${s.source}`);
  for (const f of s.sources) {
    lines.push(
      `  ${f.file}  spk=${f.speaker}  enc=${f.encoding}  kept=${f.wordsKept}  ` +
        `punc=${f.skipped.punctuation} badtime=${f.skipped.badTime} ` +
        `zerodur=${f.skipped.nonPositiveDuration} empty=${f.skipped.emptyText}`
    );
    lines.push(`    sha256 ${f.sha256}`);
  }
  const tags = Object.entries(s.otherTags)
    .sort(([a], [b]) => bySpeakerName(a, b))
    .map(([t, n]) => `${t}=${n}`)
    .join(' ');
  lines.push(`non-word elements skipped: ${tags || 'none'}`);
  lines.push(
    `dropped tokens: punctuation=${s.skipped.punctuation} bad-time=${s.skipped.badTime} ` +
      `zero-or-negative-duration=${s.skipped.nonPositiveDuration} empty-text=${s.skipped.emptyText}`
  );
  lines.push('');
  const w = s.words;
  lines.push(
    `WORD truth: ${w.count} words, span ${w.spanSec?.map((x) => x.toFixed(2)).join('–')}s`
  );
  lines.push(
    `  speech: ${sec(w.speakerTimeSec)} speaker-time, ${sec(w.unionSpeechSec)} wall-clock, ` +
      `${sec(w.overlapSec)} genuine overlap`
  );
  lines.push(
    `  word duration: median ${sec(w.durations.medianSec)}, p95 ${sec(w.durations.p95Sec)}, ` +
      `max ${sec(w.durations.maxSec)}`
  );
  lines.push(
    `  per speaker: ${Object.entries(w.speakers)
      .map(([k, v]) => `${k} ${v.count}w/${v.speechSec.toFixed(0)}s`)
      .join(', ')}`
  );
  const t = s.turns;
  lines.push(`TURN truth (gap >= ${s.maxGapSec}s ends a turn): ${t.count} turns`);
  lines.push(
    `  turn duration: median ${sec(t.durations.medianSec)}, p95 ${sec(t.durations.p95Sec)}, ` +
      `max ${sec(t.durations.maxSec)}`
  );
  lines.push(`  speaker-time: ${sec(t.speakerTimeSec)}`);

  if (s.bias) {
    const b = s.bias;
    lines.push('');
    lines.push(`OLD segment-layer truth (${s.oldSegmentTruth.file}) vs word truth:`);
    lines.push(
      `  ${b.segmentCount} segments spanning ${sec(b.segmentSpanSec)}; ` +
        `max segment ${sec(b.segmentDurations.maxSec)}, median ${sec(b.segmentDurations.medianSec)}`
    );
    const silenceVerdict = `${pct(b.segmentSilenceShare)} of the old turn-level truth is not speech`;
    lines.push(
      `  of that span, ${sec(b.segmentSpeechSec)} is real speech and ${sec(b.segmentSilenceSec)} is SILENCE → ${silenceVerdict}`
    );
    lines.push(
      `  per speaker silence: ${Object.entries(b.perSpeaker)
        .map(([k, v]) => `${k} ${pct(v.silenceShare)}`)
        .join(', ')}`
    );
    lines.push(
      `  overlap: ${sec(b.overlap.turnLevelSec)} annotated at turn level, ` +
        `${sec(b.overlap.wordLevelSec)} real at word level`
    );
    const spurious = `${sec(b.overlap.spuriousSec)} (${pct(b.overlap.spuriousShare)})`;
    lines.push(
      `  → ${spurious} of annotated "overlap" is NOT overlap at word level — that is the bias`
    );
  }
  lines.push('');
  return lines.join('\n');
}

// ── main ─────────────────────────────────────────────────────────────────────

function main() {
  let args;
  try {
    args = parseArgs(process.argv.slice(2));
  } catch (e) {
    process.stderr.write(`${e.message}\n\n${USAGE}`);
    process.exit(1);
    return;
  }
  if (args.help || !args.words || !args.out) {
    process.stderr.write(USAGE);
    process.exit(args.help ? 0 : 1);
    return;
  }
  if (!Number.isFinite(args.maxGapSec) || args.maxGapSec <= 0) {
    process.stderr.write('--max-gap must be a positive number of seconds\n');
    process.exit(1);
    return;
  }

  const wordsDir = resolve(args.words);
  const outDir = resolve(args.out);
  mkdirSync(outDir, { recursive: true });

  let meetings = discoverMeetings(wordsDir);
  if (args.meetings.length) {
    const want = new Set(args.meetings);
    meetings = new Map([...meetings].filter(([id]) => want.has(id)));
    for (const id of want) {
      if (!meetings.has(id)) {
        process.stderr.write(`no words.xml found for meeting ${id} in ${wordsDir}\n`);
        process.exit(1);
        return;
      }
    }
  }
  if (!meetings.size) {
    process.stderr.write(`no <meeting>.<A-D>.words.xml files in ${wordsDir}\n`);
    process.exit(1);
    return;
  }

  const summaries = [];
  for (const [meeting, files] of meetings) {
    const { words, turns, summary } = buildMeeting(meeting, files, {
      maxGapSec: args.maxGapSec,
      oldTruthDir: args.oldTruthDir ? resolve(args.oldTruthDir) : null,
    });
    const slug = meeting.toLowerCase();
    const wordPath = join(outDir, `ami-${slug}.word-truth.json`);
    const turnPath = join(outDir, `ami-${slug}.turn-truth.json`);
    writeFileSync(wordPath, serializeIntervals(words));
    writeFileSync(turnPath, serializeIntervals(turns));
    summary.outputs = { wordTruth: wordPath, turnTruth: turnPath };
    summaries.push(summary);
    process.stdout.write(renderSummary(summary));
    process.stdout.write(`wrote ${wordPath}\nwrote ${turnPath}\n\n`);
  }

  if (args.report) {
    writeFileSync(args.report, `${JSON.stringify({ meetings: summaries }, null, 2)}\n`);
    process.stdout.write(`wrote ${resolve(args.report)}\n`);
  }
  process.stdout.write(
    'NOTE: ami-*.speaker-truth.json (segment layer) is left untouched on purpose — ' +
      'published numbers reference it.\n'
  );
}

if (import.meta.url === `file://${process.argv[1]}`) main();
