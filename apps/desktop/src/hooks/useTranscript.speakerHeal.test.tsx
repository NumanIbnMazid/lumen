// @vitest-environment happy-dom
/**
 * Regression test for LUM-0101 G1: an already-rendered transcript row whose
 * speaker label heals (a vendor re-label merge, or print-overlap consolidation)
 * must relabel LIVE, not just after the recording stops.
 *
 * `speaker-updated` fires on every committed turn, so the frontend throttles it
 * to a no-op while `activeRefcount > 0` (live) to avoid re-polling SQLite on
 * every diarization label — see the comment in `subscribeEvents`. But that same
 * throttle silently swallowed the rare "two clusters actually merged" case too,
 * so a healed row stayed wrong for the rest of the live session.
 *
 * The engine now emits a second, distinct `speaker-heal` event ONLY when a merge
 * actually happened (at most a handful of times per session). This test proves
 * the frontend always refreshes the live snapshot on `speaker-heal`, even
 * while recording, while still throttling the routine `speaker-updated`
 * event. A delta poll is not enough: a local repair can update an old row
 * after a newer final has advanced the incremental cursor past it.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const invokeCalls: { cmd: string; args: Record<string, unknown> | undefined }[] = [];
const listenHandlers = new Map<string, ((event: { payload: unknown }) => void)[]>();
const callOrder: string[] = [];

interface SnapshotRequest {
  meetingId: string;
  promise: Promise<unknown>;
  resolve: (rows: unknown[]) => void;
}

const snapshotRequests: SnapshotRequest[] = [];
let deferSnapshots = false;
const listenAttempts = new Map<string, number>();
const rejectListenRemaining = new Map<string, number>();

function snapshotRequest(meetingId: string): Promise<unknown> {
  let resolve!: (rows: unknown[]) => void;
  const promise = new Promise<unknown>((next) => {
    resolve = next;
  });
  const request = { meetingId, promise, resolve };
  snapshotRequests.push(request);
  if (!deferSnapshots) queueMicrotask(() => resolve([]));
  return promise;
}

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => {
    invokeCalls.push({ cmd, args });
    callOrder.push(`invoke:${cmd}`);
    if (cmd === 'get_transcript_segments') {
      return snapshotRequest(String(args?.meeting_id ?? args?.meetingId ?? ''));
    }
    if (cmd === 'get_transcript_segments_since') return Promise.resolve([]);
    return Promise.resolve(undefined);
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((event: string, handler: (e: { payload: unknown }) => void) => {
    callOrder.push(`listen:${event}`);
    listenAttempts.set(event, (listenAttempts.get(event) ?? 0) + 1);
    const rejectsRemaining = rejectListenRemaining.get(event) ?? 0;
    if (rejectsRemaining > 0) {
      rejectListenRemaining.set(event, rejectsRemaining - 1);
      return Promise.reject(new Error(`synthetic ${event} registration failure`));
    }
    const list = listenHandlers.get(event) ?? [];
    list.push(handler);
    listenHandlers.set(event, list);
    return Promise.resolve(() => {
      const idx = list.indexOf(handler);
      if (idx >= 0) list.splice(idx, 1);
    });
  }),
}));

vi.mock('../lib/tauriRuntime.js', () => ({
  isTauriRuntime: () => true,
}));

import { groupIntoSentences } from '../lib/transcript.js';
import { useTranscriptFinals } from './useTranscript.js';

function Probe({ id }: { id: string }) {
  const finals = useTranscriptFinals(id, { isActive: true });
  return (
    <div data-meeting={id}>
      {finals.map((row) => (
        <article
          key={row.id}
          data-row-id={row.id}
          data-speaker-id={row.speaker_id ?? row.speakerId ?? 'unknown'}
          data-start-ms={row.start_ms}
          data-end-ms={row.end_ms}
        >
          {row.text}
          <button type="button" data-correction-for={row.id}>
            Correct
          </button>
        </article>
      ))}
    </div>
  );
}

function GroupedProbe({ id }: { id: string }) {
  const finals = useTranscriptFinals(id, { isActive: true });
  return (
    <div>
      {groupIntoSentences(finals).map((row) => (
        <article key={row.id} data-speaker-id={row.speakerId ?? 'unknown'}>
          {row.text}
        </article>
      ))}
    </div>
  );
}

async function flush(ms = 0) {
  await act(async () => {
    await new Promise<void>((r) => setTimeout(r, ms));
  });
}

function countDeltaPolls(meetingId: string): number {
  return invokeCalls.filter(
    (c) => c.cmd === 'get_transcript_segments_since' && (c.args?.meeting_id as string) === meetingId
  ).length;
}

function countSnapshotFetches(meetingId: string): number {
  return invokeCalls.filter(
    (c) => c.cmd === 'get_transcript_segments' && (c.args?.meeting_id as string) === meetingId
  ).length;
}

function fire(event: string, payload: unknown) {
  for (const handler of listenHandlers.get(event) ?? []) {
    handler({ payload });
  }
}

function segment(
  meetingId: string,
  speakerId: string,
  opts: { id?: string; speakerUpdatedAt?: number; text?: string } = {}
) {
  return {
    id: opts.id ?? `${meetingId}-row`,
    meeting_id: meetingId,
    start_ms: 1_000,
    end_ms: 2_000,
    text: opts.text ?? 'Fixed synthetic words.',
    language: 'en',
    speaker_id: speakerId,
    speaker_updated_at: opts.speakerUpdatedAt ?? 1,
    turn_key: 'turn-11111111111111111111111111111111',
    created_at: 1,
  };
}

function transcriptRows(
  meetingId: string,
  targetSpeakerId: string,
  targetSpeakerCursor: number
): ReturnType<typeof segment>[] {
  return Array.from({ length: 7 }, (_, index) => {
    const rowIndex = index + 1;
    const target = rowIndex === 4;
    return {
      ...segment(meetingId, target ? targetSpeakerId : `cluster-${rowIndex}`, {
        id: `${meetingId}-row-${rowIndex}`,
        speakerUpdatedAt: target ? targetSpeakerCursor : rowIndex,
        text: target ? 'Immutable canonical owner target.' : `Stable context row ${rowIndex}.`,
      }),
      start_ms: rowIndex * 1_000,
      end_ms: rowIndex * 1_000 + 750,
      turn_key: `turn-${rowIndex.toString(16).padStart(32, '0')}`,
      created_at: rowIndex,
    };
  });
}

describe('useTranscript speaker-heal live bypass', () => {
  let container: HTMLDivElement;
  let root: Root;
  let mounted: boolean;

  beforeEach(() => {
    invokeCalls.length = 0;
    listenHandlers.clear();
    callOrder.length = 0;
    snapshotRequests.length = 0;
    deferSnapshots = false;
    listenAttempts.clear();
    rejectListenRemaining.clear();
    Object.defineProperty(document, 'visibilityState', {
      configurable: true,
      value: 'visible',
    });
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
    mounted = true;
  });

  afterEach(async () => {
    if (mounted) {
      await act(async () => {
        root.unmount();
      });
    }
    container.remove();
    await new Promise<void>((r) => setTimeout(r, 10));
  });

  it('renders source withdrawal from speaker-heal and rejects the older named snapshot', async () => {
    const meetingId = 'source-withdrawal';
    deferSnapshots = true;
    await act(async () => root.render(<GroupedProbe id={meetingId} />));
    await flush();
    const before = [0, 1, 2].map((index) => ({
      ...segment(meetingId, 'A', {
        id: `source-${index}`,
        text: `word${index}`,
        speakerUpdatedAt: 10,
      }),
      start_ms: index * 1000,
      end_ms: (index + 1) * 1000,
    }));
    await act(async () => snapshotRequests[0]?.resolve(before));
    await flush();
    act(() => {
      fire('speaker-heal', meetingId);
      fire('speaker-heal', meetingId);
    });
    await flush();
    const withdrawn = before.map((row, index) =>
      index === 1
        ? {
            ...row,
            speaker_id: null,
            speakerId: 'A',
            speaker_updated_at: 20,
            speaker_update_reason: 'acoustic_source_uncertain',
          }
        : row
    );
    await act(async () => snapshotRequests[2]?.resolve(withdrawn));
    await flush();
    const owners = () =>
      Array.from(container.querySelectorAll('article'), (row) =>
        row.getAttribute('data-speaker-id')
      );
    expect(owners()).toEqual(['A', 'unknown', 'A']);
    await act(async () => snapshotRequests[1]?.resolve(before));
    await flush();
    expect(owners()).toEqual(['A', 'unknown', 'A']);
    act(() => fire('speaker-heal', meetingId));
    await flush();
    const corrected = before.map((row, index) =>
      index === 1
        ? {
            ...row,
            speaker_id: 'B',
            speaker_updated_at: 30,
            speaker_update_reason: 'acoustic_source_corrected',
          }
        : row
    );
    await act(async () => snapshotRequests[3]?.resolve(corrected));
    await flush();
    expect(owners()).toEqual(['A', 'B', 'A']);
    expect(Array.from(container.querySelectorAll('article'), (row) => row.textContent)).toEqual([
      'word0',
      'word1',
      'word2',
    ]);
  });

  it('keeps a repaired parent and child when stale snapshots and longer final events arrive', async () => {
    const meetingId = 'late-boundary-order';
    deferSnapshots = true;
    await act(async () => root.render(<Probe id={meetingId} />));
    await flush();
    const parent = {
      ...segment(meetingId, 'a', { id: 'parent', text: 'first second' }),
      start_ms: 0,
      end_ms: 2000,
    };
    const later = {
      ...segment(meetingId, 'c', { id: 'later', text: 'later' }),
      start_ms: 3000,
      end_ms: 4000,
    };
    snapshotRequests[0]?.resolve([parent, later]);
    await flush();
    const retainedElement = container.querySelector('[data-row-id="parent"]');
    const unchangedElement = container.querySelector('[data-row-id="later"]');

    fire('speaker-heal', meetingId);
    await flush();
    fire('speaker-heal', meetingId);
    await flush();
    const left = { ...parent, text: 'first ', end_ms: 1000, speaker_updated_at: 30 };
    const right = {
      ...parent,
      id: 'child',
      text: 'second',
      start_ms: 1000,
      speaker_id: 'b',
      speaker_updated_at: 30,
      turn_key: 'turn-22222222222222222222222222222222',
    };
    snapshotRequests[2]?.resolve([left, right, later]);
    await flush();
    snapshotRequests[1]?.resolve([parent, later]);
    await flush();
    await act(async () => fire('transcript-segment', parent));
    await flush();

    const rows = Array.from(container.querySelectorAll('article'));
    expect(rows.map((row) => row.getAttribute('data-row-id'))).toEqual([
      'parent',
      'child',
      'later',
    ]);
    expect(rows.map((row) => row.firstChild?.textContent)).toEqual(['first ', 'second', 'later']);
    expect(rows.map((row) => row.getAttribute('data-speaker-id'))).toEqual(['a', 'b', 'c']);
    expect(rows[0]).toBe(retainedElement);
    expect(rows[2]).toBe(unchangedElement);
  });

  it('does not poll on routine speaker-updated while live (activeRefcount > 0)', async () => {
    await act(async () => {
      root.render(<Probe id="m-heal-1" />);
    });
    await flush();
    const before = countDeltaPolls('m-heal-1');

    await act(async () => {
      fire('speaker-updated', 'm-heal-1');
    });
    await flush();

    expect(countDeltaPolls('m-heal-1')).toBe(before);
  });

  it('refreshes the live snapshot on speaker-heal, even while live', async () => {
    await act(async () => {
      root.render(<Probe id="m-heal-2" />);
    });
    await flush();
    const beforeSnapshots = countSnapshotFetches('m-heal-2');
    const beforeDeltas = countDeltaPolls('m-heal-2');

    await act(async () => {
      fire('speaker-heal', 'm-heal-2');
    });
    await flush();

    expect(countSnapshotFetches('m-heal-2')).toBeGreaterThan(beforeSnapshots);
    expect(countDeltaPolls('m-heal-2')).toBe(beforeDeltas);
  });

  it('ignores speaker-heal events for a different meeting', async () => {
    await act(async () => {
      root.render(<Probe id="m-heal-3" />);
    });
    await flush();
    const before = countDeltaPolls('m-heal-3');

    await act(async () => {
      fire('speaker-heal', 'some-other-meeting');
    });
    await flush();

    expect(countDeltaPolls('m-heal-3')).toBe(before);
  });

  it('registers the event listeners before requesting the initial snapshot', async () => {
    await act(async () => {
      root.render(<Probe id="m-heal-order" />);
    });
    await flush();

    const snapshotIndex = callOrder.indexOf('invoke:get_transcript_segments');
    const segmentListenerIndex = callOrder.indexOf('listen:transcript-segment');
    const healListenerIndex = callOrder.indexOf('listen:speaker-heal');
    expect(segmentListenerIndex).toBeGreaterThanOrEqual(0);
    expect(healListenerIndex).toBeGreaterThanOrEqual(0);
    expect(segmentListenerIndex).toBeLessThan(snapshotIndex);
    expect(healListenerIndex).toBeLessThan(snapshotIndex);
  });

  it('retries a rejected listener before snapshot readiness and visibility cannot bypass the barrier', async () => {
    deferSnapshots = true;
    rejectListenRemaining.set('speaker-heal', 1);
    await act(async () => {
      root.render(<Probe id="m-listener-retry" />);
    });
    await flush();

    expect(snapshotRequests).toHaveLength(0);
    expect(listenAttempts.get('speaker-heal')).toBe(1);

    await act(async () => {
      document.dispatchEvent(new Event('visibilitychange'));
    });
    await flush();
    expect(snapshotRequests).toHaveLength(0);

    await flush(40);
    expect(listenAttempts.get('transcript-segment')).toBe(2);
    expect(listenAttempts.get('transcript-partial')).toBe(2);
    expect(listenAttempts.get('speaker-updated')).toBe(2);
    expect(listenAttempts.get('speaker-heal')).toBe(2);
    expect(listenAttempts.get('transcript-documents-updated')).toBe(2);
    expect(snapshotRequests).toHaveLength(1);

    await act(async () => {
      fire('transcript-segment', segment('m-listener-retry', 'cluster-between'));
    });
    expect(container.querySelector('[data-row-id="m-listener-retry-row"]')).not.toBeNull();
    await act(async () => {
      snapshotRequests[0]?.resolve([]);
      await Promise.resolve();
    });
    expect(
      container
        .querySelector('[data-row-id="m-listener-retry-row"]')
        ?.getAttribute('data-speaker-id')
    ).toBe('cluster-between');
  });

  it('bounds permanent listener rejection and stops retries plus peer listeners on unmount', async () => {
    deferSnapshots = true;
    rejectListenRemaining.set('transcript-partial', 99);
    await act(async () => {
      root.render(<Probe id="m-listener-permanent" />);
    });
    await flush(150);

    expect(listenAttempts.get('transcript-segment')).toBe(3);
    expect(listenAttempts.get('transcript-partial')).toBe(3);
    expect(listenAttempts.get('speaker-updated')).toBe(3);
    expect(listenAttempts.get('speaker-heal')).toBe(3);
    expect(listenAttempts.get('transcript-documents-updated')).toBe(3);
    expect(snapshotRequests).toHaveLength(0);
    expect([...listenHandlers.values()].flat()).toHaveLength(0);

    await act(async () => root.unmount());
    mounted = false;
    const attemptsAtUnmount = new Map(listenAttempts);
    await flush(60);
    expect(listenAttempts).toEqual(attemptsAtUnmount);
    expect([...listenHandlers.values()].flat()).toHaveLength(0);
  });

  it('does not lose a final emitted after listener registration while the initial snapshot is pending', async () => {
    deferSnapshots = true;
    await act(async () => {
      root.render(<Probe id="m-heal-between" />);
    });
    await flush();
    expect(snapshotRequests).toHaveLength(1);

    await act(async () => {
      fire('transcript-segment', segment('m-heal-between', 'cluster-current'));
    });
    expect(container.querySelector('[data-row-id="m-heal-between-row"]')).not.toBeNull();

    await act(async () => {
      snapshotRequests[0]?.resolve([]);
      await Promise.resolve();
    });

    const row = container.querySelector('[data-row-id="m-heal-between-row"]');
    expect(row?.getAttribute('data-speaker-id')).toBe('cluster-current');
    expect(row?.textContent).toContain('Fixed synthetic words.');
    expect(row?.querySelector('[data-correction-for="m-heal-between-row"]')).not.toBeNull();
  });

  it('does not let a stale initial response overwrite a newer speaker-heal response', async () => {
    deferSnapshots = true;
    await act(async () => {
      root.render(<Probe id="m-heal-stale" />);
    });
    await flush();
    expect(snapshotRequests).toHaveLength(1);

    await act(async () => {
      fire('speaker-heal', 'm-heal-stale');
    });
    expect(snapshotRequests).toHaveLength(2);

    const healed = segment('m-heal-stale', 'cluster-canonical', { speakerUpdatedAt: 20 });
    const stale = segment('m-heal-stale', 'cluster-provisional', { speakerUpdatedAt: 10 });
    await act(async () => {
      snapshotRequests[1]?.resolve([healed]);
      await Promise.resolve();
    });
    await act(async () => {
      snapshotRequests[0]?.resolve([stale]);
      await Promise.resolve();
    });

    const row = container.querySelector('[data-row-id="m-heal-stale-row"]');
    expect(row?.getAttribute('data-speaker-id')).toBe('cluster-canonical');
    expect(row?.getAttribute('data-start-ms')).toBe('1000');
    expect(row?.getAttribute('data-end-ms')).toBe('2000');
    expect(row?.textContent).toContain('Fixed synthetic words.');
    expect(row?.querySelector('[data-correction-for="m-heal-stale-row"]')).not.toBeNull();
  });

  it.each([
    ['empty', 'later-response-first'],
    ['empty', 'healed-response-first'],
    ['significant-drop', 'later-response-first'],
    ['significant-drop', 'healed-response-first'],
    ['stale-full', 'later-response-first'],
    ['stale-full', 'healed-response-first'],
  ] as const)(
    'reconciles %s whole responses by row cursor with %s completion',
    async (responseKind, completionOrder) => {
      deferSnapshots = true;
      const meetingId = `m-response-${responseKind}-${completionOrder}`;
      await act(async () => {
        root.render(<Probe id={meetingId} />);
      });
      await flush();
      expect(snapshotRequests).toHaveLength(1);

      const baseline = transcriptRows(meetingId, 'cluster-provisional', 10);
      await act(async () => {
        snapshotRequests[0]?.resolve(baseline);
        await Promise.resolve();
      });
      expect(container.querySelectorAll('article')).toHaveLength(7);

      await act(async () => fire('speaker-heal', meetingId));
      await act(async () => fire('speaker-heal', meetingId));
      expect(snapshotRequests).toHaveLength(3);

      const healed = transcriptRows(meetingId, 'cluster-canonical', 30);
      const laterResponse =
        responseKind === 'empty'
          ? []
          : responseKind === 'significant-drop'
            ? baseline.slice(0, 2)
            : transcriptRows(meetingId, 'cluster-provisional', 10);
      const healRequest = snapshotRequests[1];
      const laterRequest = snapshotRequests[2];
      if (completionOrder === 'later-response-first') {
        await act(async () => {
          laterRequest?.resolve(laterResponse);
          await Promise.resolve();
        });
        await act(async () => {
          healRequest?.resolve(healed);
          await Promise.resolve();
        });
      } else {
        await act(async () => {
          healRequest?.resolve(healed);
          await Promise.resolve();
        });
        await act(async () => {
          laterRequest?.resolve(laterResponse);
          await Promise.resolve();
        });
      }

      const target = container.querySelector(`[data-row-id="${meetingId}-row-4"]`);
      expect(container.querySelectorAll('article')).toHaveLength(7);
      expect(target?.getAttribute('data-speaker-id')).toBe('cluster-canonical');
      expect(target?.getAttribute('data-start-ms')).toBe('4000');
      expect(target?.getAttribute('data-end-ms')).toBe('4750');
      expect(target?.textContent).toContain('Immutable canonical owner target.');
      expect(target?.querySelector(`[data-correction-for="${meetingId}-row-4"]`)).not.toBeNull();
    }
  );
});
