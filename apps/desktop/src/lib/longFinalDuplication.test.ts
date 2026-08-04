import { describe, expect, it } from 'vitest';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { EMPTY_GROUPING_CACHE, regroupIncrementally } from './incrementalGrouping.js';

const seg = (id: string, text: string, startMs: number): TranscriptSegment => ({
  id,
  meeting_id: 'm',
  start_ms: startMs,
  end_ms: startMs + 1000,
  text,
  language: 'en',
  speaker_id: 'spk-1',
});

describe('LUM-0203 regression: a long final must not duplicate on append', () => {
  it('keeps one row per segment and unique ids', () => {
    const long = 'This is a committed sentence of a reasonable length. '.repeat(11).trim();
    const a = seg('L', long, 0);
    const b = seg('N', 'Next line.', 60_000);
    let cache = regroupIncrementally(EMPTY_GROUPING_CACHE, [a]);
    cache = regroupIncrementally(cache, [a, b]);
    const ids = cache.sentences.map((s) => s.id);
    expect(new Set(ids).size, `duplicate row ids: ${JSON.stringify(ids)}`).toBe(ids.length);
    const rendered = cache.sentences.map((s) => s.text).join(' ');
    const occurrences =
      rendered.split('This is a committed sentence of a reasonable length.').length - 1;
    expect(occurrences, 'the long final was rendered more than once').toBe(11);
  });
});
