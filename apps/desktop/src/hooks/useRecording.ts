import { invoke } from '@tauri-apps/api/core';
import { type UnlistenFn, listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';

type RecordingStatus = 'idle' | 'recording' | 'paused' | 'stopping' | 'stopped';

interface RecordingState {
  status: RecordingStatus;
  meetingId: string | null;
  elapsedMs: number;
  audioLevel: number;
  encryptedPath: string | null;
  error: string | null;
}

interface UseRecordingReturn extends RecordingState {
  start: () => Promise<void>;
  stop: () => Promise<void>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
}

const POLL_INTERVAL_MS = 100;

export function useRecording(): UseRecordingReturn {
  const [state, setState] = useState<RecordingState>({
    status: 'idle',
    meetingId: null,
    elapsedMs: 0,
    audioLevel: 0,
    encryptedPath: null,
    error: null,
  });

  const pollRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const unlistenTranscriptErrorRef = useRef<UnlistenFn | null>(null);
  // Reentrancy guard: stop() involves an audio-thread join + AES file encrypt
  // that can take 1–3s. Without this, repeated clicks while pending would fire
  // additional `stop_recording` invocations that error out with `NotRecording`
  // and clobber the original call's success state.
  const stoppingRef = useRef(false);

  const stopPolling = useCallback(() => {
    if (pollRef.current !== null) {
      clearInterval(pollRef.current);
      pollRef.current = null;
    }
  }, []);

  const startPolling = useCallback(() => {
    stopPolling();
    pollRef.current = setInterval(async () => {
      try {
        const [level, durationMs] = await Promise.all([
          invoke<number>('get_audio_level'),
          invoke<number>('get_recording_duration_ms'),
        ]);
        setState((s) => ({ ...s, audioLevel: level, elapsedMs: durationMs }));
      } catch {
        // polling errors are non-fatal
      }
    }, POLL_INTERVAL_MS);
  }, [stopPolling]);

  useEffect(() => {
    const unlisten = listen<string>('transcription-error', ({ payload }) => {
      setState((s) => ({ ...s, error: `Transcription error: ${payload}` }));
    });
    unlisten.then((fn) => {
      unlistenTranscriptErrorRef.current = fn;
    });
    return () => {
      unlistenTranscriptErrorRef.current?.();
      unlistenTranscriptErrorRef.current = null;
    };
  }, []);

  useEffect(() => () => stopPolling(), [stopPolling]);

  const start = useCallback(async () => {
    try {
      setState((s) => ({ ...s, error: null }));
      const res = await invoke<{ meeting_id: string }>('start_recording');
      const { meeting_id } = res;

      setState((s) => ({
        ...s,
        status: 'recording',
        meetingId: meeting_id,
        elapsedMs: 0,
        audioLevel: 0,
        encryptedPath: null,
      }));

      startPolling();

      // Start transcription pipeline and open live-caption overlay.
      // Language + Whisper model come from settings ("auto" → null lets Whisper detect).
      const settings = await invoke<{ transcriptionLanguage: string; whisperModel: string }>(
        'get_settings'
      );
      const language =
        !settings.transcriptionLanguage || settings.transcriptionLanguage === 'auto'
          ? null
          : settings.transcriptionLanguage;
      await invoke('start_transcription', {
        meetingId: meeting_id,
        language,
        model: settings.whisperModel || null,
      });
      await invoke('open_overlay_window', { meetingId: meeting_id }).catch(() => {
        // Overlay may already be open — non-fatal.
      });
    } catch (e) {
      setState((s) => ({ ...s, error: String(e) }));
    }
  }, [startPolling]);

  const stop = useCallback(async () => {
    if (stoppingRef.current) return;
    stoppingRef.current = true;
    stopPolling();
    // Flip UI to 'stopping' immediately so the button swaps to a disabled
    // "Stopping…" state — otherwise the user keeps seeing the stop button
    // during the 1–3s it takes to join + encrypt and clicks it again.
    setState((s) => ({ ...s, status: 'stopping', audioLevel: 0, error: null }));
    try {
      // Stop transcription first so it can drain remaining audio.
      await invoke('stop_transcription');
      await invoke('close_overlay_window').catch(() => {});

      const res = await invoke<{ meeting_id: string; path: string }>('stop_recording');
      setState((s) => ({
        ...s,
        status: 'stopped',
        audioLevel: 0,
        encryptedPath: res.path,
      }));
    } catch (e) {
      setState((s) => ({ ...s, status: 'idle', error: String(e) }));
    } finally {
      stoppingRef.current = false;
    }
  }, [stopPolling]);

  const pause = useCallback(async () => {
    try {
      await invoke('pause_recording');
      setState((s) => ({ ...s, status: 'paused' }));
    } catch (e) {
      setState((s) => ({ ...s, error: String(e) }));
    }
  }, []);

  const resume = useCallback(async () => {
    try {
      await invoke('resume_recording');
      setState((s) => ({ ...s, status: 'recording' }));
    } catch (e) {
      setState((s) => ({ ...s, error: String(e) }));
    }
  }, []);

  return { ...state, start, stop, pause, resume };
}
