// @vitest-environment happy-dom
import { act } from 'react';
import { flushSync } from 'react-dom';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Speaker } from '../hooks/useSpeakers.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type EventHandler = (event: { payload: unknown }) => void;
type DeferredRequest<T> = {
  meetingId: string;
  promise: Promise<T>;
  resolve: (value: T) => void;
};

const transcriptSnapshots = new Map<string, TranscriptSegment[]>();
const speakerRequests: DeferredRequest<Speaker[]>[] = [];
const listenHandlers = new Map<string, EventHandler[]>();
const callOrder: string[] = [];
const listenCompletionResolvers: Array<() => void> = [];
let deferListenCompletion = false;

function deferredSpeakerRequest(meetingId: string): Promise<Speaker[]> {
  let resolve!: (value: Speaker[]) => void;
  const promise = new Promise<Speaker[]>((next) => {
    resolve = next;
  });
  speakerRequests.push({ meetingId, promise, resolve });
  return promise;
}

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: Record<string, unknown>) => {
    const meetingId = String(args?.meeting_id ?? args?.meetingId ?? '');
    callOrder.push(`invoke:${cmd}`);
    if (cmd === 'speakers_list') return deferredSpeakerRequest(meetingId);
    if (cmd === 'get_transcript_segments') {
      return Promise.resolve(transcriptSnapshots.get(meetingId) ?? []);
    }
    if (cmd === 'get_transcript_segments_since') return Promise.resolve([]);
    return Promise.resolve(undefined);
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((event: string, handler: EventHandler) => {
    callOrder.push(`listen:${event}`);
    const handlers = listenHandlers.get(event) ?? [];
    handlers.push(handler);
    listenHandlers.set(event, handlers);
    const unlisten = () => {
      const index = handlers.indexOf(handler);
      if (index >= 0) handlers.splice(index, 1);
    };
    if (!deferListenCompletion) return Promise.resolve(unlisten);
    return new Promise<() => void>((resolve) => {
      listenCompletionResolvers.push(() => resolve(unlisten));
    });
  }),
}));

vi.mock('../hooks/useSettings.js', () => ({
  useSettings: () => ({ settings: { maxSpeakers: 8 } }),
}));

vi.mock('../hooks/useCloudEntitlements.js', () => ({
  useCloudEntitlements: () => ({ status: { managedMode: false, config: null } }),
}));

vi.mock('../hooks/useVoiceTags.js', () => ({
  useVoiceTagResolver: () => () => null,
}));

vi.mock('../lib/tauriRuntime.js', () => ({
  isTauriRuntime: () => true,
}));

const { LiveTranscriptCaptionCore } = await import('./LiveTranscriptCaptionCore.js');

interface VendorReplay {
  vendor: 'speechmatics' | 'soniox' | 'elevenlabs';
  canonicalTexts: readonly [string, string, string, string, string, string, string, string];
  timingOffsetMs: number;
  timingStrideMs: number;
  timingDurationMs: number;
  partialRevisions: ReadonlyArray<{
    text: string;
    speakerId: string | null;
    endMs: number;
  }>;
  finalText: string;
  finalSpeakerId: string;
}

