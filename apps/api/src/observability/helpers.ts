import { randomUUID } from 'node:crypto';
import { batchSkuForAccuracy, liveSkuForAccuracy } from '@lumen/billing-core';
import type { AccuracyMode } from '@lumen/shared-contracts';
import type { ControlPlaneStore } from '../db/port.js';
import type { ApiCallRecorder } from './recorder.js';
import type { RecordApiCallInput } from './recorder.js';
import { requestIdFromHeader } from './recorder.js';

export interface ApiCallContext {
  requestId: string;
  startedAt: number;
}

export function beginApiCall(requestIdHeader?: string): ApiCallContext {
  return {
    requestId: requestIdFromHeader(requestIdHeader) ?? randomUUID(),
    startedAt: Date.now(),
  };
}

export function speechmaticsChannel(mode: 'live' | 'batch', accuracy: AccuracyMode): string {
  return mode === 'live' ? liveSkuForAccuracy(accuracy) : batchSkuForAccuracy(accuracy);
}

export async function resolveUserEmail(
  store: ControlPlaneStore,
  userId: string | null | undefined
): Promise<string | null> {
  if (!userId) return null;
  const user = await store.getAppUser(userId);
  return user?.email ?? null;
}

export async function finishApiCall(
  recorder: ApiCallRecorder | undefined,
  ctx: ApiCallContext,
  input: Omit<RecordApiCallInput, 'requestId' | 'durationMs'>
): Promise<void> {
  if (!recorder) return;
  await recorder.record({
    ...input,
    requestId: ctx.requestId,
    durationMs: Date.now() - ctx.startedAt,
  });
}

export function statusFromHttp(httpStatus: number): RecordApiCallInput['status'] {
  if (httpStatus === 402 || httpStatus === 429) return 'blocked';
  if (httpStatus >= 400) return 'error';
  return 'ok';
}
