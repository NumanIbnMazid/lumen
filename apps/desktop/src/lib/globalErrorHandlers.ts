import { info as logInfo, error as logToFile } from '@tauri-apps/plugin-log';

import { recordClientError } from './clientErrorBuffer.js';
import { type UserFacingError, describeUnknownError, redactSensitive } from './userFacingError.js';

let installed = false;
let overlayRoot: HTMLDivElement | null = null;
let escapeHandler: ((e: KeyboardEvent) => void) | null = null;

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function closeErrorOverlay(): void {
  if (!overlayRoot?.isConnected) return;
  overlayRoot.style.display = 'none';
  const expanded = overlayRoot.querySelector('#lumen-ge-expanded') as HTMLElement | null;
  const chevron = overlayRoot.querySelector('#lumen-ge-chevron') as HTMLElement | null;
  const expandBtn = overlayRoot.querySelector('#lumen-ge-expand-row') as HTMLElement | null;
  if (expanded) expanded.style.display = 'none';
  if (chevron) chevron.style.transform = 'rotate(0deg)';
  if (expandBtn) expandBtn.setAttribute('aria-expanded', 'false');
  if (escapeHandler) {
    document.removeEventListener('keydown', escapeHandler);
    escapeHandler = null;
  }
}

function ensureErrorOverlay(): HTMLDivElement {
  if (overlayRoot?.isConnected) return overlayRoot;

  const overlay = document.createElement('div');
  overlay.id = 'lumen-ge-overlay';
  overlay.setAttribute('aria-hidden', 'true');
  overlay.style.cssText = [
    'display:none',
    'position:fixed',
    'inset:0',
    'z-index:2147483000',
    'flex-direction:row',
    'align-items:center',
    'justify-content:center',
    'background:var(--lumen-modal-scrim, rgba(0,0,0,0.55))',
    'padding:20px',
    'box-sizing:border-box',
  ].join(';');

  overlay.innerHTML = `
    <div
      id="lumen-ge-panel"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="lumen-ge-title"
      style="width:100%;max-width:min(440px,calc(100vw - 32px));border-radius:14px;padding:20px 20px 16px;font-family:system-ui,-apple-system,sans-serif;background:var(--lumen-glass-fill-strong, #1c1c26);color:var(--lumen-text-primary, rgba(255, 255, 255, 0.92));box-shadow:var(--lumen-glass-shadow-strong, 0 16px 48px -12px rgba(0, 0, 0, 0.6));border:1px solid var(--lumen-glass-border-strong, rgba(255, 255, 255, 0.16));backdrop-filter:blur(var(--lumen-glass-blur, 24px));-webkit-backdrop-filter:blur(var(--lumen-glass-blur, 24px))"
      tabindex="-1"
    >
      <h2 id="lumen-ge-title" style="margin:0 0 10px;font-size:17px;font-weight:600;color:var(--lumen-error, #fb7185);line-height:1.3;">
        Title
      </h2>
      <p id="lumen-ge-body" style="margin:0;font-size:14px;line-height:1.5;color:var(--lumen-text-secondary, rgba(255, 255, 255, 0.7));">
        Message
      </p>
      <button
        type="button"
        id="lumen-ge-expand-row"
        aria-expanded="false"
        aria-controls="lumen-ge-expanded"
        style="display:flex;align-items:center;gap:8px;margin-top:14px;padding:6px 0;background:transparent;border:none;color:var(--lumen-text-muted, rgba(255, 255, 255, 0.65));cursor:pointer;font-size:12px;font-weight:500;text-align:left;width:100%;"
      >
        <svg id="lumen-ge-chevron" width="16" height="16" viewBox="0 0 20 20" fill="currentColor" aria-hidden="true" style="flex-shrink:0;transition:transform 0.15s ease;">
          <path fill-rule="evenodd" d="M8.22 5.22a.75.75 0 0 1 1.06 0l4.25 4.25a.75.75 0 0 1 0 1.06L9.28 14.78a.75.75 0 0 1-1.06-1.06L11.94 10 8.22 6.28a.75.75 0 0 1 0-1.06Z" clip-rule="evenodd" />
        </svg>
        <span id="lumen-ge-expand-label">Details</span>
      </button>
      <pre
        id="lumen-ge-expanded"
        hidden
        style="display:none;margin:10px 0 0;padding:12px;border-radius:10px;background:var(--lumen-input-fill, rgba(255, 255, 255, 0.06));border:1px solid var(--lumen-input-border, rgba(255, 255, 255, 0.14));font-size:11px;line-height:1.45;color:var(--lumen-text-secondary, rgba(255, 255, 255, 0.7));white-space:pre-wrap;word-break:break-word;max-height:min(280px,42vh);overflow:auto;font-family:ui-monospace,SFMono-Regular,Menlo,Monaco,Consolas,monospace;"
      ></pre>
      <p style="margin:12px 0 0;font-size:11px;line-height:1.45;color:var(--lumen-text-muted, rgba(255, 255, 255, 0.65));">
        A short entry was saved to the local log. Expand <strong>Details</strong> to preview what “Copy details” will include.
      </p>
      <div style="display:flex;flex-wrap:wrap;gap:8px;margin-top:16px;justify-content:flex-end;">
        <button type="button" id="lumen-ge-copy" style="cursor:pointer;border-radius:10px;border:1px solid var(--lumen-glass-border-strong, rgba(255, 255, 255, 0.16));background:var(--lumen-hover-surface, rgba(255, 255, 255, 0.08));color:var(--lumen-text-primary, rgba(255, 255, 255, 0.92));padding:8px 14px;font-size:13px;">
          Copy details
        </button>
        <button type="button" id="lumen-ge-close" style="cursor:pointer;border-radius:10px;border:none;background:var(--lumen-accent-from, #6366f1);color:#fff;padding:8px 16px;font-size:13px;font-weight:500;">
          OK
        </button>
      </div>
    </div>`;

  document.body.appendChild(overlay);

  const panel = overlay.querySelector('#lumen-ge-panel') as HTMLElement;
  const expandedEl = overlay.querySelector('#lumen-ge-expanded') as HTMLElement;
  const expandBtn = overlay.querySelector('#lumen-ge-expand-row') as HTMLButtonElement;
  const chevron = overlay.querySelector('#lumen-ge-chevron') as HTMLElement;
  const copyBtn = overlay.querySelector('#lumen-ge-copy');
  const closeBtn = overlay.querySelector('#lumen-ge-close');

  panel.addEventListener('click', (e) => e.stopPropagation());

  expandBtn.addEventListener('click', (e) => {
    e.stopPropagation();
    const isCollapsed = expandedEl.hasAttribute('hidden') || expandedEl.style.display !== 'block';
    if (isCollapsed) {
      expandedEl.style.display = 'block';
      expandedEl.removeAttribute('hidden');
      expandBtn.setAttribute('aria-expanded', 'true');
      chevron.style.transform = 'rotate(90deg)';
    } else {
      expandedEl.style.display = 'none';
      expandedEl.setAttribute('hidden', '');
      expandBtn.setAttribute('aria-expanded', 'false');
      chevron.style.transform = 'rotate(0deg)';
    }
  });

  overlay.addEventListener('click', () => closeErrorOverlay());

  copyBtn?.addEventListener('click', (e) => {
    e.stopPropagation();
    const payload = overlay.dataset.copyPayload ?? '';
    void navigator.clipboard.writeText(payload).catch(() => {});
  });

  closeBtn?.addEventListener('click', (e) => {
    e.stopPropagation();
    closeErrorOverlay();
  });

  overlayRoot = overlay as HTMLDivElement;
  overlay.style.display = 'none';
  return overlayRoot;
}

