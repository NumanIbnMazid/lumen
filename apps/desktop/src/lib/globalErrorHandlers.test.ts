import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const { logInfoMock, logErrorMock } = vi.hoisted(() => ({
  logInfoMock: vi.fn(() => Promise.resolve()),
  logErrorMock: vi.fn(() => Promise.resolve()),
}));

vi.mock('@tauri-apps/plugin-log', () => ({
  info: logInfoMock,
  error: logErrorMock,
}));

import * as userFacingError from './userFacingError.js';

import { clearClientErrorBuffer, getRecentClientErrors } from './clientErrorBuffer.js';
import { presentAppError } from './globalErrorHandlers.js';

describe('presentAppError', () => {
  beforeEach(() => {
    clearClientErrorBuffer();
    document.body.replaceChildren();
    logErrorMock.mockClear();
    logInfoMock.mockClear();
    vi.restoreAllMocks();
  });

  afterEach(() => {
    document.body.replaceChildren();
    vi.restoreAllMocks();
  });

  it('shows overlay, logs digest, and records NETWORK client error', () => {
    const result = presentAppError(new Error('fetch failed: connection refused'));

    expect(result.code).toBe('NETWORK');

    const overlay = document.getElementById('lumen-ge-overlay');
    expect(overlay).not.toBeNull();
    expect(overlay?.style.display).toBe('flex');
    expect(overlay?.getAttribute('aria-hidden')).toBe('false');

    expect(logErrorMock).toHaveBeenCalled();
    expect(getRecentClientErrors()).toContain('[NETWORK]');

    const title = document.querySelector('#lumen-ge-title');
    const body = document.querySelector('#lumen-ge-body');
    expect(title?.textContent).toBeTruthy();
    expect(body?.textContent).toBeTruthy();

    expect(overlay?.dataset.copyPayload).toBe(result.copyReportText);
  });

  it('escapes angle brackets in titles when rendering innerHTML', () => {
    vi.spyOn(userFacingError, 'describeUnknownError').mockReturnValueOnce({
      title: '<b>Bad</b>',
      userMessage: 'safe body',
      code: 'TEST',
      copyReportText: 'copy bundle',
    });

    presentAppError('ignored');

    const title = document.querySelector('#lumen-ge-title');
    expect(title?.innerHTML).not.toContain('<b>');
    expect(title?.innerHTML).toContain('&lt;b&gt;');
  });

  it('copy button writes dataset copyPayload to clipboard', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    const prev = Object.getOwnPropertyDescriptor(navigator, 'clipboard');
    try {
      Object.defineProperty(navigator, 'clipboard', {
        value: { writeText },
        configurable: true,
      });

      vi.spyOn(userFacingError, 'describeUnknownError').mockReturnValueOnce({
        title: 'T',
        userMessage: 'U',
        code: 'CLIP',
        copyReportText: 'PAYLOAD_FOR_CLIPBOARD_TEST',
      });

      presentAppError('any');

      document
        .querySelector('#lumen-ge-copy')
        ?.dispatchEvent(new MouseEvent('click', { bubbles: true }));

      await vi.waitFor(() => {
        expect(writeText).toHaveBeenCalledWith('PAYLOAD_FOR_CLIPBOARD_TEST');
      });
    } finally {
      if (prev) {
        Object.defineProperty(navigator, 'clipboard', prev);
      } else {
        Reflect.deleteProperty(navigator, 'clipboard');
      }
    }
  });

  // LUM-0236: a QA pass reported the dialog as undismissable (OK, the banner's
  // ×, and repeated attempts all failed to clear it). Read alongside the panel
  // CSS defect fixed in this same patch, the far more likely explanation is
  // that a human aiming at an invisible, unbordered panel kept missing its
  // small hit targets while landing on inert panel padding (which stops the
  // click reaching the backdrop's own dismiss handler) — not a broken handler.
  // These lock down that every dismiss path actually works at the DOM level.
  it('OK button click closes the overlay', () => {
    presentAppError(new Error('boom'));
    const overlay = document.getElementById('lumen-ge-overlay');
    expect(overlay?.style.display).toBe('flex');

    document
      .querySelector('#lumen-ge-close')
      ?.dispatchEvent(new MouseEvent('click', { bubbles: true }));

    expect(overlay?.style.display).toBe('none');
  });

  it('clicking the backdrop outside the panel closes the overlay', () => {
    presentAppError(new Error('boom'));
    const overlay = document.getElementById('lumen-ge-overlay');
    expect(overlay?.style.display).toBe('flex');

    // Dispatched on the overlay itself (the full-screen scrim), not on the
    // panel — this is the click-outside-to-dismiss path.
    overlay?.dispatchEvent(new MouseEvent('click', { bubbles: true }));

    expect(overlay?.style.display).toBe('none');
  });

  it('clicking inside the panel body (not a control) does not close the overlay', () => {
    // Documents the intentional stopPropagation on the panel: a modal must not
    // dismiss itself just because a click landed somewhere inside its own
    // bounds. This is the behaviour that, combined with an invisible panel a
    // human cannot see the edges of, produces the "won't dismiss" symptom —
    // without the click handling itself being wrong.
    presentAppError(new Error('boom'));
    const overlay = document.getElementById('lumen-ge-overlay');
    const panel = document.getElementById('lumen-ge-panel');

    panel?.dispatchEvent(new MouseEvent('click', { bubbles: true }));

    expect(overlay?.style.display).toBe('flex');
  });

  it('Escape closes the overlay', () => {
    presentAppError(new Error('boom'));
    const overlay = document.getElementById('lumen-ge-overlay');
    expect(overlay?.style.display).toBe('flex');

    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));

    expect(overlay?.style.display).toBe('none');
  });

  it('panel container gives every var() a literal, legible fallback (LUM-0236)', () => {
    // The panel previously styled itself with background/box-shadow/border
    // custom properties that had no fallback, so a theme block missing one of
    // them (or the stylesheet not yet loaded when the handler first fires)
    // rendered an invisible panel: heading, body and buttons drawn directly
    // over the page with no card and no backdrop separation. Every var() the
    // panel container declares must carry a literal fallback so that can never
    // recur, regardless of what themes.css does or does not define.
    presentAppError(new Error('boom'));
    const panel = document.getElementById('lumen-ge-panel');
    const style = panel?.getAttribute('style') ?? '';

    expect(style).toMatch(/background:var\(--lumen-glass-fill-strong,\s*#/);
    expect(style).toMatch(/color:var\(--lumen-text-primary,\s*rgba\(/);
    expect(style).toMatch(/box-shadow:var\(--lumen-glass-shadow-strong,\s*0/);
    expect(style).toMatch(/border:1px solid var\(--lumen-glass-border-strong,\s*rgba\(/);
    expect(style).toMatch(/backdrop-filter:blur\(var\(--lumen-glass-blur,\s*\d+px\)\)/);
  });
});

describe('installGlobalErrorHandlers', () => {
  beforeEach(async () => {
    const { clearClientErrorBuffer: clearBuf } = await import('./clientErrorBuffer.js');
    clearBuf();
    document.body.replaceChildren();
    logInfoMock.mockClear();
    logErrorMock.mockClear();
  });

  it('logs once when invoked twice (idempotent)', async () => {
    vi.resetModules();

    const fresh = await import('./globalErrorHandlers.js');
    fresh.installGlobalErrorHandlers();
    fresh.installGlobalErrorHandlers();

    expect(logInfoMock).toHaveBeenCalledTimes(1);
    expect(logInfoMock).toHaveBeenCalledWith('Global error handlers installed');
  });

  it('delivers reason to presentAppError on synthetic unhandledrejection', async () => {
    vi.resetModules();
    document.body.replaceChildren();

    const ufe = await import('./userFacingError.js');
    vi.spyOn(ufe, 'describeUnknownError').mockReturnValue({
      title: 'T',
      userMessage: 'U',
      code: 'UNEXPECTED',
      copyReportText: 'copy',
    });

    const fresh = await import('./globalErrorHandlers.js');
    fresh.installGlobalErrorHandlers();

    const reason = new Error('rejected');
    const p = Promise.reject(reason);
    void p.catch(() => {});
    const evt = Object.assign(new Event('unhandledrejection'), {
      promise: p,
      reason,
    });
    window.dispatchEvent(evt);

    expect(document.getElementById('lumen-ge-overlay')).not.toBeNull();

    vi.restoreAllMocks();
  });

  it('records window "error" events to buffer and log without opening overlay', async () => {
    vi.resetModules();
    document.body.replaceChildren();
    logErrorMock.mockClear();

    const buffer = await import('./clientErrorBuffer.js');
    buffer.clearClientErrorBuffer();

    const fresh = await import('./globalErrorHandlers.js');
    fresh.installGlobalErrorHandlers();

    const err = new ReferenceError('bad ref');
    const evt = Object.assign(new Event('error'), {
      message: err.message,
      error: err,
    });
    window.dispatchEvent(evt);

    expect(buffer.getRecentClientErrors()).toContain('Uncaught: ReferenceError: bad ref');
    expect(logErrorMock).toHaveBeenCalledWith('Uncaught: ReferenceError: bad ref');
    expect(document.getElementById('lumen-ge-overlay')).toBeNull();
  });

  it('redacts home-directory paths from raw window "error" messages (no PII in diagnostics)', async () => {
    vi.resetModules();
    logErrorMock.mockClear();
    const buffer = await import('./clientErrorBuffer.js');
    buffer.clearClientErrorBuffer();

    const fresh = await import('./globalErrorHandlers.js');
    fresh.installGlobalErrorHandlers();

    const err = new Error('failed to read /Users/alice/Documents/secret-meeting.wav');
    window.dispatchEvent(Object.assign(new Event('error'), { message: err.message, error: err }));

    // The raw username-bearing path must not reach the shareable buffer or the log.
    const captured = buffer.getRecentClientErrors();
    expect(captured).not.toContain('/Users/alice');
    expect(captured).toContain('[folder]');
    expect(logErrorMock).toHaveBeenCalledWith(expect.stringContaining('[folder]'));
    expect(logErrorMock).not.toHaveBeenCalledWith(expect.stringContaining('/Users/alice'));
  });
});
