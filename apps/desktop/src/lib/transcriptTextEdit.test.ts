/**
 * LUM-0251 / owner report — transcript line text-edit plumbing: the exact IPC
 * payload, and that a saved edit forces a full transcript refetch rather than
 * relying on the delta poll (which does not watch a plain text rewrite).
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';

const invokeCalls: Array<{ cmd: string; args: unknown }> = [];
let invokeResult: unknown = null;
let invokeShouldReject = false;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: unknown) => {
    invokeCalls.push({ cmd, args });
    return invokeShouldReject
      ? Promise.reject(new Error('backend refused'))
      : Promise.resolve(invokeResult);
  }),
}));

const refreshTranscriptFull = vi.fn();
vi.mock('../hooks/useTranscript.js', () => ({
  refreshTranscriptFull: (...args: unknown[]) => refreshTranscriptFull(...args),
}));

import { editTranscriptLineText } from './transcriptTextEdit.js';

beforeEach(() => {
  invokeCalls.length = 0;
  invokeResult = null;
  invokeShouldReject = false;
  refreshTranscriptFull.mockClear();
});

describe('editTranscriptLineText', () => {
  it('sends the meeting, span and corrected text, and reports success', async () => {
    const ok = await editTranscriptLineText('m1', 1_000, 2_000, 'corrected line');
    expect(ok).toBe(true);
    expect(invokeCalls).toEqual([
      {
        cmd: 'edit_transcript_line_text',
        args: { meetingId: 'm1', startMs: 1_000, endMs: 2_000, text: 'corrected line' },
      },
    ]);
  });

  it('forces a full transcript refetch on success, not a delta poll', async () => {
    await editTranscriptLineText('m1', 1_000, 2_000, 'corrected line');
    expect(refreshTranscriptFull).toHaveBeenCalledWith('m1');
  });

  it('does not refetch when the backend refuses the edit', async () => {
    invokeShouldReject = true;
    const ok = await editTranscriptLineText('m1', 1_000, 2_000, 'corrected line');
    expect(ok).toBe(false);
    expect(refreshTranscriptFull).not.toHaveBeenCalled();
  });
});
