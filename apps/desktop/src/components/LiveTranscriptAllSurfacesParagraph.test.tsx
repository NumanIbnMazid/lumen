// @vitest-environment happy-dom
import { Suspense, act, startTransition } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { type Sentence, speakerColor } from '../lib/transcript.js';
import { projectTranscriptParagraphs } from '../lib/transcriptParagraphs.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const state = vi.hoisted(() => ({
  sentences: [] as Sentence[],
  partial: null as null | Record<string, unknown>,
  partialSubscribers: [] as Array<(text: string) => void>,
  speakerRevision: 0,
}));

vi.mock('../hooks/useTranscript.js', () => ({
  useTranscriptFinals: (meetingId: string) =>
    state.sentences.map((sentence) => ({
      id: sentence.id,
      meeting_id: meetingId,
      text: sentence.text,
      language: 'en',
      speaker_id: sentence.speakerId,
      turn_key: sentence.turnKey,
      start_ms: sentence.startMs,
      end_ms: sentence.endMs,
    })),
  useTranscriptPartial: () => state.partial,
  subscribeToPartialText: (_meetingId: string, callback: (text: string) => void) => {
    state.partialSubscribers.push(callback);
    return () => {
      const index = state.partialSubscribers.indexOf(callback);
      if (index >= 0) state.partialSubscribers.splice(index, 1);
    };
  },
}));

vi.mock('../hooks/useIncrementalGroupedSentences.js', () => ({
  useIncrementalGroupedSentences: () => state.sentences,
}));

const speakerProjection = {
  speakers: [
    {
      id: 'cluster-a',
      meeting_id: 'surface-meeting',
      label: 'cluster-a',
      name: 'Known person',
      voice_profile_id: 'profile-shared',
      match_source: 'voice_library',
    },
    {
      id: 'cluster-b',
      meeting_id: 'surface-meeting',
      label: 'cluster-b',
      name: 'Known person',
      voice_profile_id: 'profile-shared',
      match_source: 'voice_library',
    },
    {
      id: 'cluster-c',
      meeting_id: 'surface-meeting',
      label: 'cluster-c',
      name: 'Second person',
      voice_profile_id: 'profile-second',
      match_source: 'voice_library',
    },
    {
      id: 'cluster-d',
      meeting_id: 'surface-meeting',
      label: 'cluster-d',
      name: 'Second person',
      voice_profile_id: 'profile-second',
      match_source: 'voice_library',
    },
    // A numbered voice nobody has named: the one case where a picker may
    // start with "every line" ticked (LUM-0302).
    {
      id: 'cluster-e',
      meeting_id: 'surface-meeting',
      label: 'cluster-e',
      name: null,
      voice_profile_id: null,
      match_source: 'acoustic',
    },
  ],
  provisionalSpeakerIds: new Set<string>(),
  speakerMap: new Map([
    ['cluster-a', 'Known person'],
    ['cluster-b', 'Known person'],
    ['cluster-c', 'Second person'],
    ['cluster-d', 'Second person'],
  ]),
  speakerStatusMap: new Map([
    ['cluster-a', 'auto'],
    ['cluster-b', 'auto'],
    ['cluster-c', 'auto'],
    ['cluster-d', 'auto'],
  ]),
  speakerContinuationMap: new Map([
    ['cluster-a', 'profile:profile-shared'],
    ['cluster-b', 'profile:profile-shared'],
    ['cluster-c', 'profile:profile-second'],
    ['cluster-d', 'profile:profile-second'],
  ]),
};

vi.mock('../hooks/useSpeakers.js', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../hooks/useSpeakers.js')>()),
  useSpeakers: () => ({
    ...speakerProjection,
    speakers: speakerProjection.speakers.map((speaker) => ({
      ...speaker,
      label: `${speaker.label}-revision-${state.speakerRevision}`,
    })),
  }),
}));

vi.mock('../hooks/useVoiceLibrary.js', () => ({
  useVoiceLibraryProfiles: () => [],
}));

vi.mock('../hooks/useStickySpeakerNumbering.js', () => ({
  useStickySpeakerNumbering: (_meetingId: string | null, order: string[]) => order,
}));

vi.mock('../hooks/useSettings.js', () => ({
  useSettings: () => ({ settings: { maxSpeakers: 8 } }),
}));

vi.mock('../hooks/useCloudEntitlements.js', () => ({
  useCloudEntitlements: () => ({ status: { managedMode: false, config: null } }),
}));

vi.mock('../hooks/useVoiceTags.js', () => ({
  useVoiceTagResolver: () => () => null,
  voiceTagBudgetForSurface: ({ configuredMaxSpeakers }: { configuredMaxSpeakers?: number }) =>
    configuredMaxSpeakers ?? 0,
}));

const { LiveTranscript } = await import('./LiveTranscript.js');
const { LiveTranscriptCaptionCore } = await import('./LiveTranscriptCaptionCore.js');
const { LiveTranscriptFinalsBlock } = await import('./LiveTranscriptLiveBody.js');
const { LiveTranscriptPartialLayer } = await import('./LiveTranscriptPartialLayer.js');

type Surface = 'home' | 'overlay' | 'pulse' | 'saved';

interface VendorSchedule {
  vendor: 'speechmatics' | 'soniox' | 'elevenlabs';
  strideMs: number;
  texts: readonly string[];
  partialRevisions: ReadonlyArray<{
    text: string;
    speakerId: string | null;
    endMs: number;
  }>;
}

const VENDOR_SCHEDULES: readonly VendorSchedule[] = [
  {
    vendor: 'speechmatics',
    strideMs: 1_100,
    texts: ['Word-timed opening.', 'Word-timed detail.', 'Word-timed close.'],
    partialRevisions: [
      { text: 'Word-timed hypothesis.', speakerId: 'cluster-b', endMs: 4_420 },
      { text: 'Word-timed hypothesis closes.', speakerId: 'cluster-b', endMs: 4_780 },
    ],
  },
  {
    vendor: 'soniox',
    strideMs: 1_375,
    texts: ['Cumulative token.', 'Cumulative token stream.', 'Cumulative token stream closes.'],
    partialRevisions: [
      { text: 'Cumulative', speakerId: 'cluster-b', endMs: 3_050 },
      { text: 'Cumulative token stream', speakerId: 'cluster-b', endMs: 3_340 },
      { text: 'Cumulative token stream closes.', speakerId: 'cluster-b', endMs: 3_690 },
    ],
  },
  {
    vendor: 'elevenlabs',
    strideMs: 1_725,
    texts: ['Speakerless opening.', 'Locally owned continuation.', 'Pause-committed close.'],
    partialRevisions: [{ text: 'Speakerless provider hypothesis.', speakerId: null, endMs: 4_880 }],
  },
] as const;

function turnKey(vendorIndex: number, lineIndex: number): string {
  return `turn-${(vendorIndex * 100 + lineIndex + 1).toString(16).padStart(32, '0')}`;
}

function scheduleSentences(schedule: VendorSchedule, vendorIndex: number): Sentence[] {
  return schedule.texts.map((text, lineIndex) => {
    const startMs = 1_000 + lineIndex * schedule.strideMs;
    return {
      id: turnKey(vendorIndex, lineIndex),
      turnKey: turnKey(vendorIndex, lineIndex),
      speakerId: lineIndex % 2 === 0 ? 'cluster-a' : 'cluster-b',
      startMs,
      endMs: startMs + 900,
      text,
      speakerUpdatedAt: 100 + lineIndex,
      speakerUpdateReason: 'local_window_attribution',
      isComplete: true,
    };
  });
}

function requiredSchedule(index: number): VendorSchedule {
  const schedule = VENDOR_SCHEDULES[index];
  if (!schedule) throw new Error(`missing vendor schedule ${index}`);
  return schedule;
}

function requiredSentence(sentences: readonly Sentence[], index: number): Sentence {
  const sentence = sentences[index];
  if (!sentence) throw new Error(`missing transcript sentence ${index}`);
  return sentence;
}

interface SurfaceElementOptions {
  meetingId?: string;
  scrollRef?: { current: HTMLDivElement | null };
  atBottomRef?: { current: boolean };
  followTail?: boolean;
  speakerCorrection?: {
    onOpen: (sentence: Sentence, anchorRect: DOMRect) => void;
    openSentenceId: string | null;
  };
}

function surfaceElement(surface: Surface, options: SurfaceElementOptions = {}) {
  const meetingId = options.meetingId ?? 'surface-meeting';
  if (surface === 'overlay' || surface === 'pulse') {
    return (
      <LiveTranscriptCaptionCore
        meetingId={meetingId}
        isActive
        scrollRef={options.scrollRef ?? { current: null }}
        atBottomRef={options.atBottomRef ?? { current: false }}
        isLiveTailFollowMode={options.followTail ?? false}
        suppressScrollHandlerUntilRef={{ current: 0 }}
        formatTime={(ms) => String(ms)}
        stableSpeakerChrome={surface === 'pulse'}
        rowSize="sm"
        {...(options.speakerCorrection ? { speakerCorrection: options.speakerCorrection } : {})}
      />
    );
  }
  return (
    <LiveTranscript
      meetingId={meetingId}
      isActive={surface === 'home'}
      isFollowingLiveRecording={surface === 'home'}
      layout="column-fill"
      compactChrome
      enableLineSpeakerCorrection
    />
  );
}

