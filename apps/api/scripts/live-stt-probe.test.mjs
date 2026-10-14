import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it, vi } from 'vitest';
import {
  characterErrorRate,
  meanNativeScore,
  parseArgs,
  partialRevisionMetrics,
  readExactReference,
  readPcm16Wav,
  runSoniox,
  sonioxSocketOptions,
  sonioxStartRequest,
  wordErrorRate,
} from './live-stt-probe.mjs';

function pcm16MonoWav(samples, sampleRate = 16_000) {
  const dataBytes = samples.length * 2;
  const wav = Buffer.alloc(44 + dataBytes);
  wav.write('RIFF', 0);
  wav.writeUInt32LE(36 + dataBytes, 4);
  wav.write('WAVE', 8);
  wav.write('fmt ', 12);
  wav.writeUInt32LE(16, 16);
  wav.writeUInt16LE(1, 20);
  wav.writeUInt16LE(1, 22);
  wav.writeUInt32LE(sampleRate, 24);
  wav.writeUInt32LE(sampleRate * 2, 28);
  wav.writeUInt16LE(2, 32);
  wav.writeUInt16LE(16, 34);
  wav.write('data', 36);
  wav.writeUInt32LE(dataBytes, 40);
  samples.forEach((sample, index) => wav.writeInt16LE(sample, 44 + index * 2));
  return wav;
}

describe('live STT probe', () => {
  it('expands all to exactly the three implemented live adapters', () => {
    const defaults = parseArgs(['--file', 'fixture.wav']);
    expect(defaults.vendors).toEqual(['speechmatics', 'soniox', 'elevenlabs']);
    expect(defaults.chunkMs).toBe(100);
    expect(defaults.sonioxStopMode).toBe('eos');
    expect(() => parseArgs(['--file', 'fixture.wav', '--vendor', 'assemblyai'])).toThrow(
      /unsupported live vendor/
    );
  });

  it('accepts explicit chunk and Soniox stop lanes', () => {
    const options = parseArgs([
      '--file',
      'fixture.wav',
      '--chunk-ms',
      '20',
      '--soniox-stop-mode',
      'finalize-close',
    ]);
    expect(options.chunkMs).toBe(20);
    expect(options.sonioxStopMode).toBe('finalize-close');
    expect(() =>
      parseArgs(['--file', 'fixture.wav', '--soniox-stop-mode', 'periodic-finalize'])
    ).toThrow(/--soniox-stop-mode/);
  });

  it('reads and duration-limits a PCM16 mono 16 kHz fixture', () => {
    const dir = mkdtempSync(join(tmpdir(), 'lumen-live-probe-'));
    try {
      const path = join(dir, 'fixture.wav');
      writeFileSync(path, pcm16MonoWav(Array.from({ length: 32_000 }, (_, index) => index % 100)));
      const fixture = readPcm16Wav(path, 1.25);
      expect(fixture.durationMs).toBe(1_250);
      expect(fixture.audio.length).toBe(40_000);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('scores case and punctuation independently from word errors', () => {
    expect(wordErrorRate('Hello, world!', 'hello world')).toBe(0);
    expect(wordErrorRate('one two three', 'one four three')).toBeCloseTo(1 / 3);
  });

  it('preserves Bengali combining marks that distinguish words', () => {
    expect(wordErrorRate('এটিকে মঙ্গলবার।', 'এটিকে মঙ্গলবার')).toBe(0);
    expect(wordErrorRate('দিন', 'দীন')).toBe(1);
    expect(characterErrorRate('এটিকে মঙ্গলবার।', 'এটিকে মঙ্গলবার')).toBe(0);
    expect(characterErrorRate('দিন', 'দীন')).toBeCloseTo(1 / 3);
  });

  it('separates monotonic partial growth from non-monotonic retractions', () => {
    expect(
      partialRevisionMetrics([
        { type: 'partial', text: 'hello' },
        { type: 'partial', text: 'hello wrong' },
        { type: 'partial', text: 'hello right' },
        { type: 'final', text: 'hello right' },
        { type: 'partial', text: 'a new utterance does not retract the prior one' },
      ])
    ).toEqual({
      partialCount: 4,
      nonMonotonicRevisionCount: 1,
      maxRetractedCharacters: 5,
    });
  });

  it('accepts transcription truth only as an explicit exact-reference file', () => {
    const dir = mkdtempSync(join(tmpdir(), 'lumen-live-reference-'));
    try {
      const path = join(dir, 'reference.txt');
      writeFileSync(path, 'The exact selected waveform transcript.\n');
      expect(readExactReference(path)).toBe('The exact selected waveform transcript.');
      expect(() => readExactReference(join(dir, 'missing.txt'))).toThrow();
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('keeps unavailable native evidence distinct from a genuine zero', () => {
    expect(meanNativeScore([undefined, Number.NaN, 2], (value) => value <= 1)).toBeNull();
    expect(meanNativeScore([0, 0.8, undefined], (value) => value >= 0 && value <= 1)).toBe(0.4);
    expect(meanNativeScore([-0.2, -0.6, 0.1], (value) => value <= 0)).toBeCloseTo(-0.4);
  });

  it('sends the Soniox key with the connection and never in the start request (LUM-0337)', () => {
    const options = sonioxSocketOptions('temp-key');
    expect(options.headers).toEqual({ Authorization: 'Bearer temp-key' });
    const start = sonioxStartRequest('en');
    expect(start).not.toHaveProperty('api_key');
    expect(JSON.stringify(start)).not.toContain('temp-key');
    expect(start.language_hints).toEqual(['en']);
  });

  it('opens its Soniox socket with the key in the header and no protocols list (LUM-0337 review)', async () => {
    // ws reads `https.request` each time it opens a wss:// socket, so this sees
    // what runSoniox sends Soniox. Throwing keeps the test off the network.
    const https = createRequire(import.meta.url)('node:https');
    const opened = [];
    const socket = vi.spyOn(https, 'request').mockImplementation((options) => {
      opened.push(options);
      throw new Error('synthetic: no network in this test');
    });
    const mint = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValue(new Response(JSON.stringify({ api_key: 'snx_temp_synthetic' })));
    vi.stubEnv('LUMEN_SONIOX_API_KEY', 'synthetic-master-key');
    try {
      await expect(
        runSoniox(Buffer.alloc(3_200), 'en', { chunkMs: 100, sonioxStopMode: 'finalize-close' })
      ).rejects.toThrow('synthetic: no network in this test');
      expect(opened).toHaveLength(1);
      expect(opened[0].host).toBe('stt-rt.soniox.com');
      expect(opened[0].headers.Authorization).toBe('Bearer snx_temp_synthetic');
      expect(opened[0].headers['Sec-WebSocket-Protocol']).toBeUndefined();
    } finally {
      socket.mockRestore();
      mint.mockRestore();
      vi.unstubAllEnvs();
    }
  });
});
