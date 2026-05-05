import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';

export interface SpeakerRow {
  id: string;
  meetingId: string;
  label: string;
  name: string | null;
  voiceProfileId: string | null;
  createdAt: number;
}

export interface SummarySectionRow {
  title: string;
  content: string;
}

export interface SummaryTimestampRow {
  label: string;
  timeS: number;
}

export interface SummaryRow {
  id: string;
  meetingId: string;
  title: string;
  template: string;
  provider: string;
  sections: SummarySectionRow[];
  actionItems: string[];
  keyTimestamps: SummaryTimestampRow[];
  createdAt: number;
}

export type MeetingFlowStatus =
  | 'idle'
  | 'recording'
  | 'processing'
  | 'naming'
  | 'summarizing'
  | 'done';

interface MeetingFlowState {
  status: MeetingFlowStatus;
  meetingId: string | null;
  encryptedPath: string | null;
  speakers: SpeakerRow[];
  summary: SummaryRow | null;
  error: string | null;
}

interface UseMeetingFlowReturn extends MeetingFlowState {
  startDiarization: () => Promise<void>;
  assignSpeakerName: (speakerId: string, name: string) => Promise<void>;
  startSummary: (template: string) => Promise<void>;
  reset: () => void;
}

export function useMeetingFlow(
  meetingId: string | null,
  encryptedPath: string | null
): UseMeetingFlowReturn {
  const [state, setState] = useState<MeetingFlowState>({
    status: 'idle',
    meetingId,
    encryptedPath,
    speakers: [],
    summary: null,
    error: null,
  });

  // Keep meetingId/encryptedPath in sync when props change (e.g. after stop_recording).
  useEffect(() => {
    setState((s) => ({
      ...s,
      meetingId,
      encryptedPath,
      status: encryptedPath && s.status === 'recording' ? 'idle' : s.status,
    }));
  }, [meetingId, encryptedPath]);

  const unlistenRefs = useRef<Array<() => void>>([]);

  useEffect(() => {
    const cleanup = unlistenRefs.current;
    return () => {
      for (const fn of cleanup) fn();
    };
  }, []);

  useEffect(() => {
    let active = true;

    const setup = async () => {
      const unlisten1 = await listen<{ meeting_id: string; speaker_count: number }>(
        'diarization-complete',
        async ({ payload }) => {
          if (!active || payload.meeting_id !== meetingId) return;
          const speakers = await invoke<SpeakerRow[]>('get_speakers', {
            meetingId: payload.meeting_id,
          });
          setState((s) => ({ ...s, status: 'naming', speakers, error: null }));
        }
      );

      const unlisten2 = await listen<{ meeting_id: string; summary_id: string }>(
        'summary-complete',
        async ({ payload }) => {
          if (!active || payload.meeting_id !== meetingId) return;
          const summary = await invoke<SummaryRow | null>('get_summary', {
            meetingId: payload.meeting_id,
          });
          setState((s) => ({ ...s, status: 'done', summary, error: null }));
        }
      );

      unlistenRefs.current = [unlisten1, unlisten2];
    };

    setup().catch(console.error);
    return () => {
      active = false;
    };
  }, [meetingId]);

  const startDiarization = useCallback(async () => {
    if (!meetingId || !encryptedPath) return;
    setState((s) => ({ ...s, status: 'processing', error: null }));
    try {
      await invoke('run_diarization', { meetingId, encryptedPath });
    } catch (e) {
      setState((s) => ({ ...s, status: 'idle', error: String(e) }));
    }
  }, [meetingId, encryptedPath]);

  const assignSpeakerName = useCallback(async (speakerId: string, name: string) => {
    await invoke('assign_speaker_name', { speakerId, name });
    setState((s) => ({
      ...s,
      speakers: s.speakers.map((sp) => (sp.id === speakerId ? { ...sp, name } : sp)),
    }));
  }, []);

  const startSummary = useCallback(
    async (template: string) => {
      if (!meetingId) return;
      setState((s) => ({ ...s, status: 'summarizing', error: null }));
      try {
        await invoke('generate_summary', { meetingId, template });
      } catch (e) {
        setState((s) => ({ ...s, status: 'naming', error: String(e) }));
      }
    },
    [meetingId]
  );

  const reset = useCallback(() => {
    setState({
      status: 'idle',
      meetingId: null,
      encryptedPath: null,
      speakers: [],
      summary: null,
      error: null,
    });
  }, []);

  return { ...state, startDiarization, assignSpeakerName, startSummary, reset };
}