const VENDOR_REPLAYS: readonly VendorReplay[] = [
  {
    vendor: 'speechmatics',
    canonicalTexts: [
      'Shared profile opening.',
      'Shared profile continuation.',
      'First same-name person.',
      'Second same-name person.',
      'Unknown interruption.',
      'Shared profile after unknown.',
      'First reconnect voice.',
      'Second reconnect voice.',
    ],
    timingOffsetMs: 0,
    timingStrideMs: 2_000,
    timingDurationMs: 1_000,
    partialRevisions: [
      { text: 'Word-timed hypothesis.', speakerId: 'cluster-b', endMs: 4_420 },
      { text: 'Word-timed hypothesis closes.', speakerId: 'cluster-b', endMs: 4_780 },
    ],
    finalText: 'Word-timed hypothesis closes.',
    finalSpeakerId: 'cluster-b',
  },
  {
    vendor: 'soniox',
    canonicalTexts: [
      'Cumulative token opening.',
      'Cumulative token continuation.',
      'Cumulative first namesake.',
      'Cumulative second namesake.',
      'Cumulative unknown boundary.',
      'Cumulative owner after boundary.',
      'Cumulative reconnect epoch one.',
      'Cumulative reconnect epoch two.',
    ],
    timingOffsetMs: 125,
    timingStrideMs: 1_375,
    timingDurationMs: 925,
    partialRevisions: [
      { text: 'Cumulative', speakerId: 'cluster-b', endMs: 3_050 },
      { text: 'Cumulative token stream', speakerId: 'cluster-b', endMs: 3_340 },
      { text: 'Cumulative token stream closes.', speakerId: 'cluster-b', endMs: 3_690 },
    ],
    finalText: 'Cumulative token stream closes.',
    finalSpeakerId: 'cluster-b',
  },
  {
    vendor: 'elevenlabs',
    canonicalTexts: [
      'Speakerless lane opening.',
      'Locally owned continuation.',
      'First equal-name local owner.',
      'Second equal-name local owner.',
      'Speakerless hard boundary.',
      'Known owner after speakerless boundary.',
      'Reconnect-local owner epoch one.',
      'Reconnect-local owner epoch two.',
    ],
    timingOffsetMs: 310,
    timingStrideMs: 1_725,
    timingDurationMs: 1_110,
    partialRevisions: [{ text: 'Speakerless provider hypothesis.', speakerId: null, endMs: 4_880 }],
    finalText: 'Speakerless provider hypothesis.',
    finalSpeakerId: 'cluster-b',
  },
] as const;

function turnKey(index: number): string {
  return `turn-${index.toString(16).padStart(32, '0')}`;
}

function row(
  meetingId: string,
  index: number,
  speakerId: string | null,
  text: string
): TranscriptSegment {
  const startMs = index * 2_000;
  return {
    id: `${meetingId}-segment-${index}`,
    meeting_id: meetingId,
    start_ms: startMs,
    end_ms: startMs + 1_000,
    text,
    language: 'en',
    speaker_id: speakerId,
    speaker_updated_at: 10 + index,
    turn_key: turnKey(index),
    created_at: 10 + index,
  };
}

function speaker(
  meetingId: string,
  id: string,
  opts: {
    name?: string | null;
    match?: string;
    profile?: string | null;
    label?: string;
  } = {}
): Speaker {
  return {
    id,
    meeting_id: meetingId,
    label: opts.label ?? id,
    name: opts.name ?? null,
    voice_profile_id: opts.profile ?? null,
    match_source: opts.match ?? 'unknown',
  };
}

function canonicalRows(
  meetingId: string,
  replay: VendorReplay = VENDOR_REPLAYS[0] as VendorReplay
): TranscriptSegment[] {
  const speakerIds = [
    'cluster-a',
    'cluster-b',
    'same-name-a',
    'same-name-b',
    null,
    'cluster-a',
    'epoch-one',
    'epoch-two',
  ] as const;
  return replay.canonicalTexts.map((text, index) => {
    const rowIndex = index + 1;
    const startMs = replay.timingOffsetMs + rowIndex * replay.timingStrideMs;
    return {
      ...row(meetingId, rowIndex, speakerIds[index] ?? null, text),
      start_ms: startMs,
      end_ms: startMs + replay.timingDurationMs,
    };
  });
}

function canonicalSpeakers(meetingId: string): Speaker[] {
  return [
    speaker(meetingId, 'cluster-a', {
      name: 'Known person',
      match: 'voice_library',
      profile: 'profile-shared',
    }),
    speaker(meetingId, 'cluster-b', {
      name: 'Known person',
      match: 'voice_library',
      profile: 'profile-shared',
    }),
    speaker(meetingId, 'same-name-a', {
      name: 'Alex',
      match: 'manual',
      profile: 'profile-alex-a',
    }),
    speaker(meetingId, 'same-name-b', {
      name: 'Alex',
      match: 'manual',
      profile: 'profile-alex-b',
    }),
    speaker(meetingId, 'epoch-one', {
      name: 'provider-speaker-7',
      match: 'provisional',
      profile: 'hostile-profile-alias',
      label: 'provider-speaker-7',
    }),
    speaker(meetingId, 'epoch-two', {
      name: 'provider-speaker-7',
      match: 'provisional',
      profile: 'hostile-profile-alias',
      label: 'provider-speaker-7',
    }),
  ];
}

