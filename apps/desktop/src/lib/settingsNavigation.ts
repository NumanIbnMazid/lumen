/** Deep link to Settings → Cloud & sync → conflict resolution section. */
export const CLOUD_SYNC_CONFLICTS_SETTINGS_LINK = {
  pathname: '/settings',
  search: '?tab=cloudSync',
  hash: '#cloud-sync-conflicts',
} as const;

export type SettingsTabId =
  | 'general'
  | 'cloudSync'
  | 'devices'
  | 'transcription'
  | 'recap'
  | 'about'
  | 'help';

const VALID_SETTINGS_TABS = new Set<SettingsTabId>([
  'general',
  'cloudSync',
  'devices',
  'transcription',
  'recap',
  'about',
  'help',
]);

export function settingsTabFromLocation(
  search: string,
  hash: string,
  state: unknown
): SettingsTabId | null {
  const params = new URLSearchParams(search);
  const fromQuery = params.get('tab');
  if (fromQuery && VALID_SETTINGS_TABS.has(fromQuery as SettingsTabId)) {
    return fromQuery as SettingsTabId;
  }
  const fromState = (state as { settingsTab?: SettingsTabId } | null)?.settingsTab;
  if (fromState && VALID_SETTINGS_TABS.has(fromState)) return fromState;
  if (hash === '#cloud-sync-conflicts') return 'cloudSync';
  return null;
}

export function focusCloudSyncConflictsSection(): void {
  const el = document.getElementById('cloud-sync-conflicts');
  if (!(el instanceof HTMLElement)) return;
  el.scrollIntoView({ behavior: 'smooth', block: 'center' });
  el.focus({ preventScroll: true });
}
