#!/usr/bin/env node
/**
 * Credentialed, paced live-STT protocol probe (LUM-0088).
 *
 * Sends the same PCM16/16 kHz/mono WAV to every implemented Lumen live vendor
 * at audio-clock pace and records partial/final/completion timing. This is a
 * wire-contract verifier, not a replacement for the native file-as-mic run:
 * Lumen's local speaker engine still needs its independent DER gate.
 *
 * Secrets are read from process env or the repo .env and are never written to
 * the event ledger. Third-party audio stays outside Git.
 */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { WebSocket } from 'ws';

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');
const DEFAULT_TIMEOUT_MS = 15_000;
const PCM_BYTES_PER_MS = 32;

function parseArgs(argv) {
  const out = {
    vendor: 'all',
    file: '',
    seconds: 24,
    language: 'en',
    out: '',
    reference: '',
    chunkMs: 100,
    sonioxStopMode: 'eos',
  };
  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index];
    if (arg === '--') continue;
    if (arg === '--vendor') out.vendor = argv[++index] ?? out.vendor;
    else if (arg === '--file') out.file = argv[++index] ?? '';
    else if (arg === '--seconds') out.seconds = Number(argv[++index]);
    else if (arg === '--language') out.language = argv[++index] ?? 'en';
    else if (arg === '--out') out.out = argv[++index] ?? '';
    else if (arg === '--reference') out.reference = argv[++index] ?? '';
    else if (arg === '--chunk-ms') out.chunkMs = Number(argv[++index]);
    else if (arg === '--soniox-stop-mode') out.sonioxStopMode = argv[++index] ?? out.sonioxStopMode;
    else throw new Error(`unknown argument: ${arg}`);
  }
  if (!out.file) throw new Error('--file is required');
  if (!Number.isFinite(out.seconds) || out.seconds <= 0 || out.seconds > 180) {
    throw new Error('--seconds must be within 0–180');
  }
  if (!Number.isInteger(out.chunkMs) || out.chunkMs < 20 || out.chunkMs > 1_000) {
    throw new Error('--chunk-ms must be an integer within 20–1000');
  }
  if (!['eos', 'finalize-eos', 'finalize-close'].includes(out.sonioxStopMode)) {
    throw new Error('--soniox-stop-mode must be eos, finalize-eos, or finalize-close');
  }
  const vendors = out.vendor === 'all' ? ['speechmatics', 'soniox', 'elevenlabs'] : [out.vendor];
  for (const vendor of vendors) {
    if (!['speechmatics', 'soniox', 'elevenlabs'].includes(vendor)) {
      throw new Error(`unsupported live vendor: ${vendor}`);
    }
  }
  return { ...out, vendors };
}

function loadRepoEnv() {
  const path = resolve(repoRoot, '.env');
  if (!existsSync(path)) return;
  for (const raw of readFileSync(path, 'utf8').split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    const equals = line.indexOf('=');
    if (equals <= 0) continue;
    const key = line.slice(0, equals).trim();
    if (process.env[key] !== undefined) continue;
    let value = line.slice(equals + 1).trim();
    if (
      value.length >= 2 &&
      ((value.startsWith('"') && value.endsWith('"')) ||
        (value.startsWith("'") && value.endsWith("'")))
    ) {
      value = value.slice(1, -1);
    }
    process.env[key] = value;
  }
}

