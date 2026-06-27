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

function normalizeLanguage(language: string): string {
  const trimmed = language.trim();
  return trimmed ? trimmed : 'auto';
}

function buildJobConfig(req: BatchTranscribeRequest): Record<string, unknown> {
  const language = normalizeLanguage(req.language);
  const operatingPoint = req.accuracy === 'standard' ? 'standard' : 'enhanced';
  if (!language || language === 'auto') {
    return {
      type: 'transcription',
      transcription_config: {
        language: 'auto',
        operating_point: operatingPoint,
        diarization: 'speaker',
      },
      language_identification_config: {
        low_confidence_action: 'allow',
        default_language: normalizeLanguage(req.fallbackLanguage) || 'en',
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
    form.set(
      'config',
      new Blob([JSON.stringify(buildJobConfig(req))], { type: 'application/json' })
    );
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
