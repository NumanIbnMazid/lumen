import { useMemo } from 'react';
import { stickyNumberingOrder } from '../lib/speakerDisplay.js';

/**
 * Module-level sticky order, keyed by meeting. Shared across EVERY live
 * surface (transcript, caption core, Pulse) so all views number the same
 * person identically, and a component remount mid-meeting keeps the numbering
 * instead of resetting it (per-component state was the original churn bug).
 * Only the current meeting's order is retained; switching meetings resets it.
 */
let sharedMeetingId: string | null | undefined;
let sharedOrder: string[] = [];

/**
 * Makes a live "Speaker N" numbering order sticky for the lifetime of the
 * MEETING (LUM-0055 label-churn fix): once an id is numbered, it keeps that
 * number even when backend fork/merge/evidence-filtering removes or reorders
 * it in later snapshots — across all mounted live views. Resets when
 * `meetingId` changes.
 */
export function useStickySpeakerNumbering(
  meetingId: string | null | undefined,
  incoming: string[]
): string[] {
  return useMemo(() => {
    if (sharedMeetingId !== meetingId) {
      sharedMeetingId = meetingId;
      sharedOrder = [];
    }
    sharedOrder = stickyNumberingOrder(sharedOrder, incoming);
    return sharedOrder;
  }, [meetingId, incoming]);
}

/** Test-only: clear the module-level sticky state between test cases. */
export function resetStickySpeakerNumberingForTests(): void {
  sharedMeetingId = undefined;
  sharedOrder = [];
}