function readPcm16Wav(path, maxSeconds) {
  const wav = readFileSync(path);
  if (wav.toString('ascii', 0, 4) !== 'RIFF' || wav.toString('ascii', 8, 12) !== 'WAVE') {
    throw new Error('fixture must be a RIFF/WAVE file');
  }
  let format = null;
  let pcm = null;
  for (let offset = 12; offset + 8 <= wav.length; ) {
    const id = wav.toString('ascii', offset, offset + 4);
    const size = wav.readUInt32LE(offset + 4);
    const start = offset + 8;
    const end = Math.min(wav.length, start + size);
    if (id === 'fmt ' && size >= 16) {
      format = {
        encoding: wav.readUInt16LE(start),
        channels: wav.readUInt16LE(start + 2),
        sampleRate: wav.readUInt32LE(start + 4),
        bitsPerSample: wav.readUInt16LE(start + 14),
      };
    } else if (id === 'data') {
      pcm = wav.subarray(start, end);
    }
    offset = start + size + (size % 2);
  }
  if (!format || !pcm) throw new Error('fixture is missing fmt or data');
  if (
    format.encoding !== 1 ||
    format.channels !== 1 ||
    format.sampleRate !== 16_000 ||
    format.bitsPerSample !== 16
  ) {
    throw new Error(
      `fixture must be PCM16/mono/16k (got encoding=${format.encoding}, channels=${format.channels}, rate=${format.sampleRate}, bits=${format.bitsPerSample})`
    );
  }
  const requestedBytes = Math.floor(maxSeconds * 16_000) * 2;
  const audio = pcm.subarray(0, Math.min(pcm.length, requestedBytes));
  return {
    audio,
    durationMs: audio.length / PCM_BYTES_PER_MS,
    fixtureDurationMs: pcm.length / PCM_BYTES_PER_MS,
  };
}

function readExactReference(path) {
  if (!path) return '';
  const text = readFileSync(path, 'utf8').trim();
  if (!text) throw new Error('--reference must contain the exact selected waveform transcript');
  return text;
}

