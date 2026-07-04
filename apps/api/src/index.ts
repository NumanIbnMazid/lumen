// @lumen/api — Lumen cloud control + data plane.
// Holds vendor keys, mints short-lived Speechmatics tokens, proxies recap/chat,
// signs entitlement/config snapshots, ingests usage, and processes Paddle
// webhooks. The desktop client is untrusted; this service is authoritative.

export { type AppDeps, createApp } from './app.js';
export { type ApiEnv, loadEnv } from './env.js';
export {
  type AuthVerifier,
  type AuthedUser,
  bearerFromHeader,
  RejectAllAuthVerifier,
  StaticAuthVerifier,
  SupabaseJwtVerifier,
} from './auth/verifier.js';
export {
  canonicalize,
  generateSignerKeys,
  keysFromPrivatePem,
  publicKeyPem,
  signPayload,
  type SignerKeys,
  verifyPayload,
} from './crypto/signing.js';
export type { ControlPlaneStore } from './db/port.js';
export { InMemoryStore } from './db/memory.js';
export { buildEffectiveConfig } from './services/config.js';
export { buildEntitlement } from './services/entitlements.js';
export {
  mapPaddleEvent,
  parsePaddleSignature,
  type PaddleEvent,
  verifyPaddleSignature,
} from './billing/paddle.js';
export {
  FakeSpeechmaticsMinter,
  HttpSpeechmaticsMinter,
  realtimeWssUrl,
  type SpeechmaticsTokenMinter,
} from './providers/speechmatics.js';
export {
  FakeLlmGateway,
  HttpLlmGateway,
  type LlmGateway,
  type LlmChatRequest,
  type LlmChatResult,
} from './providers/llm.js';
export { FakeBatchTranscriber, type BatchTranscriber } from './providers/batch.js';
