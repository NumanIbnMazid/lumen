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

// Same skeleton pattern for the rest; the runner treats an unavailable/throwing
// adapter as "skipped", so these are safe to register before they are wired.
export class GladiaAdapter {
  constructor({ apiKey = process.env.LUMEN_GLADIA_API_KEY } = {}) {
    this.id = 'gladia';
    this.apiKey = apiKey;
  }
  available() {
    return Boolean(this.apiKey);
  }
  async transcribe() {
    throw new Error('gladia adapter not yet wired');
  }
}

export class SpeechmaticsAdapter {
  constructor({ apiKey = process.env.LUMEN_SPEECHMATICS_API_KEY } = {}) {
    this.id = 'speechmatics';
    this.apiKey = apiKey;
  }
  available() {
    return Boolean(this.apiKey);
  }
  async transcribe() {
    throw new Error('speechmatics adapter not yet wired');
  }
}

export class ElevenLabsScribeAdapter {
  constructor({ apiKey = process.env.LUMEN_ELEVENLABS_API_KEY } = {}) {
    this.id = 'elevenlabs';
    this.apiKey = apiKey;
  }
  available() {
    return Boolean(this.apiKey);
  }
  async transcribe() {
    throw new Error('elevenlabs adapter not yet wired');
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
