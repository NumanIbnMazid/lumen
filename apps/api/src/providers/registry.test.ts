import type {
  BatchTranscribeRequest as CapBatchRequest,
  DiarizationRequest as CapDiarizationRequest,
  LlmRequest as CapLlmRequest,
} from '@lumen/ai-providers';
import { describe, expect, it } from 'vitest';
import type {
  BatchTranscribeRequest as HttpBatchRequest,
  BatchTranscriber as HttpBatchTranscriber,
} from './batch.js';
import { FakeBatchTranscriber } from './batch.js';
import { FakeLlmGateway } from './llm.js';
import {
  SpeechmaticsBatchAdapter,
  SpeechmaticsDiarizer,
  buildProviderRegistry,
} from './registry.js';

function capRequest(overrides: Partial<CapBatchRequest> = {}): CapBatchRequest {
  return {
    audio: new Uint8Array([1, 2, 3]),
    durationSeconds: 42,
    language: 'bn',
    fallbackLanguage: 'en',
    context: { userId: 'u1', meetingId: 'm1', region: 'us1' },
    ...overrides,
  };
}

function capLlmRequest(overrides: Partial<CapLlmRequest> = {}): CapLlmRequest {
  return {
    model: 'claude-x',
    messages: [{ role: 'user', content: 'summarize this meeting' }],
    maxTokens: 512,
    temperature: 0.2,
    context: { userId: 'u1', region: 'eu2' },
    ...overrides,
  };
}

describe('SpeechmaticsBatchAdapter', () => {
  it('maps a capability request onto the concrete transcriber and back', async () => {
    const inner = new FakeBatchTranscriber();
    const adapter = new SpeechmaticsBatchAdapter(inner);
    const res = await adapter.transcribeBatch(capRequest());

    expect(inner.calls).toBe(1);
    expect(res.vendorJobId).toContain('fake-batch-m1');
    expect(res.usage.vendorId).toBe('speechmatics');
    expect(res.usage.capability).toBe('stt.batch');
    expect(res.usage.billableSeconds).toBe(42);
    expect(res.usage.sku).toBe('speechmatics:stt-batch:enhanced');
  });

  it('honors explicit region/accuracy options over the request context', async () => {
    const inner = new FakeBatchTranscriber();
    const adapter = new SpeechmaticsBatchAdapter(inner, { region: 'eu1', accuracy: 'standard' });
    const res = await adapter.transcribeBatch(capRequest());
    expect(res.usage.sku).toBe('speechmatics:stt-batch:standard');
  });

  it('registry resolves speechmatics stt.batch to a working adapter', async () => {
    const registry = buildProviderRegistry({ batch: new FakeBatchTranscriber() });
    expect(registry.has('speechmatics', 'stt.batch')).toBe(true);
    const adapter = registry.resolve('speechmatics', 'stt.batch');
    const res = await adapter.transcribeBatch(capRequest());
    expect(res.usage.vendorId).toBe('speechmatics');
  });

  it('resolving an unregistered vendor/capability throws', () => {
    const registry = buildProviderRegistry({ batch: new FakeBatchTranscriber() });
    expect(() => registry.resolve('assemblyai', 'stt.batch')).toThrow(/No provider adapter/);
  });

  it('only registers capabilities whose provider is wired', () => {
    const registry = buildProviderRegistry({ llm: new FakeLlmGateway() });
    expect(registry.has('speechmatics', 'stt.batch')).toBe(false);
    expect(registry.has('assemblyai', 'llm.recap')).toBe(true);
    expect(registry.has('assemblyai', 'llm.chat')).toBe(true);
  });
});

function diarizationRequest(overrides: Partial<CapDiarizationRequest> = {}): CapDiarizationRequest {
  return {
    audio: new Uint8Array([1, 2, 3]),
    durationSeconds: 42,
    context: { userId: 'u1', meetingId: 'm1', region: 'eu2', language: 'bn' },
    ...overrides,
  };
}

class StubBatchTranscriber implements HttpBatchTranscriber {
  public lastRequest: HttpBatchRequest | undefined;
  constructor(private readonly transcript: unknown) {}
  async transcribe(req: HttpBatchRequest) {
    this.lastRequest = req;
    return { jobId: 'stub-job', transcript: this.transcript };
  }
}

