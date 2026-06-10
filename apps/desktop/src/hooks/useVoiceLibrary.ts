import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useState } from 'react';

export interface VoiceLibraryProfile {
  id: string;
  name: string;
}

/**
 * Full voice library — every enrolled profile, not limited to the current meeting.
 * Cross-session assignment should let users pick any saved voice.
 */
export function useVoiceLibraryProfiles(): VoiceLibraryProfile[] {
  const [rows, setRows] = useState<VoiceLibraryProfile[]>([]);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | null = null;

    const load = () => {
      void invoke<VoiceLibraryProfile[]>('list_voice_library_profiles')
        .then((list) => {
          if (!cancelled) setRows(list ?? []);
        })
        .catch(() => {
          if (!cancelled) setRows([]);
        });
    };

    load();
    void listen<string>('speaker-updated', () => load()).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  return rows;
}