function normalizeWords(text) {
  return (
    text
      .toLowerCase()
      .normalize('NFKC')
      // Keep combining marks: Bengali and many other scripts encode vowel signs,
      // virama, and related distinctions as \p{M}. Dropping them can collapse
      // genuinely different words and under-report WER.
      .replace(/[^\p{L}\p{M}\p{N}' ]+/gu, ' ')
      .split(/\s+/)
      .filter(Boolean)
  );
}

function errorRate(ref, hyp) {
  if (ref.length === 0) return null;
  let prior = Array.from({ length: hyp.length + 1 }, (_, index) => index);
  for (let i = 1; i <= ref.length; i += 1) {
    const next = [i];
    for (let j = 1; j <= hyp.length; j += 1) {
      next[j] = Math.min(
        next[j - 1] + 1,
        prior[j] + 1,
        prior[j - 1] + Number(ref[i - 1] !== hyp[j - 1])
      );
    }
    prior = next;
  }
  return prior[hyp.length] / ref.length;
}

function wordErrorRate(reference, hypothesis) {
  return errorRate(normalizeWords(reference), normalizeWords(hypothesis));
}

function normalizeCharacters(text) {
  // CER is over NFKC Unicode code points, excluding whitespace and punctuation.
  // Keeping marks is essential for Indic scripts: a vowel-sign substitution
  // must remain visible even when the surrounding consonants are identical.
  return Array.from(
    text
      .toLowerCase()
      .normalize('NFKC')
      .replace(/[^\p{L}\p{M}\p{N}]+/gu, '')
  );
}

function characterErrorRate(reference, hypothesis) {
  return errorRate(normalizeCharacters(reference), normalizeCharacters(hypothesis));
}

function partialRevisionMetrics(events) {
  let partialCount = 0;
  let nonMonotonicRevisionCount = 0;
  let maxRetractedCharacters = 0;
  let previous = null;
  for (const event of events) {
    if (event.type === 'final') {
      previous = null;
      continue;
    }
    if (event.type !== 'partial' || typeof event.text !== 'string') continue;
    partialCount += 1;
    const current = normalizeCharacters(event.text);
    if (previous === null) {
      previous = current;
      continue;
    }
    let common = 0;
    while (
      common < previous.length &&
      common < current.length &&
      previous[common] === current[common]
    ) {
      common += 1;
    }
    const retracted = previous.length - common;
    if (retracted > 0) {
      nonMonotonicRevisionCount += 1;
      maxRetractedCharacters = Math.max(maxRetractedCharacters, retracted);
    }
    previous = current;
  }
  return {
    partialCount,
    nonMonotonicRevisionCount,
    maxRetractedCharacters,
  };
}

const sleep = (ms) => new Promise((resolveSleep) => setTimeout(resolveSleep, Math.max(0, ms)));

async function paceAudio(audio, chunkMs, send, startedAt = performance.now()) {
  const chunkBytes = chunkMs * PCM_BYTES_PER_MS;
  let sequence = 0;
  for (let offset = 0; offset < audio.length; offset += chunkBytes) {
    const target = startedAt + offset / PCM_BYTES_PER_MS;
    await sleep(target - performance.now());
    const chunk = audio.subarray(offset, Math.min(audio.length, offset + chunkBytes));
    sequence += 1;
    await send(chunk, sequence);
  }
  return { startedAt, sequence };
}

function safeJson(raw) {
  try {
    return JSON.parse(raw.toString('utf8'));
  } catch {
    return null;
  }
}

function makeLedger(vendor) {
  return {
    vendor,
    status: 'running',
    model: '',
    durationMs: 0,
    transcript: '',
    speakers: [],
    firstPartialMs: null,
    firstFinalMs: null,
    completionMs: null,
    finalArrivalLagMs: [],
    nativeScoreKind: null,
    nativeScoreValues: [],
    events: [],
  };
}

function meanNativeScore(values, predicate) {
  const valid = values.filter(
    (value) => typeof value === 'number' && Number.isFinite(value) && predicate(value)
  );
  if (valid.length === 0) return null;
  return valid.reduce((sum, value) => sum + value, 0) / valid.length;
}

function noteEvent(ledger, startedAt, type, data = {}) {
  const receivedAtMs = Math.round(performance.now() - startedAt);
  ledger.events.push({ type, receivedAtMs, ...data });
  if (type === 'partial' && ledger.firstPartialMs === null) ledger.firstPartialMs = receivedAtMs;
  if (type === 'final' && ledger.firstFinalMs === null) ledger.firstFinalMs = receivedAtMs;
  if (type === 'complete') ledger.completionMs = receivedAtMs;
  if (type === 'final' && Number.isFinite(data.endMs)) {
    ledger.finalArrivalLagMs.push(Math.round(receivedAtMs - data.endMs));
  }
}

async function fetchJson(url, init, label) {
  const response = await fetch(url, init);
  if (!response.ok) throw new Error(`${label} failed: HTTP ${response.status}`);
  return response.json();
}

async function speechmaticsToken() {
  const master = process.env.LUMEN_SPEECHMATICS_API_KEY?.trim();
  if (!master) throw new Error('LUMEN_SPEECHMATICS_API_KEY is not configured');
  const body = await fetchJson(
    'https://mp.speechmatics.com/v1/api_keys?type=rt',
    {
      method: 'POST',
      headers: { authorization: `Bearer ${master}`, 'content-type': 'application/json' },
      body: JSON.stringify({ ttl: 60 }),
    },
    'Speechmatics temporary-key mint'
  );
  if (!body.key_value) throw new Error('Speechmatics temporary-key response omitted key_value');
  const region = (process.env.LUMEN_SPEECHMATICS_REGION ?? 'eu1').toLowerCase();
  const host = region.startsWith('us')
    ? 'us'
    : region === 'au1'
      ? 'au'
      : region === 'eu2'
        ? 'eu2'
        : 'eu';
  return { token: body.key_value, url: `wss://${host}.rt.speechmatics.com/v2` };
}

async function sonioxToken(sessionId) {
  const master = process.env.LUMEN_SONIOX_API_KEY?.trim();
  if (!master) throw new Error('LUMEN_SONIOX_API_KEY is not configured');
  const body = await fetchJson(
    'https://api.soniox.com/v1/auth/temporary-api-key',
    {
      method: 'POST',
      headers: { authorization: `Bearer ${master}`, 'content-type': 'application/json' },
      body: JSON.stringify({
        usage_type: 'transcribe_websocket',
        expires_in_seconds: 60,
        single_use: true,
        max_session_duration_seconds: 300,
        client_reference_id: sessionId,
      }),
    },
    'Soniox temporary-key mint'
  );
  if (!body.api_key) throw new Error('Soniox temporary-key response omitted api_key');
  return body.api_key;
}

async function elevenLabsToken() {
  const master = process.env.LUMEN_ELEVENLABS_API_KEY?.trim();
  if (!master) throw new Error('LUMEN_ELEVENLABS_API_KEY is not configured');
  const body = await fetchJson(
    'https://api.elevenlabs.io/v1/single-use-token/realtime_scribe',
    { method: 'POST', headers: { 'xi-api-key': master } },
    'ElevenLabs single-use token mint'
  );
  if (!body.token) throw new Error('ElevenLabs token response omitted token');
  return body.token;
}

async function runSpeechmatics(audio, language, options) {
  const ledger = makeLedger('speechmatics');
  ledger.model = 'standard';
  ledger.nativeScoreKind = 'speechmatics_final_alternative_confidence_mean';
  ledger.durationMs = audio.length / PCM_BYTES_PER_MS;
  const { token, url } = await speechmaticsToken();
  const ws = new WebSocket(url, {
    headers: { authorization: `Bearer ${token}` },
    handshakeTimeout: 10_000,
  });
  const openedAt = performance.now();
  let audioStartedAt = openedAt;
  let started = false;
  let completed = false;
  const finals = [];
  const speakers = new Set();
  let lastSequence = 0;

  const done = new Promise((resolveDone, rejectDone) => {
    const timeout = setTimeout(
      () => rejectDone(new Error('Speechmatics completion timeout')),
      ledger.durationMs + DEFAULT_TIMEOUT_MS
    );
    ws.on('error', rejectDone);
    ws.on('open', () => {
      ws.send(
        JSON.stringify({
          message: 'StartRecognition',
          audio_format: { type: 'raw', encoding: 'pcm_s16le', sample_rate: 16_000 },
          transcription_config: {
            language,
            enable_partials: true,
            max_delay: 1.5,
            max_delay_mode: 'fixed',
            diarization: 'speaker',
            speaker_diarization_config: {
              get_speakers: true,
              max_speakers: 20,
              prefer_current_speaker: true,
            },
            model: 'standard',
          },
        })
      );
    });
    ws.on('message', async (raw) => {
      const msg = safeJson(raw);
      if (!msg) return;
      if (msg.message === 'Error') {
        clearTimeout(timeout);
        rejectDone(new Error(`Speechmatics error: ${msg.reason ?? 'unknown'}`));
      } else if (msg.message === 'RecognitionStarted' && !started) {
        started = true;
        audioStartedAt = performance.now();
        await paceAudio(
          audio,
          options.chunkMs,
          async (chunk, sequence) => {
            lastSequence = sequence;
            ws.send(chunk);
          },
          audioStartedAt
        );
        ws.send(JSON.stringify({ message: 'EndOfStream', last_seq_no: lastSequence }));
      } else if (msg.message === 'AddPartialTranscript') {
        const text = (msg.metadata?.transcript ?? '').trim();
        if (text) noteEvent(ledger, audioStartedAt, 'partial', { text });
      } else if (msg.message === 'AddTranscript') {
        const text = (msg.metadata?.transcript ?? '').trim();
        const results = msg.results ?? [];
        const startMs = Math.round((results[0]?.start_time ?? 0) * 1000);
        const endMs = Math.round((results.at(-1)?.end_time ?? startMs / 1000) * 1000);
        for (const result of results) {
          const speaker = result.alternatives?.[0]?.speaker;
          if (speaker) speakers.add(`${speaker}`);
        }
        if (text) {
          const nativeScore = meanNativeScore(
            results
              .filter((result) => result.type === 'word')
              .map((result) => result.alternatives?.[0]?.confidence),
            (value) => value >= 0 && value <= 1
          );
          if (nativeScore !== null) ledger.nativeScoreValues.push(nativeScore);
          const speakerLabels = [
            ...new Set(
              results
                .map((result) => result.alternatives?.[0]?.speaker)
                .filter(Boolean)
                .map(String)
            ),
          ];
          finals.push(text);
          noteEvent(ledger, audioStartedAt, 'final', {
            text,
            startMs,
            endMs,
            speakerLabels,
            nativeScore,
          });
        }
      } else if (msg.message === 'EndOfTranscript') {
        completed = true;
        noteEvent(ledger, audioStartedAt, 'complete');
        clearTimeout(timeout);
        resolveDone();
        ws.close();
      }
    });
    ws.on('close', () => {
      if (!completed) {
        clearTimeout(timeout);
        rejectDone(new Error('Speechmatics socket closed before EndOfTranscript'));
      }
    });
  });
  await done;
  ledger.transcript = finals.join(' ');
  ledger.speakers = [...speakers].sort();
  ledger.status = 'passed';
  return ledger;
}

// Soniox takes the key with the connection, in the Authorization header, and
// from 15 January 2027 refuses a connection whose key is only in the start
// request (its guide "Migrate WebSocket authentication", read 2026-10-14,
// LUM-0337).
function sonioxSocketOptions(token) {
  return { handshakeTimeout: 10_000, headers: { Authorization: `Bearer ${token}` } };
}

function sonioxStartRequest(language) {
  return {
    model: 'stt-rt-v5',
    audio_format: 'pcm_s16le',
    sample_rate: 16_000,
    num_channels: 1,
    language_hints: [language],
    enable_speaker_diarization: true,
    enable_language_identification: true,
    enable_endpoint_detection: true,
    endpoint_latency_adjustment_level: 2,
    endpoint_sensitivity: 0.3,
    max_endpoint_delay_ms: 1500,
  };
}

async function runSoniox(audio, language, options) {
  const ledger = makeLedger('soniox');
  ledger.model = 'stt-rt-v5';
  ledger.nativeScoreKind = 'soniox_final_token_confidence';
  ledger.durationMs = audio.length / PCM_BYTES_PER_MS;
  const token = await sonioxToken(`lumen-live-probe-${Date.now()}`);
  const ws = new WebSocket(
    'wss://stt-rt.soniox.com/transcribe-websocket',
    sonioxSocketOptions(token)
  );
  let audioStartedAt = performance.now();
  let completed = false;
  const finalTokens = [];
  const speakers = new Set();
  let eosSent = false;
  let finalizeFallbackTimer = null;

  const sendEos = () => {
    if (eosSent || ws.readyState !== WebSocket.OPEN) return;
    eosSent = true;
    ws.send(Buffer.alloc(0));
    noteEvent(ledger, audioStartedAt, 'eos');
  };

  const done = new Promise((resolveDone, rejectDone) => {
    const timeout = setTimeout(() => {
      ws.close();
      rejectDone(new Error('Soniox completion timeout'));
    }, ledger.durationMs + 30_000);
    ws.on('error', rejectDone);
    ws.on('open', async () => {
      ws.send(JSON.stringify(sonioxStartRequest(language)));
      audioStartedAt = performance.now();
      await paceAudio(audio, options.chunkMs, async (chunk) => ws.send(chunk), audioStartedAt);
      if (options.sonioxStopMode !== 'eos') {
        ws.send(JSON.stringify({ type: 'finalize' }));
        noteEvent(ledger, audioStartedAt, 'finalize-request');
        finalizeFallbackTimer = setTimeout(sendEos, 5_000);
      } else {
        sendEos();
      }
    });
    ws.on('message', (raw) => {
      const msg = safeJson(raw);
      if (!msg) return;
      if (msg.error_code != null || msg.error_type) {
        clearTimeout(timeout);
        rejectDone(new Error(`Soniox error: ${msg.error_type ?? msg.error_code}`));
        return;
      }
      ledger.vendorProgress = {
        finalAudioProcMs:
          msg.final_audio_proc_ms ?? ledger.vendorProgress?.finalAudioProcMs ?? null,
        totalAudioProcMs:
          msg.total_audio_proc_ms ?? ledger.vendorProgress?.totalAudioProcMs ?? null,
      };
      const partial = [];
      let partialEndMs = 0;
      for (const tokenRow of msg.tokens ?? []) {
        if (tokenRow.text === '<fin>') {
          noteEvent(ledger, audioStartedAt, 'finalize-ack');
          if (finalizeFallbackTimer) clearTimeout(finalizeFallbackTimer);
          if (options.sonioxStopMode === 'finalize-close') {
            completed = true;
            noteEvent(ledger, audioStartedAt, 'complete', { manualFinalizeAck: true });
            clearTimeout(timeout);
            resolveDone();
            ws.close();
          } else {
            sendEos();
          }
          continue;
        }
        if (tokenRow.text === '<end>') continue;
        if (tokenRow.is_final) {
          const nativeScore = meanNativeScore(
            [tokenRow.confidence],
            (value) => value >= 0 && value <= 1
          );
          if (nativeScore !== null) ledger.nativeScoreValues.push(nativeScore);
          finalTokens.push(tokenRow.text ?? '');
          if (tokenRow.speaker != null) speakers.add(`${tokenRow.speaker}`);
          noteEvent(ledger, audioStartedAt, 'final', {
            text: tokenRow.text ?? '',
            startMs: tokenRow.start_ms ?? 0,
            endMs: tokenRow.end_ms ?? 0,
            speaker: tokenRow.speaker == null ? null : String(tokenRow.speaker),
            nativeScore,
          });
        } else {
          partial.push(tokenRow.text ?? '');
          partialEndMs = Math.max(partialEndMs, tokenRow.end_ms ?? 0);
        }
      }
      const partialText = partial.join('').trim();
      if (partialText)
        noteEvent(ledger, audioStartedAt, 'partial', { text: partialText, endMs: partialEndMs });
      if (msg.finished) {
        completed = true;
        ledger.vendorProgress = {
          finalAudioProcMs: msg.final_audio_proc_ms ?? null,
          totalAudioProcMs: msg.total_audio_proc_ms ?? null,
        };
        noteEvent(ledger, audioStartedAt, 'complete');
        clearTimeout(timeout);
        if (finalizeFallbackTimer) clearTimeout(finalizeFallbackTimer);
        resolveDone();
        ws.close();
      }
    });
    ws.on('close', () => {
      if (!completed) {
        clearTimeout(timeout);
        if (finalizeFallbackTimer) clearTimeout(finalizeFallbackTimer);
        rejectDone(new Error('Soniox socket closed before finished=true'));
      }
    });
  });
  try {
    await done;
    ledger.status = 'passed';
  } catch (error) {
    ledger.status = 'failed';
    ledger.error = error instanceof Error ? error.message : String(error);
  }
  ledger.transcript = finalTokens.join('').trim();
  ledger.speakers = [...speakers].sort();
  return ledger;
}

async function runElevenLabs(audio, language, options) {
  const ledger = makeLedger('elevenlabs');
  ledger.model = 'scribe_v2_realtime';
  ledger.nativeScoreKind = 'elevenlabs_final_word_logprob_mean';
  ledger.durationMs = audio.length / PCM_BYTES_PER_MS;
  const token = await elevenLabsToken();
  const url = new URL('wss://api.elevenlabs.io/v1/speech-to-text/realtime');
  url.searchParams.set('token', token);
  url.searchParams.set('model_id', 'scribe_v2_realtime');
  url.searchParams.set('audio_format', 'pcm_16000');
  url.searchParams.set('commit_strategy', 'vad');
  url.searchParams.set('include_language_detection', 'true');
  url.searchParams.set('include_timestamps', 'true');
  if (language !== 'auto') url.searchParams.set('language_code', language);
  const ws = new WebSocket(url, { handshakeTimeout: 10_000 });
  let audioStartedAt = performance.now();
  let committedAfterStop = false;
  let completed = false;
  const finals = [];
  let fallbackBare = '';
  let completionTimer = null;

  const done = new Promise((resolveDone, rejectDone) => {
    const timeout = setTimeout(
      () => rejectDone(new Error('ElevenLabs committed-final timeout')),
      ledger.durationMs + DEFAULT_TIMEOUT_MS
    );
    ws.on('error', rejectDone);
    ws.on('open', async () => {
      audioStartedAt = performance.now();
      await paceAudio(
        audio,
        options.chunkMs,
        async (chunk) => {
          ws.send(
            JSON.stringify({
              message_type: 'input_audio_chunk',
              audio_base_64: chunk.toString('base64'),
            })
          );
        },
        audioStartedAt
      );
      committedAfterStop = true;
      ws.send(
        JSON.stringify({
          message_type: 'input_audio_chunk',
          audio_base_64: '',
          commit: true,
        })
      );
    });
    ws.on('message', (raw) => {
      const msg = safeJson(raw);
      if (!msg) return;
      if (msg.message_type === 'partial_transcript' && msg.text?.trim()) {
        noteEvent(ledger, audioStartedAt, 'partial', { text: msg.text.trim() });
      } else if (msg.message_type === 'committed_transcript') {
        fallbackBare = msg.text?.trim() ?? '';
      } else if (msg.message_type === 'committed_transcript_with_timestamps') {
        const text = msg.text?.trim() ?? fallbackBare;
        fallbackBare = '';
        const startMs = Math.round((msg.words?.[0]?.start ?? 0) * 1000);
        const endMs = Math.round((msg.words?.at(-1)?.end ?? startMs / 1000) * 1000);
        if (text) {
          const nativeScore = meanNativeScore(
            (msg.words ?? [])
              .filter((word) => word.type == null || word.type === 'word')
              .map((word) => word.logprob),
            (value) => value <= 0
          );
          if (nativeScore !== null) ledger.nativeScoreValues.push(nativeScore);
          finals.push(text);
          noteEvent(ledger, audioStartedAt, 'final', { text, startMs, endMs, nativeScore });
        }
        if (committedAfterStop) {
          if (completionTimer) clearTimeout(completionTimer);
          // The raw API has no finished acknowledgement. Treat a quiet period
          // after a post-commit timestamped final as the bounded completion
          // signal and retain the exact inference in the event ledger.
          completionTimer = setTimeout(() => {
            completed = true;
            noteEvent(ledger, audioStartedAt, 'complete', { inferred: true });
            clearTimeout(timeout);
            resolveDone();
            ws.close();
          }, 750);
        }
      } else if (
        ['error', 'auth_error', 'quota_exceeded', 'rate_limited', 'queue_overflow'].includes(
          msg.message_type
        )
      ) {
        clearTimeout(timeout);
        rejectDone(new Error(`ElevenLabs error: ${msg.message_type}`));
      }
    });
    ws.on('close', () => {
      if (!completed) {
        if (completionTimer) clearTimeout(completionTimer);
        clearTimeout(timeout);
        rejectDone(new Error('ElevenLabs socket closed before the stop-time committed final'));
      }
    });
  });
  await done;
  ledger.transcript = finals.join(' ');
  ledger.status = 'passed';
  return ledger;
}

function percentile(values, fraction) {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.ceil(sorted.length * fraction) - 1)];
}

