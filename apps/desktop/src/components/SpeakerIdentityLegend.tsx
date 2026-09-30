import { useId, useState } from 'react';
import type { SpeakerMatchStatus } from '../lib/speakerDisplay.js';
import { matchStatusColorVar, matchStatusLabel } from '../lib/speakerDisplay.js';

/**
 * Speaker Studio identity legend (LUM-0034 phase E — "the correction-trained
 * identity made visible", design: desktop-ia-design.md §3).
 *
 * Makes the acoustic speaker engine's three identity states legible to the
 * user. These are exactly the states the LUM-0055 confidence gate produces:
 * a below-threshold or ambiguous voice resolves to **Unknown** — never a
 * guessed name — and a correction promotes a voice to **Confirmed**, which
 * the engine then trains against (LUM-0025). Surfacing the vocabulary here
 * is what turns "why is this person unnamed?" into an understood, actionable
 * state rather than a bug.
 *
 * Presentational — no Tauri, only its own open/closed state — so it renders in
 * tests and can be reused above any speaker list.
 */

interface IdentityState {
  status: SpeakerMatchStatus;
  /** One-line, plain-language meaning (multilingual-first: no idioms). */
  meaning: string;
}

const IDENTITY_STATES: IdentityState[] = [
  {
    status: 'auto',
    meaning: 'Matched to a saved voice automatically, above the confidence threshold.',
  },
  {
    status: 'manual',
    meaning: 'You named this voice. Lumen learns from it and will not overwrite it.',
  },
  {
    status: 'unknown',
    meaning: 'Not confident enough to name. Shown as “Speaker N” so it is never wrongly labelled.',
  },
];

/** Token-driven dot using the SAME status→color vocabulary as the pills. */
function StatusDot({ status }: { status: SpeakerMatchStatus }) {
  return (
    <span
      aria-hidden="true"
      className="mt-1.5 h-2 w-2 shrink-0 rounded-full"
      style={{ backgroundColor: matchStatusColorVar(status) }}
    />
  );
}

/**
 * `defaultOpen={false}` starts it as a one-line question: once a library has
 * voices, the explanation above the list pushed every profile below the fold
 * of a 960×640 window (LUM-0302).
 */
export function SpeakerIdentityLegend({ defaultOpen = true }: { defaultOpen?: boolean }) {
  const [open, setOpen] = useState(defaultOpen);
  const bodyId = useId();
  return (
    <section className="glass rounded-2xl p-4" aria-label="How Lumen identifies speakers">
      <h2 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
        <button
          type="button"
          aria-expanded={open}
          aria-controls={bodyId}
          onClick={() => setOpen((value) => !value)}
          className="-mx-1 flex w-[calc(100%+0.5rem)] items-center justify-between rounded px-1 py-0.5 text-left lumen-interactive-hover"
        >
          <span>How Lumen identifies voices</span>
          <span aria-hidden="true">{open ? '−' : '+'}</span>
        </button>
      </h2>
      <div id={bodyId} hidden={!open}>
        <p className="mt-1 text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
          Every voice is matched by its acoustic fingerprint, on this device. When Lumen is not
          sure, it leaves the speaker unnamed instead of guessing — and every correction you make
          trains it for next time.
        </p>
        <ul className="mt-3 space-y-2">
          {IDENTITY_STATES.map((state) => (
            <li key={state.status} className="flex items-start gap-2.5">
              <StatusDot status={state.status} />
              <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
                <span className="font-medium" style={{ color: 'var(--lumen-text-primary)' }}>
                  {matchStatusLabel(state.status)}
                </span>
                {' — '}
                {state.meaning}
              </p>
            </li>
          ))}
        </ul>
      </div>
    </section>
  );
}
