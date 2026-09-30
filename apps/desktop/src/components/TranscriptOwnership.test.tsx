// @vitest-environment happy-dom
import { invoke } from '@tauri-apps/api/core';
import { act, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Speaker } from '../hooks/useSpeakers.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { type Sentence, groupIntoSentences, speakerColor } from '../lib/transcript.js';
import { projectTranscriptParagraphs } from '../lib/transcriptParagraphs.js';
import { TranscriptOwnershipControls } from './TranscriptOwnership.js';
import { TranscriptParagraph } from './TranscriptParagraph.js';
import {
  type SpeakerCorrectionAnchor,
  TranscriptSpeakerCorrectionPortal,
} from './TranscriptSpeakerAssignMenu.js';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => []) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const container = document.createElement('div');
document.body.appendChild(container);
let root = createRoot(container);
afterEach(() => {
  act(() => root.unmount());
  root = createRoot(container);
  vi.clearAllMocks();
});
const sentence: Sentence = {
  id: `turn-${'a'.repeat(32)}`,
  turnKey: `turn-${'a'.repeat(32)}`,
  speakerId: 'A',
  startMs: 0,
  endMs: 900,
  text: 'Alpha beta.',
  isComplete: true,
  speakerUpdatedAt: null,
  speakerUpdateReason: null,
  ownershipSpans: [
    {
      id: 'first',
      segmentIds: ['first'],
      turnKey: null,
      speakerId: 'A',
      text: 'Alpha beta.',
      startMs: 0,
      endMs: 900,
    },
  ],
};

