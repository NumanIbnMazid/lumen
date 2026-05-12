import type { SessionRow } from '../hooks/useSessions.js';

/** React Router `location.state` for `/sessions/:id/*` including optional list seed + recap citation jumps. */
export type SessionDetailLocationState = {
  session?: SessionRow;
  recapJumpMs?: unknown;
};

export function readRecapJumpMsFromLocationState(state: unknown): number | null {
  if (state == null || typeof state !== 'object') return null;
  const raw = (state as { recapJumpMs?: unknown }).recapJumpMs;
  if (typeof raw !== 'number' || !Number.isFinite(raw) || raw < 0) return null;
  return Math.floor(raw);
}

/** Strip one-shot recap navigation payload while preserving `session` seed state. */
export function locationStateWithoutRecapJump(state: unknown): SessionDetailLocationState | null {
  if (state == null || typeof state !== 'object') return null;
  const src = state as SessionDetailLocationState;
  if (src.session != null) return { session: src.session };
  return null;
}