describe('all transcript surfaces use semantic canonical-owner paragraphs', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    state.sentences = [];
    state.partial = null;
    state.partialSubscribers.length = 0;
    state.speakerRevision = 0;
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    container.remove();
  });

  it('starts "every line" ticked only from a line\'s own button (LUM-0302)', () => {
    const line = (index: number, startMs: number, text: string) => ({
      id: turnKey(41, index),
      turnKey: turnKey(41, index),
      speakerId: 'cluster-e',
      startMs,
      endMs: startMs + 1_500,
      text,
      speakerUpdatedAt: 100,
      speakerUpdateReason: 'local_row_attribution',
      isComplete: true,
    });
    const mixedKey = turnKey(41, 2);
    state.sentences = [
      line(0, 1_000, 'An unnamed voice speaks.'),
      line(1, 3_000, 'And carries on.'),
      {
        ...line(2, 6_000, 'Mixed words here.'),
        speakerId: null,
        ownershipSpans: [
          {
            id: 'slice-e',
            segmentIds: ['slice-e'],
            turnKey: mixedKey,
            text: 'Mixed words',
            startMs: 6_000,
            endMs: 6_800,
            speakerId: 'cluster-e',
          },
          {
            id: 'slice-a',
            segmentIds: ['slice-a'],
            turnKey: mixedKey,
            text: ' here.',
            startMs: 6_800,
            endMs: 7_500,
            speakerId: 'cluster-a',
          },
        ],
      },
    ];
    act(() => root.render(surfaceElement('home')));
    const everyLine = () =>
      document.querySelector<HTMLInputElement>('[role="menu"] input[type="checkbox"]');
    const close = () =>
      act(() => document.querySelector<HTMLButtonElement>('button[aria-label="Close"]')?.click());

    act(() =>
      container
        .querySelector<HTMLButtonElement>(`[data-transcript-line-correction="${turnKey(41, 0)}"]`)
        ?.click()
    );
    expect(everyLine()?.checked).toBe(true);
    close();

    const header = container
      .querySelector(`[data-transcript-line-key="${turnKey(41, 0)}"]`)
      ?.closest('article')
      ?.querySelector<HTMLButtonElement>('header button');
    if (!header) throw new Error('the unnamed voice has no header control');
    act(() => header.click());
    expect(everyLine()?.checked).toBe(false);
    close();

    const slice = Array.from(
      container.querySelectorAll<HTMLButtonElement>(
        '[aria-label="Speakers in this caption"] button'
      )
    ).find((chip) => chip.title === 'Mixed words');
    if (!slice) throw new Error('the mixed line shows no slice chips');
    act(() => slice.click());
    expect(everyLine()?.checked).toBe(false);
  });

  it('opens a fresh picker when another line is chosen while one is open (LUM-0302)', () => {
    // A picker kept for another line carried the first line's tick, typed name
    // and pending confirmation over to it (independent review, 2026-09-30).
    state.sentences = [0, 1].map((index) => ({
      id: turnKey(40, index),
      turnKey: turnKey(40, index),
      speakerId: index === 0 ? 'cluster-a' : 'cluster-c',
      startMs: 1_000 + index * 5_000,
      endMs: 3_000 + index * 5_000,
      text: `Fresh picker line ${index}.`,
      speakerUpdatedAt: 100,
      speakerUpdateReason: 'local_row_attribution',
      isComplete: true,
    }));
    act(() => root.render(surfaceElement('home')));
    const control = (index: number) =>
      container.querySelector<HTMLButtonElement>(
        `[data-transcript-line-correction="${turnKey(40, index)}"]`
      );
    const field = () =>
      document.querySelector<HTMLInputElement>('[role="menu"] input[type="text"]');
    act(() => {
      control(0)?.focus();
      control(0)?.click();
    });
    const typed = field();
    if (!typed) throw new Error('the first line opened no picker');
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
    act(() => {
      setValue?.call(typed, 'Somebody');
      typed.dispatchEvent(new Event('input', { bubbles: true }));
    });
    expect(field()?.value).toBe('Somebody');
    act(() => {
      control(1)?.focus();
      control(1)?.click();
    });
    expect(field()?.value).toBe('');
    // The old picker must not pull focus back to its own line on the way out.
    expect(document.activeElement).toBe(field());
  });

  for (const surface of ['home', 'overlay', 'pulse', 'saved'] as const) {
    it.each(VENDOR_SCHEDULES.map((schedule, index) => [schedule.vendor, schedule, index] as const))(
      `${surface} renders the %s normalized schedule as one article and paragraph`,
      (_vendor, schedule, vendorIndex) => {
        state.sentences = scheduleSentences(schedule, vendorIndex);
        act(() => root.render(surfaceElement(surface)));

        expect(container.querySelectorAll('article')).toHaveLength(1);
        expect(container.querySelectorAll('article > p')).toHaveLength(1);
        expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(
          schedule.texts.length
        );
        for (const text of schedule.texts) expect(container.textContent).toContain(text);
      }
    );
  }

  for (const surface of ['home', 'overlay', 'pulse'] as const) {
    it.each(VENDOR_SCHEDULES.map((schedule, index) => [schedule.vendor, schedule, index] as const))(
      `${surface} keeps the freshest %s subscriber revision through regroup and final`,
      (_vendor, schedule, vendorIndex) => {
        const finals = scheduleSentences(schedule, vendorIndex);
        const opening = requiredSentence(finals, 0);
        const partialBase = requiredSentence(finals, 1);
        const firstRevision = schedule.partialRevisions[0];
        const lastRevision = schedule.partialRevisions.at(-1);
        if (!firstRevision || !lastRevision) throw new Error('vendor schedule requires partials');
        state.sentences = finals.slice(0, 1);
        state.partial = {
          id: `partial:${schedule.vendor}`,
          meeting_id: 'surface-meeting',
          text: firstRevision.text,
          language: 'en',
          speaker_id: firstRevision.speakerId,
          turn_key: partialBase.turnKey,
          start_ms: partialBase.startMs,
          end_ms: firstRevision.endMs,
        };

        act(() => root.render(surfaceElement(surface)));
        const openingParagraph = Array.from(container.querySelectorAll('article')).find((article) =>
          article.textContent?.includes(opening.text)
        );
        const partialLine = container.querySelector<HTMLElement>(
          `[data-transcript-line-key="${partialBase.turnKey}"]`
        );
        const partialLineId = partialLine?.id;
        const subscriber = state.partialSubscribers.at(-1);
        expect(subscriber).toBeTypeOf('function');
        expect(partialLine?.textContent).toContain(firstRevision.text);

        for (const revision of schedule.partialRevisions) {
          act(() => subscriber?.(revision.text));
          expect(partialLine?.textContent).toContain(revision.text);
        }

        // `useTranscriptPartial` still exposes the first structural snapshot.
        // An unrelated canonical/speaker render must not roll the DOM back.
        state.speakerRevision++;
        act(() => root.render(surfaceElement(surface)));
        const regroupedLine = container.querySelector<HTMLElement>(
          `[data-transcript-line-key="${partialBase.turnKey}"]`
        );
        expect(regroupedLine).toBe(partialLine);
        expect(
          regroupedLine?.querySelector('.lumen-transcript-paragraph-line-text')?.textContent
        ).toBe(lastRevision.text);

        state.sentences = [
          opening,
          {
            ...partialBase,
            speakerId: 'cluster-b',
            text: lastRevision.text,
            endMs: lastRevision.endMs,
          },
        ];
        state.partial = null;
        act(() => root.render(surfaceElement(surface)));

        const finalLine = container.querySelector<HTMLElement>(
          `[data-transcript-line-key="${partialBase.turnKey}"]`
        );
        expect(finalLine?.id).toBe(partialLineId);
        expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(2);
        expect(container.querySelectorAll('.lumen-transcript-speaker-name')).toHaveLength(1);
        expect(finalLine?.querySelector('.lumen-transcript-paragraph-line-text')?.textContent).toBe(
          lastRevision.text
        );
        if (firstRevision.speakerId !== null) {
          expect(finalLine).toBe(partialLine);
          expect(container.querySelector('article')).toBe(openingParagraph);
        }
      }
    );
  }

  for (const surface of ['home', 'overlay', 'pulse'] as const) {
    it(`${surface} isolates a recycled partial key and retained listener across meetings`, () => {
      const finals = scheduleSentences(requiredSchedule(0), 0);
      const opening = requiredSentence(finals, 0);
      const partial = requiredSentence(finals, 1);
      const meetingAOpen = vi.fn();
      const meetingBOpen = vi.fn();
      state.sentences = [opening];
      state.partial = {
        id: 'partial:recycled-key',
        meeting_id: 'meeting-a',
        text: 'Meeting A structural text.',
        language: 'en',
        speaker_id: 'cluster-b',
        turn_key: partial.turnKey,
        start_ms: partial.startMs,
        end_ms: partial.endMs,
      };
      act(() =>
        root.render(
          surfaceElement(surface, {
            meetingId: 'meeting-a',
            scrollRef: { current: container },
            speakerCorrection: { onOpen: meetingAOpen, openSentenceId: null },
          })
        )
      );
      const meetingAListener = state.partialSubscribers.at(-1);
      const meetingAControl = container.querySelector<HTMLElement>(
        `[data-transcript-line-correction="${partial.turnKey}"]`
      );
      expect(meetingAListener).toBeTypeOf('function');
      expect(meetingAControl).not.toBeNull();
      act(() => meetingAListener?.('Meeting A latest private text.'));
      act(() => meetingAControl?.focus());
      expect(document.activeElement).toBe(meetingAControl);

      state.sentences = [{ ...opening, text: 'Meeting B committed opening.' }];
      state.partial = {
        ...state.partial,
        meeting_id: 'meeting-b',
        text: 'Meeting B structural text.',
      };
      const fallbackFocus = vi.spyOn(HTMLElement.prototype, 'focus');
      act(() =>
        root.render(
          surfaceElement(surface, {
            meetingId: 'meeting-b',
            scrollRef: { current: container },
            speakerCorrection: { onOpen: meetingBOpen, openSentenceId: null },
          })
        )
      );
      expect(fallbackFocus).toHaveBeenCalledTimes(1);
      fallbackFocus.mockRestore();
      const meetingBListener = state.partialSubscribers.at(-1);
      const meetingBControl = container.querySelector<HTMLElement>(
        `[data-transcript-line-correction="${partial.turnKey}"]`
      );
      const currentText = () =>
        container.querySelector(
          `[data-transcript-line-key="${partial.turnKey}"] .lumen-transcript-paragraph-line-text`
        )?.textContent;
      expect(meetingBListener).toBeTypeOf('function');
      expect(meetingBListener).not.toBe(meetingAListener);
      expect(state.partialSubscribers).toHaveLength(1);
      expect(currentText()).toBe('Meeting B structural text.');
      expect(container.textContent).toContain('Meeting B committed opening.');
      expect(container.textContent).not.toContain('Meeting A latest private text.');
      expect(meetingBControl).not.toBeNull();
      expect(document.activeElement).not.toBe(meetingAControl);
      expect(document.activeElement).not.toBe(meetingBControl);
      const focusTarget = document.activeElement;
      expect(focusTarget).toBeInstanceOf(HTMLElement);
      expect(focusTarget?.getAttribute('tabindex')).toBe('-1');
      expect(focusTarget?.getAttribute('role')).toBe('region');
      expect(focusTarget?.getAttribute('aria-label')).toMatch(/transcript/i);
      expect((focusTarget as HTMLElement).tabIndex).toBe(-1);

      if (surface !== 'home') {
        act(() => meetingBControl?.click());
        expect(meetingBOpen).toHaveBeenCalledTimes(1);
        expect(meetingAOpen).not.toHaveBeenCalled();
      }

      act(() => meetingAListener?.('Late Meeting A callback must be inert.'));
      expect(currentText()).toBe('Meeting B structural text.');
      act(() => meetingBListener?.('Meeting B newest text.'));
      expect(currentText()).toBe('Meeting B newest text.');
      act(() => root.render(null));
      expect(state.partialSubscribers).toHaveLength(0);
      expect(container.querySelector('[data-transcript-paragraph-window]')).toBeNull();
    });
  }

  it('invalidates same-key measured geometry and correction focus across meetings', () => {
    const offsetHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetHeight');
    let measurementReads = 0;
    let measuredHeightPx = 24;
    const sentences = Array.from(
      { length: 400 },
      (_, index): Sentence => ({
        id: turnKey(43, index),
        turnKey: turnKey(43, index),
        speakerId: index % 2 === 0 ? 'cluster-a' : 'cluster-b',
        startMs: 1_000 + index * 1_000,
        endMs: 1_900 + index * 1_000,
        text: `Meeting-scoped geometry line ${index}`,
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      })
    );
    state.sentences = sentences;
    Object.defineProperties(container, {
      clientHeight: { configurable: true, value: 320 },
      scrollHeight: { configurable: true, value: 400 * 120 },
    });
    container.scrollTop = 8_000;
    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
      configurable: true,
      get() {
        if (this.dataset.transcriptLineKey) {
          measurementReads++;
          return measuredHeightPx;
        }
        return offsetHeight?.get?.call(this) ?? 0;
      },
    });
    const scrollRef = { current: container };
    const atBottomRef = { current: false };
    const meetingAOpen = vi.fn();
    const meetingBOpen = vi.fn();
    const renderMeeting = (
      meetingId: string,
      onOpen: (sentence: Sentence, anchorRect: DOMRect) => void
    ) => (
      <LiveTranscriptCaptionCore
        meetingId={meetingId}
        isActive
        scrollRef={scrollRef}
        atBottomRef={atBottomRef}
        isLiveTailFollowMode={false}
        suppressScrollHandlerUntilRef={{ current: 0 }}
        formatTime={String}
        speakerCorrection={{ onOpen, openSentenceId: null }}
      />
    );

    try {
      act(() => root.render(renderMeeting('meeting-a', meetingAOpen)));
      expect(measurementReads).toBe(160);
      const meetingAControl = container.querySelector<HTMLElement>(
        '[data-transcript-line-correction]'
      );
      expect(meetingAControl).not.toBeNull();
      act(() => meetingAControl?.focus());
      expect(document.activeElement).toBe(meetingAControl);

      measuredHeightPx = 120;
      act(() => root.render(renderMeeting('meeting-b', meetingBOpen)));
      expect(measurementReads).toBe(320);
      const meetingBControl = container.querySelector<HTMLElement>(
        '[data-transcript-line-correction]'
      );
      expect(meetingBControl).not.toBeNull();
      expect(document.activeElement).not.toBe(meetingAControl);
      expect(document.activeElement).not.toBe(meetingBControl);
      act(() => meetingBControl?.click());
      expect(meetingBOpen).toHaveBeenCalledTimes(1);
      expect(meetingAOpen).not.toHaveBeenCalled();
      expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(160);

      act(() => root.render(null));
      expect(container.querySelector('[data-transcript-paragraph-window]')).toBeNull();
    } finally {
      if (offsetHeight) Object.defineProperty(HTMLElement.prototype, 'offsetHeight', offsetHeight);
    }
  });

  it('rederives a stable partial from newest raw text when its trailing final advances', () => {
    const opening: Sentence = {
      id: 'legacy-opening',
      turnKey: null,
      speakerId: 'cluster-a',
      startMs: 1_000,
      endMs: 2_000,
      text: 'How are',
      speakerUpdatedAt: null,
      speakerUpdateReason: null,
      isComplete: false,
    };
    state.sentences = [opening];
    state.partial = {
      id: 'partial:stable-transform',
      meeting_id: 'surface-meeting',
      text: 'How are you',
      language: 'en',
      speaker_id: 'cluster-a',
      start_ms: 1_000,
      end_ms: 4_000,
    };
    const renderLayer = () => (
      <LiveTranscriptPartialLayer
        meetingId="surface-meeting"
        isActive={false}
        finalSentences={state.sentences}
        commitBoundarySentences={state.sentences}
        scrollRef={{ current: null }}
        atBottomRef={{ current: false }}
        isLiveTailFollowMode={false}
        suppressScrollHandlerUntilRef={{ current: 0 }}
        speakerContinuationMap={speakerProjection.speakerContinuationMap}
        shouldVirtualize={false}
        virtualWindow={{ firstIndex: 0, endIndex: 0, topSpacerPx: 0, bottomSpacerPx: 0 }}
        getLineProps={(line) => ({
          sentence: line.sentence,
          speakerName: 'Known person',
          color: speakerColor(line.sentence.speakerId, ['cluster-a']),
          displayMs: line.sentence.startMs,
          formatTime: String,
          isLatest: false,
          isSpeakingNow: false,
        })}
      />
    );

    act(() => root.render(renderLayer()));
    const subscriber = state.partialSubscribers.at(-1);
    const currentPartialText = () =>
      container.querySelector(
        '[data-transcript-line-key="partial:stable-transform"] .lumen-transcript-paragraph-line-text'
      )?.textContent;
    act(() => subscriber?.('How are you today friend'));
    expect(currentPartialText()).toBe('you today friend');

    state.sentences = [{ ...opening, endMs: 3_000, text: 'How are you today' }];
    act(() => root.render(renderLayer()));
    expect(currentPartialText()).toBe('friend');
    act(() => subscriber?.('How are you today again'));
    expect(currentPartialText()).toBe('again');
  });

  it('keeps the three normalized provider schedules structurally distinct', () => {
    expect(new Set(VENDOR_SCHEDULES.map((schedule) => schedule.strideMs)).size).toBe(3);
    expect(new Set(VENDOR_SCHEDULES.map((schedule) => schedule.texts.join('|'))).size).toBe(3);
    expect(VENDOR_SCHEDULES.map((schedule) => schedule.partialRevisions.length)).toEqual([2, 3, 1]);
    expect(VENDOR_SCHEDULES[2]?.partialRevisions[0]?.speakerId).toBeNull();
  });

  it('virtualizes whole canonical paragraphs without exposing a sliced child line', () => {
    const schedule = scheduleSentences(requiredSchedule(0), 0);
    const first = requiredSentence(schedule, 0);
    const second = requiredSentence(schedule, 1);
    const third = requiredSentence(schedule, 2);
    const differentOwner = {
      ...third,
      speakerId: 'cluster-c',
      id: turnKey(9, 2),
      turnKey: turnKey(9, 2),
    };
    const paragraphs = projectTranscriptParagraphs(
      [first, second, differentOwner],
      new Map([
        ['cluster-a', 'profile:shared'],
        ['cluster-b', 'profile:shared'],
        ['cluster-c', 'profile:different'],
      ])
    );
    expect(paragraphs.map((paragraph) => paragraph.lines.length)).toEqual([2, 1]);

    act(() =>
      root.render(
        <LiveTranscriptFinalsBlock
          meetingId="surface-meeting"
          paragraphs={paragraphs}
          shouldVirtualize
          virtualWindow={{ firstIndex: 1, endIndex: 2, topSpacerPx: 40, bottomSpacerPx: 0 }}
          getLineProps={(line) => ({
            sentence: line.sentence,
            speakerName: 'Known person',
            color: speakerColor(line.sentence.speakerId, ['cluster-a', 'cluster-c']),
            displayMs: line.sentence.startMs,
            formatTime: String,
            isLatest: false,
            isSpeakingNow: false,
          })}
        />
      )
    );

    expect(container.querySelectorAll('article')).toHaveLength(1);
    expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(1);
    expect(container.textContent).toContain(differentOwner.text);
    expect(container.textContent).not.toContain(first.text);
    expect(container.textContent).not.toContain(second.text);
  });

  it('shows a toolbar in its own header row, beside the line count', () => {
    // LUM-0302: a saved meeting's speakers and insights share this row instead of stacking.
    state.sentences = scheduleSentences(requiredSchedule(0), 0);
    act(() =>
      root.render(
        <LiveTranscript
          meetingId="surface-meeting"
          layout="column-fill"
          compactChrome
          toolbar={<button type="button">Toolbar probe</button>}
        />
      )
    );
    const probe = [...container.querySelectorAll('button')].find(
      (node) => node.textContent === 'Toolbar probe'
    );
    const row = probe?.closest('.border-b');
    expect(row).toBeTruthy();
    expect(row?.textContent).toMatch(/\d+ lines?/);
    expect(row?.className).toContain('min-h-12');
  });

  it('highlights the saved line under the playback head without calling it live', () => {
    const finals = scheduleSentences(requiredSchedule(0), 0);
    const second = requiredSentence(finals, 1);
    state.sentences = finals;
    act(() =>
      root.render(
        <LiveTranscript
          meetingId="surface-meeting"
          activeMs={second.startMs}
          onSeek={vi.fn()}
          layout="column-fill"
          compactChrome
        />
      )
    );
    const lines = Array.from(container.querySelectorAll<HTMLElement>('[data-transcript-line-key]'));
    expect(lines[1]?.querySelector('.font-semibold')).not.toBeNull();
    expect(container.querySelector('.lumen-pill-live')).toBeNull();
    expect(container.querySelector('.transcript-cursor')).toBeNull();
  });

  it('keeps saved-line correction focus and seek navigation inside the paragraph', () => {
    const finals = scheduleSentences(requiredSchedule(0), 0);
    const second = requiredSentence(finals, 1);
    const third = requiredSentence(finals, 2);
    const onSeek = vi.fn();
    state.sentences = finals;
    act(() =>
      root.render(
        <LiveTranscript
          meetingId="surface-meeting"
          activeMs={second.startMs}
          onSeek={onSeek}
          layout="column-fill"
          compactChrome
          enableLineSpeakerCorrection
        />
      )
    );

    const lines = Array.from(container.querySelectorAll<HTMLElement>('[data-transcript-line-key]'));
    const correction = lines[1]?.querySelector<HTMLButtonElement>(
      '[data-transcript-line-correction]'
    );
    const seek = lines[1]?.querySelector<HTMLButtonElement>('.lumen-transcript-time--clickable');
    expect(container.querySelectorAll('article')).toHaveLength(1);
    expect(container.querySelectorAll('[data-transcript-line-correction]')).toHaveLength(3);
    expect(lines[1]?.querySelector('.font-semibold')).not.toBeNull();
    correction?.focus();
    expect(document.activeElement).toBe(correction);
    act(() => seek?.click());
    expect(onSeek).toHaveBeenCalledWith(second.startMs);

    act(() =>
      root.render(
        <LiveTranscript
          meetingId="surface-meeting"
          activeMs={third.startMs}
          onSeek={onSeek}
          layout="column-fill"
          compactChrome
          enableLineSpeakerCorrection
        />
      )
    );
    expect(document.activeElement).toBe(correction);
  });

  it.each([0, 5_000])(
    'labels synthetic playback positions and seeks to the displayed time (source start %i)',
    (startMs) => {
      state.sentences = scheduleSentences(requiredSchedule(0), 0).map((sentence) => ({
        ...sentence,
        startMs,
        endMs: startMs + 900,
      }));
      const onSeek = vi.fn();
      act(() =>
        root.render(
          <LiveTranscript
            meetingId="surface-meeting"
            playbackClock={{ positionMs: 0, durationMs: 60_000 }}
            onSeek={onSeek}
            layout="column-fill"
            compactChrome
          />
        )
      );
      const seeks = Array.from(
        container.querySelectorAll<HTMLButtonElement>('.lumen-transcript-time--clickable')
      );
      expect(seeks.map((button) => button.textContent)).toEqual(['≈ 00:00', '≈ 00:20', '≈ 00:40']);
      expect(seeks.map((button) => button.getAttribute('aria-label'))).toEqual([
        'Jump to estimated position 00:00',
        'Jump to estimated position 00:20',
        'Jump to estimated position 00:40',
      ]);
      expect(
        container.querySelector('header .lumen-transcript-paragraph-time-span')?.textContent
      ).toBe('≈ 00:00–00:40');
      for (const button of seeks) act(() => button.click());
      expect(onSeek.mock.calls).toEqual([[0], [20_000], [40_000]]);
    }
  );

  it('resets authoritative partial text for a genuinely new key and unsubscribes on unmount', () => {
    const finals = scheduleSentences(requiredSchedule(0), 0);
    const opening = requiredSentence(finals, 0);
    const partial = requiredSentence(finals, 1);
    state.sentences = [opening];
    state.partial = {
      id: 'partial:first-key',
      meeting_id: 'surface-meeting',
      text: 'First structural text.',
      language: 'en',
      speaker_id: 'cluster-b',
      turn_key: partial.turnKey,
      start_ms: partial.startMs,
      end_ms: partial.endMs,
    };
    act(() => root.render(surfaceElement('home')));
    const firstSubscriber = state.partialSubscribers.at(-1);
    act(() => firstSubscriber?.('Newest first-key text.'));

    const nextKey = turnKey(20, 2);
    state.partial = {
      ...state.partial,
      id: 'partial:next-key',
      text: 'New key starts clean.',
      turn_key: nextKey,
      start_ms: partial.endMs + 100,
      end_ms: partial.endMs + 500,
    };
    state.speakerRevision++;
    act(() => root.render(surfaceElement('home')));

    const nextLine = container.querySelector(`[data-transcript-line-key="${nextKey}"]`);
    expect(nextLine?.querySelector('.lumen-transcript-paragraph-line-text')?.textContent).toBe(
      'New key starts clean.'
    );
    expect(state.partialSubscribers).toHaveLength(1);
    expect(state.partialSubscribers[0]).not.toBe(firstSubscriber);

    act(() => root.unmount());
    expect(state.partialSubscribers).toHaveLength(0);
    root = createRoot(container);
  });

  it('remeasures a same-key virtual paragraph when a finalized child is appended', () => {
    const offsetHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetHeight');
    const clientHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'clientHeight');
    let articleMeasureReads = 0;
    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
      configurable: true,
      get() {
        if (this.tagName === 'ARTICLE') {
          articleMeasureReads++;
          return this.querySelectorAll('[data-transcript-line-key]').length > 1 ? 600 : 20;
        }
        return offsetHeight?.get?.call(this) ?? 0;
      },
    });
    Object.defineProperty(HTMLElement.prototype, 'clientHeight', {
      configurable: true,
      get() {
        if (this.classList.contains('overflow-y-auto')) return 200;
        return clientHeight?.get?.call(this) ?? 0;
      },
    });

    try {
      const first = scheduleSentences(requiredSchedule(0), 0)[0];
      if (!first) throw new Error('measurement fixture requires an opening line');
      const hardBoundaries = Array.from(
        { length: 201 },
        (_, index): Sentence => ({
          id: turnKey(30, index + 1),
          turnKey: turnKey(30, index + 1),
          speakerId: null,
          startMs: 10_000 + index * 1_000,
          endMs: 10_900 + index * 1_000,
          text: `Boundary ${index}`,
          speakerUpdatedAt: null,
          speakerUpdateReason: null,
          isComplete: true,
        })
      );
      state.sentences = [first, ...hardBoundaries];
      act(() => root.render(surfaceElement('saved')));
      const renderedBefore = container.querySelectorAll('article').length;
      const readsBefore = articleMeasureReads;

      const child: Sentence = {
        ...first,
        id: turnKey(31, 1),
        turnKey: turnKey(31, 1),
        speakerId: 'cluster-b',
        startMs: first.endMs + 10,
        endMs: first.endMs + 800,
        text: 'Finalized child extends the measured paragraph.',
      };
      state.sentences = [first, child, ...hardBoundaries];
      act(() => root.render(surfaceElement('saved')));

      expect(articleMeasureReads).toBeGreaterThan(readsBefore);
      expect(container.querySelectorAll('article').length).toBeLessThan(renderedBefore);
      expect(
        container.querySelector('article')?.querySelectorAll('[data-transcript-line-key]')
      ).toHaveLength(2);
    } finally {
      if (offsetHeight) Object.defineProperty(HTMLElement.prototype, 'offsetHeight', offsetHeight);
      if (clientHeight) Object.defineProperty(HTMLElement.prototype, 'clientHeight', clientHeight);
    }
  });

  it.each(['home', 'overlay', 'pulse'] as const)(
    '%s moves an oversized live paragraph to an older scroll window and resumes the tail at bottom',
    (surface) => {
      const sentences = Array.from({ length: 400 }, (_, index): Sentence => {
        const startMs = 1_000 + index * 1_000;
        return {
          id: turnKey(35, index),
          turnKey: turnKey(35, index),
          speakerId: index % 2 === 0 ? 'cluster-a' : 'cluster-b',
          startMs,
          endMs: startMs + 900,
          text: `Scrollable live line ${index}`,
          speakerUpdatedAt: null,
          speakerUpdateReason: null,
          isComplete: true,
        };
      });
      state.sentences = sentences;
      const target = requiredSentence(sentences, 180);
      const tail = requiredSentence(sentences, sentences.length - 1);
      const atBottomRef = { current: true };
      const scrollRef = { current: surface === 'home' ? null : container };
      let clockMs = 1_000;
      const now = vi.spyOn(Date, 'now').mockImplementation(() => clockMs);
      const raf = vi
        .spyOn(globalThis, 'requestAnimationFrame')
        .mockImplementation((callback: FrameRequestCallback) => {
          callback(clockMs);
          return 1;
        });

      try {
        if (surface !== 'home') {
          Object.defineProperties(container, {
            clientHeight: { configurable: true, value: 320 },
            scrollHeight: { configurable: true, value: 12_800 },
          });
        }
        act(() =>
          root.render(
            surfaceElement(surface, {
              scrollRef,
              atBottomRef,
              followTail: true,
            })
          )
        );
        const scrollElement =
          surface === 'home'
            ? container.querySelector<HTMLDivElement>('.lumen-live-transcript-scroll')
            : container;
        if (!scrollElement) throw new Error('live surface requires a scroll element');
        if (surface === 'home') {
          Object.defineProperties(scrollElement, {
            clientHeight: { configurable: true, value: 320 },
            scrollHeight: { configurable: true, value: 12_800 },
          });
        }
        const article = container.querySelector('article');
        expect(
          container.querySelector(`[data-transcript-line-key="${tail.turnKey}"]`)
        ).not.toBeNull();
        expect(
          container.querySelector(`[data-transcript-line-key="${target.turnKey}"]`)
        ).toBeNull();

        clockMs = 10_000;
        scrollElement.scrollTop = 180 * 32;
        atBottomRef.current = false;
        act(() => {
          if (surface === 'home') {
            scrollElement.dispatchEvent(new WheelEvent('wheel', { deltaY: -120, bubbles: true }));
          }
          scrollElement.dispatchEvent(new Event('scroll', { bubbles: true }));
        });

        expect(container.querySelector('article')).toBe(article);
        expect(
          container.querySelector(`[data-transcript-line-key="${target.turnKey}"]`)
        ).not.toBeNull();
        expect(container.querySelector(`[data-transcript-line-key="${tail.turnKey}"]`)).toBeNull();
        expect(
          Number.parseFloat(
            container.querySelector<HTMLElement>(
              '[data-testid="transcript-paragraph-line-top-spacer"]'
            )?.style.height ?? '0'
          )
        ).toBeGreaterThan(0);
        expect(
          Number.parseFloat(
            container.querySelector<HTMLElement>(
              '[data-testid="transcript-paragraph-line-bottom-spacer"]'
            )?.style.height ?? '0'
          )
        ).toBeGreaterThan(0);

        clockMs = 20_000;
        scrollElement.scrollTop = scrollElement.scrollHeight - scrollElement.clientHeight;
        atBottomRef.current = true;
        act(() => scrollElement.dispatchEvent(new Event('scroll', { bubbles: true })));
        expect(container.querySelector('article')).toBe(article);
        expect(
          container.querySelector(`[data-transcript-line-key="${tail.turnKey}"]`)
        ).not.toBeNull();
        expect(
          container.querySelector(`[data-transcript-line-key="${target.turnKey}"]`)
        ).toBeNull();
        expect(
          container.querySelector('[data-testid="transcript-paragraph-line-bottom-spacer"]')
        ).toBeNull();
      } finally {
        raf.mockRestore();
        now.mockRestore();
      }
    }
  );

  it('uses paragraph-local scroll coordinates for a later oversized live owner', () => {
    const offsetHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetHeight');
    const getBoundingClientRect = HTMLElement.prototype.getBoundingClientRect;
    const lineHeight = (index: number) => [24, 48, 72, 96][index % 4] ?? 60;
    const ownerSpanPx = 400 * 60;
    const sentences = Array.from(
      { length: 800 },
      (_, index): Sentence => ({
        id: turnKey(36, index),
        turnKey: turnKey(36, index),
        speakerId:
          index < 400
            ? index % 2 === 0
              ? 'cluster-a'
              : 'cluster-b'
            : index % 2 === 0
              ? 'cluster-c'
              : 'cluster-d',
        startMs: 1_000 + index * 1_000,
        endMs: 1_900 + index * 1_000,
        text: `${index < 400 ? 'First' : 'Second'} owner line ${index}`,
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      })
    );
    state.sentences = sentences;
    const scrollRef = { current: container };
    const atBottomRef = { current: true };
    let clockMs = 1_000;
    const now = vi.spyOn(Date, 'now').mockImplementation(() => clockMs);
    const raf = vi
      .spyOn(globalThis, 'requestAnimationFrame')
      .mockImplementation((callback: FrameRequestCallback) => {
        callback(clockMs);
        return 1;
      });
    Object.defineProperties(container, {
      clientHeight: { configurable: true, value: 320 },
      scrollHeight: { configurable: true, value: ownerSpanPx * 2 },
    });
    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
      configurable: true,
      get() {
        const key = this.dataset.transcriptLineKey;
        if (key) {
          const sourceIndex = Number.parseInt(key.slice(key.lastIndexOf('-') + 1), 16) - 3_601;
          return lineHeight(sourceIndex);
        }
        return offsetHeight?.get?.call(this) ?? 0;
      },
    });
    HTMLElement.prototype.getBoundingClientRect = function getTestRect() {
      if (this === container) return new DOMRect(0, 0, 800, 320);
      if (this.dataset.transcriptParagraphWindow) {
        const wrappers = Array.from(
          container.querySelectorAll<HTMLElement>('[data-transcript-paragraph-window]')
        );
        const paragraphIndex = wrappers.indexOf(this);
        return new DOMRect(0, paragraphIndex * ownerSpanPx - container.scrollTop, 800, ownerSpanPx);
      }
      return getBoundingClientRect.call(this);
    };

    try {
      act(() =>
        root.render(
          <LiveTranscriptCaptionCore
            meetingId="surface-meeting"
            isActive
            scrollRef={scrollRef}
            atBottomRef={atBottomRef}
            isLiveTailFollowMode
            suppressScrollHandlerUntilRef={{ current: 0 }}
            formatTime={String}
            speakerCorrection={{ onOpen: vi.fn(), openSentenceId: null }}
          />
        )
      );
      const tail = requiredSentence(sentences, 799);
      expect(
        container.querySelector(`[data-transcript-line-key="${tail.turnKey}"]`)
      ).not.toBeNull();

      const assertSecondOwnerWindow = (localIndex: number) => {
        const sourceIndex = 400 + localIndex;
        const target = requiredSentence(sentences, sourceIndex);
        clockMs += 1_000;
        container.scrollTop = ownerSpanPx + localIndex * 60;
        atBottomRef.current = false;
        act(() => container.dispatchEvent(new Event('scroll', { bubbles: true })));
        const targetLine = container.querySelector<HTMLElement>(
          `[data-transcript-line-key="${target.turnKey}"]`
        );
        expect(targetLine).not.toBeNull();
        expect(targetLine?.querySelector('[data-transcript-line-correction]')).not.toBeNull();
        expect(container.querySelector(`[data-transcript-line-key="${tail.turnKey}"]`)).toBeNull();
        const secondWrapper = Array.from(
          container.querySelectorAll<HTMLElement>('[data-transcript-paragraph-window]')
        )[1];
        const topSpacerPx = Number.parseFloat(
          secondWrapper?.querySelector<HTMLElement>(
            '[data-testid="transcript-paragraph-line-top-spacer"]'
          )?.style.height ?? '0'
        );
        expect(topSpacerPx).toBeLessThanOrEqual(localIndex * 60);
        expect(localIndex * 60).toBeLessThan(topSpacerPx + 160 * 96);
      };

      assertSecondOwnerWindow(100);
      assertSecondOwnerWindow(260);

      clockMs += 1_000;
      container.scrollTop = container.scrollHeight - container.clientHeight;
      atBottomRef.current = true;
      act(() => container.dispatchEvent(new Event('scroll', { bubbles: true })));
      expect(
        container.querySelector(`[data-transcript-line-key="${tail.turnKey}"]`)
      ).not.toBeNull();
      expect(
        container.querySelector(`[data-transcript-line-key="${turnKey(36, 500)}"]`)
      ).toBeNull();
    } finally {
      HTMLElement.prototype.getBoundingClientRect = getBoundingClientRect;
      if (offsetHeight) Object.defineProperty(HTMLElement.prototype, 'offsetHeight', offsetHeight);
      raf.mockRestore();
      now.mockRestore();
    }
  });

  it('adapts oversized paragraph spacers and scroll mapping to measured variable child heights', () => {
    const offsetHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetHeight');
    let heightScale = 1;
    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
      configurable: true,
      get() {
        const key = this.dataset.transcriptLineKey;
        if (key) {
          const sourceIndex = Number.parseInt(key.slice(key.lastIndexOf('-') + 1), 16) - 3_501;
          return ([24, 48, 72, 96][Math.abs(sourceIndex) % 4] ?? 32) * heightScale;
        }
        return offsetHeight?.get?.call(this) ?? 0;
      },
    });

    try {
      const sentences = Array.from(
        { length: 400 },
        (_, index): Sentence => ({
          id: turnKey(35, index),
          turnKey: turnKey(35, index),
          speakerId: index % 2 === 0 ? 'cluster-a' : 'cluster-b',
          startMs: 1_000 + index * 1_000,
          endMs: 1_900 + index * 1_000,
          text: index % 2 === 0 ? `Short ${index}` : `${'Wrapped words '.repeat(12)}${index}`,
          speakerUpdatedAt: null,
          speakerUpdateReason: null,
          isComplete: true,
        })
      );
      const paragraph = projectTranscriptParagraphs(
        sentences,
        speakerProjection.speakerContinuationMap
      )[0];
      if (!paragraph) throw new Error('variable-height fixture requires a paragraph');
      const renderAt = (
        scrollOffsetPx: number,
        geometryRevision = 0,
        currentParagraph = paragraph
      ) => (
        <LiveTranscriptFinalsBlock
          meetingId="surface-meeting"
          paragraphs={[currentParagraph]}
          shouldVirtualize={false}
          virtualWindow={{ firstIndex: 0, endIndex: 1, topSpacerPx: 0, bottomSpacerPx: 0 }}
          getLineProps={(line) => ({
            sentence: line.sentence,
            speakerName: 'Known person',
            color: speakerColor(line.sentence.speakerId, ['cluster-a']),
            displayMs: line.sentence.startMs,
            formatTime: String,
            isLatest: false,
            isSpeakingNow: false,
          })}
          scrollOffsetPx={scrollOffsetPx}
          geometryRevision={geometryRevision}
        />
      );

      act(() => root.render(renderAt(0)));
      const article = container.querySelector('article');
      const bottomAtTop = Number.parseFloat(
        container.querySelector<HTMLElement>(
          '[data-testid="transcript-paragraph-line-bottom-spacer"]'
        )?.style.height ?? '0'
      );
      expect(bottomAtTop).toBe(240 * 60);

      act(() => root.render(renderAt(260 * 60)));
      expect(container.querySelector('article')).toBe(article);
      expect(
        container.querySelector(`[data-transcript-line-key="${turnKey(35, 260)}"]`)
      ).not.toBeNull();
      expect(
        Number.parseFloat(
          container.querySelector<HTMLElement>(
            '[data-testid="transcript-paragraph-line-top-spacer"]'
          )?.style.height ?? '0'
        )
      ).toBe(180 * 60);
      expect(
        Number.parseFloat(
          container.querySelector<HTMLElement>(
            '[data-testid="transcript-paragraph-line-bottom-spacer"]'
          )?.style.height ?? '0'
        )
      ).toBe(60 * 60);

      act(() => root.render(renderAt(400 * 60 - 1)));
      expect(
        container.querySelector(`[data-transcript-line-key="${turnKey(35, 399)}"]`)
      ).not.toBeNull();
      expect(
        container.querySelector('[data-testid="transcript-paragraph-line-bottom-spacer"]')
      ).toBeNull();

      heightScale = 2;
      act(() => root.render(renderAt(0, 1)));
      expect(
        Number.parseFloat(
          container.querySelector<HTMLElement>(
            '[data-testid="transcript-paragraph-line-bottom-spacer"]'
          )?.style.height ?? '0'
        )
      ).toBe(240 * 120);

      heightScale = 3;
      const compatibleReprojection = {
        ...paragraph,
        lines: paragraph.lines.map((line) => ({ ...line })),
      };
      act(() => root.render(renderAt(0, 1, compatibleReprojection)));
      expect(container.querySelector('article')).toBe(article);
      expect(
        Number.parseFloat(
          container.querySelector<HTMLElement>(
            '[data-testid="transcript-paragraph-line-bottom-spacer"]'
          )?.style.height ?? '0'
        )
      ).toBe(240 * 120);
    } finally {
      if (offsetHeight) Object.defineProperty(HTMLElement.prototype, 'offsetHeight', offsetHeight);
    }
  });

  it('retains a 10k same-key paragraph measurement window through append and reprojection', () => {
    const offsetHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetHeight');
    let measurementReads = 0;
    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
      configurable: true,
      get() {
        const key = this.dataset.transcriptLineKey;
        if (key) {
          measurementReads++;
          const sourceIndex = Number.parseInt(key.slice(key.lastIndexOf('-') + 1), 16) - 3_701;
          return [24, 48, 72, 96][sourceIndex % 4] ?? 60;
        }
        return offsetHeight?.get?.call(this) ?? 0;
      },
    });

    try {
      const sentences = Array.from(
        { length: 10_000 },
        (_, index): Sentence => ({
          id: turnKey(37, index),
          turnKey: turnKey(37, index),
          speakerId: index % 2 === 0 ? 'cluster-a' : 'cluster-b',
          startMs: 1_000 + index * 1_000,
          endMs: 1_900 + index * 1_000,
          text: `Retained geometry line ${index}`,
          speakerUpdatedAt: null,
          speakerUpdateReason: null,
          isComplete: true,
        })
      );
      const project = (current: Sentence[]) => {
        const paragraph = projectTranscriptParagraphs(
          current,
          speakerProjection.speakerContinuationMap
        )[0];
        if (!paragraph) throw new Error('retention fixture requires one paragraph');
        return paragraph;
      };
      const getLineProps = (line: ReturnType<typeof project>['lines'][number]) => ({
        sentence: line.sentence,
        speakerName: 'Known person',
        color: speakerColor(line.sentence.speakerId, ['cluster-a']),
        displayMs: line.sentence.startMs,
        formatTime: String,
        isLatest: false,
        isSpeakingNow: false,
      });
      const renderParagraph = (paragraph: ReturnType<typeof project>) => (
        <LiveTranscriptFinalsBlock
          meetingId="surface-meeting"
          paragraphs={[paragraph]}
          shouldVirtualize={false}
          virtualWindow={{ firstIndex: 0, endIndex: 1, topSpacerPx: 0, bottomSpacerPx: 0 }}
          getLineProps={getLineProps}
          preferredLineIndex={5_000}
        />
      );
      const spacerHeight = (testId: string) =>
        Number.parseFloat(
          container.querySelector<HTMLElement>(`[data-testid="${testId}"]`)?.style.height ?? '0'
        );

      const paragraph = project(sentences);
      act(() => root.render(renderParagraph(paragraph)));
      const article = container.querySelector('article');
      const mountedKeys = Array.from(
        container.querySelectorAll<HTMLElement>('[data-transcript-line-key]')
      ).map((line) => line.dataset.transcriptLineKey);
      const topBefore = spacerHeight('transcript-paragraph-line-top-spacer');
      const bottomBefore = spacerHeight('transcript-paragraph-line-bottom-spacer');
      const initialMeasurementReads = measurementReads;
      expect(mountedKeys).toHaveLength(160);
      expect(initialMeasurementReads).toBe(160);
      expect(topBefore).toBe(4_920 * 60);

      const appended: Sentence = {
        ...requiredSentence(sentences, 9_999),
        id: turnKey(37, 10_000),
        turnKey: turnKey(37, 10_000),
        startMs: 10_001_000,
        endMs: 10_001_900,
        text: 'Compatible appended final.',
      };
      const appendedSentences = [...sentences, appended];
      act(() => root.render(renderParagraph(project(appendedSentences))));
      expect(container.querySelector('article')).toBe(article);
      expect(spacerHeight('transcript-paragraph-line-top-spacer')).toBe(topBefore);
      expect(spacerHeight('transcript-paragraph-line-bottom-spacer')).toBe(bottomBefore + 60);
      expect(
        Array.from(container.querySelectorAll<HTMLElement>('[data-transcript-line-key]')).map(
          (line) => line.dataset.transcriptLineKey
        )
      ).toEqual(mountedKeys);
      expect(measurementReads).toBe(initialMeasurementReads);

      const compatibleReprojection = project(
        appendedSentences.map((sentence) => ({ ...sentence }))
      );
      act(() => root.render(renderParagraph(compatibleReprojection)));
      expect(spacerHeight('transcript-paragraph-line-top-spacer')).toBe(topBefore);
      expect(container.querySelector('article')).toBe(article);
      expect(measurementReads).toBe(initialMeasurementReads);

      const changedMeasuredLine = appendedSentences.map((sentence, index) =>
        index === 5_000 ? { ...sentence, text: `${sentence.text} corrected` } : sentence
      );
      act(() => root.render(renderParagraph(project(changedMeasuredLine))));
      expect(spacerHeight('transcript-paragraph-line-top-spacer')).toBe(topBefore);
      expect(container.querySelector('article')).toBe(article);
      expect(measurementReads).toBe(initialMeasurementReads + 1);

      act(() => root.render(renderParagraph(project(sentences))));
      expect(spacerHeight('transcript-paragraph-line-top-spacer')).toBe(topBefore);
      expect(spacerHeight('transcript-paragraph-line-bottom-spacer')).toBe(bottomBefore);
      expect(container.querySelector('article')).toBe(article);
      expect(measurementReads).toBe(initialMeasurementReads + 2);
    } finally {
      if (offsetHeight) Object.defineProperty(HTMLElement.prototype, 'offsetHeight', offsetHeight);
    }
  }, 15_000);

  it('measures only the new child for symmetric one-line paragraph-window shifts', () => {
    const offsetHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'offsetHeight');
    let measurementReads = 0;
    Object.defineProperty(HTMLElement.prototype, 'offsetHeight', {
      configurable: true,
      get() {
        if (this.dataset.transcriptLineKey) {
          measurementReads++;
          return 60;
        }
        return offsetHeight?.get?.call(this) ?? 0;
      },
    });

    try {
      const sentences = Array.from(
        { length: 400 },
        (_, index): Sentence => ({
          id: turnKey(38, index),
          turnKey: turnKey(38, index),
          speakerId: index % 2 === 0 ? 'cluster-a' : 'cluster-b',
          startMs: 1_000 + index * 1_000,
          endMs: 1_900 + index * 1_000,
          text: `Symmetric window line ${index}`,
          speakerUpdatedAt: null,
          speakerUpdateReason: null,
          isComplete: true,
        })
      );
      const paragraph = projectTranscriptParagraphs(
        sentences,
        speakerProjection.speakerContinuationMap
      )[0];
      if (!paragraph) throw new Error('symmetric fixture requires one paragraph');
      const renderAt = (preferredLineIndex: number) => (
        <LiveTranscriptFinalsBlock
          meetingId="surface-meeting"
          paragraphs={[paragraph]}
          shouldVirtualize={false}
          virtualWindow={{ firstIndex: 0, endIndex: 1, topSpacerPx: 0, bottomSpacerPx: 0 }}
          getLineProps={(line) => ({
            sentence: line.sentence,
            speakerName: 'Known person',
            color: speakerColor(line.sentence.speakerId, ['cluster-a']),
            displayMs: line.sentence.startMs,
            formatTime: String,
            isLatest: false,
            isSpeakingNow: false,
          })}
          preferredLineIndex={preferredLineIndex}
        />
      );
      const assertWindow = (firstIndex: number) => {
        const wrapper = container.querySelector<HTMLElement>('[data-transcript-paragraph-window]');
        expect(wrapper?.dataset.transcriptParagraphWindowStart).toBe(String(firstIndex));
        expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(160);
        expect(
          container.querySelectorAll(`[data-transcript-line-key="${turnKey(38, firstIndex)}"]`)
        ).toHaveLength(1);
        expect(
          container.querySelector(`[data-transcript-line-key="${turnKey(38, 399)}"]`)
        ).toBeNull();
        expect(
          Number.parseFloat(
            wrapper?.querySelector<HTMLElement>(
              '[data-testid="transcript-paragraph-line-top-spacer"]'
            )?.style.height ?? '0'
          )
        ).toBe(firstIndex * 60);
      };
      const runShift = (preferredLineIndex: number, expectedFirstIndex: number) => {
        act(() => root.render(renderAt(180)));
        expect(measurementReads).toBe(160);
        assertWindow(100);
        const article = container.querySelector('article');
        act(() => root.render(renderAt(preferredLineIndex)));
        expect(measurementReads).toBe(161);
        expect(container.querySelector('article')).toBe(article);
        assertWindow(expectedFirstIndex);
      };

      runShift(181, 101);
      act(() => root.unmount());
      container.replaceChildren();
      root = createRoot(container);
      measurementReads = 0;
      runShift(179, 99);
    } finally {
      if (offsetHeight) Object.defineProperty(HTMLElement.prototype, 'offsetHeight', offsetHeight);
    }
  });

  it('settles a heterogeneous fixed-offset paragraph window without range oscillation', () => {
    const getBoundingClientRect = HTMLElement.prototype.getBoundingClientRect;
    let measurementReads = 0;
    let countMeasurementReads = true;
    const selectedStarts = new Set<string>();
    const onOpenCorrection = vi.fn();
    const lineHeight = (sourceIndex: number) => (sourceIndex < 200 ? 24 : 120);
    let scrollOffsetPx = 8_000;
    let geometryRevision = 0;
    HTMLElement.prototype.getBoundingClientRect = function getTestRect() {
      if (this === container) return new DOMRect(0, 0, 800, 320);
      if (this.dataset.transcriptParagraphWindow) {
        return new DOMRect(0, -scrollOffsetPx, 800, 400 * 72);
      }
      const key = this.dataset.transcriptLineKey;
      if (key) {
        const sourceIndex = Number.parseInt(key.slice(key.lastIndexOf('-') + 1), 16) - 3_901;
        const wrapper = this.closest<HTMLElement>('[data-transcript-paragraph-window]');
        const firstIndex = Number.parseInt(
          wrapper?.dataset.transcriptParagraphWindowStart ?? '0',
          10
        );
        const topSpacerPx = Number.parseFloat(
          wrapper?.querySelector<HTMLElement>(
            '[data-testid="transcript-paragraph-line-top-spacer"]'
          )?.style.height ?? '0'
        );
        let internalOffsetPx = 0;
        for (let lineIndex = firstIndex; lineIndex < sourceIndex; lineIndex++) {
          internalOffsetPx += lineHeight(lineIndex);
        }
        if (countMeasurementReads) {
          measurementReads++;
          selectedStarts.add(String(firstIndex));
        }
        return new DOMRect(
          0,
          -scrollOffsetPx + topSpacerPx + internalOffsetPx,
          800,
          lineHeight(sourceIndex)
        );
      }
      return getBoundingClientRect.call(this);
    };
    Object.defineProperties(container, {
      clientHeight: { configurable: true, value: 320 },
      scrollHeight: { configurable: true, value: 200 * 24 + 200 * 120 },
    });
    container.scrollTop = scrollOffsetPx;

    try {
      const sentences = Array.from(
        { length: 400 },
        (_, index): Sentence => ({
          id: turnKey(39, index),
          turnKey: turnKey(39, index),
          speakerId: index % 2 === 0 ? 'cluster-a' : 'cluster-b',
          startMs: 1_000 + index * 1_000,
          endMs: 1_900 + index * 1_000,
          text: index < 200 ? `Short line ${index}` : `${'Tall wrapped words '.repeat(20)}${index}`,
          speakerUpdatedAt: null,
          speakerUpdateReason: null,
          isComplete: true,
        })
      );
      const paragraph = projectTranscriptParagraphs(
        sentences,
        speakerProjection.speakerContinuationMap
      )[0];
      if (!paragraph) throw new Error('heterogeneous fixture requires one paragraph');
      const scrollRef = { current: container };
      const renderAt = (nextScrollOffsetPx: number) => (
        <LiveTranscriptFinalsBlock
          meetingId="surface-meeting"
          paragraphs={[paragraph]}
          shouldVirtualize={false}
          virtualWindow={{ firstIndex: 0, endIndex: 1, topSpacerPx: 0, bottomSpacerPx: 0 }}
          getLineProps={(line) => ({
            sentence: line.sentence,
            speakerName: 'Known person',
            color: speakerColor(line.sentence.speakerId, ['cluster-a']),
            displayMs: line.sentence.startMs,
            formatTime: String,
            onSeek: vi.fn(),
            isLatest: false,
            isSpeakingNow: false,
            speakerCorrection: { onOpen: onOpenCorrection, openSentenceId: null },
          })}
          scrollOffsetPx={nextScrollOffsetPx}
          scrollRef={scrollRef}
          geometryRevision={geometryRevision}
        />
      );

      act(() => root.render(renderAt(scrollOffsetPx)));
      countMeasurementReads = false;
      const wrapper = container.querySelector<HTMLElement>('[data-transcript-paragraph-window]');
      const settledStart = wrapper?.dataset.transcriptParagraphWindowStart;
      const topSpacerPx = Number.parseFloat(
        wrapper?.querySelector<HTMLElement>('[data-testid="transcript-paragraph-line-top-spacer"]')
          ?.style.height ?? '0'
      );
      const mountedHeightPx = Array.from(
        wrapper?.querySelectorAll<HTMLElement>('[data-transcript-line-key]') ?? []
      ).reduce((sum, line) => sum + line.getBoundingClientRect().height, 0);
      const visibleAnchor = container.querySelector<HTMLElement>(
        `[data-transcript-line-key="${turnKey(39, 215)}"]`
      );
      expect(topSpacerPx).toBeLessThan(scrollOffsetPx + container.clientHeight);
      expect(topSpacerPx + mountedHeightPx).toBeGreaterThan(scrollOffsetPx);
      expect(measurementReads).toBeLessThanOrEqual(160);
      expect(selectedStarts.size).toBeLessThanOrEqual(3);
      expect(visibleAnchor?.getBoundingClientRect().top).toBeCloseTo(-40, 0);
      const visibleAnchorCorrection = visibleAnchor?.querySelector<HTMLElement>(
        '[data-transcript-line-correction]'
      );
      expect(visibleAnchorCorrection).not.toBeNull();
      act(() => visibleAnchorCorrection?.focus());
      expect(document.activeElement).toBe(visibleAnchorCorrection);
      countMeasurementReads = true;
      act(() => root.render(renderAt(scrollOffsetPx)));
      countMeasurementReads = false;
      expect(wrapper?.dataset.transcriptParagraphWindowStart).toBe(settledStart);
      expect(measurementReads).toBe(160);
      expect(visibleAnchor?.getBoundingClientRect().top).toBeCloseTo(-40, 0);
      expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(160);

      const startsDuringRevision: string[] = [];
      const originalSetAttribute = wrapper?.setAttribute.bind(wrapper);
      const setAttribute = wrapper
        ? vi.spyOn(wrapper, 'setAttribute').mockImplementation((name, value) => {
            if (name === 'data-transcript-paragraph-window-start') {
              startsDuringRevision.push(value);
            }
            originalSetAttribute?.(name, value);
          })
        : null;
      const readsBeforeWidthRevision = measurementReads;
      geometryRevision = 1;
      countMeasurementReads = true;
      act(() => root.render(renderAt(scrollOffsetPx)));
      countMeasurementReads = false;
      const widthRevisionAnchor = container.querySelector<HTMLElement>(
        `[data-transcript-line-key="${turnKey(39, 215)}"]`
      );
      const widthRevisionCorrection = widthRevisionAnchor?.querySelector<HTMLElement>(
        '[data-transcript-line-correction]'
      );
      expect(startsDuringRevision.every((start) => start === settledStart)).toBe(true);
      expect(widthRevisionAnchor).toBe(visibleAnchor);
      expect(widthRevisionCorrection).toBe(visibleAnchorCorrection);
      expect(document.activeElement).toBe(visibleAnchorCorrection);
      expect(widthRevisionAnchor?.getBoundingClientRect().top).toBeCloseTo(-40, 0);
      expect(measurementReads - readsBeforeWidthRevision).toBe(160);
      expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(160);

      const visibleAnchorSeek = widthRevisionAnchor?.querySelector<HTMLElement>(
        '.lumen-transcript-time--clickable'
      );
      expect(visibleAnchorSeek).not.toBeNull();
      act(() => visibleAnchorSeek?.focus());
      expect(document.activeElement).toBe(visibleAnchorSeek);
      startsDuringRevision.length = 0;
      const readsBeforeZoomRevision = measurementReads;
      geometryRevision = 2;
      countMeasurementReads = true;
      act(() => root.render(renderAt(scrollOffsetPx)));
      countMeasurementReads = false;
      const zoomRevisionAnchor = container.querySelector<HTMLElement>(
        `[data-transcript-line-key="${turnKey(39, 215)}"]`
      );
      const zoomRevisionSeek = zoomRevisionAnchor?.querySelector<HTMLElement>(
        '.lumen-transcript-time--clickable'
      );
      expect(startsDuringRevision.every((start) => start === settledStart)).toBe(true);
      expect(zoomRevisionAnchor).toBe(widthRevisionAnchor);
      expect(zoomRevisionSeek).toBe(visibleAnchorSeek);
      expect(document.activeElement).toBe(visibleAnchorSeek);
      expect(zoomRevisionAnchor?.getBoundingClientRect().top).toBeCloseTo(-40, 0);
      expect(measurementReads - readsBeforeZoomRevision).toBe(160);
      expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(160);
      setAttribute?.mockRestore();
      const stableMeasurementReads = measurementReads;

      const assertTinyScroll = (nextOffsetPx: number, expectedAnchorTopPx: number) => {
        const previousVisibleSourceIndex = Math.min(
          ...Array.from(container.querySelectorAll<HTMLElement>('[data-transcript-line-key]'))
            .filter((line) => {
              const rect = line.getBoundingClientRect();
              return rect.bottom > 0 && rect.top < container.clientHeight;
            })
            .map(
              (line) =>
                Number.parseInt(
                  (line.dataset.transcriptLineKey ?? '').slice(
                    (line.dataset.transcriptLineKey ?? '').lastIndexOf('-') + 1
                  ),
                  16
                ) - 3_901
            )
        );
        countMeasurementReads = true;
        scrollOffsetPx = nextOffsetPx;
        container.scrollTop = nextOffsetPx;
        act(() => root.render(renderAt(nextOffsetPx)));
        countMeasurementReads = false;
        const currentAnchor = container.querySelector<HTMLElement>(
          `[data-transcript-line-key="${turnKey(39, 215)}"]`
        );
        const currentVisibleSourceIndex = Math.min(
          ...Array.from(container.querySelectorAll<HTMLElement>('[data-transcript-line-key]'))
            .filter((line) => {
              const rect = line.getBoundingClientRect();
              return rect.bottom > 0 && rect.top < container.clientHeight;
            })
            .map(
              (line) =>
                Number.parseInt(
                  (line.dataset.transcriptLineKey ?? '').slice(
                    (line.dataset.transcriptLineKey ?? '').lastIndexOf('-') + 1
                  ),
                  16
                ) - 3_901
            )
        );
        expect(currentAnchor?.getBoundingClientRect().top).toBeCloseTo(expectedAnchorTopPx, 0);
        expect(document.activeElement).toBe(visibleAnchorSeek);
        expect(currentVisibleSourceIndex).toBeGreaterThanOrEqual(previousVisibleSourceIndex);
        expect(measurementReads).toBe(stableMeasurementReads);
        expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(160);
        const currentWrapper = container.querySelector<HTMLElement>(
          '[data-transcript-paragraph-window]'
        );
        const currentTopSpacerPx = Number.parseFloat(
          currentWrapper?.querySelector<HTMLElement>(
            '[data-testid="transcript-paragraph-line-top-spacer"]'
          )?.style.height ?? '0'
        );
        const currentMountedHeightPx = Array.from(
          currentWrapper?.querySelectorAll<HTMLElement>('[data-transcript-line-key]') ?? []
        ).reduce((sum, line) => sum + line.getBoundingClientRect().height, 0);
        expect(currentTopSpacerPx).toBeLessThan(nextOffsetPx + container.clientHeight);
        expect(currentTopSpacerPx + currentMountedHeightPx).toBeGreaterThan(nextOffsetPx);
      };

      assertTinyScroll(8_010, -50);
      assertTinyScroll(8_020, -60);
      assertTinyScroll(8_030, -70);
      countMeasurementReads = true;
      scrollOffsetPx = 8_000;
      container.scrollTop = scrollOffsetPx;
      act(() => root.render(renderAt(scrollOffsetPx)));
      countMeasurementReads = false;
      expect(
        container
          .querySelector<HTMLElement>(`[data-transcript-line-key="${turnKey(39, 215)}"]`)
          ?.getBoundingClientRect().top
      ).toBeCloseTo(-40, 0);
      expect(measurementReads).toBe(stableMeasurementReads);
      expect(selectedStarts.size).toBeLessThanOrEqual(3);

      const assertBoundary = (nextOffsetPx: number, expectedSourceIndex: number) => {
        const readsBeforeBoundary = measurementReads;
        countMeasurementReads = true;
        scrollOffsetPx = nextOffsetPx;
        container.scrollTop = nextOffsetPx;
        act(() => root.render(renderAt(nextOffsetPx)));
        countMeasurementReads = false;
        expect(measurementReads - readsBeforeBoundary).toBeLessThanOrEqual(160);
        expect(
          container.querySelector(
            `[data-transcript-line-key="${turnKey(39, expectedSourceIndex)}"]`
          )
        ).not.toBeNull();
        const boundaryWrapper = container.querySelector<HTMLElement>(
          '[data-transcript-paragraph-window]'
        );
        const boundaryTopSpacerPx = Number.parseFloat(
          boundaryWrapper?.querySelector<HTMLElement>(
            '[data-testid="transcript-paragraph-line-top-spacer"]'
          )?.style.height ?? '0'
        );
        const boundaryMountedHeightPx = Array.from(
          boundaryWrapper?.querySelectorAll<HTMLElement>('[data-transcript-line-key]') ?? []
        ).reduce((sum, line) => sum + line.getBoundingClientRect().height, 0);
        expect(boundaryTopSpacerPx).toBeLessThan(nextOffsetPx + container.clientHeight);
        expect(boundaryTopSpacerPx + boundaryMountedHeightPx).toBeGreaterThan(nextOffsetPx);
        expect(container.querySelectorAll('[data-transcript-line-key]')).toHaveLength(160);
        expect(document.activeElement).toBe(container);
        expect(container.getAttribute('tabindex')).toBe('-1');
        expect(container.getAttribute('role')).toBe('region');
        expect(container.getAttribute('aria-label')).toMatch(/transcript/i);
        expect(container.tabIndex).toBe(-1);
        expect(container.querySelector('button')).not.toBeNull();
      };

      assertBoundary(0, 0);
      const firstLineSeek = container.querySelector<HTMLElement>(
        `[data-transcript-line-key="${turnKey(39, 0)}"] .lumen-transcript-time--clickable`
      );
      expect(firstLineSeek).not.toBeNull();
      act(() => firstLineSeek?.focus());
      expect(document.activeElement).toBe(firstLineSeek);
      assertBoundary(28_480, 399);
    } finally {
      HTMLElement.prototype.getBoundingClientRect = getBoundingClientRect;
    }
  });

  it('preserves a visible child pixel in paragraph two after heterogeneous measurement', () => {
    const getBoundingClientRect = HTMLElement.prototype.getBoundingClientRect;
    const firstParagraphHeightPx = 400 * 60;
    let secondLocalOffsetPx = 8_000;
    let globalScrollOffsetPx = firstParagraphHeightPx + secondLocalOffsetPx;
    let secondParagraphReads = 0;
    let countMeasurementReads = true;
    const selectedStarts = new Set<string>();
    const secondLineHeight = (localIndex: number) => (localIndex < 200 ? 24 : 120);
    HTMLElement.prototype.getBoundingClientRect = function getTestRect() {
      if (this === container) return new DOMRect(0, 0, 800, 320);
      if (this.dataset.transcriptParagraphWindow) {
        const wrappers = Array.from(
          container.querySelectorAll<HTMLElement>('[data-transcript-paragraph-window]')
        );
        const paragraphIndex = wrappers.indexOf(this);
        return new DOMRect(
          0,
          paragraphIndex === 0 ? -globalScrollOffsetPx : -secondLocalOffsetPx,
          800,
          paragraphIndex === 0 ? firstParagraphHeightPx : 400 * 72
        );
      }
      const key = this.dataset.transcriptLineKey;
      if (key) {
        const sourceIndex = Number.parseInt(key.slice(key.lastIndexOf('-') + 1), 16) - 4_101;
        const wrapper = this.closest<HTMLElement>('[data-transcript-paragraph-window]');
        const wrappers = Array.from(
          container.querySelectorAll<HTMLElement>('[data-transcript-paragraph-window]')
        );
        const paragraphIndex = wrapper ? wrappers.indexOf(wrapper) : -1;
        const firstIndex = Number.parseInt(
          wrapper?.dataset.transcriptParagraphWindowStart ?? '0',
          10
        );
        const topSpacerPx = Number.parseFloat(
          wrapper?.querySelector<HTMLElement>(
            '[data-testid="transcript-paragraph-line-top-spacer"]'
          )?.style.height ?? '0'
        );
        const localSourceIndex = paragraphIndex === 0 ? sourceIndex : sourceIndex - 400;
        let internalOffsetPx = 0;
        for (let lineIndex = firstIndex; lineIndex < localSourceIndex; lineIndex++) {
          internalOffsetPx += paragraphIndex === 0 ? 60 : secondLineHeight(lineIndex);
        }
        if (paragraphIndex === 1 && countMeasurementReads) {
          secondParagraphReads++;
          selectedStarts.add(String(firstIndex));
        }
        const wrapperTopPx = paragraphIndex === 0 ? -globalScrollOffsetPx : -secondLocalOffsetPx;
        return new DOMRect(
          0,
          wrapperTopPx + topSpacerPx + internalOffsetPx,
          800,
          paragraphIndex === 0 ? 60 : secondLineHeight(localSourceIndex)
        );
      }
      return getBoundingClientRect.call(this);
    };
    Object.defineProperties(container, {
      clientHeight: { configurable: true, value: 320 },
      scrollHeight: { configurable: true, value: firstParagraphHeightPx + 400 * 120 },
    });
    container.scrollTop = globalScrollOffsetPx;

    try {
      const sentences = Array.from(
        { length: 800 },
        (_, index): Sentence => ({
          id: turnKey(41, index),
          turnKey: turnKey(41, index),
          speakerId:
            index < 400
              ? index % 2 === 0
                ? 'cluster-a'
                : 'cluster-b'
              : index % 2 === 0
                ? 'cluster-c'
                : 'cluster-d',
          startMs: 1_000 + index * 1_000,
          endMs: 1_900 + index * 1_000,
          text: index < 600 ? `Short line ${index}` : `${'Tall wrapped words '.repeat(20)}${index}`,
          speakerUpdatedAt: null,
          speakerUpdateReason: null,
          isComplete: true,
        })
      );
      const paragraphs = projectTranscriptParagraphs(
        sentences,
        speakerProjection.speakerContinuationMap
      );
      expect(paragraphs).toHaveLength(2);
      const scrollRef = { current: container };
      const renderAt = (nextGlobalScrollOffsetPx: number, geometryRevision = 0) => (
        <LiveTranscriptFinalsBlock
          meetingId="surface-meeting"
          paragraphs={paragraphs}
          shouldVirtualize={false}
          virtualWindow={{ firstIndex: 0, endIndex: 2, topSpacerPx: 0, bottomSpacerPx: 0 }}
          getLineProps={(line) => ({
            sentence: line.sentence,
            speakerName: line.sourceIndex < 400 ? 'Known person' : 'Second person',
            color: speakerColor(line.sentence.speakerId, ['cluster-a', 'cluster-c']),
            displayMs: line.sentence.startMs,
            formatTime: String,
            onSeek: vi.fn(),
            isLatest: false,
            isSpeakingNow: false,
            speakerCorrection: { onOpen: vi.fn(), openSentenceId: null },
          })}
          scrollOffsetPx={nextGlobalScrollOffsetPx}
          scrollRef={scrollRef}
          geometryRevision={geometryRevision}
        />
      );

      act(() => root.render(renderAt(globalScrollOffsetPx)));
      countMeasurementReads = false;
      const secondWrapper = Array.from(
        container.querySelectorAll<HTMLElement>('[data-transcript-paragraph-window]')
      )[1];
      const topSpacerPx = Number.parseFloat(
        secondWrapper?.querySelector<HTMLElement>(
          '[data-testid="transcript-paragraph-line-top-spacer"]'
        )?.style.height ?? '0'
      );
      const mountedHeightPx = Array.from(
        secondWrapper?.querySelectorAll<HTMLElement>('[data-transcript-line-key]') ?? []
      ).reduce((sum, line) => sum + line.getBoundingClientRect().height, 0);
      const visibleAnchor = container.querySelector<HTMLElement>(
        `[data-transcript-line-key="${turnKey(41, 615)}"]`
      );
      expect(topSpacerPx).toBeLessThan(secondLocalOffsetPx + container.clientHeight);
      expect(topSpacerPx + mountedHeightPx).toBeGreaterThan(secondLocalOffsetPx);
      expect(secondParagraphReads).toBeLessThanOrEqual(160);
      expect(selectedStarts.size).toBeLessThanOrEqual(3);
      expect(visibleAnchor?.getBoundingClientRect().top).toBeCloseTo(-40, 0);
      countMeasurementReads = true;
      act(() => root.render(renderAt(globalScrollOffsetPx)));
      countMeasurementReads = false;
      expect(secondParagraphReads).toBe(160);
      expect(visibleAnchor?.getBoundingClientRect().top).toBeCloseTo(-40, 0);

      for (const [deltaPx, expectedTopPx] of [
        [10, -50],
        [20, -60],
        [30, -70],
      ] as const) {
        countMeasurementReads = true;
        secondLocalOffsetPx = 8_000 + deltaPx;
        globalScrollOffsetPx = firstParagraphHeightPx + secondLocalOffsetPx;
        container.scrollTop = globalScrollOffsetPx;
        act(() => root.render(renderAt(globalScrollOffsetPx)));
        countMeasurementReads = false;
        const currentAnchor = container.querySelector<HTMLElement>(
          `[data-transcript-line-key="${turnKey(41, 615)}"]`
        );
        expect(currentAnchor?.getBoundingClientRect().top).toBeCloseTo(expectedTopPx, 0);
        expect(secondParagraphReads).toBe(160);
        expect(container.querySelectorAll('[data-transcript-line-key]').length).toBeLessThanOrEqual(
          320
        );
        const currentSecondWrapper = Array.from(
          container.querySelectorAll<HTMLElement>('[data-transcript-paragraph-window]')
        )[1];
        const currentTopSpacerPx = Number.parseFloat(
          currentSecondWrapper?.querySelector<HTMLElement>(
            '[data-testid="transcript-paragraph-line-top-spacer"]'
          )?.style.height ?? '0'
        );
        const currentMountedHeightPx = Array.from(
          currentSecondWrapper?.querySelectorAll<HTMLElement>('[data-transcript-line-key]') ?? []
        ).reduce((sum, line) => sum + line.getBoundingClientRect().height, 0);
        expect(currentTopSpacerPx).toBeLessThan(secondLocalOffsetPx + container.clientHeight);
        expect(currentTopSpacerPx + currentMountedHeightPx).toBeGreaterThan(secondLocalOffsetPx);
      }
      secondLocalOffsetPx = 8_000;
      globalScrollOffsetPx = firstParagraphHeightPx + secondLocalOffsetPx;
      countMeasurementReads = true;
      container.scrollTop = globalScrollOffsetPx;
      act(() => root.render(renderAt(globalScrollOffsetPx)));
      countMeasurementReads = false;
      expect(
        container
          .querySelector<HTMLElement>(`[data-transcript-line-key="${turnKey(41, 615)}"]`)
          ?.getBoundingClientRect().top
      ).toBeCloseTo(-40, 0);
      expect(secondParagraphReads).toBe(160);
      expect(selectedStarts.size).toBeLessThanOrEqual(3);

      const sameCoordinateAnchor = container.querySelector<HTMLElement>(
        `[data-transcript-line-key="${turnKey(41, 615)}"]`
      );
      const sameCoordinateCorrection = sameCoordinateAnchor?.querySelector<HTMLElement>(
        '[data-transcript-line-correction]'
      );
      expect(sameCoordinateCorrection).not.toBeNull();
      act(() => sameCoordinateCorrection?.focus());
      const fallbackFocus = vi.spyOn(container, 'focus');
      const readsBeforeWidthRevision = secondParagraphReads;
      countMeasurementReads = true;
      act(() => root.render(renderAt(globalScrollOffsetPx, 1)));
      countMeasurementReads = false;
      const widthRevisionAnchor = container.querySelector<HTMLElement>(
        `[data-transcript-line-key="${turnKey(41, 615)}"]`
      );
      const widthRevisionCorrection = widthRevisionAnchor?.querySelector<HTMLElement>(
        '[data-transcript-line-correction]'
      );
      expect(widthRevisionAnchor).toBe(sameCoordinateAnchor);
      expect(widthRevisionCorrection).toBe(sameCoordinateCorrection);
      expect(document.activeElement).toBe(sameCoordinateCorrection);
      expect(widthRevisionAnchor?.getBoundingClientRect().top).toBeCloseTo(-40, 0);
      expect(secondParagraphReads - readsBeforeWidthRevision).toBe(160);
      expect(fallbackFocus).not.toHaveBeenCalled();

      const sameCoordinateSeek = widthRevisionAnchor?.querySelector<HTMLElement>(
        '.lumen-transcript-time--clickable'
      );
      expect(sameCoordinateSeek).not.toBeNull();
      act(() => sameCoordinateSeek?.focus());
      const readsBeforeZoomRevision = secondParagraphReads;
      countMeasurementReads = true;
      act(() => root.render(renderAt(globalScrollOffsetPx, 2)));
      countMeasurementReads = false;
      const zoomRevisionAnchor = container.querySelector<HTMLElement>(
        `[data-transcript-line-key="${turnKey(41, 615)}"]`
      );
      const zoomRevisionSeek = zoomRevisionAnchor?.querySelector<HTMLElement>(
        '.lumen-transcript-time--clickable'
      );
      expect(zoomRevisionAnchor).toBe(widthRevisionAnchor);
      expect(zoomRevisionSeek).toBe(sameCoordinateSeek);
      expect(document.activeElement).toBe(sameCoordinateSeek);
      expect(zoomRevisionAnchor?.getBoundingClientRect().top).toBeCloseTo(-40, 0);
      expect(secondParagraphReads - readsBeforeZoomRevision).toBe(160);
      expect(fallbackFocus).not.toHaveBeenCalled();

      const readsBeforeResize = secondParagraphReads;
      secondLocalOffsetPx = 4_000;
      countMeasurementReads = true;
      act(() => root.render(renderAt(globalScrollOffsetPx, 3)));
      countMeasurementReads = false;
      expect(secondParagraphReads - readsBeforeResize).toBe(160);
      const resizedSecondWrapper = Array.from(
        container.querySelectorAll<HTMLElement>('[data-transcript-paragraph-window]')
      )[1];
      const resizedTopSpacerPx = Number.parseFloat(
        resizedSecondWrapper?.querySelector<HTMLElement>(
          '[data-testid="transcript-paragraph-line-top-spacer"]'
        )?.style.height ?? '0'
      );
      const resizedMountedHeightPx = Array.from(
        resizedSecondWrapper?.querySelectorAll<HTMLElement>('[data-transcript-line-key]') ?? []
      ).reduce((sum, line) => sum + line.getBoundingClientRect().height, 0);
      expect(resizedSecondWrapper?.dataset.transcriptParagraphWindowStart).toBe('45');
      expect(resizedTopSpacerPx).toBeLessThan(secondLocalOffsetPx + container.clientHeight);
      expect(resizedTopSpacerPx + resizedMountedHeightPx).toBeGreaterThan(secondLocalOffsetPx);
      expect(
        container.querySelector(`[data-transcript-line-key="${turnKey(41, 615)}"]`)
      ).toBeNull();
      expect(fallbackFocus).toHaveBeenCalledTimes(1);
      expect(document.activeElement).toBe(container);
      expect(container.getAttribute('tabindex')).toBe('-1');
      expect(container.getAttribute('role')).toBe('region');
      expect(container.getAttribute('aria-label')).toMatch(/transcript/i);
      fallbackFocus.mockRestore();
    } finally {
      HTMLElement.prototype.getBoundingClientRect = getBoundingClientRect;
    }
  });

  it('bounds stable wrapper ref callbacks to the current outer paragraph window', () => {
    const ownerCount = 10_000;
    const oversizedLineCount = 161;
    const sentences: Sentence[] = [];
    for (let ownerIndex = 0; ownerIndex < ownerCount; ownerIndex++) {
      const lineCount = ownerIndex < 3 ? oversizedLineCount : 1;
      for (let lineIndex = 0; lineIndex < lineCount; lineIndex++) {
        const sourceIndex = sentences.length;
        const startMs = 1_000 + sourceIndex * 1_000;
        sentences.push({
          id: turnKey(49, sourceIndex),
          turnKey: turnKey(49, sourceIndex),
          speakerId: `outer-owner-${ownerIndex}`,
          startMs,
          endMs: startMs + 900,
          text: `Outer owner line ${sourceIndex}`,
          speakerUpdatedAt: null,
          speakerUpdateReason: null,
          isComplete: true,
        });
      }
    }
    const projectedParagraphs = projectTranscriptParagraphs(sentences);
    expect(projectedParagraphs).toHaveLength(ownerCount);
    let numericParagraphReads = 0;
    const paragraphs = new Proxy(projectedParagraphs, {
      get(target, property, receiver) {
        if (typeof property === 'string' && /^\d+$/.test(property)) numericParagraphReads++;
        return Reflect.get(target, property, receiver);
      },
    });

    const nativeMapSet = Map.prototype.set;
    const callbackMaps = new Set<Map<unknown, unknown>>();
    const mapSet = vi.spyOn(Map.prototype, 'set').mockImplementation(function setMapEntry(
      this: Map<unknown, unknown>,
      key: unknown,
      value: unknown
    ) {
      const result = nativeMapSet.call(this, key, value);
      if (typeof key === 'string' && key.includes('\u0000') && typeof value === 'function') {
        callbackMaps.add(this);
      }
      return result;
    });
    const renderWindow = (paragraphIndex: number) => (
      <LiveTranscriptFinalsBlock
        meetingId="surface-meeting"
        paragraphs={paragraphs}
        shouldVirtualize
        virtualWindow={{
          firstIndex: paragraphIndex,
          endIndex: paragraphIndex + 1,
          topSpacerPx: 0,
          bottomSpacerPx: 0,
        }}
        getLineProps={(line) => ({
          sentence: line.sentence,
          speakerName: 'Outer owner',
          color: speakerColor(line.sentence.speakerId, []),
          displayMs: line.sentence.startMs,
          formatTime: String,
          isLatest: false,
          isSpeakingNow: false,
        })}
        scrollOffsetPx={0}
      />
    );

    try {
      act(() => root.render(renderWindow(0)));
      const callbackMap = Array.from(callbackMaps).find((candidate) => candidate.size === 1);
      expect(callbackMap).toBeDefined();
      const initialCallback = Array.from(callbackMap?.values() ?? [])[0];
      numericParagraphReads = 0;
      act(() => root.render(renderWindow(0)));
      expect(numericParagraphReads).toBeLessThanOrEqual(15);
      expect(callbackMap?.size).toBe(1);
      expect(Array.from(callbackMap?.values() ?? [])[0]).toBe(initialCallback);
      expect(container.querySelectorAll('article')).toHaveLength(1);
      expect(container.querySelectorAll('[data-transcript-line-key]').length).toBeLessThanOrEqual(
        160
      );

      for (let paragraphIndex = 1; paragraphIndex < 3; paragraphIndex++) {
        numericParagraphReads = 0;
        act(() => root.render(renderWindow(paragraphIndex)));
        expect(numericParagraphReads).toBeLessThanOrEqual(15);
        expect(callbackMap?.size).toBeLessThanOrEqual(1);
        expect(container.querySelectorAll('[data-transcript-paragraph-window]')).toHaveLength(1);
        expect(container.querySelectorAll('article')).toHaveLength(1);
        expect(container.querySelectorAll('[data-transcript-line-key]').length).toBeLessThanOrEqual(
          160
        );
      }

      act(() => root.render(null));
      expect(callbackMap?.size).toBe(0);
    } finally {
      mapSet.mockRestore();
    }
  });

  it('does not retain adaptive scope state from abandoned concurrent windows', () => {
    const ownerCount = 102;
    const linesPerOwner = 161;
    const sentences = Array.from({ length: ownerCount * linesPerOwner }, (_, index): Sentence => {
      const startMs = 1_000 + index * 1_000;
      return {
        id: turnKey(51, index),
        turnKey: turnKey(51, index),
        speakerId: `concurrent-owner-${Math.floor(index / linesPerOwner)}`,
        startMs,
        endMs: startMs + 900,
        text: `Concurrent owner line ${index}`,
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      };
    });
    const paragraphs = projectTranscriptParagraphs(sentences);
    expect(paragraphs).toHaveLength(ownerCount);

    const nativeMapSet = Map.prototype.set;
    const geometryMaps = new Set<Map<unknown, unknown>>();
    const localOffsetMaps = new Set<Map<unknown, unknown>>();
    const anchorMaps = new Set<Map<unknown, unknown>>();
    const wrapperMaps = new Set<Map<unknown, unknown>>();
    const callbackMaps = new Set<Map<unknown, unknown>>();
    const mapSet = vi.spyOn(Map.prototype, 'set').mockImplementation(function setMapEntry(
      this: Map<unknown, unknown>,
      key: unknown,
      value: unknown
    ) {
      const result = nativeMapSet.call(this, key, value);
      if (typeof key !== 'string' || !key.includes('\u0000')) return result;
      if (typeof value === 'function') {
        callbackMaps.add(this);
        return result;
      }
      if (value instanceof HTMLElement) {
        wrapperMaps.add(this);
        return result;
      }
      if (!value || typeof value !== 'object') return result;
      if ('index' in value) geometryMaps.add(this);
      if ('paragraphOffsetPx' in value) localOffsetMaps.add(this);
      if ('targetLineIndex' in value && 'targetViewportOffsetPx' in value) anchorMaps.add(this);
      return result;
    });
    let shouldSuspend = false;
    const unresolved = new Promise<never>(() => undefined);
    const SuspendAfterFinals = () => {
      if (shouldSuspend) throw unresolved;
      return null;
    };
    const renderWindow = (paragraphIndex: number) => (
      <Suspense fallback={null}>
        <LiveTranscriptFinalsBlock
          meetingId="surface-meeting"
          paragraphs={paragraphs}
          shouldVirtualize
          virtualWindow={{
            firstIndex: paragraphIndex,
            endIndex: paragraphIndex + 1,
            topSpacerPx: 0,
            bottomSpacerPx: 0,
          }}
          getLineProps={(line) => ({
            sentence: line.sentence,
            speakerName: 'Concurrent owner',
            color: speakerColor(line.sentence.speakerId, []),
            displayMs: line.sentence.startMs,
            formatTime: String,
            isLatest: false,
            isSpeakingNow: false,
          })}
          scrollOffsetPx={0}
        />
        <SuspendAfterFinals />
      </Suspense>
    );

    try {
      act(() => root.render(renderWindow(0)));
      const geometryMap = Array.from(geometryMaps)[0];
      const localOffsetMap = Array.from(localOffsetMaps)[0];
      const anchorMap = Array.from(anchorMaps)[0];
      const wrapperMap = Array.from(wrapperMaps)[0];
      const callbackMap = Array.from(callbackMaps)[0];
      expect(geometryMap?.size).toBe(1);
      expect(anchorMap?.size).toBe(1);
      expect(wrapperMap?.size).toBe(1);
      expect(callbackMap?.size).toBe(1);

      for (let paragraphIndex = 1; paragraphIndex <= 100; paragraphIndex++) {
        shouldSuspend = true;
        act(() => {
          startTransition(() => root.render(renderWindow(paragraphIndex)));
        });
      }

      shouldSuspend = false;
      act(() => root.render(renderWindow(101)));
      expect(container.querySelectorAll('[data-transcript-paragraph-window]')).toHaveLength(1);
      expect(container.querySelectorAll('article')).toHaveLength(1);
      expect(container.querySelectorAll('[data-transcript-line-key]').length).toBeLessThanOrEqual(
        160
      );
      expect(geometryMap?.size ?? 0).toBeLessThanOrEqual(1);
      expect(localOffsetMap?.size ?? 0).toBeLessThanOrEqual(1);
      expect(anchorMap?.size ?? 0).toBeLessThanOrEqual(1);
      expect(wrapperMap?.size ?? 0).toBeLessThanOrEqual(1);
      expect(callbackMap?.size ?? 0).toBeLessThanOrEqual(1);

      act(() => root.render(null));
      expect(geometryMap?.size ?? 0).toBe(0);
      expect(localOffsetMap?.size ?? 0).toBe(0);
      expect(anchorMap?.size ?? 0).toBe(0);
      expect(wrapperMap?.size ?? 0).toBe(0);
      expect(callbackMap?.size ?? 0).toBe(0);
    } finally {
      mapSet.mockRestore();
    }
  }, 30_000);

  it('keeps one 10,000-line owner as one semantic article with bounded mounted controls', () => {
    const sentences = Array.from({ length: 10_000 }, (_, index): Sentence => {
      const startMs = 1_000 + index * 1_000;
      return {
        id: turnKey(40, index),
        turnKey: turnKey(40, index),
        speakerId: index % 2 === 0 ? 'cluster-a' : 'cluster-b',
        startMs,
        endMs: startMs + 900,
        text: `Bounded canonical line ${index}`,
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      };
    });
    const active = requiredSentence(sentences, 9_000);
    const onSeek = vi.fn();
    state.sentences = sentences;
    act(() =>
      root.render(
        <LiveTranscript
          meetingId="surface-meeting"
          activeMs={active.startMs}
          onSeek={onSeek}
          layout="column-fill"
          compactChrome
          enableLineSpeakerCorrection
        />
      )
    );

    const articles = container.querySelectorAll('article');
    const mountedLines = container.querySelectorAll('[data-transcript-line-key]');
    const activeLine = container.querySelector(`[data-transcript-line-key="${active.turnKey}"]`);
    const article = articles.item(0);
    const header = article.querySelector('header');
    const correction = activeLine?.querySelector<HTMLElement>('[data-transcript-line-correction]');
    expect(articles).toHaveLength(1);
    expect(container.querySelectorAll('article > p')).toHaveLength(1);
    expect(container.querySelectorAll('article > header')).toHaveLength(1);
    expect(mountedLines.length).toBeLessThanOrEqual(160);
    expect(activeLine).not.toBeNull();
    expect(correction).not.toBeNull();
    const seek = activeLine?.querySelector<HTMLButtonElement>('.lumen-transcript-time--clickable');
    act(() => seek?.click());
    expect(onSeek).toHaveBeenCalledWith(active.startMs);

    act(() => correction?.focus());
    const nextActive = requiredSentence(sentences, 9_050);
    act(() =>
      root.render(
        <LiveTranscript
          meetingId="surface-meeting"
          activeMs={nextActive.startMs}
          onSeek={onSeek}
          layout="column-fill"
          compactChrome
          enableLineSpeakerCorrection
        />
      )
    );
    expect(container.querySelectorAll('article')).toHaveLength(1);
    expect(container.querySelector('article')).toBe(article);
    expect(container.querySelector('article > header')).toBe(header);
    expect(
      container.querySelector(`[data-transcript-line-key="${nextActive.turnKey}"]`)
    ).not.toBeNull();
    expect(container.querySelectorAll('[data-transcript-line-key]').length).toBeLessThanOrEqual(
      160
    );
    expect(document.activeElement).toBe(correction);
  }, 15_000);
});

