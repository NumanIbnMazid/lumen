import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useEffect } from 'react';
import { Outlet, useNavigate } from 'react-router-dom';
import { CloudSyncActivityIndicator } from '../components/CloudSyncActivityIndicator.js';
import { SettingsSaveStatus } from '../components/SettingsSaveStatus.js';
import { Sidebar } from '../components/Sidebar.js';
import { useDesktopNotificationWarmup } from '../hooks/useDesktopNotificationWarmup.js';
import { useKeyboardShortcuts } from '../hooks/useKeyboardShortcuts.js';
import { useOnlineCloudSync } from '../hooks/useOnlineCloudSync.js';
import { OPEN_CLOUD_SYNC_SETTINGS_EVENT } from '../lib/crossWindowEvents.js';
import { writePipelineState } from '../lib/meetingSummaryPipelineStorage.js';

export function Main() {
  useKeyboardShortcuts();
  useDesktopNotificationWarmup();
  useOnlineCloudSync();

  const navigate = useNavigate();

  /** After stop recording (any window), open this session’s Summary tab and show pipeline progress. */
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen<string>('recording-stopped', ({ payload: meetingId }) => {
      if (!meetingId) return;
      writePipelineState(meetingId, 'diarizing', Date.now());
      navigate(`/sessions/${meetingId}`, { replace: true });
      // Windows WebView2 often rejects foreground focus steals; never surface a modal here.
      void invoke<void>('focus_main_window').catch(() => {});
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [navigate]);

  /** See `src/lib/crossWindowEvents.ts` for the cross-window contract this is one half of (LUM-0236). */
  useEffect(() => {
    let unlisten: (() => void) | undefined;
    listen(OPEN_CLOUD_SYNC_SETTINGS_EVENT, () => {
      navigate('/settings?tab=cloudSync');
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [navigate]);

  return (
    <div
      className="app-bg flex h-screen gap-3 overflow-hidden p-3"
      style={{ color: 'var(--lumen-text-primary)' }}
    >
      <Sidebar />
      <main className="app-canvas relative flex min-h-0 flex-1 flex-col overflow-hidden rounded-[20px]">
        <CloudSyncActivityIndicator />
        <SettingsSaveStatus />
        {/* min-h-0 lets nested overflow-y-auto routes (e.g. Settings) paint instead of collapsing to 0 height */}
        <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
          <Outlet />
        </div>
      </main>
    </div>
  );
}
