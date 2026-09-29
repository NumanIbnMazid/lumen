/**
 * Server-side proxy to the AssemblyAI LLM Gateway for recap + chat. The desktop
 * sends prompts to `apps/api`, which injects the vendor key and returns the
 * completion plus token usage (so we can meter AI credits authoritatively).
 */

export interface LlmMessage {
  role: 'system' | 'user' | 'assistant';
  content: string;
}

export type ReasoningEffort = 'minimal' | 'low' | 'medium' | 'high';

export interface LlmChatRequest {
  model: string;
  messages: LlmMessage[];
  maxTokens: number;
  temperature: number;
  region?: 'us' | 'eu';
  responseFormat?: { type: 'json_object' };
  /** Sent as `reasoning_effort`; see {@link defaultReasoningEffort}. */
  reasoningEffort?: ReasoningEffort;
}

/**
 * GPT-5, GPT-5 mini and GPT-5 nano reason before they answer — at medium
 * effort unless told otherwise — and the hidden reasoning counts against
 * `max_tokens`. Measured on the managed recap request (LUM-0298): gpt-5-nano
 * spent 9–16k hidden tokens and 80–130 s per recap, so a short meeting could
 * spend the whole budget and return nothing, and a long one passed the
 * gateway deadline. At `low` the same recap took 16–21 s with the same
 * grounding on the public AMI meeting; `minimal` was faster but invented action
 * items and wrote timestamps past the end of the meeting.
 *
 * Every other model is sent exactly as before. GPT-5.1 and later default to no
 * reasoning (and reject a non-default temperature once it is switched on).
 * Some others also reason by default — Gemini 2.5 Flash and Pro, gpt-oss — and
 * need their own measurement before they are added here.
 */
const REASONS_BY_DEFAULT = /^gpt-5(?:-mini|-nano)?(?:-\d{4}-\d{2}-\d{2})?$/i;

export function defaultReasoningEffort(model: string): ReasoningEffort | undefined {
  return REASONS_BY_DEFAULT.test(model.trim()) ? 'low' : undefined;
}

export interface LlmChatResult {
  content: string;
  inTokens: number;
  outTokens: number;
  /**
   * The provider's own stop reason (`stop`, `length`, …), passed straight
   * through. The desktop evidence guard needs it to tell "the answer ran out of
   * tokens" from "the answer was not grounded" — without it a truncated reply
   * ends mid-sentence with no citation and is reported to the user as a
   * grounding failure (LUM-0143 fix-order item 1). `undefined` when the gateway
   * omits it; never invent a value, an assumed `stop` is a silent lie.
   */
  finishReason?: string;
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
      finishReason: 'stop',
    };
  }
}

/**
 * Per-request deadline for the LLM gateway. Node's global `fetch` (undici)
 * defaults to a ~300 s headers timeout, so a stalled upstream would hang a
 * recap/chat request for five minutes and then surface an opaque
 * `UND_ERR_HEADERS_TIMEOUT`. A meeting recap generates non-streaming (headers
 * arrive only after the full completion), but even a 16k-token recap on a fast
 * model completes well inside this window — so exceeding it means the gateway
 * stalled, and we should fail fast and retry rather than wait out the default.
 */
const LLM_REQUEST_TIMEOUT_MS = 120_000;
/** One retry: transient gateway stalls / resets usually clear on a second try. */
const LLM_MAX_ATTEMPTS = 2;

/** True for transient failures worth a retry (timeout / socket reset / DNS). */
function isRetryableLlmError(err: unknown): boolean {
  if (err instanceof Error) {
    if (err.name === 'AbortError' || err.name === 'TimeoutError') return true;
    const code = (err as { cause?: { code?: string } }).cause?.code ?? '';
    return [
      'UND_ERR_HEADERS_TIMEOUT',
      'UND_ERR_BODY_TIMEOUT',
      'UND_ERR_CONNECT_TIMEOUT',
      'ECONNRESET',
      'ECONNREFUSED',
      'ETIMEDOUT',
      'EAI_AGAIN',
    ].includes(code);
  }
  return false;
}

class LlmGatewayHttpError extends Error {
  constructor(
    readonly status: number,
    readonly detail: string
  ) {
    super(`llm gateway failed: ${status}${detail ? ` ${detail}` : ''}`);
  }
}