describe('the main window keeps following the newest line (LUM-0294)', () => {
  const CLIENT_HEIGHT = 320;
  let container: HTMLDivElement;
  let root: Root;
  let clockMs: number;
  let scrollHeight: number;

  function liveLines(count: number): Sentence[] {
    return Array.from({ length: count }, (_, index) => {
      const startMs = 1_000 + index * 1_000;
      return {
        id: turnKey(36, index),
        turnKey: turnKey(36, index),
        speakerId: index % 2 === 0 ? 'cluster-a' : 'cluster-c',
        startMs,
        endMs: startMs + 900,
        text: `Following live line ${index}.`,
        speakerUpdatedAt: 100 + index,
        speakerUpdateReason: 'local_row_attribution',
        isComplete: true,
      };
    });
  }

  function renderHome(lines: number): HTMLDivElement {
    state.sentences = liveLines(lines);
    act(() => root.render(surfaceElement('home')));
    const scroller = container.querySelector<HTMLDivElement>('.lumen-live-transcript-scroll');
    if (!scroller) throw new Error('home live scroller missing');
    return scroller;
  }

  function scrollTo(scroller: HTMLDivElement, top: number): void {
    clockMs += 1_000;
    scroller.scrollTop = top;
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });
  }

  beforeEach(() => {
    state.sentences = [];
    state.partial = null;
    state.partialSubscribers.length = 0;
    state.speakerRevision = 0;
    clockMs = 1_000;
    scrollHeight = 2_000;
    vi.spyOn(Date, 'now').mockImplementation(() => clockMs);
    vi.spyOn(globalThis, 'requestAnimationFrame').mockImplementation((callback) => {
      callback(clockMs);
      return 1;
    });
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    container.remove();
    vi.restoreAllMocks();
  });

  it('keeps following when a committed caption shrinks and regrows the list', async () => {
    const scroller = renderHome(30);
    Object.defineProperties(scroller, {
      clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
      scrollHeight: { configurable: true, get: () => scrollHeight },
    });
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT);
    expect(container.textContent).not.toContain('New captions below');

    // A caption commits (the list changes), WebKit clamps the view 106 px up,
    // and the scroll event arrives with nobody touching anything.
    state.sentences = liveLines(31);
    act(() => root.render(surfaceElement('home')));
    await new Promise((resolve) => setTimeout(resolve, 0));
    scrollHeight = 2_024;
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT - 106);

    expect(container.textContent).not.toContain('New captions below');
    expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
  });

  it('keeps a short upward trackpad scroll instead of pulling the reader back', () => {
    const scroller = renderHome(30);
    Object.defineProperties(scroller, {
      clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
      scrollHeight: { configurable: true, get: () => scrollHeight },
    });
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT);
    // 40 px up: past the 24 px wheel rule, short of the old 96 px one. The
    // wheel and the scroll it causes land before React re-renders, as they do
    // on a trackpad, so nothing may read a follow state the wheel left stale.
    clockMs += 1_000;
    scroller.scrollTop = scrollHeight - CLIENT_HEIGHT - 40;
    act(() => {
      scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -40, bubbles: true }));
      scroller.dispatchEvent(new Event('scroll'));
    });

    expect(container.textContent).toContain('New captions below');
    expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT - 40);

    // Well after the reader's input, the next caption lands and shifts the
    // list: the reader who left the tail is not pulled back to it.
    const readerPosition = scroller.scrollTop;
    state.sentences = liveLines(31);
    act(() => root.render(surfaceElement('home')));
    scrollHeight = 2_060;
    clockMs += 2_000;
    vi.spyOn(performance, 'now').mockImplementation(() => clockMs + 1_000_000);
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });
    expect(scroller.scrollTop).toBe(readerPosition);
    expect(container.textContent).toContain('New captions below');
  });

  it('leaves a saved transcript on its old 8/96 px rule', () => {
    state.sentences = liveLines(30);
    act(() => root.render(surfaceElement('saved')));
    const scroller = container.querySelector<HTMLDivElement>('[class*="overflow-y-auto"]');
    if (!scroller) throw new Error('saved scroller missing');
    Object.defineProperties(scroller, {
      clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
      scrollHeight: { configurable: true, get: () => scrollHeight },
    });
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT);
    expect(container.textContent).not.toContain('Jump to bottom');
    // One arrow key up: 40 px. A saved transcript does not move under the
    // reader, and "Jump to bottom" has always waited for 96 px here.
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT - 40);
    expect(container.textContent).not.toContain('Jump to bottom');
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT - 120);
    expect(container.textContent).toContain('Jump to bottom');
  });

  it('offers no "Jump to bottom" in a saved transcript before the reader has been at its end', () => {
    // LUM-0302: a saved transcript opens at its first line, where the pill only covered text.
    state.sentences = liveLines(30);
    act(() => root.render(surfaceElement('saved')));
    const scroller = container.querySelector<HTMLDivElement>('[class*="overflow-y-auto"]');
    if (!scroller) throw new Error('saved scroller missing');
    Object.defineProperties(scroller, {
      clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
      scrollHeight: { configurable: true, get: () => scrollHeight },
    });
    expect(container.textContent).not.toContain('Jump to bottom');
    scrollTo(scroller, 400);
    expect(container.textContent).not.toContain('Jump to bottom');
    // Once the reader has been at the end, scrolling away offers the way back.
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT);
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT - 120);
    expect(container.textContent).toContain('Jump to bottom');
  });

  it('offers "New captions below" in a live transcript opened at a citation', () => {
    // LUM-0302 review: a live list opened from a deep link (an AI Assistant
    // citation) starts away from its end while captions keep arriving below.
    const lines = liveLines(30);
    state.sentences = lines;
    act(() =>
      root.render(
        <LiveTranscript
          meetingId="surface-meeting"
          isActive
          isFollowingLiveRecording
          activeMs={lines[3]?.startMs ?? 0}
          layout="column-fill"
          compactChrome
          enableLineSpeakerCorrection
        />
      )
    );
    expect(container.textContent).toContain('New captions below');
  });

  it('brings the newest line back after a list change no caption announces', async () => {
    const scroller = renderHome(30);
    Object.defineProperties(scroller, {
      clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
      scrollHeight: { configurable: true, get: () => scrollHeight },
    });
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT);
    // A late speaker label adds 35 px; no caption event follows it.
    scrollHeight += 35;
    scroller.appendChild(document.createElement('p'));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
  });

  it('still offers "New captions below" when the reader scrolls up', () => {
    const scroller = renderHome(30);
    Object.defineProperties(scroller, {
      clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
      scrollHeight: { configurable: true, get: () => scrollHeight },
    });
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT);
    scroller.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageUp', bubbles: true }));
    scrollTo(scroller, 400);

    expect(container.textContent).toContain('New captions below');
    expect(scroller.scrollTop).toBe(400);
  });

  /** Frames run only when the test says so, to land input between a follow and its write. */
  function queueFrames(): () => void {
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(globalThis, 'requestAnimationFrame').mockImplementation((callback) => {
      frames.push(callback);
      return frames.length;
    });
    return () => {
      for (let i = 0; i < 4; i++) {
        const batch = frames.splice(0);
        act(() => {
          for (const callback of batch) callback(clockMs);
        });
      }
    };
  }

  async function commitCaption(lines: number): Promise<void> {
    state.sentences = liveLines(lines);
    act(() => root.render(surfaceElement('home')));
    await new Promise((resolve) => setTimeout(resolve, 0));
  }

  it('keeps following after the reader scrolls back down to the newest line', async () => {
    const scroller = renderHome(30);
    Object.defineProperties(scroller, {
      clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
      scrollHeight: { configurable: true, get: () => scrollHeight },
    });
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT);
    // At the bottom the reader scrolls down, or a trackpad's momentum carries
    // on after reaching it: nothing moves.
    act(() => {
      scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: 30, bubbles: true }));
    });
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true }));
    // Within that second, the next committed caption's layout move.
    await commitCaption(31);
    scrollHeight = 2_024;
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT - 106);

    expect(container.textContent).not.toContain('New captions below');
    expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
  });

  it('leaves a reader who scrolls up before a queued follow runs where they are', async () => {
    const runFrames = queueFrames();
    const scroller = renderHome(30);
    Object.defineProperties(scroller, {
      clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
      scrollHeight: { configurable: true, get: () => scrollHeight },
    });
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT);
    await commitCaption(31);
    runFrames();
    // The committed caption's layout move queues a follow two frames out…
    scrollHeight = 2_024;
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT - 106);
    // …and before those frames run, the reader presses Page Up.
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageUp', bubbles: true }));
    const readerAt = scrollHeight - CLIENT_HEIGHT - 406;
    scroller.scrollTop = readerAt;
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });
    expect(container.textContent).toContain('New captions below');

    runFrames();
    expect(scroller.scrollTop).toBe(readerAt);
    expect(container.textContent).toContain('New captions below');
  });

  it('forgets a wheel from just before "New captions below" is pressed', async () => {
    const runFrames = queueFrames();
    const scroller = renderHome(30);
    Object.defineProperties(scroller, {
      clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
      scrollHeight: { configurable: true, get: () => scrollHeight },
    });
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT);
    runFrames();
    clockMs += 1_000;
    scroller.scrollTop = scrollHeight - CLIENT_HEIGHT - 400;
    act(() => {
      scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -300, bubbles: true }));
      scroller.dispatchEvent(new Event('scroll'));
    });
    runFrames();
    const pill = Array.from(container.querySelectorAll('button')).find((button) =>
      button.textContent?.includes('New captions below')
    );
    if (!pill) throw new Error('"New captions below" missing');

    // Within the same second the reader presses the pill, and the jump lands.
    act(() => pill.click());
    for (let i = 0; i < 4; i++) {
      runFrames();
      act(() => {
        scroller.dispatchEvent(new Event('scroll'));
      });
    }
    // 200 ms later the next caption's layout move lands.
    clockMs += 200;
    await commitCaption(31);
    scrollHeight = 2_024;
    scroller.scrollTop = scrollHeight - CLIENT_HEIGHT - 106;
    act(() => {
      scroller.dispatchEvent(new Event('scroll'));
    });
    runFrames();

    expect(container.textContent).not.toContain('New captions below');
    expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
  });

  it('shows "Jump to bottom" in a saved transcript once an upward wheel is 24 px up', () => {
    state.sentences = liveLines(30);
    act(() => root.render(surfaceElement('saved')));
    const scroller = container.querySelector<HTMLDivElement>('[class*="overflow-y-auto"]');
    if (!scroller) throw new Error('saved scroller missing');
    Object.defineProperties(scroller, {
      clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
      scrollHeight: { configurable: true, get: () => scrollHeight },
    });
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT);
    // The first notch is read at the bottom, and its 40 px scroll stays under
    // the saved view's 96 px rule…
    act(() => {
      scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -40, bubbles: true }));
    });
    scrollTo(scroller, scrollHeight - CLIENT_HEIGHT - 40);
    expect(container.textContent).not.toContain('Jump to bottom');
    // …the next notch finds the view 40 px up.
    act(() => {
      scroller.dispatchEvent(new WheelEvent('wheel', { deltaY: -40, bubbles: true }));
    });
    expect(container.textContent).toContain('Jump to bottom');
  });
});

