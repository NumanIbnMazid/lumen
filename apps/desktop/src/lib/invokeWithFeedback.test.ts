import { beforeEach, describe, expect, it, vi } from 'vitest';

const { invokeMock, presentAppErrorMock, logErrorMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  presentAppErrorMock: vi.fn(),
  logErrorMock: vi.fn(() => Promise.resolve()),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

vi.mock('@tauri-apps/plugin-log', () => ({
  error: logErrorMock,
}));

vi.mock('./globalErrorHandlers.js', () => ({
  presentAppError: presentAppErrorMock,
}));

import { invokeWithFeedback } from './invokeWithFeedback.js';

describe('invokeWithFeedback', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    presentAppErrorMock.mockReset();
    logErrorMock.mockClear();
    logErrorMock.mockImplementation(() => Promise.resolve());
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
    const r = await invokeWithFeedback('other');
    expect(r).toEqual({ ok: false });
    expect(presentAppErrorMock).toHaveBeenCalledWith(err);
    expect(logErrorMock).toHaveBeenCalledWith(expect.stringContaining('[invoke other]'));
    expect(logErrorMock).toHaveBeenCalledWith(expect.stringContaining('ipc failed'));
  });
});
