import type { BatchTranscribeRequest as CapBatchRequest } from '@lumen/ai-providers';
import { describe, expect, it } from 'vitest';
import { FakeBatchTranscriber } from './batch.js';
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
    const registry = buildProviderRegistry(new FakeBatchTranscriber());
    expect(registry.has('speechmatics', 'stt.batch')).toBe(true);
    const adapter = registry.resolve('speechmatics', 'stt.batch');
    const res = await adapter.transcribeBatch(capRequest());
    expect(res.usage.vendorId).toBe('speechmatics');
  });

  it('resolving an unregistered vendor/capability throws', () => {
    const registry = buildProviderRegistry(new FakeBatchTranscriber());
    expect(() => registry.resolve('assemblyai', 'stt.batch')).toThrow(/No provider adapter/);
  });
});