describe('lines still waiting for a speaker (LUM-0294)', () => {
  let container: HTMLDivElement;
  let root: Root;

  function waitingLine(index: number, text: string): Sentence {
    const startMs = 5_000 + index * 700;
    const id = turnKey(37, index);
    return {
      id,
      turnKey: id,
      speakerId: null,
      startMs,
      endMs: startMs + 600,
      text,
      speakerUpdatedAt: null,
      speakerUpdateReason: null,
      isComplete: /[.!?]$/.test(text),
      ownershipSpans: [
        {
          id: `${id}-source`,
          segmentIds: [`${id}-source`],
          turnKey: id,
          speakerId: null,
          startMs,
          endMs: startMs + 600,
          text,
        },
      ],
    };
  }

  const named: Sentence = {
    id: turnKey(37, 90),
    turnKey: turnKey(37, 90),
    speakerId: 'cluster-a',
    startMs: 1_000,
    endMs: 4_000,
    text: 'That works for the smaller order.',
    speakerUpdatedAt: 100,
    speakerUpdateReason: 'local_row_attribution',
    isComplete: true,
  };
  const waiting = [
    waitingLine(1, 'We need to arrange the'),
    waitingLine(2, 'delivery before the end'),
    waitingLine(3, 'of the week.'),
  ];

  beforeEach(() => {
    state.sentences = [named, ...waiting];
    state.partial = null;
    state.partialSubscribers.length = 0;
    state.speakerRevision = 0;
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    container.remove();
  });

  for (const surface of ['home', 'overlay', 'pulse'] as const) {
    it(`${surface} prints one heading and no chip row over consecutive waiting lines`, () => {
      act(() => root.render(surfaceElement(surface)));
      const articles = container.querySelectorAll('article');
      expect(articles).toHaveLength(2);
      const waitingArticle = articles[1];
      expect(waitingArticle?.querySelector('header')?.textContent).toContain('Unknown speaker');
      expect(waitingArticle?.querySelectorAll('header')).toHaveLength(1);
      for (const line of waiting) expect(waitingArticle?.textContent).toContain(line.text);
      expect(container.querySelector('[aria-label="Speakers in this caption"]')).toBeNull();
      // The fragments of one unfinished sentence read as one line; the newest
      // fragment is the live tail and keeps its own.
      const lines = Array.from(
        waitingArticle?.querySelectorAll('.lumen-transcript-paragraph-line-text') ?? []
      );
      expect(lines).toHaveLength(2);
      expect(lines[0]?.textContent).toContain(waiting[0]?.text);
      expect(lines[0]?.textContent).toContain(waiting[1]?.text);
    });
  }

  it('never offers to give a waiting group one speaker in one click', () => {
    // `home` wires speaker correction, as the live session page does.
    act(() => root.render(surfaceElement('home')));
    const waitingArticle = container.querySelectorAll('article')[1];
    expect(waitingArticle?.querySelector('header button')).toBeNull();
    expect(container.querySelector('[title^="Change speaker for these"]')).toBeNull();
    expect(container.textContent).not.toMatch(/Change speaker for all \d+ lines/);
  });

  it('lets each line of a joined waiting row be corrected, with or without ownership spans', () => {
    for (const lines of [waiting, waiting.map(({ ownershipSpans: _spans, ...line }) => line)]) {
      state.sentences = [named, ...lines];
      act(() => root.render(surfaceElement('home')));
      const waitingArticle = container.querySelectorAll('article')[1];
      const correctPart = waitingArticle?.querySelector<HTMLButtonElement>(
        'button[aria-label="Correct part of this turn"]'
      );
      if (!correctPart) throw new Error('the joined row offers no "Correct a part"');
      act(() => correctPart.click());
      const slices = Array.from(
        waitingArticle?.querySelectorAll('[aria-label="Speakers in this caption"] button') ?? []
      ).map((slice) => slice.getAttribute('title'));
      expect(slices).toEqual([waiting[0]?.text, waiting[1]?.text]);
      act(() => root.unmount());
      root = createRoot(container);
    }
  });

  it('a saved transcript keeps one heading per waiting line, as before', () => {
    act(() => root.render(surfaceElement('saved')));
    expect(container.querySelectorAll('article')).toHaveLength(1 + waiting.length);
  });
});

