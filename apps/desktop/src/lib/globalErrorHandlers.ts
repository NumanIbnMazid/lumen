import { info as logInfo, error as logToFile } from '@tauri-apps/plugin-log';

import { recordClientError } from './clientErrorBuffer.js';
import type { ErrorContext, UserFacingError } from './userFacingError.js';

let installed = false;
let overlayRoot: HTMLDivElement | null = null;
let escapeHandler: ((e: KeyboardEvent) => void) | null = null;

let returnFocus: HTMLElement | null = null;

function closeErrorOverlay(): void {
  if (!overlayRoot?.isConnected || overlayRoot.style.display === 'none') return;
  overlayRoot.style.display = 'none';
  overlayRoot.setAttribute('aria-hidden', 'true');
  const expanded = overlayRoot.querySelector('#lumen-ge-expanded') as HTMLElement | null;
  const chevron = overlayRoot.querySelector('#lumen-ge-chevron') as HTMLElement | null;
  const expandBtn = overlayRoot.querySelector('#lumen-ge-expand-row') as HTMLElement | null;
  if (expanded) {
    expanded.style.display = 'none';
    expanded.setAttribute('hidden', '');
  }
  if (chevron) chevron.style.transform = 'rotate(0deg)';
  if (expandBtn) expandBtn.setAttribute('aria-expanded', 'false');
  if (escapeHandler) {
    document.removeEventListener('keydown', escapeHandler);
    escapeHandler = null;
  }
  if (returnFocus?.isConnected) returnFocus.focus();
  returnFocus = null;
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
      aria-describedby="lumen-ge-action lumen-ge-body lumen-ge-reference"
      style="width:100%;max-height:calc(100vh - 40px);overflow:auto;box-sizing:border-box;max-width:min(440px,calc(100vw - 32px));border-radius:14px;padding:20px 20px 16px;font-family:system-ui,-apple-system,sans-serif;background:var(--lumen-glass-fill-strong, #1c1c26);color:var(--lumen-text-primary, rgba(255, 255, 255, 0.92));box-shadow:var(--lumen-glass-shadow-strong, 0 16px 48px -12px rgba(0, 0, 0, 0.6));border:1px solid var(--lumen-glass-border-strong, rgba(255, 255, 255, 0.16));backdrop-filter:blur(var(--lumen-glass-blur, 24px));-webkit-backdrop-filter:blur(var(--lumen-glass-blur, 24px))"
      tabindex="-1"
    >
      <h2 id="lumen-ge-title" style="margin:0 0 10px;font-size:17px;font-weight:600;color:var(--lumen-error, #fb7185);line-height:1.3;">
        Title
      </h2>
      <p id="lumen-ge-action" style="margin:0 0 6px;font-size:12px;font-weight:600;color:var(--lumen-text-primary, rgba(255,255,255,0.92));"></p>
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
        tabindex="0"
        hidden
        style="display:none;margin:10px 0 0;padding:12px;border-radius:10px;background:var(--lumen-input-fill, rgba(255, 255, 255, 0.06));border:1px solid var(--lumen-input-border, rgba(255, 255, 255, 0.14));font-size:11px;line-height:1.45;color:var(--lumen-text-secondary, rgba(255, 255, 255, 0.7));user-select:text;white-space:pre-wrap;word-break:break-word;max-height:min(280px,42vh);overflow:auto;font-family:ui-monospace,SFMono-Regular,Menlo,Monaco,Consolas,monospace;"
      ></pre>
      <p style="margin:12px 0 0;font-size:11px;line-height:1.45;color:var(--lumen-text-muted, rgba(255, 255, 255, 0.65));">
        Expand <strong>Details</strong> to preview the safe issue report. Raw error text and request contents are omitted.
      </p>
      <p id="lumen-ge-reference" style="margin:8px 0 0;font-size:11px;overflow-wrap:anywhere;color:var(--lumen-text-muted, rgba(255,255,255,0.65));"></p>
      <p id="lumen-ge-copy-status" role="status" aria-live="polite" style="margin:8px 0 0;font-size:12px;color:var(--lumen-text-secondary, rgba(255,255,255,0.7));"></p>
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

  copyBtn?.addEventListener('click', async (e) => {
    e.stopPropagation();
    const payload = overlay.dataset.copyPayload ?? '';
    const status = overlay.querySelector('#lumen-ge-copy-status') as HTMLElement;
    try {
      await navigator.clipboard.writeText(payload);
      if (overlay.dataset.copyPayload === payload) status.textContent = 'Issue details copied.';
    } catch {
      if (overlay.dataset.copyPayload !== payload) return;
      status.textContent = 'Copy failed. Select the report in Details and copy it manually.';
      expandedEl.style.display = 'block';
      expandedEl.removeAttribute('hidden');
      expandBtn.setAttribute('aria-expanded', 'true');
      chevron.style.transform = 'rotate(90deg)';
      expandedEl.focus();
    }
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
  returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  el.style.display = 'flex';
  el.setAttribute('aria-hidden', 'false');

  escapeHandler = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      closeErrorOverlay();
    } else if (e.key === 'Tab') {
      const controls = [...el.querySelectorAll<HTMLElement>('button, [tabindex="0"]')].filter(
        (node) => !node.closest('[hidden]')
      );
      const first = controls[0];
      const last = controls.at(-1);
      const active = document.activeElement;
      if (e.shiftKey && (active === first || !controls.some((node) => node === active))) {
        e.preventDefault();
        last?.focus();
      } else if (!e.shiftKey && (active === last || !controls.some((node) => node === active))) {
        e.preventDefault();
        first?.focus();
      }
    }
  };
  document.addEventListener('keydown', escapeHandler);
}

/**
 * Creates and logs one safe report for inline error surfaces without opening a modal.
 */
export function reportAppError(reason: unknown, context?: ErrorContext): UserFacingError {
  const described = recordClientError(reason, context);
  void logToFile(described.copyReportText).catch(() => {});
  return described;
}

/** Show the same report in an accessible modal with copyable details. */
export function presentAppError(reason: unknown, context?: ErrorContext): UserFacingError {
  closeErrorOverlay();
  const described = reportAppError(reason, context);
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
  if (titleEl) titleEl.textContent = described.title;
  if (bodyEl) bodyEl.textContent = described.userMessage;
  dlg.dataset.copyPayload = described.copyReportText;
  (dlg.querySelector('#lumen-ge-action') as HTMLElement).textContent =
    `Action: ${described.action}`;
  (dlg.querySelector('#lumen-ge-reference') as HTMLElement).textContent =
    `Code: ${described.code} · Reference: ${described.reference}`;
  (dlg.querySelector('#lumen-ge-copy-status') as HTMLElement).textContent = '';

  openErrorOverlay();

  const panel = dlg.querySelector('#lumen-ge-panel') as HTMLElement | null;
  queueMicrotask(() => {
    if (dlg.isConnected && dlg.style.display === 'flex') panel?.focus();
  });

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
    reportAppError(event.error ?? event.message, { command: 'uncaught_error' });
  });

  window.addEventListener('unhandledrejection', (event) => {
    presentAppError(event.reason, { command: 'unhandled_promise' });
    event.preventDefault();
  });

  void logInfo('Global error handlers installed').catch(() => {});
}
