/** Source-specific decisions must not be replaced by another member's identity. */
type AttributionRow = {
  speaker_id?: string | null;
  speakerId?: string | null;
  speaker_update_reason?: string | null;
  speakerUpdateReason?: string | null;
};

export function sourceSpeakerId(row: AttributionRow): string | null {
  return row.speaker_id !== undefined ? row.speaker_id : (row.speakerId ?? null);
}

export function sourceAttributionKind(row: AttributionRow | null | undefined): string | null {
  if (!row) return null;
  const reason = row.speaker_update_reason ?? row.speakerUpdateReason;
  const owner = sourceSpeakerId(row);
  if (reason === 'acoustic_source_uncertain' && owner === null) return reason;
  if (reason === 'acoustic_source_corrected' && owner !== null) return reason;
  return null;
}

export function sourceAttributionBoundary(
  before: AttributionRow | null | undefined,
  after: AttributionRow
): boolean {
  if (!before) return false;
  const left = sourceAttributionKind(before);
  const right = sourceAttributionKind(after);
  if (left === null && right === null) return false;
  return left !== right || sourceSpeakerId(before) !== sourceSpeakerId(after);
}

export function sourceFragmentKey(turnKey: string, sourceId: string): string {
  return `${turnKey}:source:${encodeURIComponent(sourceId)}`;
}
