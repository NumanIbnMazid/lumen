// @lumen/ai-providers — pluggable AI adapter interfaces + registry.
//
// User flows bind to capabilities (`stt.live`, `llm.recap`, ...), not vendors.
// Adding a new provider = implement the relevant capability interface(s), then
// register adapter factories for (vendorId, capability). Secrets stay in apps/api.

import type { Capability, VendorId } from '@lumen/shared-contracts';

export * from './benchmark.js';
export * from './language.js';
export * from './routing.js';
export * from './vendor-seed.js';

export interface ProviderContext {
  userId: string;
  meetingId?: string;
  language?: string;
  planSlug?: string;
  region?: string;
}

export interface ProviderUsageEstimate {
  vendorId: VendorId;
  capability: Capability;
  sku: string;
  billableSeconds?: number;
  inTokens?: number;
  outTokens?: number;
  estimatedCostUsd?: number;
}

export interface LiveTranscribeRequest {
  audio: AsyncIterable<Uint8Array>;
  language: string;
  fallbackLanguage?: string;
  context: ProviderContext;
  onSegment: (segment: LiveTranscriptSegment) => void;
}

export interface LiveTranscriptSegment {
  id: string;
  text: string;
  startMs: number;
  endMs: number;
  isFinal: boolean;
  speakerLabel?: string;
  language?: string;
  confidence?: number;
}

/**
 * stt.live is temp-token provisioning, not server-side transcription: the
 * client connects to the vendor's realtime socket directly, so the capability
 * grants ACCESS (short-lived token + endpoint) rather than running audio
 * through the server (LUM-0043).
 */
export interface LiveAccessRequest {
  region: string;
  ttlSeconds: number;
  context: ProviderContext;
}

export interface LiveAccessGrant {
  vendorId: VendorId;
  token: string;
  expiresAtMs: number;
  /** Realtime endpoint the client should connect to, when vendor-specific. */
  wssUrl?: string;
}

export interface LiveAccessProvisioner {
  readonly vendorId: VendorId;
  provisionLiveAccess(req: LiveAccessRequest): Promise<LiveAccessGrant>;
}

export interface BatchTranscribeRequest {
  audio: Uint8Array;
  durationSeconds: number;
  language: string;
  fallbackLanguage?: string;
  context: ProviderContext;
}

export interface BatchTranscribeResult {
  vendorJobId: string;
  transcript: unknown;
  usage: ProviderUsageEstimate;
}

export interface DiarizationRequest {
  audio: Uint8Array;
  durationSeconds: number;
  context: ProviderContext;
}

export interface SpeakerTurn {
  speakerLabel: string;
  startMs: number;
  endMs: number;
  confidence?: number;
}

export interface LanguageDetectionRequest {
  audio: Uint8Array;
  context: ProviderContext;
}

export interface LanguageDetectionResult {
  primaryLanguage: string;
  languages: { language: string; confidence: number }[];
}

export interface LlmMessage {
  role: 'system' | 'user' | 'assistant';
  content: string;
}

export interface LlmRequest {
  model: string;
  messages: LlmMessage[];
  maxTokens: number;
  temperature: number;
  responseFormat?: { type: 'json_object' };
  context: ProviderContext;
}

export interface LlmResult {
  content: string;
  usage: ProviderUsageEstimate;
}

export interface LiveTranscriber {
  transcribeLive(req: LiveTranscribeRequest): Promise<ProviderUsageEstimate>;
}

export interface BatchTranscriber {
  transcribeBatch(req: BatchTranscribeRequest): Promise<BatchTranscribeResult>;
}

export interface Diarizer {
  diarize(req: DiarizationRequest): Promise<SpeakerTurn[]>;
}

export interface LanguageDetector {
  detectLanguage(req: LanguageDetectionRequest): Promise<LanguageDetectionResult>;
}

export interface RecapLlm {
  recap(req: LlmRequest): Promise<LlmResult>;
}

export interface ChatLlm {
  chat(req: LlmRequest): Promise<LlmResult>;
}

export interface ProviderAdapterMap {
  'stt.live': LiveTranscriber;
  'stt.batch': BatchTranscriber;
  diarization: Diarizer;
  'language.detect': LanguageDetector;
  'llm.recap': RecapLlm;
  'llm.chat': ChatLlm;
}

export type ImplementedCapability = keyof ProviderAdapterMap;
export type AdapterFactory<C extends ImplementedCapability = ImplementedCapability> =
  () => ProviderAdapterMap[C];

export interface AdapterRegistration<C extends ImplementedCapability = ImplementedCapability> {
  vendorId: VendorId;
  capability: C;
  factory: AdapterFactory<C>;
}

function key(vendorId: VendorId, capability: ImplementedCapability): string {
  return `${vendorId}:${capability}`;
}

export class ProviderRegistry {
  private readonly registrations = new Map<string, AdapterFactory>();

  register<C extends ImplementedCapability>(registration: AdapterRegistration<C>): void {
    this.registrations.set(
      key(registration.vendorId, registration.capability),
      registration.factory as AdapterFactory
    );
  }

  has(vendorId: VendorId, capability: ImplementedCapability): boolean {
    return this.registrations.has(key(vendorId, capability));
  }

  resolve<C extends ImplementedCapability>(
    vendorId: VendorId,
    capability: C
  ): ProviderAdapterMap[C] {
    const factory = this.registrations.get(key(vendorId, capability));
    if (!factory) throw new Error(`No provider adapter registered for ${vendorId}:${capability}`);
    return factory() as ProviderAdapterMap[C];
  }
}

export class FakeBatchTranscriber implements BatchTranscriber {
  constructor(private readonly vendorId: VendorId = 'fake-vendor') {}

  async transcribeBatch(req: BatchTranscribeRequest): Promise<BatchTranscribeResult> {
    return {
      vendorJobId: `fake-${req.context.meetingId ?? 'meeting'}`,
      transcript: { text: 'fake transcript', language: req.language },
      usage: {
        vendorId: this.vendorId,
        capability: 'stt.batch',
        sku: `${this.vendorId}:stt-batch`,
        billableSeconds: req.durationSeconds,
      },
    };
  }
}

export class FakeRecapLlm implements RecapLlm, ChatLlm {
  constructor(private readonly vendorId: VendorId = 'fake-vendor') {}

  async recap(req: LlmRequest): Promise<LlmResult> {
    return this.complete(req, 'llm.recap');
  }

  async chat(req: LlmRequest): Promise<LlmResult> {
    return this.complete(req, 'llm.chat');
  }

  private async complete(
    req: LlmRequest,
    capability: 'llm.recap' | 'llm.chat'
  ): Promise<LlmResult> {
    const inTokens = Math.ceil(
      req.messages.reduce((sum, message) => sum + message.content.length, 0) / 4
    );
    return {
      content: `[fake ${capability} for ${req.model}]`,
      usage: {
        vendorId: this.vendorId,
        capability,
        sku: `${this.vendorId}:${req.model}`,
        inTokens,
        outTokens: 64,
      },
    };
  }
}
