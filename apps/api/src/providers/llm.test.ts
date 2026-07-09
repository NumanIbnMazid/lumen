import { afterEach, describe, expect, it, vi } from 'vitest';
import { HttpLlmGateway, type LlmChatRequest } from './llm.js';

const REQ: LlmChatRequest = {
  model: 'gemini-2.5-flash-lite',
  messages: [{ role: 'user', content: 'hi' }],
  maxTokens: 256,
  temperature: 0.3,
};

function okResponse(content: string) {
  return {
    ok: true,
    status: 200,
    json: async () => ({
      choices: [{ message: { content } }],
      usage: { prompt_tokens: 11, completion_tokens: 22 },
    }),
    text: async () => '',
  } as unknown as Response;
}

function errResponse(status: number, body = '') {
  return {
    ok: false,
    status,
    json: async () => ({}),
    text: async () => body,
  } as unknown as Response;
}

describe('HttpLlmGateway resilience', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('retries once on a transient socket error, then succeeds', async () => {
    const reset = Object.assign(new Error('socket hang up'), { cause: { code: 'ECONNRESET' } });
    const fetchMock = vi
      .fn()
      .mockRejectedValueOnce(reset)
      .mockResolvedValueOnce(okResponse('ok recap'));
    vi.stubGlobal('fetch', fetchMock);

    const out = await new HttpLlmGateway('key').chat(REQ);
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(out.content).toBe('ok recap');
    expect(out.inTokens).toBe(11);
    expect(out.outTokens).toBe(22);
  });

  it('retries once on a 5xx gateway status, then succeeds', async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(errResponse(503, 'upstream busy'))
      .mockResolvedValueOnce(okResponse('recovered'));
    vi.stubGlobal('fetch', fetchMock);

    const out = await new HttpLlmGateway('key').chat(REQ);
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(out.content).toBe('recovered');
  });

  it('does NOT retry a 4xx (client) error', async () => {
    const fetchMock = vi.fn().mockResolvedValue(errResponse(400, 'bad request'));
    vi.stubGlobal('fetch', fetchMock);

    await expect(new HttpLlmGateway('key').chat(REQ)).rejects.toThrow(/400/);
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it('surfaces a clean timeout message when the upstream stalls', async () => {
    const timeout = Object.assign(new Error('aborted'), { name: 'TimeoutError' });
    const fetchMock = vi.fn().mockRejectedValue(timeout);
    vi.stubGlobal('fetch', fetchMock);

    await expect(new HttpLlmGateway('key').chat(REQ)).rejects.toThrow(/timed out after \d+s/);
    // Retried once (timeout is transient), then gave up with the clean message.
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });
});
