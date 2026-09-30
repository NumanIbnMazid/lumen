// @vitest-environment happy-dom
/**
 * LUM-0302 — the saved meeting's compact layout, at page level: the header's icon-only buttons
 * keep their names, filing stays in the header, and the Transcript tab's speakers and insights
 * reach the transcript's own header row.
 */
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { SessionDetail } from './SessionDetail.js';

const state = vi.hoisted(() => ({
  recording: {
    meetingId: null as string | null,
    status: 'idle',
    elapsedMs: 0,
    liveCaptionsWarning: null,
  },
  segments: [
    { id: 's1', speaker_id: 'spk-a', start_ms: 0, end_ms: 4_000, text: 'Hello there.' },
    { id: 's2', speaker_id: 'spk-b', start_ms: 4_500, end_ms: 8_000, text: 'Hi, how are you?' },
  ],
  speakers: [
    { id: 'spk-a', meeting_id: 'saved-a', label: 'S1', name: 'Ana', voice_profile_id: null },
    { id: 'spk-b', meeting_id: 'saved-a', label: 'S2', name: null, voice_profile_id: null },
  ],
  empty: [],
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async () => null),
  convertFileSrc: (path: string) => path,
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock('../hooks/useRecording.js', () => ({
  useRecording: () => state.recording,
  useRecordingStable: () => state.recording,
}));
vi.mock('../hooks/useSessions.js', () => ({
  useSession: () => ({
    session: {
      id: 'saved-a',
      title: 'Synthetic saved session',
      status: 'completed',
      createdAt: 0,
      durationMs: 8_000,
      segmentCount: 2,
    },
    loading: false,
    reload: vi.fn(),
    recordingPhase: 'idle',
    finalizationError: null,
  }),
  formatSessionDate: () => 'Today',
}));
vi.mock('../hooks/useSyncStatus.js', () => ({ useSyncStatus: () => null }));
vi.mock('../hooks/useTranscript.js', () => ({
  useTranscriptFinals: () => state.segments,
  useTranscript: () => ({ finalSegments: state.segments }),
}));
vi.mock('../hooks/useMargins.js', () => ({
  useMargins: () => ({
    notes: state.empty,
    loading: false,
    addNote: vi.fn(),
    updateNote: vi.fn(),
    deleteNote: vi.fn(),
  }),
}));
vi.mock('../hooks/useSpeakers.js', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../hooks/useSpeakers.js')>()),
  useSpeakers: () => ({
    speakers: state.speakers,
    speakerMap: new Map([['spk-a', 'Ana']]),
  }),
}));
vi.mock('../hooks/useVoiceLibrary.js', () => ({
  useVoiceLibraryProfiles: () => [],
}));
vi.mock('../components/SpeakerInlineChip.js', () => ({
  SpeakerInlineChip: ({ speaker }: { speaker: { id: string } }) => (
    <span data-testid={`chip-${speaker.id}`} />
  ),
}));
vi.mock('../components/MeetingOrganisation.js', () => ({
  MeetingOrganisation: () => <div data-testid="meeting-organisation" />,
}));
vi.mock('../components/SyncConflictsBanner.js', () => ({ SyncConflictsBanner: () => null }));
// The transcript itself is covered by its own suites; here it only has to show what the page
// hands its header row.
vi.mock('../components/LiveTranscript.js', () => ({
  LiveTranscript: ({ toolbar }: { toolbar?: import('react').ReactNode }) => (
    <div data-testid="transcript-header-row">{toolbar}</div>
  ),
}));
vi.mock('../components/AddSelectionToVocabulary.js', () => ({
  AddSelectionToVocabulary: () => null,
}));

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let container: HTMLDivElement;

async function render(tab: string) {
  await act(async () =>
    root.render(
      <MemoryRouter initialEntries={[`/sessions/saved-a/${tab}`]}>
        <Routes>
          <Route path="/sessions/:id/*" element={<SessionDetail />} />
        </Routes>
      </MemoryRouter>
    )
  );
}

function button(name: string): HTMLButtonElement | undefined {
  return [...container.querySelectorAll('button')].find(
    (node) => node.getAttribute('aria-label') === name
  );
}

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
});

it('keeps a name on every icon-only header button and filing in the header', async () => {
  await render('margins');
  const back = button('Back to Sessions');
  expect(back).toBeDefined();
  expect(back?.textContent?.trim()).toBe('');
  const trash = button('Move to Trash');
  expect(trash).toBeDefined();
  expect(trash?.textContent?.trim()).toBe('');
  // Folder and tag live on the facts line, beside Move to Trash.
  const organisation = container.querySelector('[data-testid="meeting-organisation"]');
  expect(organisation).not.toBeNull();
  expect(organisation?.parentElement?.contains(trash ?? null)).toBe(true);
});

it("puts the speakers and insights in the transcript's own header row", async () => {
  await render('echo');
  const headerRow = container.querySelector('[data-testid="transcript-header-row"]');
  expect(headerRow?.querySelector('[data-testid="chip-spk-a"]')).not.toBeNull();
  expect(headerRow?.querySelector('[data-testid="chip-spk-b"]')).not.toBeNull();
  expect(headerRow?.querySelector('.lumen-chip-rail')).not.toBeNull();
  const insights = [...(headerRow?.querySelectorAll('button') ?? [])].find((node) =>
    node.textContent?.includes('Insights')
  );
  expect(insights?.getAttribute('aria-expanded')).toBe('false');
  // No second header section above the transcript any more.
  expect(container.querySelector('[aria-label="Transcript header"]')).toBeNull();
});
