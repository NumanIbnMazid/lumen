import { convertFileSrc, invoke } from '@tauri-apps/api/core';

/** True in the desktop WebView on Windows. */
export function isWindowsPlaybackPlatform(): boolean {
  return typeof navigator !== 'undefined' && /Windows/i.test(navigator.userAgent);
}

/** WebView asset URL (macOS / Linux). */
export function playbackAssetSrc(osPath: string): string {
  return convertFileSrc(osPath);
}

export type PlaybackMediaRegistration = {
  url: string;
  durationMs: number;
};

export type ResolvedPlaybackSrc = {
  src: string;
  durationMs: number;
};

/**
 * Resolves a decrypted WAV path for `<audio src>`.
 * Windows uses a loopback HTTP URL (WebView2 rejects asset:// for media).
 * macOS/Linux use the Tauri asset protocol.
 */
export async function resolvePlaybackSrc(osPath: string): Promise<ResolvedPlaybackSrc> {
  const normalized = osPath.trim().replace(/\\/g, '/');
  if (!normalized) {
    throw new Error('Playback path is empty');
  }
  if (isWindowsPlaybackPlatform()) {
    const reg = await invoke<PlaybackMediaRegistration>('register_playback_media_url', {
      path: normalized,
    });
    return { src: reg.url, durationMs: reg.durationMs ?? 0 };
  }
  return { src: playbackAssetSrc(normalized), durationMs: 0 };
}

/**
 * In-memory blob URL fallback when loopback HTTP or asset playback fails (size-capped in Rust).
 */
export async function resolvePlaybackSrcBlob(osPath: string): Promise<ResolvedPlaybackSrc> {
  const normalized = osPath.trim().replace(/\\/g, '/');
  if (!normalized) {
    throw new Error('Playback path is empty');
  }
  const bytes = await invoke<number[]>('read_playback_wav', { path: normalized });
  const blob = new Blob([new Uint8Array(bytes)], { type: 'audio/wav' });
  return { src: URL.createObjectURL(blob), durationMs: 0 };
}

export function revokePlaybackSrc(src: string | null | undefined): void {
  if (src?.startsWith('blob:')) {
    URL.revokeObjectURL(src);
  }
}

/** IPC response from `get_meeting_playback_path` (sync failures inline; decrypt async). */
export type MeetingPlaybackPathResponse = {
  path?: string | null;
  failure?: {
    meetingId: string;
    code: string;
    message: string;
    deviceLabel?: string;
    devicePlatform?: string;
  } | null;
};

export function playbackFailureFromResponse(
  result: MeetingPlaybackPathResponse
): { code: string; message: string; deviceLabel?: string; devicePlatform?: string } | null {
  const f = result.failure;
  if (!f) return null;
  return {
    code: f.code ?? 'unknown',
    message: f.message ?? 'Audio playback is not available for this recording.',
    ...(f.deviceLabel != null ? { deviceLabel: f.deviceLabel } : {}),
    ...(f.devicePlatform != null ? { devicePlatform: f.devicePlatform } : {}),
  };
}

export function mediaElementErrorMessage(audio: HTMLMediaElement): string {
  const err = audio.error;
  if (!err) {
    return 'This recording could not be loaded for playback.';
  }
  switch (err.code) {
    case MediaError.MEDIA_ERR_ABORTED:
      return 'Audio loading was interrupted.';
    case MediaError.MEDIA_ERR_NETWORK:
      return 'A network error occurred while loading audio.';
    case MediaError.MEDIA_ERR_DECODE:
      return 'This recording could not be decoded for playback.';
    case MediaError.MEDIA_ERR_SRC_NOT_SUPPORTED:
      return 'This audio format is not supported in the player.';
    default:
      return err.message || 'Audio playback failed.';
  }
}

function waitForMediaCanPlay(audio: HTMLMediaElement, timeoutMs: number): Promise<void> {
  if (audio.readyState >= HTMLMediaElement.HAVE_FUTURE_DATA) {
    return Promise.resolve();
  }
  return new Promise((resolve, reject) => {
    const timer = window.setTimeout(() => {
      cleanup();
      reject(new Error('Audio is still loading. Wait a moment and press Play again.'));
    }, timeoutMs);
    const onReady = () => {
      cleanup();
      resolve();
    };
    const onErr = () => {
      cleanup();
      reject(new Error(mediaElementErrorMessage(audio)));
    };
    const cleanup = () => {
      window.clearTimeout(timer);
      audio.removeEventListener('canplay', onReady);
      audio.removeEventListener('error', onErr);
    };
    audio.addEventListener('canplay', onReady, { once: true });
    audio.addEventListener('error', onErr, { once: true });
    if (audio.readyState === HTMLMediaElement.HAVE_NOTHING) {
      audio.load();
    }
  });
}

export type PlayAudioResult = { ok: true } | { ok: false; message: string };

/** Start playback; waits for `canplay` when needed and returns a user-visible error on failure. */
export async function playHtmlAudio(audio: HTMLAudioElement): Promise<PlayAudioResult> {
  try {
    if (audio.error) {
      return { ok: false, message: mediaElementErrorMessage(audio) };
    }
    await waitForMediaCanPlay(audio, 20_000);
    await audio.play();
    if (audio.paused) {
      return { ok: false, message: 'Playback did not start. Try pressing Play again.' };
    }
    return { ok: true };
  } catch (err) {
    console.error('[lumen] audio.play() failed', err);
    return {
      ok: false,
      message: err instanceof Error ? err.message : 'Audio playback failed.',
    };
  }
}