function fire(event: string, payload: unknown): void {
  for (const handler of listenHandlers.get(event) ?? []) handler({ payload });
}

async function flush(ms = 0): Promise<void> {
  await act(async () => {
    await new Promise<void>((resolve) => setTimeout(resolve, ms));
  });
}

function articleWithText(container: HTMLElement, text: string): HTMLElement {
  const article = Array.from(container.querySelectorAll('article')).find((candidate) =>
    candidate.textContent?.includes(text)
  );
  if (!(article instanceof HTMLElement)) throw new Error(`missing synthetic row: ${text}`);
  return article;
}

function lineWithTurnKey(container: HTMLElement, key: string): HTMLElement {
  const line = container.querySelector(`[data-transcript-line-key="${key}"]`);
  if (!(line instanceof HTMLElement)) throw new Error(`missing synthetic transcript line: ${key}`);
  return line;
}

describe('LiveTranscriptCaptionCore canonical-owner replay', () => {
  let container: HTMLDivElement;
  let root: Root;
  let mounted: boolean;
  const correctionTargets: Array<{
    id: string;
    startMs: number;
    endMs: number;
    text: string;
  }> = [];

  beforeEach(() => {
    transcriptSnapshots.clear();
    speakerRequests.length = 0;
    listenHandlers.clear();
    callOrder.length = 0;
    listenCompletionResolvers.length = 0;
    deferListenCompletion = false;
    correctionTargets.length = 0;
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
    mounted = true;
  });

  afterEach(async () => {
    if (mounted) await act(async () => root.unmount());
    container.remove();
    await new Promise<void>((resolve) => setTimeout(resolve, 10));
  });

  function captionElement(meetingId: string) {
    const scrollRef = { current: null } as { current: HTMLDivElement | null };
    return (
      <LiveTranscriptCaptionCore
        meetingId={meetingId}
        isActive
        scrollRef={scrollRef}
        atBottomRef={{ current: false }}
        isLiveTailFollowMode={false}
        suppressScrollHandlerUntilRef={{ current: 0 }}
        formatTime={(ms) => String(ms)}
        speakerCorrection={{
          openSentenceId: null,
          onOpen: (sentence) => {
            correctionTargets.push({
              id: sentence.id,
              startMs: sentence.startMs,
              endMs: sentence.endMs,
              text: sentence.text,
            });
          },
        }}
      />
    );
  }

  async function render(meetingId: string): Promise<void> {
    await act(async () => {
      root.render(captionElement(meetingId));
    });
    await flush();
  }

  it.each(VENDOR_REPLAYS.map((replay) => [replay.vendor, replay] as const))(
    '%s keeps canonical identity evidence separate from names, unknowns, and reconnect labels',
    async (vendor, replay) => {
      const meetingId = `canonical-${vendor}`;
      const normalizedRows = canonicalRows(meetingId, replay);
      transcriptSnapshots.set(meetingId, normalizedRows);
      await render(meetingId);
      expect(speakerRequests).toHaveLength(1);
      await act(async () => speakerRequests[0]?.resolve(canonicalSpeakers(meetingId)));
      await flush();

      const opening = articleWithText(container, replay.canonicalTexts[0]);
      const continuation = articleWithText(container, replay.canonicalTexts[1]);
      const sameNameA = articleWithText(container, replay.canonicalTexts[2]);
      const sameNameB = articleWithText(container, replay.canonicalTexts[3]);
      const unknown = articleWithText(container, replay.canonicalTexts[4]);
      const afterUnknown = articleWithText(container, replay.canonicalTexts[5]);
      const epochOne = articleWithText(container, replay.canonicalTexts[6]);
      const epochTwo = articleWithText(container, replay.canonicalTexts[7]);

      expect(container.querySelectorAll('article')).toHaveLength(7);
      expect(opening).toBe(continuation);
      expect(opening.querySelectorAll('header')).toHaveLength(1);
      expect(opening.querySelectorAll('p.lumen-transcript-semantic-paragraph')).toHaveLength(1);
      expect(opening.querySelectorAll('[data-transcript-line-key]')).toHaveLength(2);
      expect(opening.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
      expect(sameNameA).not.toBe(sameNameB);
      expect(unknown).not.toBe(opening);
      expect(afterUnknown).not.toBe(unknown);
      expect(afterUnknown).not.toBe(opening);
      expect(epochOne).not.toBe(epochTwo);
      expect(container.textContent).not.toContain('provider-speaker-7');
      expect(container.textContent).not.toContain('hostile-profile-alias');

      const correctionButtons = Array.from(
        container.querySelectorAll<HTMLButtonElement>('button[title^="Change speaker"]')
      );
      expect(correctionButtons).toHaveLength(normalizedRows.length);
      for (const button of correctionButtons) button.click();
      expect(
        correctionTargets.map(({ id, startMs, endMs, text }) => [id, startMs, endMs, text])
      ).toEqual(
        normalizedRows.map((segment, index) => [
          turnKey(index + 1),
          segment.start_ms,
          segment.end_ms,
          segment.text,
        ])
      );
    }
  );

  it('uses structurally distinct normalized schedules for all three vendor lanes', () => {
    expect(VENDOR_REPLAYS.map((replay) => replay.partialRevisions.length)).toEqual([2, 3, 1]);
    expect(new Set(VENDOR_REPLAYS.map((replay) => replay.timingStrideMs)).size).toBe(3);
    expect(new Set(VENDOR_REPLAYS.map((replay) => replay.finalText)).size).toBe(3);
    expect(
      VENDOR_REPLAYS[0]?.partialRevisions.every((revision) => revision.speakerId != null)
    ).toBe(true);
    expect(VENDOR_REPLAYS[1]?.partialRevisions.map((revision) => revision.text)).toEqual([
      'Cumulative',
      'Cumulative token stream',
      'Cumulative token stream closes.',
    ]);
    expect(VENDOR_REPLAYS[2]?.partialRevisions[0]?.speakerId).toBeNull();
  });

  it('keeps a cached meeting B transcript isolated from meeting A projection and late A resolve', async () => {
    const meetingA = 'canonical-switch-meeting-a';
    const meetingB = 'canonical-switch-meeting-b';
    transcriptSnapshots.set(meetingA, canonicalRows(meetingA));
    transcriptSnapshots.set(meetingB, canonicalRows(meetingB));

    const withOwnerName = (meetingId: string, name: string) =>
      canonicalSpeakers(meetingId).map((entry) =>
        entry.id === 'cluster-a' || entry.id === 'cluster-b' ? { ...entry, name } : entry
      );

    await render(meetingB);
    expect(speakerRequests.at(-1)?.meetingId).toBe(meetingB);
    await act(async () =>
      speakerRequests.at(-1)?.resolve(withOwnerName(meetingB, 'Meeting B owner'))
    );
    await flush();
    expect(container.textContent).toContain('Meeting B owner');

    await render(meetingA);
    expect(speakerRequests.at(-1)?.meetingId).toBe(meetingA);
    await act(async () =>
      speakerRequests.at(-1)?.resolve(withOwnerName(meetingA, 'Meeting A owner'))
    );
    await flush();
    expect(container.textContent).toContain('Meeting A owner');

    await act(async () => fire('speaker-updated', meetingA));
    await flush(90);
    const lateARequest = speakerRequests.at(-1);
    expect(lateARequest?.meetingId).toBe(meetingA);

    await act(async () => {
      flushSync(() => root.render(captionElement(meetingB)));
      expect(container.textContent).not.toContain('Meeting A owner');
    });
    expect(container.textContent).toContain('Shared profile opening.');
    expect(container.textContent).not.toContain('Meeting A owner');

    await flush();
    const currentBRequest = speakerRequests.at(-1);
    expect(currentBRequest?.meetingId).toBe(meetingB);
    await act(async () => {
      lateARequest?.resolve(withOwnerName(meetingA, 'Late meeting A owner'));
      await Promise.resolve();
    });
    expect(container.textContent).not.toContain('Late meeting A owner');

    await act(async () => {
      currentBRequest?.resolve(withOwnerName(meetingB, 'Meeting B owner'));
      await Promise.resolve();
    });
    expect(container.textContent).toContain('Meeting B owner');
    expect(container.textContent).not.toContain('Meeting A owner');
  });

  it('registers speaker update and heal listeners before the initial speaker snapshot', async () => {
    const meetingId = 'canonical-listener-order';
    transcriptSnapshots.set(meetingId, canonicalRows(meetingId));
    await render(meetingId);

    const snapshotIndex = callOrder.indexOf('invoke:speakers_list');
    const updateListenerIndices = callOrder.flatMap((entry, index) =>
      entry === 'listen:speaker-updated' ? [index] : []
    );
    const healListenerIndices = callOrder.flatMap((entry, index) =>
      entry === 'listen:speaker-heal' ? [index] : []
    );
    // One listener belongs to useTranscript and one to useSpeakers. Counting
    // both prevents the transcript listener from false-greening a speaker-hook
    // ordering regression.
    expect(updateListenerIndices).toHaveLength(2);
    expect(healListenerIndices).toHaveLength(2);
    expect(updateListenerIndices.every((index) => index < snapshotIndex)).toBe(true);
    expect(healListenerIndices.every((index) => index < snapshotIndex)).toBe(true);
  });

  it('waits for listener registration acknowledgements before taking either initial snapshot', async () => {
    deferListenCompletion = true;
    const meetingId = 'canonical-listener-barrier';
    transcriptSnapshots.set(meetingId, canonicalRows(meetingId));
    await render(meetingId);

    expect(listenCompletionResolvers.length).toBeGreaterThanOrEqual(7);
    expect(speakerRequests).toHaveLength(0);
    expect(callOrder).not.toContain('invoke:get_transcript_segments');
    expect(callOrder).not.toContain('invoke:speakers_list');

    await act(async () => {
      for (const resolve of listenCompletionResolvers) resolve();
      await Promise.resolve();
    });
    await flush();

    expect(speakerRequests).toHaveLength(1);
    expect(callOrder).toContain('invoke:get_transcript_segments');
    expect(callOrder).toContain('invoke:speakers_list');
  });

  it('keeps pending-acknowledgement handlers inert and cleans them when acknowledgement arrives', async () => {
    deferListenCompletion = true;
    const meetingId = 'canonical-listener-pending-unmount';
    transcriptSnapshots.set(meetingId, canonicalRows(meetingId));
    await render(meetingId);

    expect(listenCompletionResolvers.length).toBeGreaterThanOrEqual(7);
    expect([...listenHandlers.values()].flat().length).toBeGreaterThanOrEqual(7);
    expect(speakerRequests).toHaveLength(0);
    expect(callOrder).not.toContain('invoke:get_transcript_segments');

    await act(async () => root.unmount());
    mounted = false;
    await flush(120);
    // Tauri does not expose an unlisten handle until this promise acknowledges,
    // so physical detachment cannot precede acknowledgement. The closures must
    // already be inert after unmount, then detach as soon as the handles arrive.
    fire('speaker-updated', meetingId);
    fire('speaker-heal', meetingId);
    fire('transcript-segment', row(meetingId, 9, 'cluster-a', 'Must stay detached.'));
    expect(speakerRequests).toHaveLength(0);
    expect(callOrder).not.toContain('invoke:get_transcript_segments');

    await act(async () => {
      for (const resolve of listenCompletionResolvers) resolve();
      await Promise.resolve();
    });
    await flush();
    expect([...listenHandlers.values()].flat()).toHaveLength(0);
    expect(speakerRequests).toHaveLength(0);
  });

  it('keeps the newer canonical profile link when the initial speaker snapshot resolves last', async () => {
    const meetingId = 'canonical-stale-snapshot';
    transcriptSnapshots.set(meetingId, canonicalRows(meetingId).slice(0, 2));
    await render(meetingId);
    expect(speakerRequests).toHaveLength(1);

    await act(async () => fire('speaker-updated', meetingId));
    await flush(90);
    expect(speakerRequests).toHaveLength(2);

    const canonical = canonicalSpeakers(meetingId).slice(0, 2);
    const stale = canonical.map((entry) => ({
      ...entry,
      name: null,
      voice_profile_id: null,
      match_source: 'provisional',
    }));
    await act(async () => speakerRequests[1]?.resolve(canonical));
    await flush();
    await act(async () => speakerRequests[0]?.resolve(stale));
    await flush();

    const opening = articleWithText(container, 'Shared profile opening.');
    const continuation = articleWithText(container, 'Shared profile continuation.');
    expect(container.querySelectorAll('article')).toHaveLength(1);
    expect(continuation).toBe(opening);
    expect(opening.querySelectorAll('header')).toHaveLength(1);
    expect(opening.querySelectorAll('[data-transcript-line-key]')).toHaveLength(2);
    expect(container.textContent).toContain('Known person');
  });

  it('refreshes canonical ownership on speaker-heal without changing row correction targets', async () => {
    const meetingId = 'canonical-speaker-heal';
    transcriptSnapshots.set(meetingId, canonicalRows(meetingId).slice(0, 2));
    await render(meetingId);
    expect(speakerRequests).toHaveLength(1);

    const before = canonicalSpeakers(meetingId)
      .slice(0, 2)
      .map((entry) => ({ ...entry, voice_profile_id: null, name: null, match_source: 'unknown' }));
    await act(async () => speakerRequests[0]?.resolve(before));
    await flush();
    const separateOpening = articleWithText(container, 'Shared profile opening.');
    const separateContinuation = articleWithText(container, 'Shared profile continuation.');
    expect(container.querySelectorAll('article')).toHaveLength(2);
    expect(separateContinuation).not.toBe(separateOpening);

    await act(async () => fire('speaker-heal', meetingId));
    await flush(90);
    expect(speakerRequests).toHaveLength(2);
    await act(async () => speakerRequests[1]?.resolve(canonicalSpeakers(meetingId).slice(0, 2)));
    await flush();

    const paragraph = articleWithText(container, 'Shared profile opening.');
    expect(container.querySelectorAll('article')).toHaveLength(1);
    expect(articleWithText(container, 'Shared profile continuation.')).toBe(paragraph);
    expect(paragraph.querySelectorAll('header')).toHaveLength(1);
    expect(paragraph.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
    expect(paragraph.querySelectorAll('[data-transcript-line-key]')).toHaveLength(2);
    const correctionButtons = Array.from(
      container.querySelectorAll<HTMLButtonElement>('button[title^="Change speaker"]')
    );
    expect(correctionButtons).toHaveLength(2);
    for (const button of correctionButtons) button.click();
    expect(correctionTargets).toEqual([
      {
        id: turnKey(1),
        startMs: 2_000,
        endMs: 3_000,
        text: 'Shared profile opening.',
      },
      {
        id: turnKey(2),
        startMs: 4_000,
        endMs: 5_000,
        text: 'Shared profile continuation.',
      },
    ]);
  });

  it.each(VENDOR_REPLAYS.map((replay) => [replay.vendor, replay] as const))(
    '%s keeps one immutable line contract from a keyed partial to its matching final',
    async (vendor, replay) => {
      const meetingId = `canonical-partial-final-${vendor}`;
      transcriptSnapshots.set(meetingId, [row(meetingId, 1, 'cluster-a', 'Stable opening line.')]);
      await render(meetingId);
      await act(async () => speakerRequests[0]?.resolve(canonicalSpeakers(meetingId).slice(0, 2)));
      await flush();
      const openingArticle = articleWithText(container, 'Stable opening line.');

      const partialStartMs = replay.timingOffsetMs + replay.timingStrideMs * 2;
      const matching = {
        ...row(meetingId, 2, replay.finalSpeakerId, replay.finalText),
        start_ms: partialStartMs,
        end_ms: replay.partialRevisions.at(-1)?.endMs ?? partialStartMs,
      };
      const firstPartial = replay.partialRevisions[0];
      if (!firstPartial) throw new Error(`${vendor} replay requires an initial partial`);
      for (const revision of replay.partialRevisions) {
        await act(async () => {
          fire('transcript-partial', {
            ...matching,
            id: `${meetingId}-provider-partial`,
            text: revision.text,
            speaker_id: revision.speakerId,
            end_ms: revision.endMs,
          });
        });
        await flush();
        const currentTail = articleWithText(container, revision.text);
        const sharesCanonicalOwner = revision.speakerId === 'cluster-b';
        expect(container.querySelectorAll('article')).toHaveLength(sharesCanonicalOwner ? 1 : 2);
        expect(currentTail === openingArticle).toBe(sharesCanonicalOwner);
        expect(currentTail.querySelectorAll('header')).toHaveLength(1);
        expect(currentTail.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
        expect(currentTail.querySelectorAll('[data-transcript-line-key]')).toHaveLength(
          sharesCanonicalOwner ? 2 : 1
        );
        const currentLine = lineWithTurnKey(container, turnKey(2));
        expect(currentLine.dataset.startMs).toBe(String(matching.start_ms));
        expect(currentLine.dataset.endMs).toBe(String(firstPartial.endMs));
        expect(currentLine.textContent).toContain(revision.text);
      }

      const partialArticle = articleWithText(container, replay.finalText);
      const partialSharesCanonicalOwner = replay.partialRevisions.at(-1)?.speakerId === 'cluster-b';
      expect(partialArticle === openingArticle).toBe(partialSharesCanonicalOwner);
      const partialLine = lineWithTurnKey(container, turnKey(2));
      const partialLineId = partialLine.id;
      const partialControl = partialLine.querySelector<HTMLButtonElement>(
        '[data-transcript-line-correction]'
      );
      expect(partialControl).not.toBeNull();
      const partialControlId = partialControl?.id;
      expect(partialControl?.dataset.transcriptLineCorrection).toBe(turnKey(2));
      partialControl?.click();

      await act(async () => {
        fire('transcript-segment', { ...matching, id: `${meetingId}-committed-final` });
      });
      await flush();

      const finalArticle = articleWithText(container, replay.finalText);
      expect(container.querySelectorAll('article')).toHaveLength(1);
      expect(finalArticle).toBe(openingArticle);
      expect(finalArticle.querySelectorAll('header')).toHaveLength(1);
      expect(finalArticle.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
      expect(finalArticle.querySelectorAll('[data-transcript-line-key]')).toHaveLength(2);
      const finalLine = lineWithTurnKey(container, turnKey(2));
      expect(finalLine.id).toBe(partialLineId);
      expect(finalLine.dataset.startMs).toBe(String(matching.start_ms));
      expect(finalLine.dataset.endMs).toBe(String(matching.end_ms));
      expect(finalLine.textContent).toContain(matching.text);
      const finalControl = finalLine.querySelector<HTMLButtonElement>(
        '[data-transcript-line-correction]'
      );
      expect(finalControl).not.toBeNull();
      expect(finalControl?.id).toBe(partialControlId);
      expect(finalControl?.dataset.transcriptLineCorrection).toBe(turnKey(2));
      finalControl?.click();
      expect(correctionTargets).toEqual([
        {
          id: turnKey(2),
          startMs: matching.start_ms,
          endMs: replay.partialRevisions[0]?.endMs,
          text: replay.partialRevisions[0]?.text,
        },
        {
          id: turnKey(2),
          startMs: matching.start_ms,
          endMs: matching.end_ms,
          text: matching.text,
        },
      ]);
    }
  );
});
