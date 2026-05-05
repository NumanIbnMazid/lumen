import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useRef, useState } from 'react';

type RecordingStatus = 'idle' | 'recording' | 'paused' | 'stopped';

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
      await invoke('start_transcription', { meetingId: meeting_id, language: null });
      await invoke('open_overlay_window', { meetingId: meeting_id }).catch(() => {
        // Overlay may already be open — non-fatal.
      });
    } catch (e) {
      setState((s) => ({ ...s, error: String(e) }));
    }
  }, [startPolling]);

  const stop = useCallback(async () => {
    stopPolling();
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
      setState((s) => ({ ...s, error: String(e) }));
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
