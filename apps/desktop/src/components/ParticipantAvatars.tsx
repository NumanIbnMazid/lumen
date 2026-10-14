import { useMemo } from 'react';
import { useSpeakers } from '../hooks/useSpeakers.js';
import { useStickySpeakerNumbering } from '../hooks/useStickySpeakerNumbering.js';
import { pluralize } from '../lib/pluralize.js';
import { speakerChipLabel, speakerNumberingOrder } from '../lib/speakerDisplay.js';
import { SpeakerAvatar } from './SpeakerAvatar.js';

/**
 * Overlapping participant-avatar stack — shows *who* was in a meeting at a
 * glance. Colour-coded per speaker, sharing the transcript's palette +
 * "Speaker N" numbering so a voice keeps one identity everywhere (the detail
 * header, the meetings list, anywhere participants are summarised).
 *
 * Isolated so `useSpeakers` re-renders only this subtree, and reused across
 * surfaces instead of re-implemented — the meetings list mounts one per
 * visible row (a bounded, per-page `speakers_list` read).
 */
export function ParticipantAvatars({
  meetingId,
  limit = 5,
  size = 22,
}: {
  meetingId: string | null;
  limit?: number;
  size?: number;
}) {
  const { speakers } = useSpeakers(meetingId);
  // Sticky, like every other speaker surface — an avatar whose colour differs
  // from its own transcript rows is the same divergence as a wrong number.
  const order = useStickySpeakerNumbering(
    meetingId,
    useMemo(() => speakerNumberingOrder(speakers), [speakers])
  );
  const byId = useMemo(() => new Map(speakers.map((s) => [s.id, s])), [speakers]);
  if (speakers.length === 0) return null;
  // The order also holds speakers this view cannot draw (one the list is resting): they take
  // no avatar and are not counted in the "+N".
  const drawn = order.filter((sid) => byId.has(sid));
  const shown = drawn.slice(0, limit);
  const extra = drawn.length - shown.length;
  return (
    <div className="flex items-center" aria-label={pluralize(speakers.length, 'speaker')}>
      {shown.map((sid, i) => {
        const s = byId.get(sid);
        if (!s) return null;
        const label = speakerChipLabel(s, order);
        return (
          <span
            key={sid}
            className={i > 0 ? '-ml-1.5' : ''}
            style={{ zIndex: shown.length - i }}
            title={label}
          >
            <SpeakerAvatar name={label} speakerId={s.id} order={order} size={size} />
          </span>
        );
      })}
      {extra > 0 ? (
        <span
          className="-ml-1.5 flex items-center justify-center rounded-full px-1.5 text-[10px] font-medium"
          style={{
            height: size,
            background: 'var(--lumen-glass-fill-strong)',
            border: '1px solid var(--lumen-glass-border)',
            color: 'var(--lumen-text-tertiary)',
          }}
        >
          +{extra}
        </span>
      ) : null}
    </div>
  );
}
