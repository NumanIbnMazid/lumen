import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useMemo, useState } from 'react';

export interface Speaker {
  id: string;
  meeting_id: string;
  meetingId?: string;
  label: string;
  name: string | null;
  match_source: string;
  matchSource?: string;
}

export function useSpeakers(meetingId: string | null) {
  const [speakers, setSpeakers] = useState<Speaker[]>([]);

  useEffect(() => {
    if (!meetingId) {
      setSpeakers([]);
      return;
    }
    let cancelled = false;
    let unlisten: (() => void) | null = null;

    const load = () => {
      invoke<Speaker[]>('get_speakers', { meeting_id: meetingId, meetingId })
        .then((rows) => {
          if (cancelled) return;
          setSpeakers(rows);
        })
        .catch(() => {});
    };

    load();
    listen<string>('speaker-updated', ({ payload }) => {
      if (cancelled || payload !== meetingId) return;
      load();
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });

    return () => {
      cancelled = true;
      unlisten?.();
      unlisten = null;
    };
  }, [meetingId]);

  const speakerMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const s of speakers) {
      map.set(s.id, s.name?.trim() || s.label);
    }
    return map;
  }, [speakers]);

  const speakerStatusMap = useMemo(() => {
    const map = new Map<string, 'auto' | 'manual' | 'unknown'>();
    for (const s of speakers) {
      const raw = (s.matchSource ?? s.match_source ?? 'unknown').toLowerCase();
      const status: 'auto' | 'manual' | 'unknown' =
        raw === 'auto' ? 'auto' : raw === 'manual' ? 'manual' : 'unknown';
      map.set(s.id, status);
    }
    return map;
  }, [speakers]);

  return { speakers, speakerMap, speakerStatusMap };
}
