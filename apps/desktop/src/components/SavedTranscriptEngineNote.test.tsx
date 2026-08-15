// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Sentence } from '../lib/transcript.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const state = vi.hoisted(() => ({
  sentences: [] as Sentence[],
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
  useTranscriptPartial: () => null,
  subscribeToPartialText: () => () => undefined,
}));

vi.mock('../hooks/useIncrementalGroupedSentences.js', () => ({
  useIncrementalGroupedSentences: () => state.sentences,
}));

vi.mock('../hooks/useSpeakers.js', () => ({
  useSpeakers: () => ({
    speakers: [
      {
        id: 'cluster-a',
        meeting_id: 'note-meeting',
        label: 'cluster-a',
        name: 'First voice',
        voice_profile_id: null,
        match_source: null,
      },
    ],
    provisionalSpeakerIds: new Set<string>(),
    speakerMap: new Map([['cluster-a', 'First voice']]),
    speakerStatusMap: new Map([['cluster-a', 'auto']]),
    speakerContinuationMap: new Map([['cluster-a', 'cluster:cluster-a']]),
  }),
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

// The empty saved transcript mounts the recovery offer, which talks to Tauri on
// mount. Nothing here is about recovery, so stub it rather than stand up an IPC
// shim just to reach the "no rows" branch.
vi.mock('./SessionRecoveryAction.js', () => ({
  SessionRecoveryAction: () => null,
}));

vi.mock('../hooks/useVoiceTags.js', () => ({
  useVoiceTagResolver: () => () => null,
  voiceTagBudgetForSurface: ({ configuredMaxSpeakers }: { configuredMaxSpeakers?: number }) =>
    configuredMaxSpeakers ?? 0,
}));

const { LiveTranscript } = await import('./LiveTranscript.js');

const NOTE = '[data-testid="saved-transcript-engine-note"]';

function storedRows(): Sentence[] {
  return [
    {
      id: 'row-1',
      turnKey: 'turn-1',
      speakerId: 'cluster-a',
      startMs: 1_000,
      endMs: 1_900,
      text: 'Stored line one.',
      speakerUpdatedAt: null,
      speakerUpdateReason: null,
      isComplete: true,
    },
    {
      id: 'row-2',
      turnKey: 'turn-2',
      speakerId: 'cluster-a',
      startMs: 2_000,
      endMs: 2_900,
      text: 'Stored line two.',
      speakerUpdatedAt: null,
      speakerUpdateReason: null,
      isComplete: true,
    },
  ];
}

describe('LUM-0224 — a saved transcript says which engine it reflects', () => {
  let container: HTMLDivElement;
  let root: Root;

  beforeEach(() => {
    state.sentences = [];
    container = document.createElement('div');
    document.body.appendChild(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    container.remove();
  });

  it('states the limitation on a saved meeting that has stored rows', () => {
    state.sentences = storedRows();
    act(() =>
      root.render(
        <LiveTranscript meetingId="note-meeting" isFollowingLiveRecording={false} compactChrome />
      )
    );

    const note = container.querySelector<HTMLElement>(NOTE);
    expect(note).not.toBeNull();
    const text = note?.textContent ?? '';
    // The fact three rounds of debugging were missing: nothing re-reads the
    // audio, so the attribution is the one the engine made during capture.
    expect(text).toMatch(/does not listen to this recording again/i);
    expect(text).toMatch(/who said each line was decided while it was recorded/i);
    // And the other half, which keeps the sentence honest: the reader's own
    // per-line corrections and speaker names are not frozen.
    expect(text).toMatch(/your own corrections and names still apply/i);
  });

  it('is read before the first transcript line', () => {
    state.sentences = storedRows();
    act(() =>
      root.render(
        <LiveTranscript meetingId="note-meeting" isFollowingLiveRecording={false} compactChrome />
      )
    );

    const note = container.querySelector<HTMLElement>(NOTE);
    const firstLine = container.querySelector<HTMLElement>('[data-transcript-line-key]');
    expect(note).not.toBeNull();
    expect(firstLine).not.toBeNull();
    expect(
      (note as HTMLElement).compareDocumentPosition(firstLine as HTMLElement) &
        Node.DOCUMENT_POSITION_FOLLOWING
    ).toBeTruthy();
  });

  it('appears on the Audio Playback shape too, which replays the same stored rows', () => {
    state.sentences = storedRows();
    // No `compactChrome`: the playback pane keeps the full "Transcript" header.
    // Deliberate — both saved surfaces read the same frozen `speaker_id` and
    // `turn_key`, so restricting the statement to one of them would leave the
    // other lying by omission.
    act(() => root.render(<LiveTranscript meetingId="note-meeting" onSeek={() => undefined} />));

    expect(container.querySelector(NOTE)).not.toBeNull();
  });

  it('never appears while the meeting is recording', () => {
    state.sentences = storedRows();
    act(() =>
      root.render(
        <LiveTranscript meetingId="note-meeting" isFollowingLiveRecording isActive compactChrome />
      )
    );

    expect(container.querySelector(NOTE)).toBeNull();
  });

  it('stays out of the way when there is nothing attributed to explain', () => {
    state.sentences = [];
    act(() =>
      root.render(
        <LiveTranscript meetingId="note-meeting" isFollowingLiveRecording={false} compactChrome />
      )
    );

    expect(container.querySelector(NOTE)).toBeNull();
  });

  it('is a quiet statement: no alert, no focus stop, and outside every live region', () => {
    state.sentences = storedRows();
    act(() =>
      root.render(
        <LiveTranscript meetingId="note-meeting" isFollowingLiveRecording={false} compactChrome />
      )
    );

    const note = container.querySelector<HTMLElement>(NOTE);
    expect(note).not.toBeNull();
    const element = note as HTMLElement;
    expect(element.tagName).toBe('P');
    expect(element.getAttribute('role')).toBeNull();
    expect(element.getAttribute('tabindex')).toBeNull();
    expect(element.getAttribute('aria-live')).toBeNull();
    // A statement inside a live region is re-announced on every transcript
    // update — the nagging failure this must not have.
    expect(element.closest('[aria-live]')).toBeNull();
    expect(element.closest('output')).toBeNull();
    expect(element.closest('[role="alert"]')).toBeNull();
    expect(element.closest('[role="status"]')).toBeNull();
  });

  it('re-renders without duplicating or animating itself', () => {
    state.sentences = storedRows();
    const render = () =>
      act(() =>
        root.render(
          <LiveTranscript meetingId="note-meeting" isFollowingLiveRecording={false} compactChrome />
        )
      );
    render();
    const first = container.querySelector<HTMLElement>(NOTE);
    state.sentences = [
      ...storedRows(),
      {
        id: 'row-3',
        turnKey: 'turn-3',
        speakerId: 'cluster-a',
        startMs: 3_000,
        endMs: 3_900,
        text: 'Stored line three.',
        speakerUpdatedAt: null,
        speakerUpdateReason: null,
        isComplete: true,
      },
    ];
    render();

    expect(container.querySelectorAll(NOTE)).toHaveLength(1);
    expect(container.querySelector(NOTE)).toBe(first);
  });

  it('uses theme tokens rather than a hardcoded colour', () => {
    state.sentences = storedRows();
    act(() =>
      root.render(
        <LiveTranscript meetingId="note-meeting" isFollowingLiveRecording={false} compactChrome />
      )
    );

    const note = container.querySelector<HTMLElement>(NOTE);
    expect(note?.style.color).toBe('var(--lumen-text-secondary)');
  });
});
