// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ParticipantAvatars } from './ParticipantAvatars.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

vi.mock('../hooks/useSpeakers.js', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../hooks/useSpeakers.js')>()),
  useSpeakers: () => ({
    speakers: [
      {
        id: 'durable-anonymous',
        meeting_id: 'meeting-1',
        label: 'provider-speaker-7',
        name: ' Provider-Speaker-7 ',
        match_source: 'local_acoustic',
      },
    ],
  }),
}));

vi.mock('../hooks/useStickySpeakerNumbering.js', () => ({
  useStickySpeakerNumbering: (_meetingId: string | null, incoming: string[]) => incoming,
}));

let container: HTMLDivElement;
let root: Root;

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
});

describe('ParticipantAvatars identity privacy', () => {
  it('renders a stable ordinal, never a case/whitespace raw-label echo', () => {
    act(() => root.render(<ParticipantAvatars meetingId="meeting-1" />));

    expect(container.textContent).toBe('1');
    expect(container.textContent?.toLowerCase()).not.toContain('provider-speaker-7');
    expect(container.querySelector('[title]')?.getAttribute('title')).toBe('Speaker 1');
    expect(container.querySelector('[aria-label]')?.getAttribute('aria-label')).toBe('1 speaker');
  });
});
