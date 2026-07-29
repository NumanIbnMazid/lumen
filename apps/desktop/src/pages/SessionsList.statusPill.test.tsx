// @vitest-environment happy-dom
//
// LUM-0152: the meetings list rendered a green `Done` pill on sessions that
// captured nothing, so the user could not tell which recordings had failed
// without opening every one. These pin the four status-pill branches, and in
// particular that a `done` session with zero segments is distinguishable.
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { SessionRow } from '../hooks/useSessions.js';
import { SessionCard } from './SessionsList.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let container: HTMLDivElement | null = null;
let root: Root | null = null;

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root?.unmount());
  container?.remove();
  container = null;
  root = null;
});

function makeSession(overrides: Partial<SessionRow> = {}): SessionRow {
  return {
    id: 'meeting-1',
    title: 'Weekly sync',
    status: 'done',
    createdAt: 1_700_000_000_000,
    startedAt: 1_700_000_000_000,
    endedAt: 1_700_000_067_000,
    durationMs: 67_000,
    segmentCount: 42,
    ...overrides,
  };
}

function renderCard(session: SessionRow, isActive = false): string {
  act(() =>
    root?.render(
      <SessionCard
        session={session}
        isActive={isActive}
        selected={false}
        onToggleSelect={() => {}}
        onClick={() => {}}
        onRename={() => {}}
        onRequestDelete={() => {}}
      />
    )
  );
  return container?.textContent ?? '';
}

describe('SessionCard status pill (LUM-0152)', () => {
  it('shows "No transcript", not "Done", when a finished session captured zero segments', () => {
    const text = renderCard(makeSession({ segmentCount: 0 }));
    expect(text).toContain('No transcript');
    expect(text).not.toContain('Done');
  });

  it('points the user at the recovery path rather than reading as broken', () => {
    renderCard(makeSession({ segmentCount: 0 }));
    const pill = container?.querySelector('[title]');
    expect(pill?.getAttribute('title')).toBe(
      'This session has no transcript. Open it to transcribe from the saved audio.'
    );
    // "needs a transcript", not "failed" — the audio is usually still recoverable.
    expect(pill?.className).toContain('lumen-pill-warn');
  });

  it('still shows "Done" once a transcript exists, so recovery restores the healthy pill', () => {
    const text = renderCard(makeSession({ segmentCount: 1 }));
    expect(text).toContain('Done');
    expect(text).not.toContain('No transcript');
  });

  it('leaves the interrupted branch alone even at zero segments', () => {
    const text = renderCard(makeSession({ status: 'interrupted', segmentCount: 0 }));
    expect(text).toContain('Interrupted');
    expect(text).not.toContain('No transcript');
  });

  it('leaves a live session alone even at zero segments', () => {
    const text = renderCard(makeSession({ status: 'recording', segmentCount: 0 }), true);
    expect(text).toContain('Live');
    expect(text).not.toContain('No transcript');
  });
});
