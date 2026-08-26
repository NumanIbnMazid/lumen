import type {
  LanguageDetectionRequest,
  LanguageDetectionResult,
  LanguageDetector,
} from '@lumen/ai-providers';

/**
 * Deterministic language detector for tests + local dev (LUM-0051). The real
 * {@link HttpSpeechmaticsLanguageDetector} replaces this on the live path; the
 * capability seam is the same so `auto` resolution is testable without a vendor.
 */
export class FakeLanguageDetector implements LanguageDetector {
  constructor(private readonly primary = 'en') {}

  async detectLanguage(_req: LanguageDetectionRequest): Promise<LanguageDetectionResult> {
    return {
      primaryLanguage: this.primary,
      languages: [{ language: this.primary, confidence: 0.99 }],
    };
  }
}

function normLang(code: unknown): string {
  return typeof code === 'string' ? code.trim().toLowerCase() : '';
}

/**
 * Rolls a Speechmatics batch language-identification result into a
 * {@link LanguageDetectionResult}. Speechmatics runs LID as part of an
 * `language: "auto"` transcription job and tags each recognized token with its
 * `language` (+ ASR `confidence`) at `results[].alternatives[].language`; the
 * top-level `metadata.language_identification.error` carries LID failures
 * (`LOW_CONFIDENCE`, `NO_SPEECH`, …).
 *
 * We aggregate the per-token languages, weighting each by its confidence, and
 * rank them; each returned `confidence` is the language's **share** of the total
 * weighted tokens (0–1). That share is the natural signal for the caller's
 * confidence gate (`resolveEffectiveLanguage`): a monolingual clip yields a high
 * share, while a 50/50 code-switch yields ~0.5 for the top language — correctly
 * *below* a typical gate, so the caller falls back rather than force one language
 * onto a mixed session (the multilingual-first contract). A metadata error, or no
 * usable tokens, yields an empty result → "no confident detection".
 *
 * Pure + fully unit-tested; the HTTP job submission that produces `raw` is the
 * only owner-gated (billed vendor) part.
 */
export function summarizeSpeechmaticsLanguages(raw: unknown): LanguageDetectionResult {
  const empty: LanguageDetectionResult = { primaryLanguage: '', languages: [] };
  if (!raw || typeof raw !== 'object') return empty;
  const root = raw as {
    metadata?: { language_identification?: { error?: unknown } };
    results?: unknown;
  };

  const lidError = root.metadata?.language_identification?.error;
  if (typeof lidError === 'string' && lidError.trim() !== '') return empty;

  const results = Array.isArray(root.results) ? root.results : [];
  const weightByLang = new Map<string, number>();
  for (const r of results) {
    const alts =
      r && typeof r === 'object' && Array.isArray((r as { alternatives?: unknown }).alternatives)
        ? ((r as { alternatives: unknown[] }).alternatives as unknown[])
        : [];
    // A recognized token's language is on its first alternative; ranked LID
    // predictions (dedicated LID output) list one language per alternative — both
    // are handled by summing every alternative that carries a language.
    for (const a of alts) {
      if (!a || typeof a !== 'object') continue;
      const lang = normLang((a as { language?: unknown }).language);
      if (!lang) continue;
      const rawConf = (a as { confidence?: unknown }).confidence;
      const conf = typeof rawConf === 'number' && rawConf >= 0 ? rawConf : 1;
      weightByLang.set(lang, (weightByLang.get(lang) ?? 0) + conf);
    }
  }

  const total = [...weightByLang.values()].reduce((s, w) => s + w, 0);
  if (total <= 0) return empty;

  const languages = [...weightByLang.entries()]
    .map(([language, weight]) => ({ language, confidence: weight / total }))
    // Stable, deterministic ranking: by share desc, then language code asc.
    .sort((a, b) => b.confidence - a.confidence || a.language.localeCompare(b.language));

  return { primaryLanguage: languages[0]?.language ?? '', languages };
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/**
 * Speechmatics batch language-identification adapter (LUM-0051). Submits a short
 * `language: "auto"` transcription job and rolls the per-token language tags up
 * via {@link summarizeSpeechmaticsLanguages}. Mirrors the proven submit → poll →
 * fetch flow of `HttpSpeechmaticsBatchTranscriber`.
 *
 * ⚠️ Live verification is owner-gated (needs a real Speechmatics key + is billed).
 * COST NOTE: LID here runs a full transcription job, so using it *before* the main
 * transcription double-transcribes. Call it on a short audio prefix, or read the
 * detected language off the main auto-transcription's result instead, when the
 * routing flow allows — see the ticket.
 */
export class HttpSpeechmaticsLanguageDetector implements LanguageDetector {
  constructor(
    private readonly apiKey: string,
    /** Speechmatics region host segment, e.g. `eu1` / `us1` (from `LUMEN_SPEECHMATICS_REGION`). */
    private readonly region: string,
    private readonly pollIntervalMs = 900
  ) {}

  async detectLanguage(req: LanguageDetectionRequest): Promise<LanguageDetectionResult> {
    if (req.audio.byteLength === 0) throw new Error('language-detect audio is empty');
    const base = `https://${this.region}.asr.api.speechmatics.com/v2`;
    const config = {
      type: 'transcription',
      transcription_config: { language: 'auto', operating_point: 'standard' },
      language_identification_config: { low_confidence_action: 'allow' },
    };
    const form = new FormData();
    // Plain string field, never a Blob — a Blob is serialized as a *file* part and
    // Speechmatics answers `422 {"code":602,"message":"config in formData is required"}`.
    // Same defect as `batch.ts`; verified against the live API (LUM-0153).
    form.set('config', JSON.stringify(config));
    form.set('data_file', new Blob([req.audio], { type: 'audio/wav' }), 'lid.wav');

    const submit = await fetch(`${base}/jobs`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${this.apiKey}` },
      body: form,
    });
    if (!submit.ok) {
      const text = await submit.text().catch(() => '');
      throw new Error(`Speechmatics LID submit failed: ${submit.status} ${text.slice(0, 400)}`);
    }
    const jobId = ((await submit.json()) as { id?: string }).id;
    if (!jobId) throw new Error('Speechmatics LID submit missing job id');

    const started = Date.now();
    const maxWaitMs = 10 * 60 * 1000;
    for (;;) {
      if (Date.now() - started > maxWaitMs) throw new Error('Speechmatics LID job timed out');
      const poll = await fetch(`${base}/jobs/${encodeURIComponent(jobId)}`, {
        headers: { Authorization: `Bearer ${this.apiKey}` },
      });
      if (!poll.ok) throw new Error(`Speechmatics LID poll failed: ${poll.status}`);
      const detail = (await poll.json()) as { job?: { status?: string }; status?: string };
      const status = (detail.job?.status ?? detail.status ?? '').toLowerCase();
      if (status === 'done' || status === 'completed' || status === 'finished') break;
      if (status === 'failed' || status === 'rejected') {
        throw new Error(`Speechmatics LID job failed: ${status}`);
      }
      await sleep(this.pollIntervalMs);
    }

    const transcript = await fetch(
      `${base}/jobs/${encodeURIComponent(jobId)}/transcript?format=json-v2`,
      { headers: { Authorization: `Bearer ${this.apiKey}` } }
    );
    if (!transcript.ok) {
      throw new Error(`Speechmatics LID transcript fetch failed: ${transcript.status}`);
    }
    return summarizeSpeechmaticsLanguages(await transcript.json());
  }
}