function openErrorOverlay(): void {
  const el = ensureErrorOverlay();
  el.style.display = 'flex';
  el.setAttribute('aria-hidden', 'false');

  escapeHandler = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      closeErrorOverlay();
    }
  };
  document.addEventListener('keydown', escapeHandler);
}

/**
 * Shows a centered modal with user-safe wording, expandable details (same text as copy bundle),
 * and Copy details for bug reports.
 */
export function presentAppError(reason: unknown): UserFacingError {
  closeErrorOverlay();
  const described = describeUnknownError(reason);
  const dlg = ensureErrorOverlay();

  const expandedEl = dlg.querySelector('#lumen-ge-expanded') as HTMLElement;
  const expandBtn = dlg.querySelector('#lumen-ge-expand-row') as HTMLButtonElement;
  const chevron = dlg.querySelector('#lumen-ge-chevron') as HTMLElement;

  expandedEl.textContent = described.copyReportText;
  expandedEl.style.display = 'none';
  expandedEl.setAttribute('hidden', '');
  expandBtn.setAttribute('aria-expanded', 'false');
  chevron.style.transform = 'rotate(0deg)';

  const titleEl = dlg.querySelector('#lumen-ge-title');
  const bodyEl = dlg.querySelector('#lumen-ge-body');
  if (titleEl) titleEl.innerHTML = escapeHtml(described.title);
  if (bodyEl) bodyEl.textContent = described.userMessage;
  dlg.dataset.copyPayload = described.copyReportText;

  const digest = `[${described.code}] ${described.userMessage}`;
  recordClientError(digest);
  void logToFile(digest).catch(() => {});

  openErrorOverlay();

  const panel = dlg.querySelector('#lumen-ge-panel') as HTMLElement | null;
  queueMicrotask(() => panel?.focus());

  return described;
}

/**
 * Captures uncaught promise rejections and shows the standard dialog.
 * Synchronous window.onerror is logged only (React boundary handles render failures).
 */
export function installGlobalErrorHandlers(): void {
  if (installed) return;
  installed = true;

  window.addEventListener('error', (event) => {
    const err = event.error;
    const fallback =
      typeof event.message === 'string' && event.message ? event.message : 'Script error';
    const msg = err instanceof Error ? `${err.name}: ${err.message}` : fallback;
    // Redact home-directory paths before this raw message reaches the client-error
    // buffer + log file — both feed the shareable diagnostic bundle, and unlike the
    // presentAppError path this one never went through describeUnknownError's
    // redaction. A raw `failed to read /Users/alice/x.wav` would otherwise leak.
    const digest = `Uncaught: ${redactSensitive(msg)}`;
    recordClientError(digest);
    void logToFile(digest).catch(() => {});
  });

  window.addEventListener('unhandledrejection', (event) => {
    presentAppError(event.reason);
    event.preventDefault();
  });

  void logInfo('Global error handlers installed').catch(() => {});
}
