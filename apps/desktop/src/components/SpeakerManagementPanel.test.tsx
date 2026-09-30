// @vitest-environment happy-dom
/**
 * LUM-0023 (owner-commissioned) — rendering-contract tests for the speaker
 * management panel: repair-queue surfacing (unnamed voices bubble to a named
 * section with a listen control), compact-mode suppression, and empty-state.
 * Dispatch behavior lives in SpeakerQuickPicker.interaction.test.tsx.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

vi.mock('../hooks/useVoiceLibrary.js', () => ({
  useVoiceLibraryProfiles: () => [{ id: 'vp1', name: 'Mina' }],
}));
vi.mock('./SpeakerInlineChip.js', () => ({
  SpeakerInlineChip: ({ speaker }: { speaker: { id: string } }) => (
    <span data-testid={`chip-${speaker.id}`} />
  ),
}));
vi.mock('./SpeakerSnippetButton.js', () => ({
  SpeakerSnippetButton: ({ speakerLabel }: { speakerLabel: string }) => (
    <button type="button" data-testid="snippet" aria-label={`Listen: ${speakerLabel}`} />
  ),
}));

import type { Speaker } from '../hooks/useSpeakers.js';
import type { TranscriptSegment } from '../hooks/useTranscript.js';
import { SpeakerManagementPanel } from './SpeakerManagementPanel.js';

function speaker(id: string, over: Partial<Speaker> = {}): Speaker {
  return {
    id,
    meeting_id: 'm1',
    label: id.toUpperCase(),
    name: null,
    voice_profile_id: null,
    ...over,
  } as Speaker;
}

function segment(speakerId: string, startMs: number, endMs: number): TranscriptSegment {
  return {
    id: `seg-${speakerId}-${startMs}`,
    speaker_id: speakerId,
    start_ms: startMs,
    end_ms: endMs,
    text: 'hello there general conversation',
  } as unknown as TranscriptSegment;
}

let host: HTMLDivElement;
let root: Root | null = null;

function render(props: Partial<Parameters<typeof SpeakerManagementPanel>[0]> = {}) {
  root = createRoot(host);
  act(() => {
    root?.render(
      <MemoryRouter>
        <SpeakerManagementPanel
          meetingId="m1"
          speakers={[speaker('s1'), speaker('s2', { name: 'Rahim' })]}
          {...props}
        />
      </MemoryRouter>
    );
  });
}

beforeEach(() => {
  host = document.createElement('div');
  document.body.appendChild(host);
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  host.remove();
  document.body.innerHTML = '';
});

describe('SpeakerManagementPanel', () => {
  it('renders nothing with no speakers', () => {
    render({ speakers: [] });
    expect(document.querySelector('[aria-label="Speakers"]')).toBeNull();
  });

  it('surfaces unnamed voices in the repair queue with a count', () => {
    render();
    expect(document.body.textContent).toContain('1 voice needs a name');
    const review = document.querySelector('[aria-label="Voices needing a name"]');
    expect(review).not.toBeNull();
    // The unnamed speaker appears in the queue; the named one only in the full list.
    expect(review?.querySelector('[data-testid="chip-s1"]')).not.toBeNull();
    expect(review?.querySelector('[data-testid="chip-s2"]')).toBeNull();
  });

  it('pluralizes the repair-queue heading', () => {
    render({ speakers: [speaker('s1'), speaker('s3')] });
    expect(document.body.textContent).toContain('2 voices need a name');
  });

  it('offers a listen control only when segments provide a snippet window', () => {
    render({ segments: [segment('s1', 1_000, 6_000)] });
    expect(document.querySelector('[data-testid="snippet"]')).not.toBeNull();
    act(() => root?.unmount());
    render(); // no segments
    expect(document.querySelector('[data-testid="snippet"]')).toBeNull();
  });

  it('compact mode hides the header and the repair queue', () => {
    render({ compact: true });
    expect(document.querySelector('[aria-label="Voices needing a name"]')).toBeNull();
    expect(document.body.textContent).not.toContain('needs a name');
    // Chips still render for both speakers.
    expect(document.querySelector('[data-testid="chip-s1"]')).not.toBeNull();
    expect(document.querySelector('[data-testid="chip-s2"]')).not.toBeNull();
  });

  it('compact mode keeps every chip on one row that scrolls sideways', () => {
    // LUM-0302: the chips share the transcript's header row, which must keep one height.
    render({ compact: true });
    const rail = document.querySelector('[data-testid="chip-s1"]')?.parentElement;
    expect(rail?.classList.contains('lumen-chip-rail')).toBe(true);
    expect(rail?.classList.contains('flex-wrap')).toBe(false);
    expect(rail?.querySelector('[data-testid="chip-s2"]')).not.toBeNull();
    // A vertical wheel scrolls an overflowing rail sideways.
    if (!rail) throw new Error('rail missing');
    Object.defineProperty(rail, 'scrollWidth', { configurable: true, value: 600 });
    Object.defineProperty(rail, 'clientWidth', { configurable: true, value: 200 });
    act(() => {
      rail.dispatchEvent(new WheelEvent('wheel', { deltaY: 80, bubbles: true }));
    });
    expect(rail.scrollLeft).toBe(80);
  });

  it('the full panel still wraps its chips', () => {
    render();
    // The last chip for s1 is the one in the main list; the first sits in the repair queue.
    const rail = [...document.querySelectorAll('[data-testid="chip-s1"]')].at(-1)?.parentElement;
    expect(rail?.classList.contains('flex-wrap')).toBe(true);
  });

  it('all-named state shows the rename hint instead of the review prompt', () => {
    render({ speakers: [speaker('s1', { name: 'Ana' }), speaker('s2', { name: 'Rahim' })] });
    expect(document.body.textContent).toContain('Click a name to rename');
  });
});
