import { invoke } from '@tauri-apps/api/core';
import { useCallback, useEffect, useState } from 'react';
import { formatDevicePlatform } from '../lib/deviceDisplay.js';
import { invokeWithFeedback } from '../lib/invokeWithFeedback.js';

export type DeviceListRow = {
  id: string;
  userId: string;
  label: string;
  platform: string;
  createdAt: number;
  lastSeenAt: number;
};

function formatSeen(ms: number): string {
  const d = new Date(ms);
  return d.toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });
}

export function DevicesSettingsPanel() {
  const [rows, setRows] = useState<DeviceListRow[]>([]);
  const [installId, setInstallId] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);
  const [removingId, setRemovingId] = useState<string | null>(null);

  const reload = useCallback(async () => {
    setLoading(true);
    try {
      const [list, thisInstall] = await Promise.all([
        invoke<DeviceListRow[]>('list_devices'),
        invoke<string | null>('get_install_device_id'),
      ]);
      setRows(list);
      setInstallId(thisInstall);
    } catch {
      setRows([]);
      setInstallId(null);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void reload();
  }, [reload]);

  const removeDevice = useCallback(
    async (id: string) => {
      if (!window.confirm('Remove this device from the list? Recordings stay in your library.')) {
        return;
      }
      setRemovingId(id);
      const r = await invokeWithFeedback<void>('remove_device', {
        device_id: id,
        deviceId: id,
      });
      setRemovingId(null);
      if (r.ok) void reload();
    },
    [reload]
  );

  return (
    <div className="space-y-6">
      <div>
        <h2 className="text-sm font-semibold" style={{ color: 'var(--lumen-text-primary)' }}>
          Devices
        </h2>
        <p
          className="mt-1 max-w-xl text-xs leading-relaxed"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          Machines registered for this Lumen library. Session audio stays on the device that
          captured it; other devices can still open transcripts and recaps.
        </p>
      </div>

      {loading ? (
        <div
          className="glass rounded-2xl px-5 py-8 text-sm"
          style={{ color: 'var(--lumen-text-muted)' }}
        >
          Loading…
        </div>
      ) : rows.length === 0 ? (
        <div
          className="glass rounded-2xl px-5 py-8 text-sm"
          style={{ color: 'var(--lumen-text-muted)' }}
        >
          No devices registered yet.
        </div>
      ) : (
        <div className="glass overflow-hidden rounded-2xl">
          <table className="w-full text-left text-xs">
            <thead>
              <tr style={{ borderBottom: '1px solid var(--lumen-glass-border)' }}>
                <th
                  className="px-4 py-3 font-medium"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  Name
                </th>
                <th
                  className="px-4 py-3 font-medium"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  Platform
                </th>
                <th
                  className="px-4 py-3 font-medium"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  Last seen
                </th>
                <th
                  className="px-4 py-3 font-medium"
                  style={{ color: 'var(--lumen-text-tertiary)' }}
                >
                  {' '}
                </th>
              </tr>
            </thead>
            <tbody>
              {rows.map((d) => {
                const isThis = installId != null && d.id === installId;
                const busy = removingId === d.id;
                return (
                  <tr
                    key={d.id}
                    style={{ borderTop: '1px solid var(--lumen-glass-border)' }}
                    className="lumen-interactive-hover"
                  >
                    <td className="px-4 py-3">
                      <div className="flex flex-wrap items-center gap-2">
                        <span
                          className="font-medium"
                          style={{ color: 'var(--lumen-text-primary)' }}
                        >
                          {d.label}
                        </span>
                        {isThis ? (
                          <span className="lumen-pill lumen-pill-neutral px-2 py-0.5 text-[10px]">
                            This install
                          </span>
                        ) : null}
                      </div>
                    </td>
                    <td className="px-4 py-3" style={{ color: 'var(--lumen-text-secondary)' }}>
                      {formatDevicePlatform(d.platform) || d.platform}
                    </td>
                    <td className="px-4 py-3" style={{ color: 'var(--lumen-text-secondary)' }}>
                      {formatSeen(d.lastSeenAt)}
                    </td>
                    <td className="px-4 py-3 text-right">
                      {isThis ? null : (
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => void removeDevice(d.id)}
                          className="rounded-lg px-2 py-1 text-[11px] font-medium lumen-danger-hover disabled:opacity-50"
                          style={{ color: 'var(--lumen-text-secondary)' }}
                        >
                          {busy ? 'Removing…' : 'Remove from list'}
                        </button>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
