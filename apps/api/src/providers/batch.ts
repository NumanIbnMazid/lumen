import type { SpeechmaticsRegion } from '@lumen/shared-contracts';

export interface BatchTranscribeRequest {
  meetingId: string;
  durationSeconds: number;
  accuracy: 'standard' | 'enhanced';
  language: string;
  fallbackLanguage: string;
  region: SpeechmaticsRegion;
  audio: Uint8Array;
}

export interface BatchTranscribeResult {
  jobId: string;
  transcript: unknown;
}

export interface BatchTranscriber {
  transcribe(req: BatchTranscribeRequest): Promise<BatchTranscribeResult>;
}

export class FakeBatchTranscriber implements BatchTranscriber {
  public calls = 0;
  async transcribe(req: BatchTranscribeRequest): Promise<BatchTranscribeResult> {
    this.calls += 1;
    return {
      jobId: `fake-batch-${req.meetingId}-${this.calls}`,
      transcript: {
        results: [
          {
            alternatives: [
              {
                content: 'fake batch transcript',
                speaker: 'S1',
                language: req.fallbackLanguage,
                time: 0,
                end_time: Math.max(1, req.durationSeconds),
              },
            ],
          },
        ],
      },
    };
  }
}

function batchBaseUrl(region: SpeechmaticsRegion): string {
  return `https://${region}.asr.api.speechmatics.com/v2`;
}

/**
 * Language tags the product offers that are NOT the tag Speechmatics uses for the same
 * language. Verified against the live API on 2026-07-29:
 *   `zh`  -> 400 `Languagepack 'zh' is not supported`
 *   `cmn` -> 201 (Mandarin), `yue` -> 201 (Cantonese)
 * Both language pickers offer `zh` (`Settings.tsx:1200`,
 * `RecordingInputControls.tsx:60`), so without this mapping a Chinese user's batch
 * transcription fails outright. Mandarin is the safe reading of a bare `zh`.
 */
const VENDOR_LANGUAGE_ALIASES: Readonly<Record<string, string>> = { zh: 'cmn' };

function normalizeLanguage(language: string): string {
  const trimmed = language.trim().toLowerCase();
  if (!trimmed) return 'auto';
  return VENDOR_LANGUAGE_ALIASES[trimmed] ?? trimmed;
}

function buildJobConfig(req: BatchTranscribeRequest): Record<string, unknown> {
  const language = normalizeLanguage(req.language);
  const operatingPoint = req.accuracy === 'standard' ? 'standard' : 'enhanced';
  if (language === 'auto') {
    return {
      type: 'transcription',
      transcription_config: {
        language: 'auto',
        operating_point: operatingPoint,
        diarization: 'speaker',
      },
      // `default_language` is deliberately NOT sent. Two independent reasons:
      //
      // 1. Correctness. The only value available to put there is `fallbackLanguage`,
      //    which the desktop fills from `settings.summary_output_language` — the
      //    *recap output* preference. That says nothing about the language people
      //    spoke, so asserting it as the ASR fallback is the same category error as
      //    LUM-0158, just smaller.
      // 2. It is rejected for real users. The vendor supports a *narrower* language set
      //    for identification than for transcription, and answers 400 for the rest:
      //      `default_language: "bn"` -> 400 `default_language bn is not supported for
      //      language identification`   (while `language: "bn"` transcription -> 201)
      //    Both pickers offer Bengali, so a Bengali user got a hard failure on every
      //    managed batch job. Omitting the field is accepted (verified 201) and needs
      //    no hand-maintained allowlist that would rot the next time the vendor's LID
      //    coverage changes.
      //
      // `low_confidence_action: 'allow'` means a low-confidence identification is used
      // anyway, so the field was rarely load-bearing even when it was accepted.
      language_identification_config: {
        low_confidence_action: 'allow',
      },
    };
  }
  return {
    type: 'transcription',
    transcription_config: {
      language,
      operating_point: operatingPoint,
      diarization: 'speaker',
    },
  };
}

async function sleep(ms: number): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, ms));
}

export class HttpSpeechmaticsBatchTranscriber implements BatchTranscriber {
  constructor(private readonly apiKey: string) {}

  async transcribe(req: BatchTranscribeRequest): Promise<BatchTranscribeResult> {
    if (req.audio.byteLength === 0) throw new Error('batch audio is empty');
    const base = batchBaseUrl(req.region);
    const form = new FormData();
    // `config` MUST be a plain string form field, never a Blob. A Blob value is
    // serialized as a *file* part (`filename="blob"`), and Speechmatics then rejects the
    // whole submit with `422 {"code":602,"message":"config in formData is required"}` —
    // it only reads `config` from non-file fields. Their own reference request is
    // `-F config='{...}' -F data_file=@audio.wav`: field, then file. See batch.test.ts,
    // which asserts on the serialized multipart wire bytes rather than on FormData.get().
    form.set('config', JSON.stringify(buildJobConfig(req)));
    form.set('data_file', new Blob([req.audio], { type: 'audio/wav' }), 'session.wav');
    const submit = await fetch(`${base}/jobs`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${this.apiKey}` },
      body: form,
    });
    if (!submit.ok) {
      const text = await submit.text().catch(() => '');
      throw new Error(`Speechmatics batch submit failed: ${submit.status} ${text.slice(0, 400)}`);
    }
    const submitted = (await submit.json()) as { id?: string };
    const jobId = submitted.id;
    if (!jobId) throw new Error('Speechmatics batch submit missing job id');

    const started = Date.now();
    const maxWaitMs = 60 * 60 * 1000;
    for (;;) {
      if (Date.now() - started > maxWaitMs) throw new Error('Speechmatics batch job timed out');
      const poll = await fetch(`${base}/jobs/${encodeURIComponent(jobId)}`, {
        headers: { Authorization: `Bearer ${this.apiKey}` },
      });
      if (!poll.ok) throw new Error(`Speechmatics batch poll failed: ${poll.status}`);
      const detail = (await poll.json()) as { job?: { status?: string }; status?: string };
      const status = (detail.job?.status ?? detail.status ?? '').toLowerCase();
      if (status === 'done' || status === 'completed' || status === 'finished') break;
      if (status === 'failed' || status === 'rejected') {
        throw new Error(`Speechmatics batch job failed: ${status}`);
      }
      await sleep(900);
    }

    const transcript = await fetch(
      `${base}/jobs/${encodeURIComponent(jobId)}/transcript?format=json-v2`,
      { headers: { Authorization: `Bearer ${this.apiKey}` } }
    );
    if (!transcript.ok) {
      const text = await transcript.text().catch(() => '');
      throw new Error(
        `Speechmatics transcript fetch failed: ${transcript.status} ${text.slice(0, 400)}`
      );
    }
    return { jobId, transcript: await transcript.json() };
  }
}
