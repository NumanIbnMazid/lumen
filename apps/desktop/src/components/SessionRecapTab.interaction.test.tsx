// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const handlers = new Map<string, (event: { payload: unknown }) => void>();
let currentSummary = summary('old', 'Previous outcome. [00:10]', 100);

function summary(id: string, content: string, createdAt: number) {
  return {
    id,
    meetingId: 'm1',
    title: 'Weekly review',
    template: 'smart_recap',
    outputLanguage: 'en',
    detailLevel: 'standard',
    provider: 'test',
    fallbackNotice: null,
    createdAt,
    sections: [
      {
        id: `${id}-section`,
        title: 'At a glance',
        content,
        speakers: [],
        anchorTimeS: 10,
        endTimeS: 12,
        transcriptContext: null,
        originalContent: null,
        manuallyEditedAt: null,
      },
    ],
    actionItems: [],
    keyTimestamps: [],
  };
}

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn((command: string) => {
    if (command === 'get_summary') return Promise.resolve(currentSummary);
    if (command === 'list_summary_versions') {
      return Promise.resolve([
        {
          id: currentSummary.id,
          template: currentSummary.template,
          outputLanguage: 'en',
          detailLevel: 'standard',
          provider: 'test',
          createdAt: currentSummary.createdAt,
        },
      ]);
    }
    if (command === 'generate_summary') return Promise.resolve(undefined);
    return Promise.resolve(undefined);
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((event: string, handler: (event: { payload: unknown }) => void) => {
    handlers.set(event, handler);
    return Promise.resolve(() => handlers.delete(event));
  }),
}));

vi.mock('react-router-dom', () => ({
  useLocation: () => ({ state: null }),
  useNavigate: () => vi.fn(),
}));

vi.mock('../hooks/useSettings.js', () => ({
  useSettings: () => ({
    settings: {
      summaryTemplate: 'smart_recap',
      summaryCustomTemplates: [],
      summaryOutputLanguage: 'en',
      summaryDetailLevel: 'standard',
    },
    save: vi.fn(),
  }),
}));

vi.mock('./RecapTemplatePicker.js', () => ({
  RecapTemplatePicker: () => <button type="button">Smart Recap</button>,
}));

vi.mock('./SummaryTemplateManagerModal.js', () => ({
  SummaryTemplateManagerModal: () => null,
}));

vi.mock('./SummaryMarkdownEditor.js', async () => {
  const React = await import('react');
  return {
    SummaryMarkdownEditor: React.forwardRef(
      ({ markdown }: { markdown: string }, _ref: React.ForwardedRef<unknown>) => (
        <pre>{markdown}</pre>
      )
    ),
  };
});

import { SessionRecapTab } from './SessionRecapTab.js';

let container: HTMLDivElement;
let root: Root;

async function flush(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

beforeEach(() => {
  handlers.clear();
  currentSummary = summary('old', 'Previous outcome. [00:10]', 100);
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  vi.clearAllMocks();
});

describe('SessionRecapTab regeneration review', () => {
  it('shows a side-by-side decision before the user keeps a generated version', async () => {
    await act(async () => {
      root.render(<SessionRecapTab meetingId="m1" isLive={false} onReloadSession={vi.fn()} />);
    });
    await flush();
    const generate = [...container.querySelectorAll('button')].find((button) =>
      button.textContent?.includes('Generate new version')
    );
    expect(generate).toBeInstanceOf(HTMLButtonElement);

    await act(async () => generate?.click());
    await flush();
    currentSummary = summary('new', 'Generated outcome. [00:12]', 200);
    await act(async () => {
      handlers.get('summary-complete')?.({ payload: { meetingId: 'm1' } });
    });
    await flush();

    expect(container.textContent).toContain('Compare generated and previous content');
    expect(container.textContent).toContain('Generated outcome');
    expect(container.textContent).toContain('Previous outcome');
    const keep = [...container.querySelectorAll('button')].find(
      (button) => button.textContent?.trim() === 'Keep new version'
    );
    await act(async () => keep?.click());
    expect(container.textContent).not.toContain('Compare generated and previous content');
  });
});
