// Wires the concrete apps/api providers behind the @lumen/ai-providers capability
// registry, so user flows resolve by capability (`stt.batch`, ...) and never bind
// to a concrete vendor. This is the first real adapter of the vendor-abstraction
// platform (LUM-0043); add more adapters + registrations the same way.
import type {
  BatchTranscribeRequest as CapBatchRequest,
  BatchTranscribeResult as CapBatchResult,
  BatchTranscriber as CapBatchTranscriber,
  ChatLlm as CapChatLlm,
  DiarizationRequest as CapDiarizationRequest,
  Diarizer as CapDiarizer,
  LiveAccessGrant as CapLiveAccessGrant,
  LiveAccessProvisioner as CapLiveAccessProvisioner,
  LiveAccessRequest as CapLiveAccessRequest,
  LlmRequest as CapLlmRequest,
  LlmResult as CapLlmResult,
  RecapLlm as CapRecapLlm,
  SpeakerTurn as CapSpeakerTurn,
} from '@lumen/ai-providers';
import { ProviderRegistry } from '@lumen/ai-providers';
import type { SpeechmaticsRegion, VendorId } from '@lumen/shared-contracts';
import type { BatchTranscriber as HttpBatchTranscriber } from './batch.js';
import type { LlmGateway } from './llm.js';
import type { SpeechmaticsTokenMinter } from './speechmatics.js';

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

/**
 * Adapts the Speechmatics realtime token minter to the capability-level
 * `stt.live` access-provisioning interface (LUM-0043): live STT is
 * client-connects-direct, so the capability grants a short-lived token +
 * endpoint rather than streaming audio through the server.
 */
export class SpeechmaticsLiveProvisioner implements CapLiveAccessProvisioner {
  readonly vendorId = SPEECHMATICS;

  constructor(private readonly minter: SpeechmaticsTokenMinter) {}

  async provisionLiveAccess(req: CapLiveAccessRequest): Promise<CapLiveAccessGrant> {
    const minted = await this.minter.mintRealtimeToken({
      region: (req.region as SpeechmaticsRegion) ?? DEFAULT_REGION,
      ttlSeconds: req.ttlSeconds,
    });
    return {
      vendorId: SPEECHMATICS,
      token: minted.token,
      expiresAtMs: minted.expiresAtMs,
      wssUrl: minted.wssUrl,
    };
  }
}

/**
 * Adapts Speechmatics batch transcription (whose jobs already run
 * `diarization: 'speaker'`) to the capability-level `diarization` interface by
 * mapping the json-v2 transcript to SpeakerTurn[]. Behavioral contract:
 * docs/project/redesign/LUM-0050-diarization-adapter-spec.md
 */
export class SpeechmaticsDiarizer implements CapDiarizer {
  constructor(
    private readonly inner: HttpBatchTranscriber,
    private readonly opts: SpeechmaticsBatchOptions = {}
  ) {}

  async diarize(req: CapDiarizationRequest): Promise<CapSpeakerTurn[]> {
    const region =
      this.opts.region ?? (req.context.region as SpeechmaticsRegion | undefined) ?? DEFAULT_REGION;
    const accuracy = this.opts.accuracy ?? 'enhanced';
    const language = req.context.language ?? 'auto';
    const { transcript } = await this.inner.transcribe({
      meetingId: req.context.meetingId ?? 'meeting',
      durationSeconds: req.durationSeconds,
      accuracy,
      language,
      fallbackLanguage: language,
      region,
      audio: req.audio,
    });
    return mapTranscriptToTurns(transcript);
  }
}

interface SpeechmaticsWord {
  speaker?: string;
  time?: number;
  end_time?: number;
  confidence?: number;
}
interface SpeechmaticsResult {
  start_time?: number;
  end_time?: number;
  alternatives?: SpeechmaticsWord[];
}

/**
 * Map a Speechmatics json-v2 transcript to SpeakerTurn[]. Timestamps are read
 * from `alternatives[0]` (the fake shape) with a fallback to result-level
 * `start_time`/`end_time` (the real json-v2 shape). Results with no usable
 * timing are skipped; a malformed transcript throws.
 */
function mapTranscriptToTurns(transcript: unknown): CapSpeakerTurn[] {
  if (
    !transcript ||
    typeof transcript !== 'object' ||
    !Array.isArray((transcript as { results?: unknown }).results)
  ) {
    throw new Error('malformed Speechmatics transcript: missing results[]');
  }
  const results = (transcript as { results: SpeechmaticsResult[] }).results;
  const turns: CapSpeakerTurn[] = [];
  for (const r of results) {
    const alt = r.alternatives?.[0];
    const startS = alt?.time ?? r.start_time;
    const endS = alt?.end_time ?? r.end_time;
    if (startS === undefined || endS === undefined) continue;
    const turn: CapSpeakerTurn = {
      speakerLabel: alt?.speaker ?? 'S1',
      startMs: Math.round(startS * 1000),
      endMs: Math.round(endS * 1000),
    };
    if (alt?.confidence !== undefined) turn.confidence = alt.confidence;
    turns.push(turn);
  }
  return turns;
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
    registry.register({
      vendorId: SPEECHMATICS,
      capability: 'diarization',
      factory: () => new SpeechmaticsDiarizer(batch, wiring.speechmatics),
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
