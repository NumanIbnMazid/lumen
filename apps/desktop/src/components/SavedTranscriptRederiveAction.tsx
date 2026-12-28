import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';

/**
 * LUM-0224 option A — the control that lets a saved meeting benefit from a
 * later speaker fix.
 *
 * Where a row breaks (`turn_key`) and who owns it (`speaker_id`) were written
 * into `transcript_segment` at capture time and, until now, nothing ever
 * revisited them. So every speaker improvement shipped after a recording was
 * invisible for that recording — a gap that cost three rounds of debugging,
 * because the same saved meeting was reopened after each fix and showed the
 * same old result, exactly as it had to.
 *
 * This replaces `SavedTranscriptEngineNote`, which stated that limitation in one
 * muted sentence: "Lumen does not listen to this recording again". That sentence
 * became false the moment this shipped, so it is gone rather than reworded, and
 * the action took its slot.
 *
 * Design constraints this deliberately satisfies:
 *
 * - **One slot, three truths.** The strip says the same thing whether the run is
 *   possible, impossible, or finished: what the reader is looking at, and what
 *   they can do about it. A meeting whose audio was cleaned up gets the reason
 *   here, not a button that fails when pressed.
 * - **Announced on endings only.** The "working" line sits outside every live
 *   region; only the outcome lands in the polite `<output>`. A region that
 *   speaks on every intermediate step is the flooding failure LUM-0164 fixed on
 *   this same surface.
 * - **Focus is never dropped.** Start and Stop are the *same* button node with a
 *   changing label, so a keyboard or screen-reader user who starts a run still
 *   holds the control when it finishes. The restore effect is a belt for the
 *   case where a re-render takes the node out from under them anyway.
 * - **"Nothing changed" is a real outcome.** It is a different sentence from
 *   "stopped" and from a failure, because they mean different things to a reader
 *   deciding whether to trust what is on screen.
 */

/** Mirrors `RederiveStatus` in `src-tauri/src/ipc/rederive.rs`. */
export type RederiveStatus = {
  meetingId: string;
  canRederive: boolean;
  blockedCode?: string | null;
  blockedMessage?: string | null;
  segmentCount: number;
  /** Rows the reader corrected by hand. These are frozen and never rewritten. */
  protectedCount: number;
  inFlight: boolean;
};

/** Mirrors `RederivationOutcome` in `src-tauri/src/speaker_rederivation.rs`. */
export type RederivationOutcome = {
  meetingId: string;
  /** `changed` | `unchanged` | `cancelled`. */
  status: string;
  rowsExamined: number;
  rowsRewritten: number;
  rowsProtected: number;
  speakersCreated: number;
};

/**
 * The first half of the strip, in both the offerable and the blocked case.
 *
 * It states the thing the interface never said: this attribution is a decision
 * made at capture time, not a live reading of the audio.
 */
export const REDERIVE_LEAD =
  'Who said each line was decided while it was recorded, by the version of Lumen running then.';

const REDERIVE_OFFER = 'Lumen can listen to the saved audio again and work the speakers out now.';

export const REDERIVE_WORKING =
  'Listening to the recording and working out the speakers. You can keep reading while this runs.';

export const REDERIVE_ACTION_LABEL = 'Work out the speakers again';
export const REDERIVE_STOP_LABEL = 'Stop';

