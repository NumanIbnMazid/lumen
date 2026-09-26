type SpeakerIdentitySource = 'local' | 'vendor';

/** Blank on a new form leaves the mode unset; an existing value can be cleared. */
export function speakerIdentitySourcePatch(
  value: string,
  previous?: SpeakerIdentitySource | null
): { speakerIdentitySource?: SpeakerIdentitySource | null } {
  if (value === 'local' || value === 'vendor') return { speakerIdentitySource: value };
  return value === '' && previous != null ? { speakerIdentitySource: null } : {};
}
