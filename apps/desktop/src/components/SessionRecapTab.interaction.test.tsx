// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/**
 * One event, several listeners: `SessionRecapTab`, `useMeetingRecoveryStatus`
 * (LUM-0152) and `SessionRecoveryAction` all subscribe to the same pipeline
 * events. A single-slot map silently keeps only the last registration, so a
 * dispatch would reach one component and quietly skip the one under test.
 */
const handlers = new Map<string, Set<(event: { payload: unknown }) => void>>();

function emit(event: string, payload: unknown): void {
  for (const handler of handlers.get(event) ?? []) handler({ payload });
}
let currentSummary = summary('old', 'Previous outcome. [00:10]', 100);
let loadFailure = false;
let liveMarkdown = '';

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
    if (command === 'towline_connection')
      return Promise.resolve({
        origin: 'https://tasks.example',
        appOrigin: 'https://tasks.example',
        accountId: 'synthetic-account',
        accountName: 'Test account',
        available: true,
      });
    if (command === 'towline_transfers') return Promise.resolve([]);
    if (command === 'get_summary') {
      return loadFailure
        ? Promise.reject(new Error('network offline'))
        : Promise.resolve(currentSummary);
    }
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
    const set = handlers.get(event) ?? new Set();
    set.add(handler);
    handlers.set(event, set);
    return Promise.resolve(() => set.delete(handler));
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
      ({ initialMarkdown }: { initialMarkdown: string }, ref: React.ForwardedRef<unknown>) => {
        React.useImperativeHandle(ref, () => ({
          getMarkdown: () => liveMarkdown || initialMarkdown,
        }));
        return <pre>{initialMarkdown}</pre>;
      }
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
  loadFailure = false;
  liveMarkdown = '';
  const stored = new Map<string, string>();
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => stored.get(key) ?? null,
    setItem: (key: string, value: string) => stored.set(key, value),
    removeItem: (key: string) => stored.delete(key),
    clear: () => stored.clear(),
    key: (index: number) => [...stored.keys()][index] ?? null,
    get length() {
      return stored.size;
    },
  } satisfies Storage);
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});

describe('SessionRecapTab regeneration review', () => {
  it('shows transcript evidence by default', async () => {
    await act(async () => {
      root.render(<SessionRecapTab meetingId="m1" isLive={false} onReloadSession={vi.fn()} />);
    });
    await flush();

    const toggle = [...container.querySelectorAll('button[aria-pressed]')].find((button) =>
      button.textContent?.includes('Timestamps')
    );
    expect(toggle?.getAttribute('aria-pressed')).toBe('true');
    expect(toggle?.getAttribute('title')).toBe('Hide timestamps');
  });

  it('keeps a load failure distinct from an empty recap and offers recovery', async () => {
    loadFailure = true;
    await act(async () => {
      root.render(<SessionRecapTab meetingId="m1" isLive={false} onReloadSession={vi.fn()} />);
    });
    await flush();

    expect(container.textContent).toContain('Recap temporarily unavailable');
    expect(container.textContent).toContain('Your recording is safe');
    expect(container.textContent).not.toContain('Turn this recording into a useful recap');

    loadFailure = false;
    const retry = [...container.querySelectorAll('button')].find((button) =>
      button.textContent?.includes('Try loading recap again')
    );
    await act(async () => retry?.click());
    await flush();
    expect(container.textContent).toContain('Previous outcome');
  });

  it('explains a saved recap that carries no content instead of showing bare headings', async () => {
    // LUM-0132: a native run persisted a recap whose every section body was
    // blank. The tab rendered five empty headings with no explanation and no
    // retry, which reads as a broken product.
    currentSummary = summary('empty', '   ', 100);
    await act(async () => {
      root.render(<SessionRecapTab meetingId="m1" isLive={false} onReloadSession={vi.fn()} />);
    });
    await flush();

    expect(container.textContent).toContain('No recap content was produced');
    const regenerate = [...container.querySelectorAll('button')].find((button) =>
      button.textContent?.includes('Generate new version')
    );
    expect(regenerate).toBeInstanceOf(HTMLButtonElement);
  });

  it('does not show the empty-content notice when the recap has content', async () => {
    await act(async () => {
      root.render(<SessionRecapTab meetingId="m1" isLive={false} onReloadSession={vi.fn()} />);
    });
    await flush();

    expect(container.textContent).not.toContain('No recap content was produced');
  });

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
      emit('summary-complete', { meetingId: 'm1' });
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

it('reviews unsaved live editor actions through the real recap host', async () => {
  vi.stubGlobal('requestIdleCallback', (callback: () => void) => {
    callback();
    return 1;
  });
  await act(async () =>
    root.render(<SessionRecapTab meetingId="m1" isLive={false} onReloadSession={vi.fn()} />)
  );
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 5));
  });
  liveMarkdown = '# Synthetic recap\n\n## Actions\n- Unsaved current action';
  const send = [...container.querySelectorAll('button')].find(
    (button) => button.textContent === 'Send to Towline'
  );
  await act(async () => send?.click());
  expect(container.querySelector<HTMLInputElement>('[aria-label="Task title 1"]')?.value).toBe(
    'Unsaved current action'
  );
  expect(currentSummary.actionItems).toEqual([]);
});
