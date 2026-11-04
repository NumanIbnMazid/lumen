import { invoke } from '@tauri-apps/api/core';

export type TowlineConnectionView = {
  origin: string;
  appOrigin: string;
  accountId: string;
  accountName: string;
  available: boolean;
};
export type TowlineTransfer = {
  key: string;
  meetingId: string;
  title: string;
  notes: string;
  due: string | null;
  sourceUri: string;
  origin: string;
  appOrigin: string;
  accountId: string;
  taskId: string | null;
  state: 'pending' | 'open' | 'completed' | 'missing' | 'conflict' | 'unavailable';
  checkedAt: number | null;
  error: string | null;
};
export type TowlineAction = {
  expectedOrigin: string;
  expectedAccountId: string;
  meetingId: string;
  actionText: string;
  occurrence: number;
  title: string;
  notes: string;
  due: string | null;
  timestampMs: number | null;
};

export function httpsOrigin(value: string): string {
  const url = new URL(value.trim());
  if (
    url.protocol !== 'https:' ||
    url.username ||
    url.password ||
    url.pathname !== '/' ||
    url.search ||
    url.hash
  ) {
    throw new Error('Use an HTTPS origin without credentials, a path, query or fragment.');
  }
  return url.origin;
}

export function reviewedActions(actions: string[]) {
  const occurrences = new Map<string, number>();
  return actions.map((actionText) => {
    // Rust str::split_whitespace uses Unicode White_Space (not JavaScript's \s).
    const normalized = actionText
      .split(/\p{White_Space}+/u)
      .filter(Boolean)
      .join(' ');
    const occurrence = occurrences.get(normalized) ?? 0;
    occurrences.set(normalized, occurrence + 1);
    return { actionText, occurrence, title: actionText, notes: '', due: '', selected: false };
  });
}

export function sameDestination(
  connection: TowlineConnectionView | null,
  receipt: TowlineTransfer
) {
  return (
    !!connection?.available &&
    connection.origin === receipt.origin &&
    connection.accountId === receipt.accountId
  );
}

export const towline = {
  connection: () => invoke<TowlineConnectionView | null>('towline_connection'),
  connect: (origin: string, appOrigin: string, token: string) =>
    invoke<TowlineConnectionView>('towline_connect', { origin, appOrigin, token }),
  disconnect: () => invoke<void>('towline_disconnect'),
  transfers: (meetingId: string) => invoke<TowlineTransfer[]>('towline_transfers', { meetingId }),
  send: (input: TowlineAction) => invoke<TowlineTransfer>('towline_send_action', { input }),
  retry: (key: string, expectedOrigin: string, expectedAccountId: string) =>
    invoke<TowlineTransfer>('towline_retry_transfer', { key, expectedOrigin, expectedAccountId }),
  refresh: (key: string, expectedOrigin: string, expectedAccountId: string) =>
    invoke<TowlineTransfer>('towline_refresh_transfer', { key, expectedOrigin, expectedAccountId }),
  openTask: (receipt: TowlineTransfer) => {
    if (!receipt.taskId) return Promise.reject(new Error('No linked task.'));
    const url = `${httpsOrigin(receipt.appOrigin)}/tug/${encodeURIComponent(receipt.taskId)}`;
    return invoke<void>('open_external_url', { url });
  },
};
