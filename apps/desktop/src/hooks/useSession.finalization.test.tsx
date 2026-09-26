// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { type SessionRow, useSession } from './useSessions.js';

const bridge = vi.hoisted(() => ({
  callbacks: new Map<string, (event: { payload: unknown }) => void>(),
  requests: [] as Array<(row: SessionRow) => void>,
  recording: { meetingId: 'test-a', status: 'recording' },
}));
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(() => new Promise<SessionRow>((resolve) => bridge.requests.push(resolve))),
}));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, callback: (event: { payload: unknown }) => void) => {
    bridge.callbacks.set(name, callback);
    return () => bridge.callbacks.delete(name);
  }),
}));
vi.mock('./useRecording.js', () => ({ useRecordingStable: () => bridge.recording }));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let root: Root;
let view: ReturnType<typeof useSession>;
function Harness({ id }: { id: string }) {
  view = useSession(id);
  return <span>{view.session?.durationMs}</span>;
}
function row(id = 'test-a', status = 'recording', durationMs: number | null = null): SessionRow {
  return {
    id,
    status,
    durationMs,
    title: null,
    createdAt: 0,
    startedAt: 0,
    endedAt: null,
    segmentCount: 0,
  };
}
async function emit(name: string, payload: unknown) {
  await act(async () => {
    bridge.callbacks.get(name)?.({ payload });
  });
}
beforeEach(() => {
  vi.useFakeTimers();
  bridge.requests.length = 0;
  bridge.callbacks.clear();
  bridge.recording = { meetingId: 'test-a', status: 'recording' };
  root = createRoot(document.createElement('div'));
});
afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
});
it('reloads finalized metadata without blanking the open session and rejects an older response', async () => {
  await act(async () => root.render(<Harness id="test-a" />));
  await act(async () => bridge.requests[0]?.(row()));
  await act(async () => {
    void view.reload();
  });
  await emit('recording-finalized', {
    meetingId: 'test-a',
    durationMs: 3661000,
    encryptedPath: 'synthetic',
  });
  expect(view.session?.id).toBe('test-a');
  expect(bridge.requests).toHaveLength(3);
  await act(async () => bridge.requests[2]?.(row('test-a', 'done', 3661000)));
  await act(async () => bridge.requests[1]?.(row()));
  expect(view.session?.durationMs).toBe(3661000);
  expect(view.recordingPhase).toBe('saved');
  await emit('recording-stopped', 'test-a');
  expect(view.recordingPhase).toBe('saved');
});
it('keeps stopped capture finalizing through idle and switches only on a terminal event', async () => {
  await act(async () => root.render(<Harness id="test-a" />));
  await act(async () => bridge.requests[0]?.(row()));
  bridge.recording.status = 'paused';
  await act(async () => root.render(<Harness id="test-a" />));
  expect(view.recordingPhase).toBe('paused');
  await emit('recording-stopped', 'test-a');
  bridge.recording.status = 'idle';
  await act(async () => root.render(<Harness id="test-a" />));
  expect(view.recordingPhase).toBe('finalizing');
  await emit('recording-finalize-failed', { meetingId: 'test-a', message: 'Unable to save audio' });
  expect(view.recordingPhase).toBe('failed');
  expect(view.finalizationError).toBe('Unable to save audio');
});
it('ignores another session and disposed listeners, including pending old loads', async () => {
  await act(async () => root.render(<Harness id="test-a" />));
  const oldCallback = bridge.callbacks.get('recording-finalized');
  await emit('recording-finalized', { meetingId: 'test-b', durationMs: 10 });
  expect(bridge.requests).toHaveLength(1);
  await act(async () => root.render(<Harness id="test-b" />));
  await act(async () => oldCallback?.({ payload: { meetingId: 'test-a', durationMs: 10 } }));
  expect(bridge.requests).toHaveLength(2);
  await act(async () => bridge.requests[1]?.(row('test-b', 'done', 20)));
  await act(async () => bridge.requests[0]?.(row()));
  expect(view.session?.id).toBe('test-b');
});
it('reconciles a reopened pending recording without confusing recap processing with saving', async () => {
  bridge.recording = { meetingId: 'other', status: 'recording' };
  await act(async () => root.render(<Harness id="test-a" />));
  await act(async () => bridge.requests[0]?.(row()));
  expect(view.recordingPhase).toBe('finalizing');
  await act(async () => vi.advanceTimersByTime(1500));
  expect(bridge.requests.length).toBeGreaterThan(1);
  await act(async () => bridge.requests.at(-1)?.(row('test-a', 'done', 100)));
  expect(view.recordingPhase).toBe('saved');
  await act(async () => {
    void view.reload();
  });
  await act(async () => bridge.requests.at(-1)?.(row('test-a', 'processing', 100)));
  expect(view.recordingPhase).toBe('saved');
});

