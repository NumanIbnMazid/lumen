import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect, useMemo, useState } from 'react';
import {
  assignedSpeakerName,
  speakerIdentityGapLabel,
  speakerNumberingOrder,
} from '../lib/speakerDisplay.js';
import {
  publishSpeakerNumberingOrder,
  retainSpeakerNumberingOrder,
} from '../lib/speakerNumberingSource.js';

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

function normalizedSourceAlias(raw: string | null | undefined): string | null {
  const value = raw?.trim().toLowerCase();
  return value ? value : null;
}

function speakerSourceState(speaker: Speaker): {
  value: string;
  conflicted: boolean;
  snake: string | null;
  camel: string | null;
} {
  const snake = normalizedSourceAlias(speaker.match_source);
  const camel = normalizedSourceAlias(speaker.matchSource);
  const conflicted = snake !== null && camel !== null && snake !== camel;
  return {
    value: conflicted ? 'provisional' : (camel ?? snake ?? 'unknown'),
    conflicted,
    snake,
    camel,
  };
}

/**
 * Normalize the dual snake/camel wire aliases once. Conflicting aliases are a
 * hostile/invalid boundary shape and fail closed as provisional evidence.
 */
export function normalizedSpeakerMatchSource(speaker: Speaker): string {
  return speakerSourceState(speaker).value;
}

/**
 * A speaker that had a number and is not on show for now (LUM-0329): while a meeting runs,
 * one that holds less than the bar as it stands and has gone silent. The backend marks it
 * `resting`. It reads "Unknown speaker" like a provisional one, and keeps its place in the
 * numbering, so nobody else's number moves and its own comes back with its next line.
 */
export function speakerIsResting(speaker: Speaker): boolean {
  return normalizedSpeakerMatchSource(speaker) === 'resting';
}

/** A speaker kept off the speaker list: never promoted, or resting. */
export function speakerIsProvisional(speaker: Speaker): boolean {
  const source = normalizedSpeakerMatchSource(speaker);
  return source === 'provisional' || source === 'resting';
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
    const name = assignedSpeakerName(s);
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
    // Only assigned names — raw diarization labels (S1, S2) belong in
    // `speaker.label` and are rendered as "Speaker N" via speakerCaptionName.
    if (name) map.set(s.id, name);
  }
  return map;
}

export interface SpeakerDisplayProjection {
  /** Confirmed/durable participants allowed into speaker rails and pickers. */
  speakers: Speaker[];
  /** Evidence-backed row owners that may receive a stable neutral voice tag. */
  provisionalSpeakerIds: Set<string>;
  /**
   * The speakers the "Speaker N" numbers run over: the shown ones and the resting ones, in
   * order of first appearance. A resting speaker is in `provisionalSpeakerIds` too.
   */
  numberingOrder: string[];
  /** Row-label policy, including durable known identities and neutral gaps. */
  speakerMap: Map<string, string>;
  speakerStatusMap: Map<string, SpeakerRecognitionStatus>;
  /**
   * Row owner id → stable presentation identity used only for adjacency chrome.
   * Two acoustic clusters linked to one saved voice share a value; anonymous
   * clusters keep separate values even when their rendered labels match.
   */
  speakerContinuationMap: Map<string, string>;
}

/**
 * Build the presentation-only identity used to suppress repeated speaker
 * headers. This never changes backend turn membership or text placement.
 *
 * A saved profile is the canonical person identity. A provisional row is not
 * allowed to claim profile fields, even if a hostile/impossible payload carries
 * them, so it remains scoped to its own opaque row id. Prefixes prevent a raw
 * row id from colliding with a profile id that happens to contain the same
 * bytes.
 */
export function buildSpeakerContinuationMap(rawSpeakers: Speaker[]): Map<string, string> {
  const map = new Map<string, string>();
  for (const speaker of rawSpeakers) {
    const speakerId = speaker.id.trim();
    if (!speakerId) continue;
    const profileId = speakerIsProvisional(speaker) ? '' : speaker.voice_profile_id?.trim();
    map.set(speakerId, profileId ? `profile:${profileId}` : `speaker:${speakerId}`);
  }
  return map;
}

/**
 * Project one backend speaker snapshot into the four display channels.
 *
 * Keeping this as one pure boundary prevents the participant rail, transcript
 * labels, neutral voice-tag eligibility, and recognition provenance from
 * silently applying different promotion rules. The backend snapshot is already
 * row-evidence scoped; a keyless/ambiguous observation has no speaker row and
 * therefore cannot be admitted or named here.
 */
export function projectSpeakersForDisplay(rawSpeakers: Speaker[]): SpeakerDisplayProjection {
  const speakers: Speaker[] = [];
  const numbered: Speaker[] = [];
  const provisionalSpeakerIds = new Set<string>();
  const speakerStatusMap = new Map<string, SpeakerRecognitionStatus>();

  for (const speaker of rawSpeakers) {
    if (speakerIsProvisional(speaker)) provisionalSpeakerIds.add(speaker.id);
    else speakers.push(speaker);
    if (!speakerIsProvisional(speaker) || speakerIsResting(speaker)) numbered.push(speaker);
    speakerStatusMap.set(
      speaker.id,
      speakerRecognitionStatus(normalizedSpeakerMatchSource(speaker))
    );
  }

  return {
    speakers,
    provisionalSpeakerIds,
    numberingOrder: speakerNumberingOrder(numbered),
    speakerMap: buildSpeakerNameMap(rawSpeakers),
    speakerStatusMap,
    speakerContinuationMap: buildSpeakerContinuationMap(rawSpeakers),
  };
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
    const xSource = speakerSourceState(x);
    const ySource = speakerSourceState(y);
    if (xSource.value !== ySource.value || xSource.conflicted !== ySource.conflicted) return false;
    // Matching snake/camel duplicates are semantically the same as one alias.
    // Once a payload is conflicting, retain both fields in equality so a
    // masked hostile-field change cannot be swallowed as an identical event.
    if (
      (xSource.conflicted || ySource.conflicted) &&
      (xSource.snake !== ySource.snake || xSource.camel !== ySource.camel)
    ) {
      return false;
    }
  }
  return true;
}

