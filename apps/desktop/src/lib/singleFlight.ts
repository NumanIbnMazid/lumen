/**
 * A synchronous single-flight latch.
 *
 * `claim()` returns `true` for the first caller and `false` for every caller
 * after it, until `release()` is called. This closes the re-entrancy window
 * that React's async `disabled` / state guards leave open: a hard double-click
 * (or Enter-repeat) fires the SECOND handler before the re-render that would
 * disable the control has committed, so a `regenBusy`-style state flag can't
 * stop it — both handlers see the stale `false`.
 *
 * Used to stop a doubled `generate_summary` on the recap Regenerate button
 * (LUM-0101) — each `generate_summary` is a billed LLM call, so a double-fire
 * means double billing plus two racing `summary-complete` events. Generalises
 * the raw-`useRef(false)` latch already proven in `SpeakerQuickPicker` (SC1).
 *
 * Deliberately not React-coupled so the guarantee is unit-testable without a
 * DOM: hold one per component in a `useRef`, `claim()` at the top of the
 * action, and `release()` on every exit path (success AND error).
 */
export interface SingleFlight {
  /** Take the latch. `true` only for the first caller until `release()`. */
  claim(): boolean;
  /** Free the latch so the next `claim()` can succeed. Idempotent. */
  release(): void;
  /** Whether the latch is currently held. */
  readonly active: boolean;
}

export function createSingleFlight(): SingleFlight {
  let inFlight = false;
  return {
    claim(): boolean {
      if (inFlight) return false;
      inFlight = true;
      return true;
    },
    release(): void {
      inFlight = false;
    },
    get active(): boolean {
      return inFlight;
    },
  };
}