it('cleans up every listener and stops reconciliation after disposal', async () => {
  bridge.recording.status = 'idle';
  await act(async () => root.render(<Harness id="test-a" />));
  await act(async () => bridge.requests[0]?.(row()));
  const callbacks = [...bridge.callbacks.values()];
  await act(async () => root.render(<span>Closed</span>));
  expect(bridge.callbacks.size).toBe(0);
  await act(async () => {
    for (const callback of callbacks)
      callback({ payload: { meetingId: 'test-a', durationMs: 10 } });
    vi.advanceTimersByTime(5000);
  });
  expect(bridge.requests).toHaveLength(1);
});

it.each(['processing', 'error', 'interrupted'])(
  'does not label persisted %s work as saving',
  async (status) => {
    bridge.recording.status = 'idle';
    await act(async () => root.render(<Harness id="test-a" />));
    await act(async () => bridge.requests[0]?.(row('test-a', status, 100)));
    expect(view.recordingPhase).toBe('saved');
    await act(async () => vi.advanceTimersByTime(5000));
    expect(bridge.requests).toHaveLength(1);
  }
);

it('settles a received Stop when the success event is missed but polling reads done', async () => {
  await act(async () => root.render(<Harness id="test-a" />));
  await act(async () => bridge.requests[0]?.(row()));
  await emit('recording-stopped', 'test-a');
  bridge.recording.status = 'idle';
  await act(async () => root.render(<Harness id="test-a" />));
  expect(view.recordingPhase).toBe('finalizing');
  await act(async () => vi.advanceTimersByTime(1500));
  await act(async () => bridge.requests.at(-1)?.(row('test-a', 'done', 5000)));
  expect(view.recordingPhase).toBe('saved');
  const requestCount = bridge.requests.length;
  await act(async () => vi.advanceTimersByTime(5000));
  expect(bridge.requests).toHaveLength(requestCount);
});

it.each(['failed', 'interrupted'])(
  'restores a persisted %s recording without its event',
  async (recordingStatus) => {
    bridge.recording = { meetingId: 'other', status: 'recording' };
    await act(async () => root.render(<Harness id="test-a" />));
    await act(async () =>
      bridge.requests[0]?.({ ...row('test-a', 'error', 48000), recordingStatus })
    );
    expect(view.recordingPhase).toBe('failed');
    expect(view.session?.durationMs).toBe(48000);
    await act(async () => vi.advanceTimersByTime(5000));
    expect(bridge.requests).toHaveLength(1);
  }
);

it('settles Stop from persisted audio failure when its event is missed', async () => {
  await act(async () => root.render(<Harness id="test-a" />));
  await act(async () => bridge.requests[0]?.(row()));
  await emit('recording-stopped', 'test-a');
  bridge.recording.status = 'idle';
  await act(async () => vi.advanceTimersByTime(1500));
  await act(async () =>
    bridge.requests.at(-1)?.({ ...row('test-a', 'failed', 48000), recordingStatus: 'failed' })
  );
  expect(view.recordingPhase).toBe('failed');
  const requestCount = bridge.requests.length;
  await act(async () => vi.advanceTimersByTime(5000));
  expect(bridge.requests).toHaveLength(requestCount);
});

it.each([
  ['recording', 'done', 'saved'],
  ['done', 'recording', 'finalizing'],
])(
  'uses audio state when meeting=%s and recording=%s disagree',
  async (status, recordingStatus, phase) => {
    bridge.recording.status = 'idle';
    await act(async () => root.render(<Harness id="test-a" />));
    await act(async () =>
      bridge.requests[0]?.({ ...row('test-a', status, 48000), recordingStatus })
    );
    expect(view.recordingPhase).toBe(phase);
  }
);

it('does not downgrade durable saved audio after a late failure event', async () => {
  bridge.recording.status = 'idle';
  await act(async () => root.render(<Harness id="test-a" />));
  await act(async () =>
    bridge.requests[0]?.({ ...row('test-a', 'done', 48000), recordingStatus: 'done' })
  );
  await emit('recording-finalize-failed', { meetingId: 'test-a', message: 'Late failure' });
  expect(view.recordingPhase).toBe('saved');
  expect(view.finalizationError).toBeNull();
});
