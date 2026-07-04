import { describe, expect, it } from 'vitest';
import { FakeBatchTranscriber, FakeRecapLlm, ProviderRegistry } from './index.js';

describe('ProviderRegistry', () => {
  it('registers and resolves adapters by vendor and capability', async () => {
    const registry = new ProviderRegistry();
    registry.register({
      vendorId: 'soniox',
      capability: 'stt.batch',
      factory: () => new FakeBatchTranscriber('soniox'),
    });

    expect(registry.has('soniox', 'stt.batch')).toBe(true);
    const adapter = registry.resolve('soniox', 'stt.batch');
    const result = await adapter.transcribeBatch({
      audio: new Uint8Array([1, 2, 3]),
      durationSeconds: 60,
      language: 'bn',
      context: { userId: 'user_1', meetingId: 'meeting_1' },
    });

    expect(result.usage).toMatchObject({
      vendorId: 'soniox',
      capability: 'stt.batch',
      billableSeconds: 60,
    });
  });

  it('fails closed when no adapter is registered', () => {
    const registry = new ProviderRegistry();
    expect(() => registry.resolve('soniox', 'stt.batch')).toThrow(
      'No provider adapter registered for soniox:stt.batch'
    );
  });

  it('supports one vendor implementing multiple capabilities', async () => {
    const registry = new ProviderRegistry();
    registry.register({
      vendorId: 'assemblyai',
      capability: 'llm.recap',
      factory: () => new FakeRecapLlm('assemblyai'),
    });
    registry.register({
      vendorId: 'assemblyai',
      capability: 'llm.chat',
      factory: () => new FakeRecapLlm('assemblyai'),
    });

    const recap = await registry.resolve('assemblyai', 'llm.recap').recap({
      model: 'gpt-5-nano',
      messages: [{ role: 'user', content: 'Summarize this meeting.' }],
      maxTokens: 512,
      temperature: 0.2,
      context: { userId: 'user_1' },
    });
    const chat = await registry.resolve('assemblyai', 'llm.chat').chat({
      model: 'gpt-5-nano',
      messages: [{ role: 'user', content: 'What did I promise?' }],
      maxTokens: 512,
      temperature: 0.2,
      context: { userId: 'user_1' },
    });

    expect(recap.usage.capability).toBe('llm.recap');
    expect(chat.usage.capability).toBe('llm.chat');
  });
});
