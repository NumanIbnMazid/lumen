import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useRef, useState } from 'react';
import { actionErrorMessage } from '../lib/actionErrorMessage.js';
import {
  playHtmlAudio,
  resolvePlaybackSrc,
  resolvePlaybackSrcBlob,
  revokePlaybackSrc,
} from '../lib/playbackPath.js';
import type { SnippetWindow } from '../lib/speakerSnippetWindow.js';
import { isTauriRuntime } from '../lib/tauriRuntime.js';

/** Backend response from `get_speaker_snippet` (LUM-0034 phase E). */
type SpeakerSnippetResponse = {
  path?: string | null;
  ready: boolean;
  message?: string | null;
};

interface SpeakerSnippetButtonProps {
  meetingId: string;
  /** Turn window to play, from `snippetWindowForSpeaker`. */
  window: SnippetWindow;
  /** Speaker label, for the aria-label ("Play a sample of Speaker 3"). */
  speakerLabel: string;
}

type State = 'idle' | 'loading' | 'playing' | 'error';

async function fetchSnippet(
  meetingId: string,
  win: SnippetWindow
): Promise<SpeakerSnippetResponse> {
  return invoke<SpeakerSnippetResponse>('get_speaker_snippet', {
    meeting_id: meetingId,
    meetingId,
    start_ms: win.startMs,
    startMs: win.startMs,
    end_ms: win.endMs,
    endMs: win.endMs,
  });
}

/** Kick the playback decrypt and resolve once this meeting's audio is ready. */
function ensureMeetingDecrypted(meetingId: string, timeoutMs = 20_000): Promise<void> {
  return new Promise((resolve, reject) => {
    let settled = false;
    const finish = (fn: () => void) => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timer);
      void unlistenReady.then((u) => u());
      void unlistenFailed.then((u) => u());
      fn();
    };
    const timer = window.setTimeout(
      () => finish(() => reject(new Error('Preparing audio timed out — try again.'))),
      timeoutMs
    );
    const unlistenReady = listen<{ meetingId: string }>('playback-ready', ({ payload }) => {
      if (payload.meetingId === meetingId) finish(resolve);
    });
    const unlistenFailed = listen<{ meetingId: string; message?: string }>(
      'playback-failed',
      ({ payload }) => {
        if (payload.meetingId === meetingId) {
          finish(() =>
            reject(new Error(payload.message || 'Audio is unavailable for this recording.'))
          );
        }
      }
    );
    // Trigger the (idempotent, coalesced) decrypt. A synchronous failure surfaces
    // via `playback-failed`, so we don't need to inspect this result.
    void invoke('get_meeting_playback_path', { meeting_id: meetingId, meetingId }).catch(() => {
      finish(() => reject(new Error('Could not start audio preparation.')));
    });
  });
}

async function loadSnippetSrc(osPath: string): Promise<string> {
  try {
    const { src } = await resolvePlaybackSrc(osPath);
    return src;
  } catch {
    const { src } = await resolvePlaybackSrcBlob(osPath);
    return src;
  }
}

/**
 * "Listen before naming" (LUM-0034 phase E): plays a short sample of an unnamed
 * voice so the user can recognise it before assigning a name. Fetches a per-turn
 * WAV via `get_speaker_snippet`; if the meeting audio isn't decrypted yet, kicks
 * playback and retries once when `playback-ready` fires.
 */
export function SpeakerSnippetButton({
  meetingId,
  window: win,
  speakerLabel,
}: SpeakerSnippetButtonProps) {
  const [state, setState] = useState<State>('idle');
  const [error, setError] = useState<string | null>(null);
  const audioRef = useRef<HTMLAudioElement | null>(null);
  const srcRef = useRef<string | null>(null);

  useEffect(() => {
    return () => {
      audioRef.current?.pause();
      revokePlaybackSrc(srcRef.current);
    };
  }, []);

  if (!isTauriRuntime()) return null;

  const stop = () => {
    audioRef.current?.pause();
    setState('idle');
  };

  const play = async () => {
    setError(null);
    setState('loading');
    try {
      let res = await fetchSnippet(meetingId, win);
      if (!res.ready) {
        await ensureMeetingDecrypted(meetingId);
        res = await fetchSnippet(meetingId, win);
      }
      if (!res.ready || !res.path) {
        throw new Error(res.message || 'Audio is not available for this recording.');
      }
      const src = await loadSnippetSrc(res.path);
      revokePlaybackSrc(srcRef.current);
      srcRef.current = src;
      const audio = audioRef.current ?? new Audio();
      audioRef.current = audio;
      audio.src = src;
      audio.onended = () => setState('idle');
      const result = await playHtmlAudio(audio);
      if (!result.ok) throw new Error(result.message);
      setState('playing');
    } catch (err) {
      setState('error');
      setError(actionErrorMessage(err, 'get_speaker_snippet'));
    }
  };

  const busy = state === 'loading';
  const glyph = state === 'playing' ? '❚❚' : state === 'loading' ? '…' : '▶';

  return (
    <button
      type="button"
      onClick={state === 'playing' ? stop : () => void play()}
      disabled={busy}
      aria-label={
        state === 'playing' ? `Stop sample of ${speakerLabel}` : `Play a sample of ${speakerLabel}`
      }
      title={error ?? `Listen to a sample of ${speakerLabel}`}
      className="shrink-0 rounded px-1 text-[11px] leading-none lumen-interactive-hover"
      style={{
        color: state === 'error' ? 'var(--lumen-error)' : 'var(--lumen-text-tertiary)',
      }}
    >
      {glyph}
    </button>
  );
}
