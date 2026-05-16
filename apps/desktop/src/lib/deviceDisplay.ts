import type { SessionRow } from '../hooks/useSessions.js';

/** Avoid generic synced labels like "This device" on remote machines. */
export function displayDeviceLabel(
  label: string | null | undefined,
  platform: string | null | undefined
): string {
  const trimmed = label?.trim() ?? '';
  if (trimmed.length > 0 && trimmed.toLowerCase() !== 'this device') {
    return trimmed;
  }
  const plat = formatDevicePlatform(platform);
  return plat.length > 0 ? `${plat} device` : 'Other device';
}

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

/** Pill copy for “where is the audio?” on session rows (all themes). */
export function sessionAudioChip(session: SessionRow): { short: string; title: string } | null {
  if (!session.audioOriginDeviceId?.trim() && !session.audioDeviceLabel?.trim()) {
    return null;
  }
  if (session.audioOnThisInstall) {
    return {
      short: 'This device',
      title: 'Audio is stored on this device.',
    };
  }
  const label = displayDeviceLabel(session.audioDeviceLabel, session.audioDevicePlatform);
  const plat = formatDevicePlatform(session.audioDevicePlatform);
  const title = plat.length > 0 ? `Audio is on ${label} (${plat}).` : `Audio is on ${label}.`;
  const short = label.length > 18 ? `${label.slice(0, 16)}…` : label;
  return { short, title };
}
