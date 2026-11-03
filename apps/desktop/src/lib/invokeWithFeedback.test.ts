import { beforeEach, describe, expect, it, vi } from 'vitest';

const { invokeMock, presentAppErrorMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  presentAppErrorMock: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

vi.mock('./globalErrorHandlers.js', () => ({
  presentAppError: presentAppErrorMock,
}));

import { invokeWithFeedback } from './invokeWithFeedback.js';

describe('invokeWithFeedback', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    presentAppErrorMock.mockReset();
  });

  it('returns ok + data when invoke succeeds', async () => {
    invokeMock.mockResolvedValue({ n: 42 });
    const r = await invokeWithFeedback<{ n: number }>('my_command', { x: 1 });
    expect(r).toEqual({ ok: true, data: { n: 42 } });
    expect(invokeMock).toHaveBeenCalledWith('my_command', { x: 1 });
    expect(presentAppErrorMock).not.toHaveBeenCalled();
  });

  it('returns ok false and surfaces error when invoke throws', async () => {
    const err = new Error('ipc failed');
    invokeMock.mockRejectedValue(err);
    const args = { transcript: 'Synthetic private meeting', apiKey: 'synthetic-secret' };
    const r = await invokeWithFeedback('start_recording', args);
    expect(r).toEqual({ ok: false });
    expect(presentAppErrorMock).toHaveBeenCalledWith(err, { command: 'start_recording' });
    expect(invokeMock).toHaveBeenCalledWith('start_recording', args);
    expect(JSON.stringify(presentAppErrorMock.mock.calls)).not.toContain(
      'Synthetic private meeting'
    );
    expect(JSON.stringify(presentAppErrorMock.mock.calls)).not.toContain('synthetic-secret');
  });
});
