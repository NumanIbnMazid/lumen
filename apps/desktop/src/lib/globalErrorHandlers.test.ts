import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
const { logInfoMock, logErrorMock } = vi.hoisted(() => ({
  logInfoMock: vi.fn(() => Promise.resolve()),
  logErrorMock: vi.fn(() => Promise.resolve()),
}));
vi.mock('@tauri-apps/plugin-log', () => ({ info: logInfoMock, error: logErrorMock }));
import { clearClientErrorBuffer, getRecentClientErrors } from './clientErrorBuffer.js';
import {
  installGlobalErrorHandlers,
  presentAppError,
  reportAppError,
} from './globalErrorHandlers.js';

beforeEach(() => {
  clearClientErrorBuffer();
  document.body.replaceChildren();
  logErrorMock.mockClear();
  logInfoMock.mockClear();
});
afterEach(() => {
  document.getElementById('lumen-ge-close')?.click();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function click(id: string) {
  document.getElementById(id)?.click();
}

describe('safe reports and modal', () => {
  it('uses one report reference/time for inline surfaces, preview, copy and both logs', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    vi.stubGlobal('navigator', { clipboard: { writeText } });
    const report = reportAppError(new Error('fetch failed'), { command: 'start_recording' });
    expect(document.getElementById('lumen-ge-overlay')).toBeNull();
    expect(getRecentClientErrors()).toBe(report.copyReportText);
    expect(logErrorMock).toHaveBeenLastCalledWith(report.copyReportText);
    const visible = presentAppError(report);
    expect(visible).toBe(report);
    expect(document.getElementById('lumen-ge-action')?.textContent).toContain('Start recording');
    expect(document.getElementById('lumen-ge-reference')?.textContent).toContain(report.reference);
    click('lumen-ge-expand-row');
    expect(document.getElementById('lumen-ge-expanded')?.textContent).toBe(report.copyReportText);
    click('lumen-ge-copy');
    await vi.waitFor(() => expect(writeText).toHaveBeenCalledWith(report.copyReportText));
    expect(document.getElementById('lumen-ge-copy-status')?.textContent).toContain('copied');
  });
  it('omits raw private messages and never interprets them as HTML', () => {
    presentAppError({
      message: '<img src=x onerror=privateSecret> Synthetic private meeting',
      userMessage: 'untrusted recovery',
    });
    expect(document.querySelector('#lumen-ge-panel img')).toBeNull();
    for (const text of ['privateSecret', 'private meeting', 'untrusted recovery']) {
      expect(document.body.textContent).not.toContain(text);
      expect(getRecentClientErrors()).not.toContain(text);
      expect(JSON.stringify(logErrorMock.mock.calls)).not.toContain(text);
    }
  });
  it('shows clipboard failure and exposes the report for manual copying', async () => {
    vi.stubGlobal('navigator', {
      clipboard: { writeText: vi.fn().mockRejectedValue(new Error('denied')) },
    });
    presentAppError('network timeout');
    click('lumen-ge-copy');
    await vi.waitFor(() =>
      expect(document.getElementById('lumen-ge-copy-status')?.textContent).toContain('Copy failed')
    );
    expect(document.getElementById('lumen-ge-expanded')?.hasAttribute('hidden')).toBe(false);
    expect(document.activeElement?.id).toBe('lumen-ge-expanded');
  });
  it('also handles missing Clipboard API without an unhandled error', async () => {
    vi.stubGlobal('navigator', {});
    presentAppError('network timeout');
    click('lumen-ge-copy');
    await vi.waitFor(() =>
      expect(document.getElementById('lumen-ge-copy-status')?.textContent).toContain('Copy failed')
    );
  });
  it.each(['button', 'backdrop', 'escape'])(
    'closes via %s, hides from accessibility and restores focus',
    async (method) => {
      const trigger = document.createElement('button');
      document.body.append(trigger);
      trigger.focus();
      presentAppError('unknown');
      await Promise.resolve();
      if (method === 'button') click('lumen-ge-close');
      if (method === 'backdrop') click('lumen-ge-overlay');
      if (method === 'escape')
        document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
      const overlay = document.getElementById('lumen-ge-overlay');
      expect(overlay?.style.display).toBe('none');
      expect(overlay?.getAttribute('aria-hidden')).toBe('true');
      expect(document.activeElement).toBe(trigger);
    }
  );
  it('keeps clicks and keyboard focus inside the modal until dismissal', async () => {
    presentAppError('network timeout');
    await Promise.resolve();
    click('lumen-ge-panel');
    expect(document.getElementById('lumen-ge-overlay')?.style.display).toBe('flex');
    expect(document.getElementById('lumen-ge-panel')?.getAttribute('aria-describedby')).toContain(
      'lumen-ge-body'
    );
    document.getElementById('lumen-ge-close')?.focus();
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', cancelable: true }));
    expect(document.activeElement?.id).toBe('lumen-ge-expand-row');
    document.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, cancelable: true })
    );
    expect(document.activeElement?.id).toBe('lumen-ge-close');
  });
  it('uses theme tokens with visible fallback values for the modal', () => {
    presentAppError('unknown');
    const style = document.getElementById('lumen-ge-panel')?.getAttribute('style') ?? '';
    expect(style).toMatch(/background:var\(--lumen-glass-fill-strong,\s*#/);
    expect(style).toMatch(/color:var\(--lumen-text-primary,\s*rgba\(/);
    expect(style).toMatch(/border:1px solid var\(--lumen-glass-border-strong,\s*rgba\(/);
  });
});

describe('global handlers', () => {
  it('installs only once', () => {
    installGlobalErrorHandlers();
    installGlobalErrorHandlers();
    expect(logInfoMock).toHaveBeenCalledTimes(1);
  });
  it('records safe window errors without opening a modal', () => {
    installGlobalErrorHandlers();
    window.dispatchEvent(
      Object.assign(new Event('error'), {
        message: 'private fallback',
        error: new ReferenceError('Synthetic private meeting /Users/alice/file'),
      })
    );
    expect(document.getElementById('lumen-ge-overlay')).toBeNull();
    const text = getRecentClientErrors();
    expect(text).toContain('Diagnostic: ReferenceError');
    expect(text).toContain('Command: uncaught_error');
    expect(text).not.toContain('private');
    expect(text).not.toContain('/Users/alice');
    expect(logErrorMock).toHaveBeenCalledWith(text);
  });
  it('reports uncaught promise failures with safe context', () => {
    installGlobalErrorHandlers();
    const event = Object.assign(new Event('unhandledrejection', { cancelable: true }), {
      reason: { cause: new Error('network timeout') },
    });
    window.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    expect(document.getElementById('lumen-ge-overlay')?.style.display).toBe('flex');
    expect(getRecentClientErrors()).toContain('Command: unhandled_promise');
    expect(getRecentClientErrors()).toContain('Code: NETWORK');
  });
});