describe("a brief unnamed reply between one speaker's lines (LUM-0307)", () => {
  let container: HTMLDivElement;
  let root: Root;

  const asks: Sentence = {
    id: turnKey(41, 1),
    turnKey: turnKey(41, 1),
    speakerId: 'cluster-a',
    startMs: 1_000,
    endMs: 4_000,
    text: 'Can we ship the smaller order first?',
    speakerUpdatedAt: 100,
    speakerUpdateReason: 'local_row_attribution',
    isComplete: true,
  };
  // The engine looked at the reply and gave it nobody: settled, not waiting.
  const reply: Sentence = {
    id: turnKey(41, 2),
    turnKey: turnKey(41, 2),
    speakerId: null,
    startMs: 4_100,
    endMs: 4_300,
    text: 'Yes.',
    speakerUpdatedAt: 110,
    speakerUpdateReason: 'local_row_relabel',
    isComplete: true,
  };
  const resumes: Sentence = {
    id: turnKey(41, 3),
    turnKey: turnKey(41, 3),
    speakerId: 'cluster-a',
    startMs: 4_500,
    endMs: 7_000,
    text: 'Then the rest can follow next week.',
    speakerUpdatedAt: 120,
    speakerUpdateReason: 'local_row_attribution',
    isComplete: true,
    continuesSpeaker: true,
  };

  beforeEach(() => {
    state.sentences = [asks, reply, resumes];
    state.partial = null;
    state.partialSubscribers.length = 0;
    state.speakerRevision = 0;
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    container.remove();
  });

  for (const surface of ['home', 'overlay', 'pulse', 'saved'] as const) {
    it(`${surface} shows the reply as a quiet row and names the newest line at once`, () => {
      act(() => root.render(surfaceElement(surface)));
      const articles = Array.from(container.querySelectorAll('article'));
      expect(articles).toHaveLength(3);
      expect(articles[1]?.classList.contains('lumen-transcript-paragraph-row--brief-reply')).toBe(
        true
      );
      // The speaker who talks again is named on the newest line itself, not only
      // once another line arrives (a heading that pops in later moves the page).
      const resumedHeader = articles[2]?.querySelector('header');
      expect(resumedHeader?.textContent ?? '').not.toContain('continued');
      expect(resumedHeader?.classList.contains('sr-only')).toBe(false);
    });
  }
});