// Executable spec for LUM-0050 — authored red before implementation.
// Contract: docs/project/redesign/LUM-0050-diarization-adapter-spec.md
describe('SpeechmaticsDiarizer (LUM-0050 executable spec)', () => {
  it('maps the Fake batch transcript to a single S1 turn spanning the audio', async () => {
    const inner = new FakeBatchTranscriber();
    const turns = await new SpeechmaticsDiarizer(inner).diarize(diarizationRequest());
    expect(inner.calls).toBe(1);
    expect(turns).toEqual([{ speakerLabel: 'S1', startMs: 0, endMs: 42000 }]);
  });

  it('maps speaker, timestamps (s → ms), and confidence from alternatives[0]', async () => {
    const inner = new StubBatchTranscriber({
      results: [
        {
          alternatives: [
            { content: 'hello', speaker: 'S1', time: 0.5, end_time: 1.25, confidence: 0.92 },
          ],
        },
        { alternatives: [{ content: 'there', speaker: 'S2', time: 1.5, end_time: 2 }] },
      ],
    });
    const turns = await new SpeechmaticsDiarizer(inner).diarize(diarizationRequest());
    expect(turns).toEqual([
      { speakerLabel: 'S1', startMs: 500, endMs: 1250, confidence: 0.92 },
      { speakerLabel: 'S2', startMs: 1500, endMs: 2000 },
    ]);
  });

  it('falls back to result-level start_time/end_time (real json-v2) and defaults speaker to S1', async () => {
    const inner = new StubBatchTranscriber({
      results: [
        { start_time: 3, end_time: 4.5, alternatives: [{ content: 'word', confidence: 0.8 }] },
        { alternatives: [] },
        {},
      ],
    });
    const turns = await new SpeechmaticsDiarizer(inner).diarize(diarizationRequest());
    expect(turns).toEqual([{ speakerLabel: 'S1', startMs: 3000, endMs: 4500, confidence: 0.8 }]);
  });

  it('returns [] for empty results and throws on a malformed transcript', async () => {
    const empty = await new SpeechmaticsDiarizer(new StubBatchTranscriber({ results: [] })).diarize(
      diarizationRequest()
    );
    expect(empty).toEqual([]);
    await expect(
      new SpeechmaticsDiarizer(new StubBatchTranscriber({ nope: true })).diarize(
        diarizationRequest()
      )
    ).rejects.toThrow(/transcript/i);
  });

  it('submits the inner batch job with context language/region and enhanced accuracy', async () => {
    const inner = new StubBatchTranscriber({ results: [] });
    await new SpeechmaticsDiarizer(inner).diarize(diarizationRequest());
    expect(inner.lastRequest).toMatchObject({
      meetingId: 'm1',
      durationSeconds: 42,
      accuracy: 'enhanced',
      language: 'bn',
      fallbackLanguage: 'bn',
      region: 'eu2',
    });
  });

  it('registry registers and resolves (speechmatics, diarization) only when batch is wired', async () => {
    const registry = buildProviderRegistry({ batch: new FakeBatchTranscriber() });
    expect(registry.has('speechmatics', 'diarization')).toBe(true);
    const turns = await registry
      .resolve('speechmatics', 'diarization')
      .diarize(diarizationRequest());
    expect(turns[0]?.speakerLabel).toBe('S1');
    expect(buildProviderRegistry({}).has('speechmatics', 'diarization')).toBe(false);
  });
});

describe('AssemblyAiLlmAdapter', () => {
  it('recap and chat share the gateway but emit distinct usage capability/sku', async () => {
    const gateway = new FakeLlmGateway();
    const registry = buildProviderRegistry({ llm: gateway });

    const recap = await registry.resolve('assemblyai', 'llm.recap').recap(capLlmRequest());
    expect(recap.usage.capability).toBe('llm.recap');
    expect(recap.usage.vendorId).toBe('assemblyai');
    expect(recap.usage.sku).toBe('assemblyai:claude-x');
    expect(recap.usage.inTokens).toBeGreaterThan(0);

    const chat = await registry.resolve('assemblyai', 'llm.chat').chat(capLlmRequest());
    expect(chat.usage.capability).toBe('llm.chat');
    expect(gateway.calls).toBe(2);
  });

  it('maps context.region to the eu/us gateway region', async () => {
    // Just exercises the path; FakeLlmGateway ignores region but the mapping must not throw.
    const registry = buildProviderRegistry({ llm: new FakeLlmGateway() });
    const res = await registry
      .resolve('assemblyai', 'llm.chat')
      .chat(capLlmRequest({ context: { userId: 'u1', region: 'eu2' } }));
    expect(res.content).toContain('fake completion');
  });
});
