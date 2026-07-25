/**
 * LUM-0120 — clip-export flow plumbing: dialog default name, cancel path,
 * and the exact IPC payload.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';

const invokeCalls: Array<{ cmd: string; args: unknown }> = [];
let savedPath: string | null = '/tmp/out.wav';

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((cmd: string, args?: unknown) => {
    invokeCalls.push({ cmd, args });
    return Promise.resolve(null);
  }),
}));
vi.mock('@tauri-apps/plugin-dialog', () => ({
  save: vi.fn((opts: { defaultPath?: string }) => {
    lastDefaultPath = opts.defaultPath ?? null;
    return Promise.resolve(savedPath);
  }),
}));
let lastDefaultPath: string | null = null;

import { exportClipForRange, exportFullAudio } from './exportClip.js';

beforeEach(() => {
  invokeCalls.length = 0;
  savedPath = '/tmp/out.wav';
  lastDefaultPath = null;
});

describe('exportClipForRange', () => {
  it('names the file from the title slug and cited minute mark', async () => {
    const out = await exportClipForRange('m1', 'Weekly Product Sync!', 252_000, 260_000);
    expect(out).toBe('/tmp/out.wav');
    expect(lastDefaultPath).toBe('Weekly-Product-Sync-clip-04m12s.wav');
    expect(invokeCalls).toEqual([
      {
        cmd: 'export_clip',
        args: { meetingId: 'm1', startMs: 252_000, endMs: 260_000, outputPath: '/tmp/out.wav' },
      },
    ]);
  });

  it('a cancelled dialog exports nothing', async () => {
    savedPath = null;
    const out = await exportClipForRange('m1', 'T', 0, 1_000);
    expect(out).toBeNull();
    expect(invokeCalls).toHaveLength(0);
  });
});

describe('exportFullAudio', () => {
  it('names the file from the title slug and sends the exact payload', async () => {
    const out = await exportFullAudio('m1', 'Weekly Product Sync!');
    expect(out).toBe('/tmp/out.wav');
    expect(lastDefaultPath).toBe('Weekly-Product-Sync-audio.wav');
    expect(invokeCalls).toEqual([
      { cmd: 'export_audio', args: { meetingId: 'm1', outputPath: '/tmp/out.wav' } },
    ]);
  });

  it('a cancelled dialog exports nothing', async () => {
    savedPath = null;
    const out = await exportFullAudio('m1', 'T');
    expect(out).toBeNull();
    expect(invokeCalls).toHaveLength(0);
  });
});
