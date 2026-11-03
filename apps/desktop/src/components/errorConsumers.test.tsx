// @vitest-environment happy-dom
import { type ReactNode, act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), save: vi.fn(), log: vi.fn(), copy: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ save: mocks.save, open: vi.fn() }));
vi.mock('@tauri-apps/plugin-log', () => ({ error: mocks.log, info: vi.fn(async () => {}) }));
import { describeUnknownError } from '../lib/userFacingError.js';
import { SettingsErrorBoundary } from '../pages/Settings.js';
import { AppErrorBoundary } from './AppErrorBoundary.js';
import { ErrorNotice } from './ErrorNotice.js';
import { ExportMenu } from './ExportMenu.js';
import { HelpDiagnosticsPanel } from './HelpDiagnosticsPanel.js';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
let host: HTMLDivElement;
let root: Root;
const PRIVATE = 'SYNTHETIC_PRIVATE_MEETING_CONTENT';
function button(text: string) {
  const found = [...document.querySelectorAll('button')].find(
    (el) => el.textContent?.trim() === text
  );
  expect(found, `button ${text}`).toBeTruthy();
  return found as HTMLButtonElement;
}
async function render(node: ReactNode) {
  await act(async () => root.render(node));
}
async function click(text: string) {
  await act(async () => button(text).click());
}
beforeEach(() => {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  mocks.invoke.mockReset();
  mocks.save.mockReset();
  mocks.log.mockReset().mockResolvedValue(undefined);
  mocks.copy.mockReset().mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText: mocks.copy },
  });
});
afterEach(() => {
  act(() => root.unmount());
  document.body.innerHTML = '';
  vi.restoreAllMocks();
});

it.each([AppErrorBoundary, SettingsErrorBoundary])(
  'keeps the boundary report stable across render/copy and never logs raw content',
  async (Boundary) => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    let broken = true;
    function Child() {
      if (broken) throw new TypeError(PRIVATE);
      return <p>Recovered screen</p>;
    }
    await render(
      <Boundary>
        <Child />
      </Boundary>
    );
    const report = host.querySelector('pre')?.textContent;
    expect(report).toContain('Reference:');
    expect(host.textContent).not.toContain(PRIVATE);
    expect(mocks.log).toHaveBeenCalledTimes(1);
    expect(mocks.log.mock.calls[0]?.[0]).toBe(report);
    await render(
      <Boundary>
        <Child />
      </Boundary>
    );
    await click('Copy details');
    expect(mocks.copy).toHaveBeenCalledWith(report);
    expect(mocks.log).toHaveBeenCalledTimes(1);
    broken = false;
    await click('Try again');
    expect(host.textContent).toContain('Recovered screen');
  }
);

it('keeps a copy failure visible without throwing or minting another report', async () => {
  const error = describeUnknownError(new Error(PRIVATE), { command: 'export_transcript' });
  await render(<ErrorNotice error={error} />);
  mocks.copy.mockRejectedValueOnce(new Error(PRIVATE));
  await click('Copy details');
  expect(host.textContent).toContain('Could not copy details');
  expect(host.textContent).not.toContain(PRIVATE);
  await click('Copy details');
  expect(mocks.copy).toHaveBeenNthCalledWith(2, error.copyReportText);
  expect(host.textContent).toContain('Copied');
  expect(mocks.log).not.toHaveBeenCalled();
});

it('excludes both personal log paths and extra diagnostics fields from a copied Help report and offers clipboard retry', async () => {
  mocks.invoke.mockResolvedValue({
    appVersion: '1.0.0',
    platform: 'macos',
    arch: 'aarch64',
    bundleIdentifier: 'app.lumen.desktop',
    logDirectory: `/synthetic/${PRIVATE}/logs`,
    primaryLogFileHint: `C:\\synthetic\\${PRIVATE}\\app.log`,
    lastAuthDiagnostic: PRIVATE,
    cloudSync: { lastTursoPingDiagnostic: PRIVATE },
    speakerEngine: {
      embeddingModelTag: 'wespeaker-resnet34-lm-v1',
      embeddingModelPath: PRIVATE,
      embeddingModelPresent: true,
      segmentationModelPresent: false,
      compiledMatchThreshold: 0.8,
      compiledMaxDistinctThreshold: 0.4,
    },
  });
  await render(<HelpDiagnosticsPanel />);
  mocks.copy.mockRejectedValueOnce(new Error(PRIVATE));
  await click('Copy diagnostic report');
  expect(host.textContent).toContain('Could not copy diagnostics');
  await click('Copy diagnostic report');
  const copied = mocks.copy.mock.calls[1]?.[0];
  expect(copied).toContain('App version: 1.0.0');
  expect(copied).toContain('Log paths: omitted for privacy');
  expect(copied).not.toContain(PRIVATE);
  expect(mocks.log).toHaveBeenCalledTimes(1);
  expect(host.textContent).toContain('Copied');
});

it('handles save-dialog rejection inside Export with retryable safe details', async () => {
  mocks.save.mockRejectedValueOnce(new Error(`permission denied ${PRIVATE}`));
  await render(<ExportMenu meetingId="synthetic-id" sessionTitle="Synthetic session" />);
  await click('Export');
  await click('.txtPlain text');
  expect(document.querySelector('[role="alert"]')).not.toBeNull();
  expect(document.body.textContent).not.toContain(PRIVATE);
  expect(mocks.invoke).not.toHaveBeenCalled();
  expect(button('Export').disabled).toBe(false);
  mocks.save.mockResolvedValueOnce('/synthetic/export.txt');
  mocks.invoke.mockResolvedValueOnce(undefined);
  await click('.txtPlain text');
  expect(mocks.invoke).toHaveBeenCalledWith(
    'export_transcript',
    expect.objectContaining({ outputPath: '/synthetic/export.txt' })
  );
});

it('treats save-dialog cancellation as normal and does not write or report an error', async () => {
  mocks.save.mockResolvedValue(null);
  await render(<ExportMenu meetingId="synthetic-id" sessionTitle="Synthetic session" />);
  await click('Export');
  await click('.txtPlain text');
  expect(mocks.invoke).not.toHaveBeenCalled();
  expect(mocks.log).not.toHaveBeenCalled();
  expect(document.querySelector('[role="alert"]')).toBeNull();
  expect(button('Export').disabled).toBe(false);
});
