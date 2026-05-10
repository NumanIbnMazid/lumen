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
  systemAudioActive: boolean;
  systemAudioWarning: string | null;
  transcriptionBackend: string | null;
}

interface UseRecordingReturn extends RecordingState {
  start: () => Promise<void>;
  stop: () => Promise<void>;
  pause: () => Promise<void>;
  resume: () => Promise<void>;
  dismissSystemAudioWarning: () => void;
  dismissError: () => void;
}

export function useRecording(): UseRecordingReturn {
  const [state, setState] = useState<RecordingState>({
    status: 'idle',
    meetingId: null,
    elapsedMs: 0,
    audioLevel: 0,
    encryptedPath: null,
    error: null,
    systemAudioActive: false,
    systemAudioWarning: null,
    transcriptionBackend: null,
  });

  const unlistenHeartbeatRef = useRef<UnlistenFn | null>(null);
  const unlistenTranscriptErrorRef = useRef<UnlistenFn | null>(null);
  const unlistenRecordingStoppedRef = useRef<UnlistenFn | null>(null);
  const unlistenBackendChangedRef = useRef<UnlistenFn | null>(null);
  const unlistenSystemAudioLiveRef = useRef<UnlistenFn | null>(null);
  const lastHeartbeatMsRef = useRef(0);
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
        lastHeartbeatMsRef.current = Date.now();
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

  // On mount: query Rust to check if a recording is already active (handles
  // page reload / hot-reload where React state resets but Rust keeps running).
  // Also subscribe to the heartbeat so state stays live after that.
  useEffect(() => {
    invoke<string | null>('get_active_meeting_id')
      .then((id) => {
        if (id) {
          lastHeartbeatMsRef.current = Date.now();
          setState((s) => (s.status === 'idle' ? { ...s, status: 'recording', meetingId: id } : s));
        }
      })
      .catch(() => {});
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

  useEffect(() => {
    invoke<string | null>('get_active_transcription_backend')
      .then((backend) => {
        setState((s) => ({ ...s, transcriptionBackend: backend ?? s.transcriptionBackend }));
      })
      .catch(() => {});

    listen<string>('transcription-backend-changed', ({ payload }) => {
      setState((s) => ({ ...s, transcriptionBackend: payload ?? null }));
    }).then((fn) => {
      unlistenBackendChangedRef.current = fn;
    });

    return () => {
      unlistenBackendChangedRef.current?.();
      unlistenBackendChangedRef.current = null;
    };
  }, []);

  useEffect(() => {
    listen<{
      systemAudioActive: boolean;
      systemAudioWarning: string | null;
    }>('system-audio-live-changed', ({ payload }) => {
      setState((s) => ({
        ...s,
        systemAudioActive: payload.systemAudioActive,
        systemAudioWarning: payload.systemAudioWarning ?? null,
      }));
    }).then((fn) => {
      unlistenSystemAudioLiveRef.current = fn;
    });
    return () => {
      unlistenSystemAudioLiveRef.current?.();
      unlistenSystemAudioLiveRef.current = null;
    };
  }, []);

  // Cross-window reliability fallback: if a backend-changed event is missed,
  // poll the runtime backend while recording is active.
  useEffect(() => {
    if (state.status !== 'recording' && state.status !== 'paused') return;
    const timer = setInterval(() => {
      invoke<string | null>('get_active_transcription_backend')
        .then((backend) => {
          setState((s) => {
            if (s.status !== 'recording' && s.status !== 'paused') return s;
            const next = backend ?? null;
            return s.transcriptionBackend === next ? s : { ...s, transcriptionBackend: next };
          });
        })
        .catch(() => {});
    }, 1000);
    return () => clearInterval(timer);
  }, [state.status]);

  // Cross-window sync: when stop_recording is called from any window (e.g. Pulse),
  // Rust emits "recording-stopped" so every window updates its own state.
  useEffect(() => {
    listen<string>('recording-stopped', () => {
      setState((s) => {
        if (s.status === 'stopping' || s.status === 'recording' || s.status === 'paused') {
          setTimeout(() => {
            setState((ss) => (ss.status === 'stopped' ? { ...ss, status: 'idle' } : ss));
          }, 1500);
          return {
            ...s,
            status: 'stopped',
            audioLevel: 0,
            meetingId: null,
            systemAudioActive: false,
            systemAudioWarning: null,
            transcriptionBackend: null,
          };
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

  // Fallback when heartbeat events are delayed/missing: keep timer and level live
  // via direct IPC polling so recording UI does not freeze at 00:00.
  useEffect(() => {
    if (state.status !== 'recording' && state.status !== 'paused') return;
    const timer = setInterval(() => {
      const stale = Date.now() - lastHeartbeatMsRef.current > 1200;
      if (!stale) return;
      Promise.all([
        invoke<number>('get_recording_duration_ms').catch(() => null),
        invoke<number>('get_audio_level').catch(() => null),
      ]).then(([durationMs, audioLevel]) => {
        setState((s) => {
          if (s.status !== 'recording' && s.status !== 'paused') return s;
          return {
            ...s,
            elapsedMs: durationMs ?? s.elapsedMs,
            audioLevel: audioLevel ?? s.audioLevel,
          };
        });
      });
    }, 300);
    return () => clearInterval(timer);
  }, [state.status]);

  // Keep meeting id synced from Rust while active so reopen actions always
  // target the currently recording session, not a stale prior id.
  useEffect(() => {
    if (state.status !== 'recording' && state.status !== 'paused') return;
    const timer = setInterval(() => {
      invoke<string | null>('get_active_meeting_id')
        .then((id) => {
          if (!id) return;
          setState((s) => (s.meetingId === id ? s : { ...s, meetingId: id }));
        })
        .catch(() => {});
    }, 1200);
    return () => clearInterval(timer);
  }, [state.status]);

  const start = useCallback(async () => {
    let recordingStarted = false;
    try {
      setState((s) => ({ ...s, error: null, systemAudioWarning: null }));
      const res = await invoke<{
        meetingId: string;
        systemAudioActive: boolean;
        systemAudioWarning: string | null;
      }>('start_recording');
      recordingStarted = true;
      const { meetingId: meeting_id, systemAudioActive, systemAudioWarning } = res;

      setState((s) => ({
        ...s,
        status: 'recording',
        meetingId: meeting_id,
        elapsedMs: 0,
        audioLevel: 0,
        encryptedPath: null,
        systemAudioActive,
        systemAudioWarning,
      }));

      startListening();

      // Transcription failure is non-fatal — audio still records fine.
      await invoke('start_transcription', {
        meeting_id: meeting_id,
        meetingId: meeting_id,
        model: null,
      }).catch((err: unknown) => {
        setState((s) => ({ ...s, error: `Transcription unavailable: ${err}` }));
      });

      // Pulse window opens automatically; transcript overlay is user-triggered
      await invoke('open_pulse_window', { meeting_id: meeting_id, meetingId: meeting_id }).catch(
        () => {}
      );
    } catch (e) {
      const msg = String(e);
      if (msg.toLowerCase().includes('already recording')) {
        // Rust has an active recording that React lost track of (e.g. hot-reload).
        // Sync state from Rust and surface the Pulse window.
        const id = await invoke<string | null>('get_active_meeting_id').catch(() => null);
        if (id) {
          setState((s) => ({ ...s, status: 'recording', meetingId: id, error: null }));
          startListening();
          await invoke('open_pulse_window', { meeting_id: id, meetingId: id }).catch(() => {});
        }
        return;
      }
      // start_recording itself failed — clean up and reset to idle
      if (recordingStarted) {
        await invoke('stop_recording').catch(() => {});
      }
      setState((s) => ({ ...s, status: 'idle', error: msg }));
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
      const res = await invoke<{ meetingId: string; path: string }>('stop_recording');
      const followupId = res.meetingId;
      const encPath = res.path;
      void invoke('run_meeting_followup', {
        meeting_id: followupId,
        meetingId: followupId,
        encrypted_path: encPath,
        encryptedPath: encPath,
      }).catch((err: unknown) => {
        setState((s) => ({
          ...s,
          error: `Recap follow-up failed to start: ${String(err)}. You can retry from the session Recap tab.`,
        }));
      });
      // Rust emits "recording-stopped" here — other windows sync via the listener above.
      await invoke('close_overlay_window').catch(() => {});
      await invoke('close_pulse_window').catch(() => {});
      setState((s) => ({
        ...s,
        status: 'stopped',
        audioLevel: 0,
        encryptedPath: res.path,
        meetingId: null,
        systemAudioActive: false,
        systemAudioWarning: null,
        transcriptionBackend: null,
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

  const dismissError = useCallback(() => {
    setState((s) => ({ ...s, error: null }));
  }, []);

  return { ...state, start, stop, pause, resume, dismissSystemAudioWarning, dismissError };
}
