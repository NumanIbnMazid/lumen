import { describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => `asset://${path}`,
  invoke: vi.fn(),
}));

import { invoke } from '@tauri-apps/api/core';

import {
  isWindowsPlaybackPlatform,
  playbackAssetSrc,
  resolvePlaybackSrc,
  revokePlaybackSrc,
} from './playbackPath.js';

describe('playbackPath', () => {
  it('playbackAssetSrc uses convertFileSrc', () => {
    expect(playbackAssetSrc(String.raw`C:\Users\me\.lumen\tmp\a.wav`)).toBe(
      String.raw`asset://C:\Users\me\.lumen\tmp\a.wav`
    );
  });

  it('resolvePlaybackSrc uses loopback HTTP on Windows', async () => {
    if (!isWindowsPlaybackPlatform()) {
      await expect(resolvePlaybackSrc('/tmp/a.wav')).resolves.toEqual({
        src: 'asset:///tmp/a.wav',
        durationMs: 0,
      });
      return;
    }
    vi.mocked(invoke).mockResolvedValueOnce({
      url: 'http://127.0.0.1:17654/playback/abc',
      durationMs: 120_000,
    });
    await expect(resolvePlaybackSrc(String.raw`C:\Users\me\.lumen\tmp\a.wav`)).resolves.toEqual({
      src: 'http://127.0.0.1:17654/playback/abc',
      durationMs: 120_000,
    });
    expect(invoke).toHaveBeenCalledWith('register_playback_media_url', {
      path: 'C:/Users/me/.lumen/tmp/a.wav',
    });
  });

  it('revokePlaybackSrc only revokes blob URLs', () => {
    const revoke = vi.spyOn(URL, 'revokeObjectURL');
    revokePlaybackSrc('blob:http://localhost/abc');
    expect(revoke).toHaveBeenCalledOnce();
    revoke.mockClear();
    revokePlaybackSrc('http://127.0.0.1:1/playback/x');
    expect(revoke).not.toHaveBeenCalled();
  });
});
