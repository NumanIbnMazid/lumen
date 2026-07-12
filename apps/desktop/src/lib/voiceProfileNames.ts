/** A voice-library profile, as far as name-collision detection cares. */
export interface NamedProfile {
  id: string;
  name: string;
}

/**
 * True when `name` (trimmed, case-insensitive) collides with a DIFFERENT profile
 * than `selfId`. Two profiles sharing a name are indistinguishable in the Speaker
 * Studio list, the "Cleanup duplicates" merge picker, and the transcript speaker
 * picker, so a rename to a duplicate must be blocked (Speaker Studio QA).
 *
 * An empty / whitespace-only name never counts as a duplicate — the caller
 * already rejects it separately.
 */
export function hasDuplicateProfileName(
  profiles: NamedProfile[],
  selfId: string,
  name: string
): boolean {
  const target = name.trim().toLowerCase();
  if (!target) return false;
  return profiles.some((p) => p.id !== selfId && p.name.trim().toLowerCase() === target);
}
