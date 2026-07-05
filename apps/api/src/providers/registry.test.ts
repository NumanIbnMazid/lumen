import type {
  BatchTranscribeRequest as CapBatchRequest,
  LlmRequest as CapLlmRequest,
} from '@lumen/ai-providers';
import { describe, expect, it } from 'vitest';
import { FakeBatchTranscriber } from './batch.js';
import { FakeLlmGateway } from './llm.js';
import { SpeechmaticsBatchAdapter, buildProviderRegistry } from './registry.js';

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
