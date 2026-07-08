// LUM-0056 — vendor adapters for the bakeoff.
//
// Every adapter normalizes to the same shape so the scorer is vendor-agnostic:
//   transcribe(clipPath, { language }) -> {
//     transcript: string,                      // full hypothesis text
//     turns: [{ speaker, startMs, endMs }],    // diarization (may be [])
//     model: string,                           // model/version, for cache key + report
//     costUsd: number|null,
//     latencyMs: number|null,
//   }
//
// Real vendors need a server-only API key (see .env.example). Adapters whose key
// is absent report themselves unavailable so the runner skips them (never abort
// the whole batch — eng review F8).

import { readFileSync } from 'node:fs';

/** In-repo fake: deterministic output for tests and a dry-run smoke of the pipeline. */
export class FakeVendorAdapter {
  constructor({ id = 'fake', transcript = 'hello world', turns = null } = {}) {
    this.id = id;
    this._transcript = transcript;
    this._turns = turns;
  }
  available() {
    return true;
  }
  async transcribe(clipPath, { language } = {}) {
    const bytes = readFileSync(clipPath).length; // touch the file so a bad path fails
    return {
      transcript: this._transcript,
      turns: this._turns ?? [{ speaker: 'S1', startMs: 0, endMs: 1000 }],
      model: `fake-1 (${language ?? 'auto'}, ${bytes}B)`,
      costUsd: 0,
      latencyMs: 0,
    };
  }
}

// ── Real adapters ────────────────────────────────────────────────────────────
// Structured from the July-2026 vendor research. The HTTP shapes below are the
// documented contracts; they stay UNVERIFIED until a key is present and the
// runner exercises them (the runner records which vendors actually ran). Keep
// each one small and normalize into the shared shape above.

/** Group per-token speaker labels into {speaker,startMs,endMs} turns. */
export function tokensToTurns(tokens) {
  const turns = [];
  for (const t of tokens ?? []) {
    const spk = t.speaker != null ? String(t.speaker) : null;
    const startMs = t.start_ms ?? t.startMs;
    const endMs = t.end_ms ?? t.endMs;
    if (spk == null || startMs == null || endMs == null) continue;
    const last = turns[turns.length - 1];
    if (last && last.speaker === spk && startMs - last.endMs < 1000) {
      last.endMs = endMs; // extend the current turn
    } else {
      turns.push({ speaker: spk, startMs, endMs });
    }
  }
  return turns;
}

const SONIOX_BASE = 'https://api.soniox.com/v1';

export class SonioxBatchAdapter {
  constructor({
    apiKey = process.env.LUMEN_SONIOX_API_KEY,
    model = process.env.LUMEN_SONIOX_MODEL,
  } = {}) {
    this.id = 'soniox';
    this.apiKey = apiKey;
    this.model = model || 'stt-async-v5';
  }
  available() {
    return Boolean(this.apiKey);
  }
  async #req(path, opts = {}) {
    const r = await fetch(`${SONIOX_BASE}${path}`, {
      ...opts,
      headers: { Authorization: `Bearer ${this.apiKey}`, ...(opts.headers ?? {}) },
    });
    if (!r.ok) throw new Error(`soniox ${path} → ${r.status} ${(await r.text()).slice(0, 200)}`);
    return r.json();
  }
  async transcribe(clipPath, { language } = {}) {
    if (!this.available()) throw new Error('LUMEN_SONIOX_API_KEY not set');
    const { readFile } = await import('node:fs/promises');
    const { setTimeout: sleep } = await import('node:timers/promises');
    const t0 = Date.now();

    // 1. upload file (multipart field "file")
    const form = new FormData();
    form.append('file', new Blob([await readFile(clipPath)]), 'clip.wav');
    const uploaded = await this.#req('/files', { method: 'POST', body: form });

    // 2. create transcription — diarization + multilingual auto-detect on;
    //    pass a language hint only when the owner labeled one.
    const body = {
      file_id: uploaded.id,
      model: this.model,
      enable_speaker_diarization: true,
      enable_language_identification: true,
    };
    if (language && language !== 'auto') body.language_hints = language.split('+');
    const created = await this.#req('/transcriptions', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    });

    // 3. poll to completion
    let obj = created;
    for (let i = 0; i < 120 && !['completed', 'error', 'failed'].includes(obj.status); i += 1) {
      await sleep(2000);
      obj = await this.#req(`/transcriptions/${created.id}`);
    }
    if (obj.status !== 'completed') {
      throw new Error(
        `soniox transcription ${obj.status}: ${obj.error_message ?? obj.error ?? ''}`
      );
    }

    // 4. fetch transcript → normalize
    const result = await this.#req(`/transcriptions/${created.id}/transcript`);
    return {
      transcript: result.text ?? '',
      turns: tokensToTurns(result.tokens),
      model: this.model,
      costUsd: null,
      latencyMs: Date.now() - t0,
    };
  }
}