async function main() {
  const options = parseArgs(process.argv.slice(2));
  loadRepoEnv();
  const fixture = resolve(repoRoot, options.file);
  const { audio, durationMs, fixtureDurationMs } = readPcm16Wav(fixture, options.seconds);
  const reference = readExactReference(
    options.reference ? resolve(repoRoot, options.reference) : ''
  );
  // A reference describes a waveform, not a prefix of one. `--seconds` feeds
  // less audio than the fixture holds, and every word after the cut then counts
  // against the vendor as a deletion.
  //
  // This is not hypothetical: the documented eight-second command scored the
  // 20 s reader-1089 fixture and reported WER 0.510 for Speechmatics. The
  // hypothesis was a word-exact prefix of the reference and 0.510 was precisely
  // the share of the reference never played. Refusing is the only safe answer —
  // a wrong accuracy number that looks plausible is worse than no number.
  if (reference && durationMs < fixtureDurationMs - 1) {
    throw new Error(
      `refusing to score: --seconds fed ${(durationMs / 1000).toFixed(2)}s of a ${(fixtureDurationMs / 1000).toFixed(2)}s fixture, but the reference describes the whole file, so every unplayed word would count as a vendor error. Drop --seconds, or supply a reference written for exactly the window you are feeding.`
    );
  }
  const runByVendor = {
    speechmatics: runSpeechmatics,
    soniox: runSoniox,
    elevenlabs: runElevenLabs,
  };
  const results = [];
  for (const vendor of options.vendors) {
    process.stderr.write(`[live-probe] ${vendor}: ${Math.round(durationMs)} ms paced fixture\n`);
    try {
      const result = await runByVendor[vendor](audio, options.language, options);
      result.wer = reference ? wordErrorRate(reference, result.transcript) : null;
      result.cer = reference ? characterErrorRate(reference, result.transcript) : null;
      result.partialRevisions = partialRevisionMetrics(result.events ?? []);
      result.p95FinalArrivalLagMs = percentile(result.finalArrivalLagMs, 0.95);
      result.nativeScoreMean = meanNativeScore(result.nativeScoreValues ?? [], () => true);
      results.push(result);
      if (result.status === 'passed') {
        process.stderr.write(
          `[live-probe] ${vendor}: PASS partial=${result.firstPartialMs ?? 'n/a'} ms final=${result.firstFinalMs ?? 'n/a'} ms completion=${result.completionMs ?? 'n/a'} ms WER=${result.wer == null ? 'n/a' : result.wer.toFixed(3)} CER=${result.cer == null ? 'n/a' : result.cer.toFixed(3)} rewrites=${result.partialRevisions.nonMonotonicRevisionCount} maxRetractedCharacters=${result.partialRevisions.maxRetractedCharacters}\n`
        );
      } else {
        process.stderr.write(`[live-probe] ${vendor}: FAIL ${result.error ?? 'unknown'}\n`);
      }
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      results.push({ vendor, status: 'failed', error: message, durationMs });
      process.stderr.write(`[live-probe] ${vendor}: FAIL ${message}\n`);
    }
  }
  const report = {
    generatedAt: new Date().toISOString(),
    fixture: {
      path: fixture,
      durationMs,
      language: options.language,
      chunkMs: options.chunkMs,
      sonioxStopMode: options.sonioxStopMode,
    },
    referenceKind: reference ? 'caller-asserted-exact-selected-waveform' : null,
    referenceWords: normalizeWords(reference).length,
    referenceCharacters: normalizeCharacters(reference).length,
    results,
  };
  if (options.out) {
    const output = resolve(repoRoot, options.out);
    mkdirSync(dirname(output), { recursive: true });
    writeFileSync(output, `${JSON.stringify(report, null, 2)}\n`);
  }
  process.stdout.write(`${JSON.stringify(report, null, 2)}\n`);
  process.exitCode = results.every((result) => result.status === 'passed') ? 0 : 1;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  main().catch((error) => {
    process.stderr.write(
      `[live-probe] ${error instanceof Error ? error.message : String(error)}\n`
    );
    process.exitCode = 1;
  });
}

export {
  characterErrorRate,
  parseArgs,
  partialRevisionMetrics,
  meanNativeScore,
  readExactReference,
  readPcm16Wav,
  runSoniox,
  sonioxSocketOptions,
  sonioxStartRequest,
  wordErrorRate,
};
