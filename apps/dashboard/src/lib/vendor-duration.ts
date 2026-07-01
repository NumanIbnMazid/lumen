/** Parse portal duration strings (H:M:S, M:S, or decimal hours) to seconds. */
export function parseDurationToSeconds(input: string): number | null {
  const trimmed = input.trim();
  if (!trimmed) return null;
  if (trimmed.includes(':')) {
    const parts = trimmed.split(':').map((p) => Number.parseFloat(p));
    if (parts.some((p) => !Number.isFinite(p))) return null;
    if (parts.length === 3) {
      return Math.round(parts[0] * 3600 + parts[1] * 60 + parts[2]);
    }
    if (parts.length === 2) {
      return Math.round(parts[0] * 3600 + parts[1] * 60);
    }
    return null;
  }
  const hours = Number.parseFloat(trimmed);
  return Number.isFinite(hours) ? Math.round(hours * 3600) : null;
}

export function parseOptionalHoursToSeconds(input: string): number | null {
  const trimmed = input.trim();
  if (!trimmed) return null;
  const hours = Number.parseFloat(trimmed);
  return Number.isFinite(hours) && hours >= 0 ? Math.round(hours * 3600) : null;
}

export function formatDurationSeconds(seconds: number): string {
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = Math.round(seconds % 60);
  return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}