/** Turn a list of {speaker, startMs, endMs} word-spans into merged turns. */
function spansToTurns(spans) {
  const turns = [];
  for (const s of spans) {
    if (s.speaker == null || s.startMs == null || s.endMs == null) continue;
    const last = turns[turns.length - 1];
    if (last && last.speaker === s.speaker && s.startMs - last.endMs < 1000) last.endMs = s.endMs;
    else turns.push({ speaker: String(s.speaker), startMs: s.startMs, endMs: s.endMs });
  }
  return turns;
}

// Gladia v2: upload → pre-recorded (diarization + auto language) → poll result.
export class GladiaAdapter {
  constructor({ apiKey = process.env.LUMEN_GLADIA_API_KEY } = {}) {
    this.id = 'gladia';
    this.apiKey = apiKey;
  }
  available() {
    return Boolean(this.apiKey);
  }
  async transcribe(clipPath, { language } = {}) {
    if (!this.available()) throw new Error('LUMEN_GLADIA_API_KEY not set');
    const { readFile } = await import('node:fs/promises');
    const { setTimeout: sleep } = await import('node:timers/promises');
    const H = { 'x-gladia-key': this.apiKey };
    const t0 = Date.now();

    const form = new FormData();
    form.append('audio', new Blob([await readFile(clipPath)]), 'clip.wav');
    const up = await fetch('https://api.gladia.io/v2/upload', {
      method: 'POST',
      headers: H,
      body: form,
    });
    if (!up.ok) throw new Error(`gladia upload ${up.status} ${(await up.text()).slice(0, 200)}`);
    const { audio_url } = await up.json();

    const body = {
      audio_url,
      diarization: true,
      language_config: { languages: language && language !== 'auto' ? language.split('+') : [] },
    };
    const init = await fetch('https://api.gladia.io/v2/pre-recorded', {
      method: 'POST',
      headers: { ...H, 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    });
    if (!init.ok)
      throw new Error(`gladia init ${init.status} ${(await init.text()).slice(0, 200)}`);
    const { result_url } = await init.json();

    let data = null;
    for (let i = 0; i < 120; i += 1) {
      await sleep(2000);
      const r = await fetch(result_url, { headers: H });
      data = await r.json();
      if (data.status === 'done' || data.status === 'error') break;
    }
    if (data?.status !== 'done') throw new Error(`gladia status ${data?.status}`);

    const tr = data.result?.transcription ?? {};
    const turns = spansToTurns(
      (tr.utterances ?? []).map((u) => ({
        speaker: u.speaker,
        startMs: Math.round((u.start ?? 0) * 1000),
        endMs: Math.round((u.end ?? 0) * 1000),
      }))
    );
    return {
      transcript: tr.full_transcript ?? '',
      turns,
      model: 'solaria-1',
      costUsd: null,
      latencyMs: Date.now() - t0,
    };
  }
}

// ElevenLabs Scribe: single synchronous multipart call (no polling).
export class ElevenLabsScribeAdapter {
  constructor({
    apiKey = process.env.LUMEN_ELEVENLABS_API_KEY,
    model = process.env.LUMEN_ELEVENLABS_MODEL,
  } = {}) {
    this.id = 'elevenlabs';
    this.apiKey = apiKey;
    this.model = model || 'scribe_v1';
  }
  available() {
    return Boolean(this.apiKey);
  }
  async transcribe(clipPath, { language } = {}) {
    if (!this.available()) throw new Error('LUMEN_ELEVENLABS_API_KEY not set');
    const { readFile } = await import('node:fs/promises');
    const t0 = Date.now();
    const form = new FormData();
    form.append('file', new Blob([await readFile(clipPath)]), 'clip.wav');
    form.append('model_id', this.model);
    form.append('diarize', 'true');
    if (language && language !== 'auto' && !language.includes('+'))
      form.append('language_code', language);
    const r = await fetch('https://api.elevenlabs.io/v1/speech-to-text', {
      method: 'POST',
      headers: { 'xi-api-key': this.apiKey },
      body: form,
    });
    if (!r.ok) throw new Error(`elevenlabs ${r.status} ${(await r.text()).slice(0, 200)}`);
    const j = await r.json();
    const turns = spansToTurns(
      (j.words ?? []).map((w) => ({
        speaker: w.speaker_id,
        startMs: Math.round((w.start ?? 0) * 1000),
        endMs: Math.round((w.end ?? 0) * 1000),
      }))
    );
    return {
      transcript: j.text ?? '',
      turns,
      model: this.model,
      costUsd: null,
      latencyMs: Date.now() - t0,
    };
  }
}

// Speechmatics batch jobs API (config mirrors the app's apps/api batch adapter).
export class SpeechmaticsAdapter {
  constructor({
    apiKey = process.env.LUMEN_SPEECHMATICS_API_KEY,
    region = process.env.LUMEN_SPEECHMATICS_REGION,
  } = {}) {
    this.id = 'speechmatics';
    this.apiKey = apiKey;
    // Self-serve keys use the standard host; a region prefix (eu2/us) is only
    // for specific/enterprise deployments. Default to standard, override via env.
    this.base = region
      ? `https://${region}.asr.api.speechmatics.com/v2`
      : 'https://asr.api.speechmatics.com/v2';
  }
  available() {
    return Boolean(this.apiKey);
  }
  async transcribe(clipPath, { language } = {}) {
    if (!this.available()) throw new Error('LUMEN_SPEECHMATICS_API_KEY not set');
    const { readFile } = await import('node:fs/promises');
    const { setTimeout: sleep } = await import('node:timers/promises');
    const H = { Authorization: `Bearer ${this.apiKey}` };
    const t0 = Date.now();

    const langOne = language && language !== 'auto' && !language.includes('+') ? language : null;
    const config = langOne
      ? {
          type: 'transcription',
          transcription_config: {
            language: langOne,
            operating_point: 'enhanced',
            diarization: 'speaker',
          },
        }
      : {
          type: 'transcription',
          transcription_config: {
            language: 'auto',
            operating_point: 'enhanced',
            diarization: 'speaker',
          },
          language_identification_config: {
            low_confidence_action: 'allow',
            default_language: 'en',
          },
        };
    const form = new FormData();
    form.append('config', JSON.stringify(config));
    form.append(
      'data_file',
      new Blob([await readFile(clipPath)], { type: 'audio/wav' }),
      'clip.wav'
    );
    const submit = await fetch(`${this.base}/jobs`, { method: 'POST', headers: H, body: form });
    if (!submit.ok)
      throw new Error(
        `speechmatics submit ${submit.status} ${(await submit.text()).slice(0, 200)}`
      );
    const jobId = (await submit.json()).id;

    let status = 'running';
    for (let i = 0; i < 120 && status === 'running'; i += 1) {
      await sleep(2000);
      const j = await (await fetch(`${this.base}/jobs/${jobId}`, { headers: H })).json();
      status = j.job?.status ?? 'running';
    }
    if (status !== 'done') throw new Error(`speechmatics job ${status}`);

    const t = await (
      await fetch(`${this.base}/jobs/${jobId}/transcript?format=json-v2`, { headers: H })
    ).json();
    const words = (t.results ?? []).filter((r) => r.type === 'word');
    const transcript = words
      .map((w) => w.alternatives?.[0]?.content ?? '')
      .join(' ')
      .replace(/\s+([.,!?])/g, '$1');
    const turns = spansToTurns(
      words.map((w) => ({
        speaker: w.alternatives?.[0]?.speaker ?? 'S1',
        startMs: Math.round((w.start_time ?? 0) * 1000),
        endMs: Math.round((w.end_time ?? 0) * 1000),
      }))
    );
    return {
      transcript,
      turns,
      model: 'speechmatics-enhanced',
      costUsd: null,
      latencyMs: Date.now() - t0,
    };
  }
}

/** Registry of real adapters, in the research-recommended order. */
export function realAdapters() {
  return [
    new SonioxBatchAdapter(),
    new GladiaAdapter(),
    new ElevenLabsScribeAdapter(),
    new SpeechmaticsAdapter(),
  ];
}
