/** Deep link to Settings → Storage & backup → conflict resolution section. */
export const CLOUD_SYNC_CONFLICTS_SETTINGS_LINK = {
  pathname: '/settings',
  search: '?tab=cloudSync',
  hash: '#cloud-sync-conflicts',
} as const;

/** Deep link to the owner-operated transcript recovery controls. */
export const TRANSCRIPT_BACKUP_SETTINGS_LINK = {
  pathname: '/settings',
  search: '?tab=cloudSync',
  hash: '#transcript-backup',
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
  if (hash === '#cloud-sync-conflicts' || hash === '#transcript-backup') return 'cloudSync';
  return null;
}

/** Wait for sections loaded over IPC, then move keyboard focus to the destination. */
export function focusCloudSyncSection(hash: string): () => void {
  if (hash !== '#cloud-sync-conflicts' && hash !== '#transcript-backup') return () => {};
  const focus = () => {
    const el = document.getElementById(hash.slice(1));
    if (!(el instanceof HTMLElement)) return false;
    el.scrollIntoView({ behavior: 'smooth', block: 'center' });
    el.focus({ preventScroll: true });
    return true;
  };
  if (focus()) return () => {};
  const observer = new MutationObserver(() => {
    if (focus()) observer.disconnect();
  });
  observer.observe(document.body, { childList: true, subtree: true });
  return () => observer.disconnect();
}
