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
