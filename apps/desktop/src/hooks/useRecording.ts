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
  systemAudioWarning: string | null;
}

interface UseRecordingReturn extends RecordingState {
  start: () => Promise<void>;
  stop: () => Promise<void>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
  dismissSystemAudioWarning: () => void;
}

export function useRecording(): UseRecordingReturn {
  const [state, setState] = useState<RecordingState>({
    status: 'idle',
    meetingId: null,
    elapsedMs: 0,
    audioLevel: 0,
    encryptedPath: null,
    error: null,
    systemAudioWarning: null,
  });

  const unlistenHeartbeatRef = useRef<UnlistenFn | null>(null);
  const unlistenTranscriptErrorRef = useRef<UnlistenFn | null>(null);
  const unlistenRecordingStoppedRef = useRef<UnlistenFn | null>(null);
  // Reentrancy guard: stop() involves an audio-thread join + AES file encrypt
  // that can take 1–3s. Without this, repeated clicks while pending would fire
  // additional `stop_recording` invocations that error out with `NotRecording`
  // and clobber the original call's success state.
  const stoppingRef = useRef(false);

  const stopListening = useCallback(() => {
    unlistenHeartbeatRef.current?.();
    unlistenHeartbeatRef.current = null;
  }, []);

  const startListening = useCallback(() => {
    stopListening();
    listen<{ durationMs: number; audioLevel: number; muted: boolean; isPaused: boolean }>(
      'recording-state',
      ({ payload }) => {
        setState((s) => ({
          ...s,
          // Sync status from heartbeat — handles Pulse window which starts idle
          status:
            s.status === 'stopping' || s.status === 'stopped'
              ? s.status
              : payload.isPaused
                ? 'paused'
                : 'recording',
          elapsedMs: payload.durationMs,
          audioLevel: payload.audioLevel,
        }));
      }
    ).then((fn) => {
      unlistenHeartbeatRef.current = fn;
    });
  }, [stopListening]);

  // Always subscribe to recording-state on mount so the Pulse window
  // (which opens mid-recording) receives heartbeat events without needing
  // to call start(). The main window's start() re-calls startListening(),
  // which safely replaces the listener via stopListening() first.
  useEffect(() => {
    startListening();
    return stopListening;
  }, [startListening, stopListening]);

  useEffect(() => {
    listen<string>('transcription-error', ({ payload }) => {
      setState((s) => ({ ...s, error: `Transcription error: ${payload}` }));
    }).then((fn) => {
      unlistenTranscriptErrorRef.current = fn;
    });
    return () => {
      unlistenTranscriptErrorRef.current?.();
      unlistenTranscriptErrorRef.current = null;
    };
  }, []);

  // Cross-window sync: when stop_recording is called from any window (e.g. Pulse),
  // Rust emits "recording-stopped" so every window updates its own state.
  useEffect(() => {
    listen<string>('recording-stopped', () => {
      setState((s) => {
        if (s.status === 'stopping' || s.status === 'recording' || s.status === 'paused') {
          setTimeout(() => {
            setState((ss) => (ss.status === 'stopped' ? { ...ss, status: 'idle' } : ss));
          }, 1500);
          return { ...s, status: 'stopped', audioLevel: 0 };
        }
        return s;
      });
    }).then((fn) => {
      unlistenRecordingStoppedRef.current = fn;
    });
    return () => {
      unlistenRecordingStoppedRef.current?.();
      unlistenRecordingStoppedRef.current = null;
    };
  }, []);

  const start = useCallback(async () => {
    try {
      setState((s) => ({ ...s, error: null, systemAudioWarning: null }));
      const res = await invoke<{
        meetingId: string;
        systemAudioActive: boolean;
        systemAudioWarning: string | null;
      }>('start_recording');
      const { meetingId: meeting_id, systemAudioWarning } = res;

      setState((s) => ({
        ...s,
        status: 'recording',
        meetingId: meeting_id,
        elapsedMs: 0,
        audioLevel: 0,
        encryptedPath: null,
        systemAudioWarning,
      }));

      startListening();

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
      // Pulse window opens automatically; transcript overlay is user-triggered
      await invoke('open_pulse_window', { meetingId: meeting_id }).catch(() => {});
    } catch (e) {
      setState((s) => ({ ...s, error: String(e) }));
    }
  }, [startListening]);

  const stop = useCallback(async () => {
    if (stoppingRef.current) return;
    stoppingRef.current = true;
    stopListening();
    setState((s) => ({ ...s, status: 'stopping', audioLevel: 0, error: null }));
    try {
      await invoke('stop_transcription');
      // stop_recording must come BEFORE closing the Pulse window.
      // If stop() is called FROM the Pulse window, close_pulse_window destroys
      // the JS context; anything awaited after it is never executed, meaning
      // stop_recording would never fire and the recording would keep going.
      const res = await invoke<{ meeting_id: string; path: string }>('stop_recording');
      // Rust emits "recording-stopped" here — other windows sync via the listener above.
      await invoke('close_overlay_window').catch(() => {});
      await invoke('close_pulse_window').catch(() => {});
      setState((s) => ({
        ...s,
        status: 'stopped',
        audioLevel: 0,
        encryptedPath: res.path,
      }));
      // Brief pause so useSessions can reload, then reset to idle
      setTimeout(() => {
        setState((s) => (s.status === 'stopped' ? { ...s, status: 'idle' } : s));
      }, 1500);
    } catch (e) {
      setState((s) => ({ ...s, status: 'idle', error: String(e) }));
    } finally {
      stoppingRef.current = false;
    }
  }, [stopListening]);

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

  const dismissSystemAudioWarning = useCallback(() => {
    setState((s) => ({ ...s, systemAudioWarning: null }));
  }, []);

  return { ...state, start, stop, pause, resume, dismissSystemAudioWarning };
}