describe('caption ownership in shared paragraph renderer', () => {
  it.each([
    { kind: 'gap', owner: 'A', secondStart: 2000, expectedEnd: 1000 },
    { kind: 'touching', owner: 'A', secondStart: 1000, expectedEnd: 3000 },
    { kind: 'single known', owner: 'A', secondStart: null, expectedEnd: 1000 },
    { kind: 'single unknown', owner: null, secondStart: null, expectedEnd: 1000 },
  ])(
    'assigns only the selected $kind owner through the real portal and picker',
    async ({ owner, secondStart, expectedEnd }) => {
      const sourceId = '00000000-0000-0000-0000-000000000001';
      const sourceText = secondStart === null ? 'Alpha' : 'Alpha beta.';
      const first: TranscriptSegment = {
        id: sourceId,
        meeting_id: 'synthetic',
        text: 'Alpha',
        start_ms: 0,
        end_ms: 1000,
        language: 'en',
        speaker_id: owner,
        created_at: 1,
        turn_key: sentence.turnKey ?? null,
        presentation: {
          turn_key: sentence.turnKey as string,
          source_id: sourceId,
          source_order: 1,
          source_bytes: sourceText.length,
          byte_start: 0,
          byte_end: 5,
        },
      };
      const rows = [first];
      if (secondStart !== null) {
        if (!first.presentation) throw new Error('fixture lineage missing');
        rows.push({
          ...first,
          id: 'second',
          text: ' beta.',
          start_ms: secondStart,
          end_ms: 3000,
          presentation: { ...first.presentation, byte_start: 5, byte_end: 11 },
        });
      }
      // Independent overlapping speech must never join this correction.
      rows.push({
        ...first,
        id: 'other-speaker',
        text: 'Interjection.',
        start_ms: secondStart === 2000 ? 1200 : 400,
        end_ms: secondStart === 2000 ? 1800 : 800,
        speaker_id: 'B',
        presentation: null,
        turn_key: `turn-${'b'.repeat(32)}`,
      });
      const projected = groupIntoSentences(rows).find((value) => value.ownershipSpans);
      if (!projected) throw new Error('presentation missing');
      const speakers: Speaker[] = ['A', 'B', 'C'].map((id) => ({
        id,
        meeting_id: 'synthetic',
        label: id,
        name: `Synthetic ${id}`,
        voice_profile_id: null,
      })) as Speaker[];
      function Harness({ value }: { value: Sentence }) {
        const [target, setTarget] = useState<SpeakerCorrectionAnchor | null>(null);
        return (
          <>
            <TranscriptOwnershipControls
              sentence={value}
              formatTime={String}
              correction={{
                openSentenceId: target?.sentenceId ?? null,
                onOpen: (selected, anchorRect, origin = 'line') =>
                  setTarget({
                    sentenceId: selected.id,
                    startMs: selected.startMs,
                    endMs: selected.endMs,
                    currentSpeakerId: selected.speakerId,
                    scope: 'line',
                    origin,
                    lineCount: 1,
                    anchorRect,
                  }),
              }}
            />
            {target && (
              <TranscriptSpeakerCorrectionPortal
                target={target}
                meetingId="synthetic"
                speakers={speakers}
                onClose={() => setTarget(null)}
              />
            )}
          </>
        );
      }
      await act(async () => root.render(<Harness value={projected} />));
      await act(async () =>
        container.querySelector<HTMLButtonElement>('[aria-label^="Correct "]')?.click()
      );
      const option = Array.from(
        document.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')
      ).find((button) => button.textContent?.includes('Synthetic C'));
      expect(option).toBeDefined();
      await act(async () => option?.click());
      const corrections = vi
        .mocked(invoke)
        .mock.calls.filter(([command]) => command === 'speaker_correct_lines');
      expect(corrections).toEqual([
        [
          'speaker_correct_lines',
          {
            meeting_id: 'synthetic',
            meetingId: 'synthetic',
            start_ms: 0,
            startMs: 0,
            end_ms: expectedEnd,
            endMs: expectedEnd,
            target: { kind: 'speaker', speaker_id: 'C' },
            restrict_to_current_owner: true,
            restrictToCurrentOwner: true,
            from_speaker_id: owner,
            fromSpeakerId: owner,
          },
        ],
      ]);
      expect(document.querySelector('[role="menu"]')).toBeNull();
    }
  );

  it.each(['daybreak', 'midnight'])(
    'keeps text and nodes stable with exact slice correction in %s',
    (theme) => {
      document.documentElement.dataset.theme = theme;
      const onOpen = vi.fn();
      const onOpenBlock = vi.fn();
      const render = (value: Sentence) => {
        const paragraph = projectTranscriptParagraphs([value])[0];
        if (!paragraph) throw new Error('paragraph missing');
        act(() =>
          root.render(
            <TranscriptParagraph
              paragraph={paragraph}
              getLineProps={() => ({
                sentence: value,
                speakerName: value.speakerId ? 'Synthetic A' : 'Multiple speakers',
                speakerNameForId: (id) =>
                  id === 'A' ? 'Synthetic A' : id === 'B' ? 'Synthetic B' : 'Unidentified speaker',
                color: speakerColor(null, []),
                displayMs: 0,
                formatTime: (ms) => String(ms),
                isLatest: false,
                isSpeakingNow: false,
                speakerCorrection: { openSentenceId: null, onOpen, onOpenBlock },
              })}
            />
          )
        );
      };
      render(sentence);
      const article = container.querySelector('article');
      const body = container.querySelector('.lumen-transcript-paragraph-line-text');
      expect(body?.textContent).toBe('Alpha beta.');
      render({
        ...sentence,
        speakerId: null,
        speakerUpdatedAt: 2,
        ownershipSpans: [
          {
            id: 'first',
            segmentIds: ['first'],
            turnKey: null,
            speakerId: 'A',
            startMs: 0,
            endMs: 400,
            text: 'Alpha',
          },
          {
            id: 'second',
            segmentIds: ['second'],
            turnKey: null,
            speakerId: null,
            startMs: 400,
            endMs: 900,
            text: ' beta.',
          },
        ],
      });
      expect(container.querySelector('article')).toBe(article);
      expect(container.querySelector('.lumen-transcript-paragraph-line-text')).toBe(body);
      expect(body?.textContent).toBe('Alpha beta.');
      const buttons = Array.from(
        container.querySelectorAll<HTMLButtonElement>('[aria-label^="Correct "]')
      );
      expect(buttons).toHaveLength(2);
      expect(buttons[1]?.getAttribute('aria-label')).toContain('Unidentified speaker');
      act(() => buttons[1]?.click());
      expect(onOpen).toHaveBeenCalledTimes(1);
      expect(onOpen.mock.calls[0]?.[0]).toMatchObject({
        id: 'second',
        speakerId: null,
        startMs: 400,
        endMs: 900,
        text: 'beta.',
      });
      expect(onOpenBlock).not.toHaveBeenCalled();
      expect(container.querySelector('header button')).toBeNull();
      expect(body?.querySelector('[data-speaker-id=""]')?.textContent).toBe(' beta.');
    }
  );
});
