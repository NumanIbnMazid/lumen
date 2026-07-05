/**
 * Speech-quality benchmark core (LUM-0032).
 *
 * Pure metric math + fixture/report shapes for the Bengali/code-switching STT
 * benchmark. No I/O here: a runner (scripts) walks a fixtures directory and
 * feeds `scoreFixture`/`buildReport`. Real Bengali audio slots in later — the
 * fixture manifest carries hypothesis text produced by any vendor, so the
 * scoring pipeline is fully testable with synthetic text-only fixtures today.
 *
 * Metrics:
 * - WER: word error rate over normalized word tokens.
 * - CER: character error rate over GRAPHEME CLUSTERS (Intl.Segmenter), so
 *   Bengali combining signs (e.g. কি = ক + ি) count as one unit, matching how
 *   readers perceive errors.
 * - DER: placeholder slot — diarization scoring needs time-aligned segments,
 *   which the manifest reserves but the scaffold does not compute yet.
 */

/** One benchmark case: reference truth vs a vendor's hypothesis. */
export interface BenchmarkFixture {
  id: string;
  /** BCP-47, e.g. "bn", "bn-BD", "en". */
  language: string;
  /** True when the reference mixes scripts/languages (Bengali+English). */
  codeSwitching: boolean;
  /** Ground-truth transcript. */
  reference: string;
  /** Vendor output being scored. */
  hypothesis: string;
  /** Vendor that produced the hypothesis (open id, matches VendorId). */
  vendorId: string;
  /** Optional capture hooks — filled by the runner when it has real calls. */
  latencyMs?: number;
  estCostUsd?: number;
  /** Reserved for DER once time-aligned diarization fixtures exist. */
  audioPath?: string;
}

/** Substitution/deletion/insertion breakdown from edit-distance alignment. */
export interface EditStats {
  substitutions: number;
  deletions: number;
  insertions: number;
  /** Reference length in scoring units (words or graphemes). */
  referenceLength: number;
  /** errors / referenceLength; 0 when both sides are empty; >1 possible. */
  rate: number;
}

export interface FixtureScore {
  id: string;
  language: string;
  codeSwitching: boolean;
  vendorId: string;
  wer: EditStats;
  cer: EditStats;
  /** Not computed by the scaffold; null until diarization scoring lands. */
  der: null;
  latencyMs: number | null;
  estCostUsd: number | null;
}

export interface BenchmarkReport {
  generatedAt: number;
  fixtureCount: number;
  scores: FixtureScore[];
  /** Micro-averaged over total errors / total reference units. */
  overall: { wer: number; cer: number };
  /** Same micro-average, restricted to code-switching fixtures (null if none). */
  codeSwitching: { wer: number; cer: number } | null;
  byVendor: { vendorId: string; fixtureCount: number; wer: number; cer: number }[];
}

/**
 * Normalize for scoring: lowercase (no-op for Bengali), strip common
 * punctuation (Latin + Bengali danda), collapse whitespace. Deliberately keeps
 * digits and mixed-script tokens intact so code-switching errors stay visible.
 */
