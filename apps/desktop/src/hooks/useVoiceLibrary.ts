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
    let debounce: ReturnType<typeof setTimeout> | null = null;

    const apply = (list: VoiceLibraryProfile[]) => {
      if (cancelled) return;
      // Keep the previous array reference when nothing changed, so consumers
      // (SpeakerQuickPicker memo, panels) don't re-render on a no-op reload.
      setRows((prev) => (profilesEqual(prev, list) ? prev : list));
    };
    const load = () => {
      void invoke<VoiceLibraryProfile[]>('list_voice_library_profiles')
        .then((list) => apply(list ?? []))
        .catch(() => apply([]));
    };
    // Coalesce `speaker-updated` bursts (S2, S3, … land within ms during live
    // diarization; the backend emits from many paths) into a single reload —
    // mirrors the debounced, reference-stable refresh in useSpeakers (LUM-0101 #3,
    // the recurring stale-event / redundant-IPC / flicker class).
    const scheduleLoad = () => {
      if (debounce) clearTimeout(debounce);
      debounce = setTimeout(load, 80);
    };

    load();
    void listen<string>('speaker-updated', () => scheduleLoad()).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });

    return () => {
      cancelled = true;
      if (debounce) clearTimeout(debounce);
      unlisten?.();
    };
  }, []);

  return rows;
}

/** Reference-stability helper: id+name equality over the profile list. */
function profilesEqual(a: VoiceLibraryProfile[], b: VoiceLibraryProfile[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    const x = a[i];
    const y = b[i];
    if (!x || !y || x.id !== y.id || x.name !== y.name) return false;
  }
  return true;
}
