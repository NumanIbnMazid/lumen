import { DEFAULT_OBSERVABILITY_CONFIG } from '@lumen/observability-core';
import type {
  ApiCallLogEntry,
  ApiCallLogListResponse,
  ApiCallLogQuery,
} from '@lumen/shared-contracts';
import { ApiCallLogQuery as ApiCallLogQuerySchema } from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';

export function parseApiCallLogQuery(args: {
  userId?: string;
  userEmail?: string;
  provider?: string;
  operation?: string;
  status?: string;
  meetingId?: string;
  fromMs: number | null;
  toMs: number | null;
  limit: number | null;
  offset: number | null;
}): ApiCallLogQuery {
  const parsed = ApiCallLogQuerySchema.safeParse({
    ...(args.userId ? { userId: args.userId } : {}),
    ...(args.userEmail ? { userEmail: args.userEmail } : {}),
    ...(args.provider === 'speechmatics' || args.provider === 'assemblyai'
      ? { provider: args.provider }
      : {}),
    ...(args.operation ? { operation: args.operation } : {}),
    ...(args.status === 'ok' || args.status === 'error' || args.status === 'blocked'
      ? { status: args.status }
      : {}),
    ...(args.meetingId ? { meetingId: args.meetingId } : {}),
    ...(args.fromMs !== null ? { fromMs: args.fromMs } : {}),
    ...(args.toMs !== null ? { toMs: args.toMs } : {}),
    ...(args.limit !== null ? { limit: args.limit } : {}),
    ...(args.offset !== null ? { offset: args.offset } : {}),
  });
  if (!parsed.success) throw new Error('invalid_query');
  return parsed.data;
}

export async function listApiCallLogs(
  store: ControlPlaneStore,
  query: ApiCallLogQuery
): Promise<ApiCallLogListResponse> {
  const limit = Math.min(
    query.limit ?? DEFAULT_OBSERVABILITY_CONFIG.defaultListLimit,
    DEFAULT_OBSERVABILITY_CONFIG.maxListLimit
  );
  const offset = query.offset ?? 0;
  return store.listApiCallLogs({ ...query, limit, offset });
}

export function summarizeApiCallLogs(entries: readonly ApiCallLogEntry[]) {
  const byProvider = new Map<
    ApiCallLogEntry['provider'],
    { provider: ApiCallLogEntry['provider']; count: number; errorCount: number }
  >();
  let errorCalls = 0;
  let blockedCalls = 0;
  let durationSum = 0;
  for (const e of entries) {
    durationSum += e.durationMs;
    if (e.status === 'error') errorCalls += 1;
    if (e.status === 'blocked') blockedCalls += 1;
    const row = byProvider.get(e.provider) ?? {
      provider: e.provider,
      count: 0,
      errorCount: 0,
    };
    row.count += 1;
    if (e.status === 'error') row.errorCount += 1;
    byProvider.set(e.provider, row);
  }
  return {
    totalCalls: entries.length,
    errorCalls,
    blockedCalls,
    avgDurationMs: entries.length > 0 ? durationSum / entries.length : 0,
    byProvider: [...byProvider.values()],
  };
}