/**
 * The request without the optional hint the model explicitly rejected, or
 * `null` when the error is not such a rejection. Some gateway models accept
 * recap JSON but reject the legacy `json_object` hint, and a model can refuse
 * `reasoning_effort` (directly, or through the temperature it then forbids).
 * Only these explicit compatibility errors are retried. The desktop still
 * parses and validates the complete recap contract before storing anything,
 * so dropping a hint does not relax the product safety gate.
 */
function withoutRejectedHint(req: LlmChatRequest, err: unknown): LlmChatRequest | null {
  if (!(err instanceof LlmGatewayHttpError) || err.status !== 400) return null;
  const detail = err.detail.toLocaleLowerCase();
  if (req.responseFormat && detail.includes('does not support response_format')) {
    const { responseFormat: _, ...rest } = req;
    return rest;
  }
  if (req.reasoningEffort && (detail.includes('reasoning') || detail.includes('temperature'))) {
    const { reasoningEffort: _, ...rest } = req;
    return rest;
  }
  return null;
}

/** Real implementation over the AssemblyAI LLM Gateway (OpenAI-compatible). */
export class HttpLlmGateway implements LlmGateway {
  constructor(private readonly apiKey: string) {}

  async chat(req: LlmChatRequest): Promise<LlmChatResult> {
    let attempt = req;
    for (;;) {
      try {
        return await this.send(attempt);
      } catch (err) {
        // Each retry removes one hint, so this ends after at most two.
        const next = withoutRejectedHint(attempt, err);
        if (!next) throw err;
        attempt = next;
      }
    }
  }

  private async send(req: LlmChatRequest): Promise<LlmChatResult> {
    const host =
      req.region === 'eu'
        ? 'https://llm-gateway.eu.assemblyai.com'
        : 'https://llm-gateway.assemblyai.com';
    const payload = JSON.stringify({
      model: req.model,
      messages: req.messages,
      max_tokens: req.maxTokens,
      temperature: req.temperature,
      ...(req.responseFormat ? { response_format: req.responseFormat } : {}),
      ...(req.reasoningEffort ? { reasoning_effort: req.reasoningEffort } : {}),
    });

    let lastErr: unknown;
    for (let attempt = 1; attempt <= LLM_MAX_ATTEMPTS; attempt += 1) {
      try {
        const res = await fetch(`${host}/v1/chat/completions`, {
          method: 'POST',
          headers: {
            Authorization: `Bearer ${this.apiKey}`,
            'Content-Type': 'application/json',
          },
          body: payload,
          // Fail fast on a stalled upstream instead of the ~5 min undici default.
          signal: AbortSignal.timeout(LLM_REQUEST_TIMEOUT_MS),
        });
        if (!res.ok) {
          // 429 / 5xx from the gateway are worth one retry; 4xx (bad request,
          // auth) are not — surface them immediately.
          const retryableStatus = res.status === 429 || res.status >= 500;
          const detail = (await res.text().catch(() => '')).slice(0, 200);
          const err = new LlmGatewayHttpError(res.status, detail);
          if (retryableStatus && attempt < LLM_MAX_ATTEMPTS) {
            lastErr = err;
            continue;
          }
          throw err;
        }
        const json = (await res.json()) as {
          choices: { message: { content: string }; finish_reason?: string }[];
          usage?: { prompt_tokens?: number; completion_tokens?: number };
        };
        const finishReason = json.choices[0]?.finish_reason;
        return {
          content: json.choices[0]?.message.content ?? '',
          inTokens: json.usage?.prompt_tokens ?? 0,
          outTokens: json.usage?.completion_tokens ?? 0,
          // Conditional spread, not `finishReason: undefined` — the project
          // builds with `exactOptionalPropertyTypes`, so "absent" and "present
          // and undefined" are different types, and absent is what we mean.
          ...(finishReason ? { finishReason } : {}),
        };
      } catch (err) {
        lastErr = err;
        if (attempt < LLM_MAX_ATTEMPTS && isRetryableLlmError(err)) continue;
        if (err instanceof Error && (err.name === 'AbortError' || err.name === 'TimeoutError')) {
          throw new Error(`llm gateway timed out after ${LLM_REQUEST_TIMEOUT_MS / 1000}s`);
        }
        throw err;
      }
    }
    throw lastErr instanceof Error ? lastErr : new Error('llm gateway failed');
  }
}
