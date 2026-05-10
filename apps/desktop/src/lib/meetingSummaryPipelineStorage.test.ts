import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  clearPipelineState,
  readPipelineState,
  shouldClearPipelineForSummary,
  writePipelineState,
} from './meetingSummaryPipelineStorage.js';

describe('meetingSummaryPipelineStorage', () => {
  const mid = 'meet-test-1';

  beforeEach(() => {
    sessionStorage.clear();
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
    sessionStorage.clear();
  });

  it('round-trips phase and startedAt', () => {
    vi.setSystemTime(2_000_000);
    writePipelineState(mid, 'summarizing', 2_000_000);
    const st = readPipelineState(mid);
    expect(st).toEqual({ phase: 'summarizing', startedAt: 2_000_000 });
  });

  it('returns null for corrupt json', () => {
    sessionStorage.setItem(`lumen:meeting-summary-pipeline:${mid}`, '{not json');
    expect(readPipelineState(mid)).toBeNull();
  });

  it('returns null for unknown phase', () => {
    sessionStorage.setItem(
      `lumen:meeting-summary-pipeline:${mid}`,
      JSON.stringify({ phase: 'idle', startedAt: 1 })
    );
    expect(readPipelineState(mid)).toBeNull();
  });

  it('expires state older than 30 minutes', () => {
    vi.setSystemTime(10_000_000);
    const old = 10_000_000 - 31 * 60 * 1000;
    sessionStorage.setItem(
      `lumen:meeting-summary-pipeline:${mid}`,
      JSON.stringify({ phase: 'diarizing', startedAt: old })
    );
    expect(readPipelineState(mid)).toBeNull();
  });

  it('clearPipelineState removes key', () => {
    writePipelineState(mid, 'summarizing', 1);
    clearPipelineState(mid);
    expect(sessionStorage.getItem(`lumen:meeting-summary-pipeline:${mid}`)).toBeNull();
  });

  it('shouldClearPipelineForSummary respects skew window', () => {
    const st = { phase: 'summarizing' as const, startedAt: 1_000_000 };
    expect(shouldClearPipelineForSummary(st, 1_000_000)).toBe(true);
    expect(shouldClearPipelineForSummary(st, 999_000)).toBe(true);
    expect(shouldClearPipelineForSummary(st, 939_000)).toBe(false);
  });
});
