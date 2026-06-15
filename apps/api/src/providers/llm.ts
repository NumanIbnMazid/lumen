/**
 * Server-side proxy to the AssemblyAI LLM Gateway for recap + chat. The desktop
 * sends prompts to `apps/api`, which injects the vendor key and returns the
 * completion plus token usage (so we can meter AI credits authoritatively).
 */

export interface LlmMessage {
  role: 'system' | 'user' | 'assistant';
  content: string;
}

export interface LlmChatRequest {
  model: string;
  messages: LlmMessage[];
  maxTokens: number;
  temperature: number;
  region?: 'us' | 'eu';
  responseFormat?: { type: 'json_object' };
}

export interface LlmChatResult {
  content: string;
  inTokens: number;
  outTokens: number;
}

export interface LlmGateway {
  chat(req: LlmChatRequest): Promise<LlmChatResult>;
}

/** Deterministic fake for tests. Reports token usage proportional to input. */
export class FakeLlmGateway implements LlmGateway {
  public calls = 0;
  async chat(req: LlmChatRequest): Promise<LlmChatResult> {
    this.calls += 1;
    const inChars = req.messages.reduce((n, m) => n + m.content.length, 0);
    return {
      content: `[fake completion for ${req.model}]`,
      inTokens: Math.ceil(inChars / 4),
      outTokens: 64,
    };
  }
}

/** Real implementation over the AssemblyAI LLM Gateway (OpenAI-compatible). */
export class HttpLlmGateway implements LlmGateway {
  constructor(private readonly apiKey: string) {}

  async chat(req: LlmChatRequest): Promise<LlmChatResult> {
    const host =
      req.region === 'eu'
        ? 'https://llm-gateway.eu.assemblyai.com'
        : 'https://llm-gateway.assemblyai.com';
    const res = await fetch(`${host}/v1/chat/completions`, {
      method: 'POST',
      headers: {
        Authorization: `Bearer ${this.apiKey}`,
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        model: req.model,
        messages: req.messages,
        max_tokens: req.maxTokens,
        temperature: req.temperature,
        ...(req.responseFormat ? { response_format: req.responseFormat } : {}),
      }),
    });
    if (!res.ok) throw new Error(`llm gateway failed: ${res.status}`);
    const json = (await res.json()) as {
      choices: { message: { content: string } }[];
      usage?: { prompt_tokens?: number; completion_tokens?: number };
    };
    return {
      content: json.choices[0]?.message.content ?? '',
      inTokens: json.usage?.prompt_tokens ?? 0,
      outTokens: json.usage?.completion_tokens ?? 0,
    };
  }
}