describe('live panes keep a growing line in view (LUM-0294)', () => {
  const CLIENT_HEIGHT = 320;
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    state.sentences = [];
    state.partial = null;
    state.partialSubscribers.length = 0;
    state.speakerRevision = 0;
    vi.spyOn(Date, 'now').mockImplementation(() => 50_000);
    vi.spyOn(globalThis, 'requestAnimationFrame').mockImplementation((callback) => {
      callback(0);
      return 1;
    });
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    container.remove();
    vi.restoreAllMocks();
  });

  for (const surface of ['home', 'overlay', 'pulse'] as const) {
    it(`${surface} follows a line that wraps while its words arrive`, () => {
      const finals = scheduleSentences(requiredSchedule(0), 0);
      const partialBase = requiredSentence(finals, 1);
      state.sentences = finals.slice(0, 1);
      state.partial = {
        id: 'partial:growing',
        meeting_id: 'surface-meeting',
        text: 'Word-timed',
        language: 'en',
        speaker_id: 'cluster-a',
        turn_key: partialBase.turnKey,
        start_ms: partialBase.startMs,
        end_ms: partialBase.startMs + 400,
      };
      const scrollRef = { current: surface === 'home' ? null : container };
      act(() =>
        root.render(
          surfaceElement(surface, { scrollRef, atBottomRef: { current: true }, followTail: true })
        )
      );
      const scroller =
        surface === 'home'
          ? container.querySelector<HTMLDivElement>('.lumen-live-transcript-scroll')
          : container;
      if (!scroller) throw new Error('live pane requires a scroller');
      let scrollHeight = 800;
      Object.defineProperties(scroller, {
        clientHeight: { configurable: true, get: () => CLIENT_HEIGHT },
        scrollHeight: { configurable: true, get: () => scrollHeight },
      });
      scroller.scrollTop = scrollHeight - CLIENT_HEIGHT;
      const subscriber = state.partialSubscribers.at(-1);
      expect(subscriber).toBeTypeOf('function');

      // The line wraps: the list is 60 px taller and nothing else changed.
      scrollHeight = 860;
      act(() => subscriber?.('Word-timed hypothesis keeps growing onto a second line'));

      expect(scroller.scrollTop).toBe(scrollHeight - CLIENT_HEIGHT);
    });
  }
});
