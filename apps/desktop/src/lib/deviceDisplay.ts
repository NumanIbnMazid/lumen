/** Human-readable OS name for device rows / playback copy (all themes). */
export function formatDevicePlatform(slug: string | null | undefined): string {
  if (!slug) return '';
  const m: Record<string, string> = {
    macos: 'macOS',
    windows: 'Windows',
    linux: 'Linux',
    unknown: '',
  };
  return m[slug] ?? slug;
}
