import { invoke } from '@tauri-apps/api/core';
// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { parseSummaryMarkdown } from '../lib/summaryMarkdown.js';
import { TowlineActionTransfer } from './TowlineActionTransfer.js';
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const meetingId = '00000000-0000-4000-8000-000000000001';
const connection = {
  origin: 'https://api.example',
  appOrigin: 'https://tasks.example',
  accountId: 'account',
  accountName: 'Test account',
  available: true,
};
const receipt = {
  key: 'receipt',
  meetingId,
  title: 'Persisted title',
  notes: '',
  due: null,
  sourceUri: `lumen://meeting/${meetingId}`,
  origin: connection.origin,
  appOrigin: connection.appOrigin,
  accountId: 'account',
  taskId: null as string | null,
  state: 'unavailable',
  checkedAt: null,
  error: 'Towline is unavailable.',
};
let el: HTMLDivElement;
let root: Root;
let markdown: string;
beforeEach(() => {
  markdown = '# Private meeting\n\n## Actions\n- Original';
  vi.mocked(invoke).mockReset();
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === 'towline_connection' ? connection : command === 'towline_transfers' ? [] : receipt
  );
  el = document.createElement('div');
  document.body.append(el);
  root = createRoot(el);
});
afterEach(() => {
  act(() => root.unmount());
  el.remove();
});
async function mount() {
  await act(async () =>
    root.render(
      <TowlineActionTransfer
        meetingId={meetingId}
        readActions={() => parseSummaryMarkdown(markdown).actionItems}
      />
    )
  );
}
async function click(text: string) {
  const button = [...el.querySelectorAll('button')].find((b) => b.textContent === text);
  expect(button, text).toBeDefined();
  await act(async () => button?.click());
}
function input(label: string, value: string) {
  const field = el.querySelector(`[aria-label="${label}"]`) as HTMLInputElement;
  act(() => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(field, value);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
}
it('reads current editor actions at review time, exports only selected reviewed fields with equal-text occurrence', async () => {
  await mount();
  markdown = '# Private meeting\n\n## Actions\n- Same action\n- Different action\n- Same   action';
  await click('Send to Towline');
  expect(el.textContent).not.toContain('Original');
  const checks = el.querySelectorAll<HTMLInputElement>('input[type="checkbox"]');
  expect([...checks].every((c) => !c.checked)).toBe(true);
  await act(async () => checks[2]?.click());
  input('Task title 3', 'Reviewed task');
  await click('Send selected to Inbox');
  expect(invoke).toHaveBeenCalledWith('towline_send_action', {
    input: {
      expectedOrigin: 'https://api.example',
      expectedAccountId: 'account',
      meetingId,
      actionText: 'Same   action',
      occurrence: 1,
      title: 'Reviewed task',
      notes: '',
      due: null,
      timestampMs: null,
    },
  });
  expect(
    vi.mocked(invoke).mock.calls.filter(([cmd]) => cmd === 'towline_send_action')
  ).toHaveLength(1);
  expect(JSON.stringify(vi.mocked(invoke).mock.calls)).not.toContain('Private meeting');
});
it('retries persisted payload by key and never offers refresh without a task', async () => {
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === 'towline_connection'
      ? connection
      : command === 'towline_transfers'
        ? [receipt]
        : receipt
  );
  await mount();
  expect(el.textContent).toContain('Persisted title');
  expect(el.textContent).not.toContain('Refresh status');
  await click('Retry saved transfer');
  expect(invoke).toHaveBeenCalledWith('towline_retry_transfer', {
    key: 'receipt',
    expectedOrigin: 'https://api.example',
    expectedAccountId: 'account',
  });
});
it('labels old destinations and prevents retargeting while allowing a validated task link', async () => {
  const old = {
    ...receipt,
    origin: 'https://old-api.example',
    taskId: 'task/one',
    state: 'completed',
    checkedAt: 1730000000000,
  };
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === 'towline_connection'
      ? connection
      : command === 'towline_transfers'
        ? [old]
        : undefined
  );
  await mount();
  expect(el.textContent).toContain('https://old-api.example');
  expect(el.textContent).toContain('Completed');
  expect(el.textContent).toContain('Checked');
  expect(
    [...el.querySelectorAll('button')].find((b) => b.textContent === 'Refresh status')?.disabled
  ).toBe(true);
  await click('Open in Towline');
  expect(invoke).toHaveBeenCalledWith('open_external_url', {
    url: 'https://tasks.example/tug/task%2Fone',
  });
});
it('retains reviewed selection after a pre-queue failure and hides raw failures', async () => {
  await mount();
  await click('Send to Towline');
  await act(async () => el.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click());
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === 'towline_send_action') throw Error('raw-token');
    return connection;
  });
  await click('Send selected to Inbox');
  expect(el.querySelector<HTMLInputElement>('input[type="checkbox"]')?.checked).toBe(true);
  expect(el.textContent).not.toContain('raw-token');
  expect(el.querySelector('[role="alert"]')).not.toBeNull();
});
it('keeps both receipts when the same action key exists at two destinations', async () => {
  const old = {
    ...receipt,
    origin: 'https://old-api.example',
    title: 'Old destination task',
    taskId: 'old-task',
    state: 'open',
  };
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === 'towline_connection'
      ? connection
      : command === 'towline_transfers'
        ? [old, receipt]
        : { ...receipt, state: 'open', taskId: 'new-task' }
  );
  await mount();
  await click('Retry saved transfer');
  expect(el.textContent).toContain('Old destination task');
  expect(el.textContent).toContain('Persisted title');
  expect(el.querySelectorAll('article')).toHaveLength(2);
});
it('returns keyboard focus after closing review and prevents an IME Enter submission', async () => {
  await mount();
  await click('Send to Towline');
  expect(document.activeElement?.textContent).toBe('Review actions for Towline');
  await act(async () => el.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click());
  const title = el.querySelector('[aria-label="Task title 1"]') as HTMLInputElement;
  const event = new KeyboardEvent('keydown', {
    key: 'Enter',
    isComposing: true,
    bubbles: true,
    cancelable: true,
  });
  await act(async () => {
    title.dispatchEvent(event);
  });
  expect(event.defaultPrevented).toBe(true);
  expect(vi.mocked(invoke).mock.calls.some(([command]) => command === 'towline_send_action')).toBe(
    false
  );
  await click('Close review');
  expect(document.activeElement?.textContent).toBe('Send to Towline');
});
it('never retargets a reviewed action after the current destination changes', async () => {
  await mount();
  await click('Send to Towline');
  await act(async () => el.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click());
  vi.mocked(invoke).mockResolvedValue({ ...connection, accountId: 'different-account' });
  await click('Send selected to Inbox');
  expect(el.textContent).toContain('destination changed');
  expect(vi.mocked(invoke).mock.calls.some(([command]) => command === 'towline_send_action')).toBe(
    false
  );
});
it('clears old meeting review and ignores late old history after meeting changes', async () => {
  let resolveOld: (rows: unknown) => void = () => {};
  vi.mocked(invoke).mockImplementation(async (command, args) => {
    if (command === 'towline_connection') return connection;
    if (command === 'towline_transfers' && (args as { meetingId: string }).meetingId === meetingId)
      return new Promise((resolve) => {
        resolveOld = resolve;
      });
    return [];
  });
  await mount();
  await click('Send to Towline');
  await act(async () =>
    root.render(
      <TowlineActionTransfer
        meetingId="00000000-0000-4000-8000-000000000002"
        readActions={() => ['Next meeting action']}
      />
    )
  );
  await act(async () => resolveOld([receipt]));
  expect(el.textContent).not.toContain('Persisted title');
  expect(el.textContent).not.toContain('Review actions for Towline');
  await click('Send to Towline');
  expect(el.textContent).toContain('Next meeting action');
  expect(el.textContent).not.toContain('Original');
});
it('refreshes a linked task manually and reports the returned completed checked time', async () => {
  vi.mocked(invoke).mockImplementation(async (command) =>
    command === 'towline_connection'
      ? connection
      : command === 'towline_transfers'
        ? [{ ...receipt, state: 'open', taskId: 'task' }]
        : { ...receipt, state: 'completed', taskId: 'task', checkedAt: 1730000000000 }
  );
  await mount();
  await click('Refresh status');
  expect(invoke).toHaveBeenCalledWith('towline_refresh_transfer', {
    key: 'receipt',
    expectedOrigin: 'https://api.example',
    expectedAccountId: 'account',
  });
  expect(el.textContent).toContain('Completed');
  expect(el.textContent).toContain('Checked');
});
it('keeps a fresh send receipt when an earlier history read completes late', async () => {
  let resolveHistory: (rows: unknown) => void = () => {};
  vi.mocked(invoke).mockImplementation(async (command) => {
    if (command === 'towline_connection') return connection;
    if (command === 'towline_transfers')
      return new Promise((resolve) => {
        resolveHistory = resolve;
      });
    return { ...receipt, state: 'open', taskId: 'new-task' };
  });
  await mount();
  await click('Send to Towline');
  await act(async () => el.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click());
  await click('Send selected to Inbox');
  await act(async () => resolveHistory([]));
  expect(el.textContent).toContain('Persisted title');
  expect(el.textContent).toContain('Open');
});
