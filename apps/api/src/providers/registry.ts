// Wires the concrete apps/api providers behind the @lumen/ai-providers capability
// registry, so user flows resolve by capability (`stt.batch`, ...) and never bind
// to a concrete vendor. This is the first real adapter of the vendor-abstraction
// platform (LUM-0043); add more adapters + registrations the same way.
import type {
  BatchTranscribeRequest as CapBatchRequest,
  BatchTranscribeResult as CapBatchResult,
  BatchTranscriber as CapBatchTranscriber,
} from '@lumen/ai-providers';
import { ProviderRegistry } from '@lumen/ai-providers';
import type { SpeechmaticsRegion, VendorId } from '@lumen/shared-contracts';
import type { BatchTranscriber as HttpBatchTranscriber } from './batch.js';

const SPEECHMATICS: VendorId = 'speechmatics';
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

/**
 * Build a ProviderRegistry with the concrete adapters registered. Extend this as
 * more providers are wrapped (AssemblyAI, Deepgram, LLM recap/chat, ...).
 */
export function buildProviderRegistry(
  batch: HttpBatchTranscriber,
  opts?: SpeechmaticsBatchOptions
): ProviderRegistry {
  const registry = new ProviderRegistry();
  registry.register({
    vendorId: SPEECHMATICS,
    capability: 'stt.batch',
    factory: () => new SpeechmaticsBatchAdapter(batch, opts),
  });
  return registry;
}
