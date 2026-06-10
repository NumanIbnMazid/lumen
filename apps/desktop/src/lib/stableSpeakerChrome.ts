import { useCallback, useRef } from 'react';
import type { Speaker } from '../hooks/useSpeakers.js';
import { speakerCaptionName } from './speakerDisplay.js';
import type { SpeakerChrome } from './transcript.js';
import { speakerColor } from './transcript.js';

export type SpeakerMatchStatus = 'auto' | 'manual' | 'unknown';

/** Fingerprint for rare speaker-label refreshes without unstable render callbacks. */
export function speakerLabelsFingerprint(speakers: readonly Speaker[]): string {
  return speakers.map((s) => `${s.id}:${s.name?.trim() ?? ''}:${s.label}`).join('|');
}

/**
 * Speaker label/color resolvers that read through refs so `renderRow` and tail
 * props stay referentially stable while live diarization updates names/order.
 * Pulse uses this with `useSpeakers` so assigned names appear without prefix
 * reconciliation on every partial event.
 */
export function useStableSpeakerChromeResolvers(
  order: string[],
  speakerMap: Map<string, string>,
  speakerStatusMap: Map<string, SpeakerMatchStatus>
) {
  const orderRef = useRef(order);
  const mapRef = useRef(speakerMap);
  const statusRef = useRef(speakerStatusMap);
  orderRef.current = order;
  mapRef.current = speakerMap;
  statusRef.current = speakerStatusMap;

  const speakerName = useCallback(
    (sid: string | null) => speakerCaptionName(sid, mapRef.current, orderRef.current),
    []
  );
  const color = useCallback((sid: string | null) => speakerColor(sid, orderRef.current), []);
  const speakerMetaTitle = useCallback((sid: string | null) => {
    const speakerStatus = sid ? statusRef.current.get(sid) || 'unknown' : 'unknown';
    if (speakerStatus === 'auto') return 'Recognised voice';
    if (speakerStatus === 'manual') return 'Confirmed speaker';
    return 'Unidentified speaker';
  }, []);

  return { speakerName, color, speakerMetaTitle };
}

export function stableSpeakerChromeForOrder(
  order: string[],
  speakerMap: Map<string, string>,
  speakerStatusMap: Map<string, SpeakerMatchStatus>
): {
  speakerName: (sid: string | null) => string;
  color: (sid: string | null) => SpeakerChrome;
  speakerMetaTitle: (sid: string | null) => string;
} {
  return {
    speakerName: (sid) => speakerCaptionName(sid, speakerMap, order),
    color: (sid) => speakerColor(sid, order),
    speakerMetaTitle: (sid) => {
      const speakerStatus = sid ? speakerStatusMap.get(sid) || 'unknown' : 'unknown';
      if (speakerStatus === 'auto') return 'Recognised voice';
      if (speakerStatus === 'manual') return 'Confirmed speaker';
      return 'Unidentified speaker';
    },
  };
}
