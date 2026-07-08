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

export class SonioxBatchAdapter {
  constructor({ apiKey = process.env.LUMEN_SONIOX_API_KEY } = {}) {
    this.id = 'soniox';
    this.apiKey = apiKey;
  }
  available() {
    return Boolean(this.apiKey);
  }
  async transcribe(_clipPath, { language } = {}) {
    if (!this.available()) throw new Error('LUMEN_SONIOX_API_KEY not set');
    // TODO(key): implement the Soniox async transcription upload + poll against
    // https://api.soniox.com — return { transcript, turns (speaker-diarized),
    // model:'stt-async-v3', costUsd, latencyMs }. Left unimplemented on purpose:
    // wiring a real vendor HTTP call we cannot run yet would be untested code.
    throw new Error(`soniox adapter not yet wired (language=${language ?? 'auto'})`);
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