function count(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

/**
 * What the reader is told about the rows they corrected themselves, before any
 * run starts.
 *
 * The `manual_*` freeze is wider than "a line I clicked": merging two speakers,
 * or renaming a voice during capture, stamps every row of that voice. A reader
 * who did either has most of the meeting protected and would otherwise press
 * the button, wait, and be told "nothing changed" without ever learning why.
 */
export function rederiveProtectedNote(segmentCount: number, protectedCount: number): string | null {
  if (protectedCount <= 0) return null;
  if (protectedCount >= segmentCount) {
    return 'Every line here is one you set yourself, so working them out again would change nothing.';
  }
  return `${count(protectedCount, 'line you set yourself stays', 'lines you set yourself stay')} as they are.`;
}

/**
 * The sentence a finished run leaves behind. Three endings, deliberately
 * distinguishable: a result, an interruption, and a failure are not the same news.
 */
export function rederiveOutcomeMessage(outcome: RederivationOutcome): string {
  if (outcome.status === 'cancelled') {
    return 'Stopped. Nothing was changed.';
  }

  const kept =
    outcome.rowsProtected > 0
      ? ` ${count(outcome.rowsProtected, 'line', 'lines')} kept your own correction.`
      : '';

  if (outcome.status === 'unchanged') {
    return `Nothing changed — the current version worked out the same speakers.${kept}`;
  }

  // A cluster the engine now splits in two loses the overlap contest against the
  // reader's existing speaker row, so the new half arrives unnamed. Better said
  // here than discovered halfway down the transcript.
  const created =
    outcome.speakersCreated > 0
      ? ` ${count(outcome.speakersCreated, 'new speaker', 'new speakers')} added, so some names may need setting.`
      : '';

  return `Done — ${outcome.rowsRewritten} of ${count(outcome.rowsExamined, 'line', 'lines')} changed.${kept}${created}`;
}

/** Pulls a readable sentence out of whatever `invoke` rejected with. */
function failureMessage(error: unknown): string {
  if (typeof error === 'object' && error !== null) {
    const message = (error as { message?: unknown }).message;
    if (typeof message === 'string' && message.trim().length > 0) return message;
  }
  if (typeof error === 'string' && error.trim().length > 0) return error;
  return 'The speakers could not be worked out again. Nothing was changed.';
}

/**
 * `listen` rejects when there is no Tauri runtime behind the window — a unit
 * test, or a browser preview of this surface. An unhandled rejection there is
 * noise in someone else's suite, not information, and this control simply has
 * nothing to subscribe to in that world.
 */
function safeListen<T>(
  event: string,
  handler: (event: { payload: T }) => void
): Promise<() => void> {
  const noop = () => undefined;
  try {
    return listen<T>(event, handler).catch(() => noop);
  } catch {
    return Promise.resolve(noop);
  }
}

function isForMeeting(payload: unknown, meetingId: string): boolean {
  return (
    typeof payload === 'object' &&
    payload !== null &&
    (payload as { meetingId?: unknown }).meetingId === meetingId
  );
}

export function SavedTranscriptRederiveAction({ meetingId }: { meetingId: string }) {
  const [status, setStatus] = useState<RederiveStatus | null>(null);
  const [running, setRunning] = useState(false);
  const [speakerCount, setSpeakerCount] = useState('');
  const countRef = useRef<HTMLInputElement>(null);
  const [outcome, setOutcome] = useState<string | null>(null);

  const actionRef = useRef<HTMLButtonElement | null>(null);
  const rootRef = useRef<HTMLDivElement | null>(null);
  /** True once the reader has used this control, which is what licenses a focus move. */
  const engagedRef = useRef(false);
  // Survives a slow probe landing after the reader moved to another session.
  const activeMeetingRef = useRef(meetingId);
  activeMeetingRef.current = meetingId;

  /**
   * @param adoptInFlight only on the first probe for a meeting. The backend
   * releases its in-flight claim *after* it emits the outcome, so a probe fired
   * by the finished event can still answer `inFlight: true` for a run that is
   * over. Adopting it there would strand the reader on a Stop button forever.
   */
  const refresh = useCallback(
    async (adoptInFlight = false) => {
      if (!meetingId) return;
      try {
        const next = await invoke<RederiveStatus>('rederive_speakers_status', {
          meeting_id: meetingId,
          meetingId,
        });
        if (activeMeetingRef.current !== meetingId) return;
        setStatus(next);
        if (adoptInFlight && next.inFlight) setRunning(true);
      } catch {
        // A probe that fails must not raise a dialog and must not leave a claim
        // on screen we can no longer stand behind. Showing nothing is honest.
        if (activeMeetingRef.current === meetingId) setStatus(null);
      }
    },
    [meetingId]
  );

  useEffect(() => {
    setStatus(null);
    setSpeakerCount('');
    setRunning(false);
    setOutcome(null);
    engagedRef.current = false;
    // The one probe allowed to adopt a run that was already going.
    void refresh(true);
  }, [refresh]);

  useEffect(() => {
    const subs = [
      safeListen<{ meetingId?: string }>('speaker-rederivation-started', ({ payload }) => {
        if (!isForMeeting(payload, meetingId)) return;
        setRunning(true);
        setOutcome(null);
      }),
      safeListen<RederivationOutcome>('speaker-rederivation-finished', ({ payload }) => {
        if (!isForMeeting(payload, meetingId)) return;
        setRunning(false);
        setOutcome(rederiveOutcomeMessage(payload));
        void refresh();
      }),
      safeListen<{ meetingId?: string; message?: string }>(
        'speaker-rederivation-failed',
        ({ payload }) => {
          if (!isForMeeting(payload, meetingId)) return;
          setRunning(false);
          setOutcome(failureMessage(payload));
          void refresh();
        }
      ),
    ];
    return () => {
      for (const sub of subs) void sub.then((un) => un());
    };
  }, [meetingId, refresh]);

  const start = useCallback(async () => {
    if (countRef.current && !countRef.current.reportValidity()) return;
    engagedRef.current = true;
    setOutcome(null);
    setRunning(true);
    try {
      await invoke('rederive_speakers', {
        meeting_id: meetingId,
        meetingId,
        ...(speakerCount ? { expectedSpeakerCount: Number(speakerCount) } : {}),
      });
    } catch (error) {
      setRunning(false);
      setOutcome(failureMessage(error));
      void refresh();
    }
  }, [meetingId, refresh, speakerCount]);

  const stop = useCallback(async () => {
    engagedRef.current = true;
    try {
      await invoke('rederive_speakers_cancel', { meeting_id: meetingId, meetingId });
    } catch {
      // The run ends on its own terms either way; the finished event is what
      // moves this out of "working", so a failed cancel needs no second sentence.
    }
  }, [meetingId]);

  /*
   * Start and Stop share one node, so this almost never fires. It exists for the
   * flip where a re-render replaces the button while the reader is holding it:
   * losing focus to `<body>` after pressing a control is a WCAG 3.2 surprise,
   * and on a long transcript it drops them back at the top of the document.
   * Gated on `engagedRef` so it can never move focus on its own.
   *
   * It recovers focus ONLY from nowhere — `<body>`, the document element, or
   * nothing at all. Anywhere else means the reader moved on deliberately, and
   * pulling them back is the worse surprise: this strip's own copy says they can
   * keep reading while it runs, so a run finishing must not yank them out of a
   * search field or another control. An earlier form of this effect refocused
   * whenever the active element was outside this component, which is precisely
   * the case where the reader had chosen to be elsewhere.
   */
  // biome-ignore lint/correctness/useExhaustiveDependencies: `running` is the intentional trigger — this re-checks after every start/finish flip rather than reading the value; refs are read inside.
  useLayoutEffect(() => {
    if (!engagedRef.current) return;
    const root = rootRef.current;
    if (!root || root.contains(document.activeElement)) return;
    const active = document.activeElement;
    const focusIsNowhere =
      active === null || active === document.body || active === document.documentElement;
    if (!focusIsNowhere) return;
    actionRef.current?.focus();
  }, [running]);

  if (!status) return null;

  const blockedMessage = running ? null : (status.blockedMessage ?? null);
  /*
   * `canRederive` is false while a pass holds the meeting, with no blocked
   * reason attached — the backend is saying "busy", not "impossible". By the
   * time the outcome reaches us that claim is a moment stale (the guard drops
   * after the event is emitted), and we know locally that the run is over. So
   * "busy with no reason" never takes the button away; only a real blocker does.
   */
  const canOffer = running || status.canRederive || !blockedMessage;
  const protectedNote = rederiveProtectedNote(status.segmentCount, status.protectedCount);

  return (
    <div
      ref={rootRef}
      data-testid="saved-transcript-rederive"
      /*
       * `shrink-0` matters at 400% zoom (WCAG 1.4.10): the shell is a flex column
       * whose list child is `flex-1`, so without it this strip is squeezed
       * instead of pushing the list down. `flex-wrap` is the other half — the
       * sentence and the button stack rather than forcing a sideways scroll.
       */
      className="flex shrink-0 flex-wrap items-center gap-x-2 gap-y-1 border-b px-4 py-1.5 text-[11px] leading-snug"
      style={{
        borderColor: 'var(--lumen-glass-border)',
        // Not `--lumen-text-muted`: that is 0.40 alpha, reserved for 10px counts
        // and well under the 4.5:1 body-text minimum on the glass surface. This
        // is prose meant to be read (LUM-0152).
        color: 'var(--lumen-text-secondary)',
      }}
    >
      {running ? (
        <p data-testid="saved-transcript-rederive-working" className="min-w-0">
          {REDERIVE_WORKING}
        </p>
      ) : (
        <p className="min-w-0">
          {REDERIVE_LEAD} {blockedMessage ?? REDERIVE_OFFER}
          {!blockedMessage && protectedNote ? ` ${protectedNote}` : null}
        </p>
      )}

      {canOffer && !running ? (
        <label className="inline-flex items-center gap-1.5">
          Number of speakers
          <input
            ref={countRef}
            type="number"
            min={1}
            max={64}
            step={1}
            placeholder="Auto"
            value={speakerCount}
            onChange={(event) => setSpeakerCount(event.currentTarget.value)}
            className="lumen-rederive-action w-16 rounded-md border px-2 text-xs"
            style={{
              background: 'var(--lumen-input-fill)',
              borderColor: 'var(--lumen-glass-border)',
              color: 'var(--lumen-text-primary)',
            }}
          />
        </label>
      ) : null}

      {canOffer ? (
        <button
          ref={actionRef}
          type="button"
          data-testid="saved-transcript-rederive-action"
          className="lumen-rederive-action lumen-interactive-hover rounded-md border px-2 text-[11px] font-medium"
          style={{
            borderColor: 'var(--lumen-glass-border)',
            color: 'var(--lumen-text-primary)',
          }}
          onClick={() => void (running ? stop() : start())}
        >
          {running ? REDERIVE_STOP_LABEL : REDERIVE_ACTION_LABEL}
        </button>
      ) : null}

      {/*
        Mounted unconditionally so the region exists in the accessibility tree
        before any message lands in it — a live region created at the same moment
        as its first message announces nothing (LUM-0164). It carries endings
        only; the "working" line above is deliberately outside it.
      */}
      <output
        data-testid="saved-transcript-rederive-outcome"
        aria-live="polite"
        className="min-w-0"
      >
        {outcome ?? ''}
      </output>
    </div>
  );
}
