import { info as logInfo, error as logToFile } from '@tauri-apps/plugin-log';

import { recordClientError } from './clientErrorBuffer.js';

let installed = false;

/**
 * Captures uncaught JS errors and promise rejections, writes them via `tauri-plugin-log`
 * (stdout + rotating log files), and buffers short lines for bug-report clipboard text.
 */
export function installGlobalErrorHandlers(): void {
  if (installed) return;
  installed = true;

  window.addEventListener('error', (event) => {
    const msg = `Uncaught: ${event.message} (${event.filename}:${event.lineno}:${event.colno})`;
    recordClientError(msg);
    void logToFile(msg).catch(() => {});
  });

  window.addEventListener('unhandledrejection', (event) => {
    const reason =
      event.reason instanceof Error
        ? `${event.reason.name}: ${event.reason.message}`
        : String(event.reason);
    const msg = `Unhandled rejection: ${reason}`;
    recordClientError(msg);
    void logToFile(msg).catch(() => {});
  });

  void logInfo('Global error handlers installed').catch(() => {});
}
