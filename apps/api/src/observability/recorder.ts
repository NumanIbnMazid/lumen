import { randomUUID } from 'node:crypto';
import {
  API_CALLS_TOTAL,
  API_CALL_DURATION_MS,
  type MetricsRegistry,
  redactMetadata,
} from '@lumen/observability-core';
import type { ApiCallLogEntry, ApiCallLogMetadata } from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';
import { isPersistableUserId } from '../db/user-id.js';

export interface ApiCallRecorderDeps {
  store: ControlPlaneStore;
  metrics: MetricsRegistry;
  enabled?: boolean;
}

export interface RecordApiCallInput {
  requestId?: string;
  userId?: string | null;
  userEmail?: string | null;
  provider: ApiCallLogEntry['provider'];
  operation: ApiCallLogEntry['operation'];
  channel?: string | null;
  meetingId?: string | null;
  sessionId?: string | null;
  status: ApiCallLogEntry['status'];
  httpStatus?: number | null;
  durationMs: number;
  billableSeconds?: number | null;
  inTokens?: number | null;
  outTokens?: number | null;
  estCostUsd?: number | null;
  errorCode?: string | null;
  metadata?: Record<string, unknown>;
  createdAt?: number;
}

export class ApiCallRecorder {
  constructor(private readonly deps: ApiCallRecorderDeps) {}

  async record(input: RecordApiCallInput): Promise<ApiCallLogEntry | null> {
    const enabled = this.deps.enabled ?? true;
    const entry: ApiCallLogEntry = {
      id: `acl_${randomUUID()}`,
      requestId: input.requestId ?? randomUUID(),
      userId: input.userId ?? null,
      userEmail: input.userEmail ?? null,
      provider: input.provider,
      operation: input.operation,
      channel: input.channel ?? null,
      meetingId: input.meetingId ?? null,
      sessionId: input.sessionId ?? null,
      status: input.status,
      httpStatus: input.httpStatus ?? null,
      durationMs: Math.max(0, Math.round(input.durationMs)),
      billableSeconds: input.billableSeconds ?? null,
      inTokens: input.inTokens ?? null,
      outTokens: input.outTokens ?? null,
      estCostUsd: input.estCostUsd ?? null,
      errorCode: input.errorCode ?? null,
      metadata: redactMetadata(input.metadata) as ApiCallLogMetadata,
      createdAt: input.createdAt ?? Date.now(),
    };

    this.deps.metrics.incCounter(API_CALLS_TOTAL, 'Total managed API proxy calls', {
      provider: entry.provider,
      operation: entry.operation,
      status: entry.status,
    });
    this.deps.metrics.observeHistogram(
      API_CALL_DURATION_MS,
      'Managed API proxy call duration in milliseconds',
      { provider: entry.provider, operation: entry.operation },
      entry.durationMs
    );

    if (!enabled) return entry;
    if (entry.userId && !isPersistableUserId(entry.userId)) {
      return entry;
    }
    // Observability must NEVER break the request it is observing. A failed audit
    // insert (e.g. a schema drift like an over-tight provider CHECK) is logged
    // and swallowed — otherwise logging a *successful* API call would turn it
    // into a 500 for the user.
    try {
      await this.deps.store.appendApiCallLog(entry);
    } catch (err) {
      console.error('[observability] appendApiCallLog failed (non-fatal):', err);
    }
    return entry;
  }
}

export function requestIdFromHeader(header: string | undefined): string | undefined {
  const trimmed = header?.trim();
  return trimmed && trimmed.length > 0 ? trimmed : undefined;
}

/** Max length of an accepted inbound request id (keeps logs + headers bounded). */
const MAX_REQUEST_ID_LEN = 128;
const SAFE_REQUEST_ID = /^[A-Za-z0-9._-]+$/;

/**
 * Accept an inbound `x-request-id` only when it is a bounded, safe token
 * (alphanumeric + `._-`, ≤128 chars) so it can be trusted in structured logs
 * and reflected in the response header; otherwise return undefined so the caller
 * mints a fresh id. Prevents reflecting arbitrary/oversized client-controlled
 * values back into responses and logs (LUM-0022).
 */
export function safeRequestId(header: string | undefined): string | undefined {
  const id = requestIdFromHeader(header);
  if (!id || id.length > MAX_REQUEST_ID_LEN || !SAFE_REQUEST_ID.test(id)) {
    return undefined;
  }
  return id;
}