const EMPTY_SPEAKERS: Speaker[] = [];
const SPEAKER_LISTENER_MAX_ATTEMPTS = 3;
const SPEAKER_LISTENER_RETRY_MS = 25;

export function useSpeakers(meetingId: string | null) {
  const [speakerSnapshot, setSpeakerSnapshot] = useState<{
    meetingId: string | null;
    rows: Speaker[];
  }>({ meetingId: null, rows: EMPTY_SPEAKERS });

  useEffect(() => {
    if (!meetingId) {
      setSpeakerSnapshot((previous) =>
        previous.meetingId === null && previous.rows.length === 0
          ? previous
          : { meetingId: null, rows: EMPTY_SPEAKERS }
      );
      return;
    }
    let cancelled = false;
    const unlistens: Array<() => void> = [];
    let observedRevision = 0;
    let requestRevision = 0;
    let listenersReady = false;
    let retryTimer: ReturnType<typeof setTimeout> | null = null;
    let resolveRetryWait: (() => void) | null = null;

    const load = () => {
      const request = ++requestRevision;
      const observedAtStart = observedRevision;
      invoke<Speaker[]>('speakers_list', { meeting_id: meetingId, meetingId })
        .then((rows) => {
          if (cancelled) return;
          // A speaker event after this request began proves its response may
          // predate a newer canonical profile link. Likewise, an older request
          // resolving after a newer one must never put provisional ownership
          // back on screen.
          if (observedAtStart !== observedRevision || request !== requestRevision) return;
          setSpeakerSnapshot((previous) =>
            previous.meetingId === meetingId && speakerListsEqual(previous.rows, rows)
              ? previous
              : { meetingId, rows }
          );
        })
        .catch(() => {});
    };

    let debounceTimer: ReturnType<typeof setTimeout> | null = null;
    const scheduleLoad = (payload: string) => {
      if (cancelled || payload !== meetingId) return;
      observedRevision += 1;
      if (!listenersReady) return;
      if (debounceTimer) clearTimeout(debounceTimer);
      // Coalesce bursty speaker events during live diarization (S2, S3, … land
      // within milliseconds) into one `speakers_list` round-trip. Keep this
      // short so partial tail badges refresh quickly on speaker turns.
      debounceTimer = setTimeout(() => {
        debounceTimer = null;
        if (!cancelled) load();
      }, 80);
    };

    const registerAttempt = async (): Promise<boolean> => {
      const results = await Promise.allSettled(
        (['speaker-updated', 'speaker-heal'] as const).map((event) =>
          listen<string>(event, ({ payload }) => scheduleLoad(payload))
        )
      );
      const successful = results.flatMap((result) =>
        result.status === 'fulfilled' ? [result.value] : []
      );
      if (cancelled || results.some((result) => result.status === 'rejected')) {
        for (const unlisten of successful) unlisten();
        return false;
      }
      unlistens.push(...successful);
      return true;
    };

    const waitForRetry = (): Promise<void> =>
      new Promise((resolve) => {
        if (cancelled) {
          resolve();
          return;
        }
        resolveRetryWait = resolve;
        retryTimer = setTimeout(() => {
          retryTimer = null;
          resolveRetryWait = null;
          resolve();
        }, SPEAKER_LISTENER_RETRY_MS);
      });

    // Establish both event channels before taking the initial snapshot. An
    // update emitted in the opposite order used to fall into the gap between
    // `speakers_list` and `listen`, leaving the old profile link until another
    // unrelated speaker event happened.
    void (async () => {
      for (let attempt = 0; attempt < SPEAKER_LISTENER_MAX_ATTEMPTS; attempt += 1) {
        const registered = await registerAttempt();
        if (cancelled) return;
        if (registered) {
          listenersReady = true;
          load();
          return;
        }
        if (attempt + 1 < SPEAKER_LISTENER_MAX_ATTEMPTS) await waitForRetry();
      }
    })();

    return () => {
      cancelled = true;
      if (debounceTimer) clearTimeout(debounceTimer);
      if (retryTimer) clearTimeout(retryTimer);
      retryTimer = null;
      resolveRetryWait?.();
      resolveRetryWait = null;
      for (const unlisten of unlistens) unlisten();
      unlistens.length = 0;
    };
  }, [meetingId]);

  // While this hook is mounted the meeting has a reader, and its published order is kept.
  useEffect(() => (meetingId ? retainSpeakerNumberingOrder(meetingId) : undefined), [meetingId]);

  const loaded = speakerSnapshot.meetingId === meetingId;
  const currentRows = loaded ? speakerSnapshot.rows : EMPTY_SPEAKERS;
  return useMemo(() => {
    const projection = projectSpeakersForDisplay(currentRows);
    // Every view of this meeting numbers its speakers from this one order (LUM-0329). Only a
    // list this hook has loaded is an order: a reader that has just mounted knows nothing
    // yet, and must not blank the order another reader of the meeting published.
    if (meetingId && loaded) publishSpeakerNumberingOrder(meetingId, projection.numberingOrder);
    return projection;
  }, [currentRows, meetingId, loaded]);
}