export function normalizeTranscript(text: string): string {
  return text
    .toLowerCase()
    .replace(/[.,!?;:"'“”‘’()[\]{}—–।॥]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim();
}

/** Word tokens for WER. Empty string → empty list (never ['']). */
export function wordTokens(text: string): string[] {
  const normalized = normalizeTranscript(text);
  return normalized.length === 0 ? [] : normalized.split(' ');
}

/**
 * Grapheme-cluster tokens for CER (whitespace excluded). Uses Intl.Segmenter so
 * Bengali consonant+vowel-sign sequences count as one perceived character.
 */
export function graphemeTokens(text: string): string[] {
  const normalized = normalizeTranscript(text).replace(/ /g, '');
  if (normalized.length === 0) return [];
  const segmenter = new Intl.Segmenter(undefined, { granularity: 'grapheme' });
  return [...segmenter.segment(normalized)].map((s) => s.segment);
}

/**
 * Levenshtein alignment with S/D/I counts (two-row DP, O(len(a)*len(b))).
 * `a` is the reference, `b` the hypothesis.
 */
export function editStats(a: readonly string[], b: readonly string[]): EditStats {
  const rows = a.length + 1;
  const cols = b.length + 1;
  // cost[i][j] packs {dist, subs, dels, ins}; keep flat arrays for speed.
  let prev = new Array<number>(cols);
  let curr = new Array<number>(cols);
  // Track operation counts alongside distance via parallel rows.
  let prevOps: { s: number; d: number; i: number }[] = new Array(cols);
  let currOps: { s: number; d: number; i: number }[] = new Array(cols);
  for (let j = 0; j < cols; j++) {
    prev[j] = j;
    prevOps[j] = { s: 0, d: 0, i: j };
  }
  for (let i = 1; i < rows; i++) {
    curr[0] = i;
    currOps[0] = { s: 0, d: i, i: 0 };
    for (let j = 1; j < cols; j++) {
      const match = a[i - 1] === b[j - 1];
      const subCost = (prev[j - 1] ?? 0) + (match ? 0 : 1);
      const delCost = (prev[j] ?? 0) + 1;
      const insCost = (curr[j - 1] ?? 0) + 1;
      const best = Math.min(subCost, delCost, insCost);
      curr[j] = best;
      const po = prevOps[j - 1] as { s: number; d: number; i: number };
      const pd = prevOps[j] as { s: number; d: number; i: number };
      const pi = currOps[j - 1] as { s: number; d: number; i: number };
      if (best === subCost) {
        currOps[j] = match ? { ...po } : { s: po.s + 1, d: po.d, i: po.i };
      } else if (best === delCost) {
        currOps[j] = { s: pd.s, d: pd.d + 1, i: pd.i };
      } else {
        currOps[j] = { s: pi.s, d: pi.d, i: pi.i + 1 };
      }
    }
    [prev, curr] = [curr, prev];
    [prevOps, currOps] = [currOps, prevOps];
  }
  const ops = prevOps[cols - 1] as { s: number; d: number; i: number };
  const errors = ops.s + ops.d + ops.i;
  const referenceLength = a.length;
  // Empty reference: rate is 0 for an empty hypothesis, else errors count as
  // pure insertions against a floor of 1 so the rate stays finite and honest.
  const denominator = referenceLength === 0 ? Math.max(1, errors) : referenceLength;
  return {
    substitutions: ops.s,
    deletions: ops.d,
    insertions: ops.i,
    referenceLength,
    rate: errors === 0 ? 0 : errors / denominator,
  };
}

/** Word error rate over normalized word tokens. */
export function wer(reference: string, hypothesis: string): EditStats {
  return editStats(wordTokens(reference), wordTokens(hypothesis));
}

/** Character (grapheme) error rate, whitespace excluded. */
export function cer(reference: string, hypothesis: string): EditStats {
  return editStats(graphemeTokens(reference), graphemeTokens(hypothesis));
}

export function scoreFixture(fixture: BenchmarkFixture): FixtureScore {
  return {
    id: fixture.id,
    language: fixture.language,
    codeSwitching: fixture.codeSwitching,
    vendorId: fixture.vendorId,
    wer: wer(fixture.reference, fixture.hypothesis),
    cer: cer(fixture.reference, fixture.hypothesis),
    der: null,
    latencyMs: fixture.latencyMs ?? null,
    estCostUsd: fixture.estCostUsd ?? null,
  };
}

function microAverage(scores: readonly FixtureScore[], pick: (s: FixtureScore) => EditStats) {
  let errors = 0;
  let units = 0;
  for (const s of scores) {
    const stats = pick(s);
    errors += stats.substitutions + stats.deletions + stats.insertions;
    units += stats.referenceLength;
  }
  return units === 0 ? 0 : errors / units;
}

export function buildReport(fixtures: readonly BenchmarkFixture[], at: number): BenchmarkReport {
  const scores = fixtures.map(scoreFixture);
  const cs = scores.filter((s) => s.codeSwitching);
  const vendorIds = [...new Set(scores.map((s) => s.vendorId))].sort();
  return {
    generatedAt: at,
    fixtureCount: scores.length,
    scores,
    overall: {
      wer: microAverage(scores, (s) => s.wer),
      cer: microAverage(scores, (s) => s.cer),
    },
    codeSwitching:
      cs.length === 0
        ? null
        : { wer: microAverage(cs, (s) => s.wer), cer: microAverage(cs, (s) => s.cer) },
    byVendor: vendorIds.map((vendorId) => {
      const vs = scores.filter((s) => s.vendorId === vendorId);
      return {
        vendorId,
        fixtureCount: vs.length,
        wer: microAverage(vs, (s) => s.wer),
        cer: microAverage(vs, (s) => s.cer),
      };
    }),
  };
}

/**
 * Parse + validate a fixtures manifest (JSON array of BenchmarkFixture).
 * Throws with a fixture-indexed message on the first structural problem so the
 * CLI fails loudly instead of scoring garbage. Offline scoring requires a
 * non-empty `hypothesis` on every fixture (live runners fill it from a vendor).
 */
export function parseFixtureManifest(json: string): BenchmarkFixture[] {
  let raw: unknown;
  try {
    raw = JSON.parse(json);
  } catch (err) {
    throw new Error(`manifest is not valid JSON: ${err instanceof Error ? err.message : err}`);
  }
  if (!Array.isArray(raw)) throw new Error('manifest must be a JSON array of fixtures');
  return raw.map((item, index) => {
    const at = `fixture[${index}]`;
    if (typeof item !== 'object' || item === null) throw new Error(`${at} must be an object`);
    const f = item as Record<string, unknown>;
    for (const key of ['id', 'language', 'reference', 'hypothesis', 'vendorId'] as const) {
      if (typeof f[key] !== 'string' || f[key].length === 0) {
        throw new Error(`${at}.${key} must be a non-empty string`);
      }
    }
    if (typeof f.codeSwitching !== 'boolean') {
      throw new Error(`${at}.codeSwitching must be a boolean`);
    }
    const fixture: BenchmarkFixture = {
      id: f.id as string,
      language: f.language as string,
      codeSwitching: f.codeSwitching,
      reference: f.reference as string,
      hypothesis: f.hypothesis as string,
      vendorId: f.vendorId as string,
    };
    if (typeof f.latencyMs === 'number') fixture.latencyMs = f.latencyMs;
    if (typeof f.estCostUsd === 'number') fixture.estCostUsd = f.estCostUsd;
    if (typeof f.audioPath === 'string') fixture.audioPath = f.audioPath;
    return fixture;
  });
}

/** Render the report as a compact markdown table (runner writes it to disk). */
export function renderReportMarkdown(report: BenchmarkReport): string {
  const pct = (x: number) => `${(x * 100).toFixed(1)}%`;
  const lines = [
    '# Speech benchmark report',
    '',
    `Fixtures: ${report.fixtureCount} · overall WER ${pct(report.overall.wer)} · CER ${pct(report.overall.cer)}`,
    report.codeSwitching
      ? `Code-switching subset: WER ${pct(report.codeSwitching.wer)} · CER ${pct(report.codeSwitching.cer)}`
      : 'Code-switching subset: (no fixtures)',
    '',
    '| vendor | fixtures | WER | CER |',
    '|--------|----------|-----|-----|',
    ...report.byVendor.map(
      (v) => `| ${v.vendorId} | ${v.fixtureCount} | ${pct(v.wer)} | ${pct(v.cer)} |`
    ),
    '',
    '| fixture | lang | code-switch | vendor | WER | CER |',
    '|---------|------|-------------|--------|-----|-----|',
    ...report.scores.map(
      (s) =>
        `| ${s.id} | ${s.language} | ${s.codeSwitching ? 'yes' : 'no'} | ${s.vendorId} | ${pct(s.wer.rate)} | ${pct(s.cer.rate)} |`
    ),
  ];
  return `${lines.join('\n')}\n`;
}
