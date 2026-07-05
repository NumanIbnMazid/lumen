// Wires the concrete apps/api providers behind the @lumen/ai-providers capability
// registry, so user flows resolve by capability (`stt.batch`, ...) and never bind
// to a concrete vendor. This is the first real adapter of the vendor-abstraction
// platform (LUM-0043); add more adapters + registrations the same way.
import type {
  BatchTranscribeRequest as CapBatchRequest,
  BatchTranscribeResult as CapBatchResult,
  BatchTranscriber as CapBatchTranscriber,
  ChatLlm as CapChatLlm,
  LlmRequest as CapLlmRequest,
  LlmResult as CapLlmResult,
  RecapLlm as CapRecapLlm,
} from '@lumen/ai-providers';
import { ProviderRegistry } from '@lumen/ai-providers';
import type { SpeechmaticsRegion, VendorId } from '@lumen/shared-contracts';
import type { BatchTranscriber as HttpBatchTranscriber } from './batch.js';
import type { LlmGateway } from './llm.js';

const SPEECHMATICS: VendorId = 'speechmatics';
const ASSEMBLYAI: VendorId = 'assemblyai';
const DEFAULT_REGION: SpeechmaticsRegion = 'eu2';

export interface SpeechmaticsBatchOptions {
  region?: SpeechmaticsRegion;
  accuracy?: 'standard' | 'enhanced';
}

/**
 * Adapts the concrete Speechmatics batch transcriber (apps/api `batch.ts`) to the
 * capability-level `stt.batch` interface, translating request/result shapes and
 * emitting a normalized ProviderUsageEstimate for billing/COGS.
 */
export class SpeechmaticsBatchAdapter implements CapBatchTranscriber {
  constructor(
    private readonly inner: HttpBatchTranscriber,
    private readonly opts: SpeechmaticsBatchOptions = {}
  ) {}

  async transcribeBatch(req: CapBatchRequest): Promise<CapBatchResult> {
    const region =
      this.opts.region ?? (req.context.region as SpeechmaticsRegion | undefined) ?? DEFAULT_REGION;
    const accuracy = this.opts.accuracy ?? 'enhanced';
    const result = await this.inner.transcribe({
      meetingId: req.context.meetingId ?? 'meeting',
      durationSeconds: req.durationSeconds,
      accuracy,
      language: req.language,
      fallbackLanguage: req.fallbackLanguage ?? req.language,
      region,
      audio: req.audio,
    });
    return {
      vendorJobId: result.jobId,
      transcript: result.transcript,
      usage: {
        vendorId: SPEECHMATICS,
        capability: 'stt.batch',
        sku: `speechmatics:stt-batch:${accuracy}`,
        billableSeconds: req.durationSeconds,
      },
    };
  }
}

function llmRegion(context: CapLlmRequest['context']): 'us' | 'eu' {
  return (context.region ?? '').toLowerCase().startsWith('eu') ? 'eu' : 'us';
}

/**
 * Adapts the AssemblyAI LLM gateway (apps/api `llm.ts`) to BOTH the `llm.recap`
 * and `llm.chat` capabilities. Recap and chat share one gateway; the capability
 * only changes the emitted usage `sku`/`capability` for metering.
 */
export class AssemblyAiLlmAdapter implements CapRecapLlm, CapChatLlm {
  constructor(private readonly gateway: LlmGateway) {}

  recap(req: CapLlmRequest): Promise<CapLlmResult> {
    return this.complete(req, 'llm.recap');
  }

  chat(req: CapLlmRequest): Promise<CapLlmResult> {
    return this.complete(req, 'llm.chat');
  }

  private async complete(
    req: CapLlmRequest,
    capability: 'llm.recap' | 'llm.chat'
  ): Promise<CapLlmResult> {
    const result = await this.gateway.chat({
      model: req.model,
      messages: req.messages,
      maxTokens: req.maxTokens,
      temperature: req.temperature,
      region: llmRegion(req.context),
      ...(req.responseFormat ? { responseFormat: req.responseFormat } : {}),
    });
    return {
      content: result.content,
      usage: {
        vendorId: ASSEMBLYAI,
        capability,
        sku: `assemblyai:${req.model}`,
        inTokens: result.inTokens,
        outTokens: result.outTokens,
      },
    };
  }
}

export interface ProviderWiring {
  /** Concrete Speechmatics batch transcriber (secrets injected in apps/api). */
  batch?: HttpBatchTranscriber;
  /** Concrete AssemblyAI LLM gateway. */
  llm?: LlmGateway;
  /** Speechmatics batch options (region/accuracy). */
  speechmatics?: SpeechmaticsBatchOptions;
}

/**
 * Build a ProviderRegistry from the concrete providers that are wired. Only the
 * capabilities whose provider is supplied get registered. Extend this as more
 * providers are wrapped (live STT, diarization, Deepgram, ...).
 */
export function buildProviderRegistry(wiring: ProviderWiring = {}): ProviderRegistry {
  const registry = new ProviderRegistry();
  if (wiring.batch) {
    const batch = wiring.batch;
    registry.register({
      vendorId: SPEECHMATICS,
      capability: 'stt.batch',
      factory: () => new SpeechmaticsBatchAdapter(batch, wiring.speechmatics),
    });
  }
  if (wiring.llm) {
    const llm = wiring.llm;
    registry.register({
      vendorId: ASSEMBLYAI,
      capability: 'llm.recap',
      factory: () => new AssemblyAiLlmAdapter(llm),
    });
    registry.register({
      vendorId: ASSEMBLYAI,
      capability: 'llm.chat',
      factory: () => new AssemblyAiLlmAdapter(llm),
    });
  }
  return registry;
}
