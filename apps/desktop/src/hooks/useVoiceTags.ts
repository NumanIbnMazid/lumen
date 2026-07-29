import { useCallback, useMemo, useRef } from 'react';
import { type Sentence, speakerOrder } from '../lib/transcript.js';
import { mergeVoiceTagOrder, voiceTagForSpeaker } from '../lib/voiceTag.js';

/**
 * Module-level voice-tag order, keyed by meeting — the same shape, and for the
 * same reason, as `useStickySpeakerNumbering`'s sticky order: a component
 * remount mid-meeting must KEEP the alphabet instead of recomputing it
 * (per-component state was the original churn bug).
 *
 * That remount is not hypothetical for this feature: `Pulse` renders the
 * caption core conditionally on `showTranscript`, so every Captions
 * collapse/expand unmounts it. With per-component state, an auto-heal that
 * rewrote an early row's speaker made the next mount recompute
 * first-appearance from the healed transcript and swap two people's letters.
 *
 * Only the CURRENT meeting's order is retained; a different meeting clears it,
 * so letters can never bleed from one meeting into the next.
 */
let sharedMeetingId: string | null | undefined;
let sharedOrder: string[] = [];

/**
 * How many letters a surface may spend (LUM-0154).
 *
 * LIVE capture is budgeted: the acoustic hypothesis set is still growing, so an
 * unbounded alphabet would burn a letter on every transient cluster and the
 * markers would stop meaning anything. `maxSpeakers` is the natural bound.
 *
 * A FINISHED meeting is not budgeted. Its speaker set is terminal, nothing can
 * flicker, and the cap was actively harmful: on the owner's two real meetings
 * the persisted `speaker` table already holds exactly 20 rows against a budget
 * of 20 — and LUM-0146 raises that to ~53 — so `useVoiceTagResolver` fell
 * through to `'?'` for precisely the unpromoted rows the marker exists to tell
 * apart.
 */
export function voiceTagBudgetForSurface(opts: {
  isLiveCapture: boolean;
  configuredMaxSpeakers: number | null | undefined;
}): number {
  if (!opts.isLiveCapture) return Number.POSITIVE_INFINITY;
  return opts.configuredMaxSpeakers ?? 0;
}

/**
 * Stable resolver for per-speaker voice tags (LUM-0134).
 *
 * The order is derived from the TRANSCRIPT's own first-appearance sequence, not
 * from the backend speaker projection: the whole point of the tag is to
 * distinguish speakers the projection has not promoted yet, and those ids are
 * absent from the numbering order by construction.
 *
 * `finalSentences` MUST be the raw grouped finals, never a view-filtered list.
 * `coalesceTrailingProvisionalTurn` hides a short unresolved run by folding it
 * into an adjacent confirmed turn; feeding that trimmed list in here made the
 * main window skip a letter Pulse had already spent, so the same person was
 * `C` in Pulse and `B` in the main window. A spent-but-unrendered letter is
 * the intended trade — `mergeVoiceTagOrder` is append-only precisely so a
 * retired cluster keeps its retired letter rather than handing it to someone
 * else.
 *
 * Cross-window scope: this module-level state is per JS realm, and Pulse is a
 * separate Tauri webview with its own module instance. The two windows agree
 * because they fold the SAME input with the same append-only, idempotent
 * merge — not because they share this variable.
 *
 * The returned callback is referentially stable (it reads through a ref), so
 * it can be threaded into the memoised caption/tail components without
 * reconciling the transcript prefix on every final.
 */
export function useVoiceTagResolver(
  meetingId: string | null | undefined,
  finalSentences: Sentence[],
  eligibleSpeakerIds?: ReadonlySet<string>,
  maxTags = Number.POSITIVE_INFINITY
): (speakerId: string | null) => string | null {
  const order = useMemo(() => {
    // A different meeting starts a fresh alphabet; the same meeting only ever
    // appends. Idempotent, so a StrictMode double-invoke, a remount, or a
    // second live surface folding the same finals is a no-op.
    if (sharedMeetingId !== meetingId) {
      sharedMeetingId = meetingId;
      sharedOrder = [];
    }
    sharedOrder = mergeVoiceTagOrder(
      sharedOrder,
      speakerOrder(finalSentences),
      eligibleSpeakerIds,
      maxTags
    );
    return sharedOrder;
  }, [meetingId, finalSentences, eligibleSpeakerIds, maxTags]);

  const orderRef = useRef(order);
  orderRef.current = order;
  const admissionRef = useRef({ eligibleSpeakerIds, maxTags });
  admissionRef.current = { eligibleSpeakerIds, maxTags };

  return useCallback((speakerId: string | null) => {
    if (!speakerId) return null;
    const currentOrder = orderRef.current;
    const { eligibleSpeakerIds: eligible, maxTags: configuredMax } = admissionRef.current;
    // Legacy/unbounded callers keep the old behavior. Production live
    // surfaces pass the evidence-ranked backend projection.
    if (!eligible) return voiceTagForSpeaker(speakerId, currentOrder);
    if (currentOrder.includes(speakerId)) return voiceTagForSpeaker(speakerId, currentOrder);

    const limit = Number.isFinite(configuredMax)
      ? Math.max(0, Math.floor(configuredMax))
      : Number.POSITIVE_INFINITY;
    // The one in-flight partial may be admitted by the backend just before
    // its first final lands. Preview its eventual next slot to avoid a
    // question-mark → letter → different-letter flicker.
    if (eligible.has(speakerId) && currentOrder.length < limit) {
      return voiceTagForSpeaker(speakerId, currentOrder);
    }
    // A raw acoustic hypothesis rejected by the authoritative projection is
    // not a distinct participant identity. Preserve an accessible signal
    // without spending an unbounded alphabet.
    return '?';
  }, []);
}

/** Test-only: clear the module-level tag order between test cases. */
export function resetVoiceTagOrderForTests(): void {
  sharedMeetingId = undefined;
  sharedOrder = [];
}
