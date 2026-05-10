import { info as logInfo, error as logToFile } from '@tauri-apps/plugin-log';

import { recordClientError } from './clientErrorBuffer.js';
import { type UserFacingError, describeUnknownError } from './userFacingError.js';

let installed = false;
let dialogContainer: HTMLDialogElement | null = null;

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function ensureDialog(): HTMLDialogElement {
  if (dialogContainer?.isConnected) return dialogContainer;

  const dlg = document.createElement('dialog');
  dlg.setAttribute('aria-modal', 'true');
  dlg.setAttribute('role', 'alertdialog');
  dlg.style.cssText = [
    'border:none',
    'border-radius:14px',
    'padding:0',
    'max-width:min(420px,calc(100vw - 32px))',
    'background:var(--lumen-bg,#121218)',
    'color:var(--lumen-text-primary,#fafafa)',
    'box-shadow:0 24px 48px rgba(0,0,0,0.45)',
  ].join(';');

  dlg.innerHTML = `
    <div style="padding:20px 20px 16px;font-family:system-ui,sans-serif;">
      <h2 id="lumen-ge-title" style="margin:0 0 10px;font-size:17px;font-weight:600;color:#fecaca;">
        Title
      </h2>
      <p id="lumen-ge-body" style="margin:0;font-size:14px;line-height:1.45;color:var(--lumen-text-secondary,#d4d4d8);">
        Message
      </p>
      <p style="margin:12px 0 0;font-size:11px;line-height:1.4;color:var(--lumen-text-muted,#a1a1aa);">
        Details were saved to the local log. Use <strong>Copy details</strong> when reporting this issue.
      </p>
      <div style="display:flex;flex-wrap:wrap;gap:8px;margin-top:18px;justify-content:flex-end;">
        <button type="button" id="lumen-ge-copy" style="cursor:pointer;border-radius:10px;border:1px solid rgba(255,255,255,0.14);background:rgba(255,255,255,0.06);color:inherit;padding:8px 14px;font-size:13px;">
          Copy details
        </button>
        <button type="button" id="lumen-ge-close" style="cursor:pointer;border-radius:10px;border:none;background:#6366f1;color:#fff;padding:8px 16px;font-size:13px;font-weight:500;">
          OK
        </button>
      </div>
    </div>`;

  document.body.appendChild(dlg);

  const copyBtn = dlg.querySelector('#lumen-ge-copy');
  const closeBtn = dlg.querySelector('#lumen-ge-close');

  copyBtn?.addEventListener('click', () => {
    const payload = dlg.dataset.copyPayload ?? '';
    void navigator.clipboard.writeText(payload).catch(() => {});
  });
  closeBtn?.addEventListener('click', () => dlg.close());
  dlg.addEventListener('cancel', (e) => {
    e.preventDefault();
    dlg.close();
  });

  dialogContainer = dlg;
  return dlg;
}

/**
 * Shows a modal with user-safe wording and a copy bundle for bug reports.
 * Logs a single-line digest (no stack traces from here).
 */
export function presentAppError(reason: unknown): UserFacingError {
  const described = describeUnknownError(reason);
  const dlg = ensureDialog();
  const titleEl = dlg.querySelector('#lumen-ge-title');
  const bodyEl = dlg.querySelector('#lumen-ge-body');
  if (titleEl) titleEl.innerHTML = escapeHtml(described.title);
  if (bodyEl) bodyEl.textContent = described.userMessage;
  dlg.dataset.copyPayload = described.copyReportText;

  const digest = `[${described.code}] ${described.userMessage}`;
  recordClientError(digest);
  void logToFile(digest).catch(() => {});

  if (typeof dlg.showModal === 'function') {
    dlg.showModal();
  } else {
    dlg.setAttribute('open', '');
  }

  return described;
}

/**
 * Captures uncaught JS errors and promise rejections, writes them via `tauri-plugin-log`,
 * and shows an in-app dialog with copy-safe reporting text.
 */
export function installGlobalErrorHandlers(): void {
  if (installed) return;
  installed = true;

  window.addEventListener('error', (event) => {
    const err = event.error;
    const fallback =
      typeof event.message === 'string' && event.message ? event.message : 'Script error';
    const msg = err instanceof Error ? `${err.name}: ${err.message}` : fallback;
    const digest = `Uncaught: ${msg}`;
    recordClientError(digest);
    void logToFile(digest).catch(() => {});
    // Avoid a second modal here: React surfaces render errors via AppErrorBoundary; listing every
    // script error would be noisy. Promise rejections (e.g. failed commands) use unhandledrejection.
  });

  window.addEventListener('unhandledrejection', (event) => {
    presentAppError(event.reason);
    event.preventDefault();
  });

  void logInfo('Global error handlers installed').catch(() => {});
}
