import { z } from 'zod';
import { Count, EpochMs, UsdAmount } from './primitives.js';
// Open vendor id (LUM-0043): usage/observability attributes to any routed vendor,
// not just the legacy speechmatics/assemblyai pair. VendorId is a superset, so
// existing rows/values stay valid.
import { VendorId } from './vendor-routing.js';

export const API_CALL_STATUSES = ['ok', 'error', 'blocked'] as const;
export const ApiCallStatus = z.enum(API_CALL_STATUSES);
export type ApiCallStatus = z.infer<typeof ApiCallStatus>;

export const API_CALL_OPERATIONS = [
  'speechmatics.session_token',
  'stt.live_session',
  'speechmatics.batch_token',
  'speechmatics.batch_transcribe',
  'assemblyai.recap',
  'assemblyai.chat',
  'usage.ingest',
] as const;
export const ApiCallOperation = z.enum(API_CALL_OPERATIONS);
export type ApiCallOperation = z.infer<typeof ApiCallOperation>;

/** Structured metadata persisted with each log row (secrets redacted server-side). */
export const ApiCallLogMetadata = z
  .object({
    region: z.string().optional(),
    accuracy: z.enum(['standard', 'enhanced']).optional(),
    model: z.string().optional(),
    language: z.string().optional(),
    sessionId: z.string().optional(),
    jobId: z.string().optional(),
    eventCount: Count.optional(),
    accepted: Count.optional(),
    duplicates: Count.optional(),
    reason: z.string().optional(),
    requestId: z.string().optional(),
  })
  .catchall(z.union([z.string(), z.number(), z.boolean(), z.null()]));
export type ApiCallLogMetadata = z.infer<typeof ApiCallLogMetadata>;

export const ApiCallLogEntry = z.object({
  id: z.string().min(1),
  requestId: z.string().min(1),
  userId: z.string().nullable(),
  userEmail: z.string().nullable(),
  provider: VendorId,
  operation: ApiCallOperation,
  /** SKU channel: rt_enhanced, batch_standard, llm:model, etc. */
  channel: z.string().nullable(),
  meetingId: z.string().nullable(),
  sessionId: z.string().nullable(),
  status: ApiCallStatus,
  httpStatus: Count.nullable(),
  durationMs: Count,
  billableSeconds: Count.nullable(),
  inTokens: Count.nullable(),
  outTokens: Count.nullable(),
  estCostUsd: UsdAmount.nullable(),
  errorCode: z.string().nullable(),
  metadata: ApiCallLogMetadata,
  createdAt: EpochMs,
});
export type ApiCallLogEntry = z.infer<typeof ApiCallLogEntry>;

export const ApiCallLogQuery = z.object({
  userId: z.string().optional(),
  userEmail: z.string().optional(),
  provider: VendorId.optional(),
  operation: ApiCallOperation.optional(),
  status: ApiCallStatus.optional(),
  meetingId: z.string().optional(),
  fromMs: EpochMs.optional(),
  toMs: EpochMs.optional(),
  limit: Count.optional(),
  offset: Count.optional(),
});
export type ApiCallLogQuery = z.infer<typeof ApiCallLogQuery>;

export const ApiCallLogListResponse = z.object({
  entries: z.array(ApiCallLogEntry),
  total: Count,
  limit: Count,
  offset: Count,
});
export type ApiCallLogListResponse = z.infer<typeof ApiCallLogListResponse>;

export const ApiCallLogSummary = z.object({
  totalCalls: Count,
  errorCalls: Count,
  blockedCalls: Count,
  avgDurationMs: z.number().nonnegative(),
  byProvider: z.array(
    z.object({
      provider: VendorId,
      count: Count,
      errorCount: Count,
    })
  ),
});
export type ApiCallLogSummary = z.infer<typeof ApiCallLogSummary>;

export const ObservabilityRuntimeConfig = z.object({
  apiCallLogEnabled: z.boolean(),
  metricsEnabled: z.boolean(),
  defaultListLimit: Count,
  maxListLimit: Count,
});
export type ObservabilityRuntimeConfig = z.infer<typeof ObservabilityRuntimeConfig>;
