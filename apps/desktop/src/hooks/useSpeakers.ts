import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useMemo, useState } from 'react';
import { speakerIdentityGapLabel } from '../lib/speakerDisplay.js';

export interface Speaker {
  id: string;
  meeting_id: string;
  meetingId?: string;
  label: string;
  name: string | null;
  /**
   * UUID of the linked `voice_profile` row, or null when this diarized
   * cluster has not been tied to a saved voice yet. Lets the per-sentence
   * assignment dropdown deduplicate "Alice (meeting speaker)" against
   * "Alice (voice library)" without showing two equivalent options.
   *
   * The Rust `SpeakerRow` struct does NOT use `#[serde(rename_all =
   * "camelCase")]`, so the wire field is `voice_profile_id`.
   */
  voice_profile_id?: string | null;
  match_source: string;
  matchSource?: string;
  /** Milliseconds when this diarization row was first seen — drives stable "Speaker N" labels. */
  created_at?: number;
  createdAt?: number;
}

export function speakerIsProvisional(speaker: Speaker): boolean {
  return (speaker.matchSource ?? speaker.match_source ?? '').toLowerCase() === 'provisional';
}

/**
 * Structural equality on the fields we actually render. The backend
 * occasionally re-emits identical speaker lists (during live recording,
 * for example, when the Rust path keeps the `speaker-updated` event for
 * brand-new speakers only — but other code paths may still kick the
 * channel without a real change). Without this dedupe, `setSpeakers`
 * would receive a new array reference every time and React would
 * propagate the change through `useTranscript`, `LiveTranscript`, and
 * the glass-wrapped transcript section. On Windows WebView2 that shows
 * up as a faint periodic blink.
 */
export type SpeakerRecognitionStatus = 'auto' | 'manual' | 'unknown';

/**
 * Map a raw `speaker.match_source` value to the provenance the UI renders.
 *
 * The Rust identity lattice writes `voice_library` for auto-recognized
 * speakers (see `speaker_engine::Identity::match_source`); some legacy callers
 * used `auto`. Both mean "the machine guessed this" and must render as `auto`
 * so the UI can prompt the user to double-check the attribution. Manual
 * corrections write `manual`; anything else (including `unknown`) is
 * unattributed.
 */
export function speakerRecognitionStatus(raw: string | null | undefined): SpeakerRecognitionStatus {
  const value = (raw ?? 'unknown').toLowerCase();
  if (value === 'auto' || value === 'voice_library') return 'auto';
  if (value === 'manual') return 'manual';
  return 'unknown';
}

/**
 * Speaker id → the name {@link speakerCaptionName} should print, or the
 * `unpromoted` identity-gap label for a cluster the backend has not promoted.
 *
 * Extracted from {@link useSpeakers} so the label policy can be exercised
 * without a React renderer. The LUM-0154 synthetic harness calls THIS function,
 * not a copy, so production and regression policy cannot drift.
 */
export function buildSpeakerNameMap(rawSpeakers: Speaker[]): Map<string, string> {
  const map = new Map<string, string>();
  for (const s of rawSpeakers) {
    if (speakerIsProvisional(s)) {
      // The `unpromoted` entry of the identity-gap table, not a literal and not
      // the `unattributed` one: a provisional cluster is a voice the engine has
      // heard and cannot yet vouch for, which is a different statement from
      // "these words belong to no voice at all". Both entries hold the same
      // words today (see `SpeakerIdentityGap`), so naming the right one is what
      // keeps this row pointing at the right entry if they ever diverge.
      //
      // `isUnknownSpeakerLabel` (LUM-0134) decides whether a row shows its voice
      // tag, and it is set membership over that same table — so a copy change
      // here cannot silently drop the tag, which a drifting literal would.
      //
      // Provisional stays on the sentinel after the meeting ends (LUM-0154).
      // A cluster is acoustic evidence, not proof of a new person. Numbering it
      // would invent a participant and can split one real person across two
      // visible labels.
      map.set(s.id, speakerIdentityGapLabel('unpromoted'));
      continue;
    }
    const name = s.name?.trim();
    // Only assigned names — raw diarization labels (S1, S2) belong in
    // `speaker.label` and are rendered as "Speaker N" via speakerCaptionName.
    if (name) map.set(s.id, name);
  }
  return map;
}

export function speakerListsEqual(a: Speaker[], b: Speaker[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    const x = a[i];
    const y = b[i];
    if (!x || !y) return false;
    if (x.id !== y.id) return false;
    if (x.label !== y.label) return false;
    if ((x.name ?? null) !== (y.name ?? null)) return false;
    if ((x.voice_profile_id ?? null) !== (y.voice_profile_id ?? null)) return false;
    const xSource = x.matchSource ?? x.match_source ?? null;
    const ySource = y.matchSource ?? y.match_source ?? null;
    if (xSource !== ySource) return false;
  }
  return true;
}

export function useSpeakers(meetingId: string | null) {
  const [rawSpeakers, setRawSpeakers] = useState<Speaker[]>([]);

  useEffect(() => {
    if (!meetingId) {
      setRawSpeakers([]);
      return;
    }
    let cancelled = false;
    let unlisten: (() => void) | null = null;

    const load = () => {
      invoke<Speaker[]>('speakers_list', { meeting_id: meetingId, meetingId })
        .then((rows) => {
          if (cancelled) return;
          setRawSpeakers((prev) => (speakerListsEqual(prev, rows) ? prev : rows));
        })
        .catch(() => {});
    };

    load();
    let debounceTimer: ReturnType<typeof setTimeout> | null = null;
    listen<string>('speaker-updated', ({ payload }) => {
      if (cancelled || payload !== meetingId) return;
      if (debounceTimer) clearTimeout(debounceTimer);
      // Coalesce bursty speaker events during live diarization (S2, S3, … land
      // within milliseconds) into one `speakers_list` round-trip. Keep this
      // short so partial tail badges refresh quickly on speaker turns.
      debounceTimer = setTimeout(() => {
        debounceTimer = null;
        if (!cancelled) load();
      }, 80);
    }).then((fn) => {
      if (cancelled) fn();
      else unlisten = fn;
    });

    return () => {
      cancelled = true;
      if (debounceTimer) clearTimeout(debounceTimer);
      unlisten?.();
      unlisten = null;
    };
  }, [meetingId]);

  const speakers = useMemo(
    () => rawSpeakers.filter((speaker) => !speakerIsProvisional(speaker)),
    [rawSpeakers]
  );

  // Keep the provisional identity state available to transcript numbering.
  // The visible speaker list intentionally filters these rows, but their ids
  // can still arrive on a live partial before the hypothesis is confirmed.
  const provisionalSpeakerIds = useMemo(
    () => new Set(rawSpeakers.filter(speakerIsProvisional).map((speaker) => speaker.id)),
    [rawSpeakers]
  );

  const speakerMap = useMemo(() => buildSpeakerNameMap(rawSpeakers), [rawSpeakers]);

  const speakerStatusMap = useMemo(() => {
    const map = new Map<string, SpeakerRecognitionStatus>();
    for (const s of rawSpeakers) {
      map.set(s.id, speakerRecognitionStatus(s.matchSource ?? s.match_source));
    }
    return map;
  }, [rawSpeakers]);

  return { speakers, provisionalSpeakerIds, speakerMap, speakerStatusMap };
}
