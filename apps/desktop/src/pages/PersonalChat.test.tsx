// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router-dom';
import { afterEach, expect, it, vi } from 'vitest';
import { PersonalChat } from './PersonalChat.js';

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  settings: {
    personalAiProvider: 'openai',
    chatgptPlanModel: 'gpt-6-astra',
    chatgptPlanEffort: 'max',
    openaiApiKey: 'synthetic',
    openaiModel: 'gpt-6-astra',
    openaiEffort: 'max',
    chatModel: 'gpt-5-mini',
    assemblyAiApiKey: 'synthetic',
  },
  status: { managedMode: false, apiBase: null },
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('../hooks/useSettings.js', () => ({ useSettings: () => ({ settings: mocks.settings }) }));
vi.mock('../hooks/useCloudEntitlements.js', () => ({
  useCloudEntitlements: () => ({ status: mocks.status, loading: false }),
}));
(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const host = document.createElement('div');
let root = createRoot(host);
function render() {
  act(() =>
    root.render(
      <MemoryRouter>
        <PersonalChat />
      </MemoryRouter>
    )
  );
}
function button(text: string) {
  return Array.from(host.querySelectorAll('button')).find((item) => item.textContent === text);
}
function enter(text: string) {
  act(() => {
    const input = host.querySelector('textarea');
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set?.call(input, text);
    input?.dispatchEvent(new Event('input', { bubbles: true }));
  });
}
afterEach(() => {
  act(() => root.unmount());
  root = createRoot(host);
  mocks.invoke.mockReset();
  mocks.status.managedMode = false;
  mocks.settings.openaiApiKey = 'synthetic';
  mocks.settings.personalAiProvider = 'openai';
  mocks.settings.openaiEffort = 'max';
});
it('sends general questions without library lookup or implicit meeting context', async () => {
  mocks.invoke.mockResolvedValue('Synthetic answer');
  render();
  expect(mocks.invoke).not.toHaveBeenCalled();
  expect(host.textContent).toContain('gpt-6-astra');
  expect(host.textContent).toContain('max');
  enter('Synthetic question');
  await act(async () => button('Send')?.click());
  expect(mocks.invoke).toHaveBeenCalledTimes(1);
  expect(mocks.invoke).toHaveBeenCalledWith(
    'send_personal_chat',
    expect.objectContaining({ content: 'Synthetic question', history: [], meetingId: null })
  );
  expect(host.textContent).toContain('Synthetic answer');
  expect(host.querySelector('select')).toBeNull();
  expect(host.textContent).toContain('Context is locked');
  act(() => button('New chat')?.click());
  expect(host.querySelector('select')?.value).toBe('');
  expect(host.textContent).not.toContain('Synthetic answer');
});
it('only loads and sends a recording after explicit selection', async () => {
  mocks.invoke.mockImplementation(async (command) =>
    command === 'search_meetings_page'
      ? { items: [{ id: 'synthetic-meeting', title: 'Synthetic recording' }] }
      : 'Grounded answer'
  );
  render();
  await act(async () => button('Choose a recording to include')?.click());
  act(() => {
    const select = host.querySelector('select');
    if (select) {
      select.value = 'synthetic-meeting';
      select.dispatchEvent(new Event('change', { bubbles: true }));
    }
  });
  enter('Synthetic question');
  await act(async () => button('Send')?.click());
  expect(mocks.invoke).toHaveBeenLastCalledWith(
    'send_personal_chat',
    expect.objectContaining({ meetingId: 'synthetic-meeting' })
  );
});
it('does not display a late reply after cancellation', async () => {
  let finish: (value: string) => void = () => {};
  mocks.invoke.mockImplementation((command) =>
    command === 'send_personal_chat'
      ? new Promise<string>((resolve) => {
          finish = resolve;
        })
      : Promise.resolve()
  );
  render();
  enter('Synthetic question');
  await act(async () => button('Send')?.click());
  await act(async () => button('Stop response')?.click());
  expect(host.textContent).toContain('Stopping delivery');
  await act(async () => finish('Late answer'));
  expect(host.textContent).not.toContain('Late answer');
});
it('shows setup and provider failures without losing the question', async () => {
  mocks.settings.openaiApiKey = '';
  render();
  expect(button('Send')?.disabled).toBe(true);
  act(() => root.unmount());
  root = createRoot(host);
  mocks.settings.openaiApiKey = 'synthetic';
  mocks.invoke.mockRejectedValue('PERSONAL_AI: OpenAI request failed (HTTP 429). Wait and retry.');
  render();
  enter('Keep this question');
  await act(async () => button('Send')?.click());
  expect(host.querySelector('[role="alert"]')?.textContent).toContain('usage limit');
  expect(host.querySelector('textarea')?.value).toBe('Keep this question');
});
it('keeps managed requests out of standalone personal transport', () => {
  mocks.status.managedMode = true;
  render();
  expect(host.querySelector('textarea')).toBeNull();
  expect(mocks.invoke).not.toHaveBeenCalled();
});

it('retries a failed recording lookup without claiming the library is empty', async () => {
  mocks.invoke
    .mockRejectedValueOnce('lookup failed')
    .mockResolvedValueOnce({ items: [{ id: 'synthetic-meeting', title: 'Synthetic recording' }] });
  render();
  await act(async () => button('Choose a recording to include')?.click());
  expect(host.textContent).toContain('Could not load recordings');
  expect(host.textContent).not.toContain('No recordings available');
  await act(async () => button('Retry loading recordings')?.click());
  expect(host.textContent).toContain('Synthetic recording');
  expect(host.querySelector('[role="alert"]')).toBeNull();
});
it('shows safe personal provider guidance for selected-recording failures', async () => {
  mocks.invoke
    .mockResolvedValueOnce({ items: [{ id: 'synthetic-meeting', title: 'Synthetic recording' }] })
    .mockRejectedValueOnce(
      'PERSONAL_AI: OpenAI request failed (HTTP 401). Contact synthetic@example.invalid.'
    );
  render();
  await act(async () => button('Choose a recording to include')?.click());
  act(() => {
    const select = host.querySelector('select');
    if (select) {
      select.value = 'synthetic-meeting';
      select.dispatchEvent(new Event('change', { bubbles: true }));
    }
  });
  enter('Synthetic question');
  await act(async () => button('Send')?.click());
  expect(host.querySelector('[role="alert"]')?.textContent).toContain('API key');
  expect(host.querySelector('[role="alert"]')?.textContent).not.toContain('Contact');
  expect(host.querySelector('[role="alert"]')?.textContent).not.toContain(
    'synthetic@example.invalid'
  );
  expect(host.querySelector('textarea')?.value).toBe('Synthetic question');
});

it.each([
  ['assemblyai', '', 'Lumen default (low)'],
  ['openai', 'default', 'Provider default'],
])('labels %s effort truthfully', (provider, effort, label) => {
  mocks.settings.personalAiProvider = provider;
  mocks.settings.openaiEffort = effort;
  render();
  expect(host.textContent).toContain(`Requested effort: ${label}`);
});

it('follows new replies at the bottom and preserves the reader position above it', async () => {
  let finish: (value: string) => void = () => {};
  mocks.invoke.mockImplementation(
    () =>
      new Promise<string>((resolve) => {
        finish = resolve;
      })
  );
  render();
  const conversation = host.querySelector<HTMLElement>('[aria-label="Conversation"]');
  if (!conversation) throw new Error('Conversation missing');
  let height = 200;
  Object.defineProperties(conversation, {
    clientHeight: { configurable: true, value: 200 },
    scrollHeight: { configurable: true, get: () => height },
  });
  enter('First question');
  height = 300;
  await act(async () => button('Send')?.click());
  height = 600;
  await act(async () => finish('First answer'));
  expect(conversation.scrollTop).toBe(400);
  expect(host.querySelector('[aria-label="Chat context"]')?.textContent).toContain('No meetings');
  act(() => {
    conversation.scrollTop = 100;
    conversation.dispatchEvent(new Event('scroll'));
  });
  enter('Second question');
  await act(async () => button('Send')?.click());
  height = 900;
  await act(async () => finish('Second answer'));
  expect(conversation.scrollTop).toBe(100);
  expect(button('Jump to latest reply')).toBeDefined();
  act(() => button('Jump to latest reply')?.click());
  expect(conversation.scrollTop).toBe(700);
});

it('binds plan requests to the displayed account and clears history after an account switch', async () => {
  mocks.settings.personalAiProvider = 'chatgpt-plan';
  let accountId = 'account-a';
  mocks.invoke.mockImplementation(async (command) => {
    if (command === 'get_chatgpt_plan_status')
      return {
        available: true,
        activeAccountId: accountId,
        pending: false,
        accounts: [{ id: accountId, label: accountId, signedIn: true, planEnabled: true }],
      };
    return 'Account-specific answer';
  });
  await act(async () => render());
  enter('First synthetic question');
  await act(async () => button('Send')?.click());
  expect(mocks.invoke).toHaveBeenCalledWith(
    'send_personal_chat',
    expect.objectContaining({
      expectedChatgptAccountId: 'account-a',
      history: [],
    })
  );
  expect(host.textContent).toContain('Account-specific answer');
  accountId = 'account-b';
  await act(async () => window.dispatchEvent(new Event('lumen:chatgpt-plan-changed')));
  expect(host.textContent).not.toContain('Account-specific answer');
  expect(host.textContent).toContain('ChatGPT account changed');
  enter('Second synthetic question');
  await act(async () => button('Send')?.click());
  expect(mocks.invoke).toHaveBeenLastCalledWith(
    'send_personal_chat',
    expect.objectContaining({
      expectedChatgptAccountId: 'account-b',
      history: [],
      meetingId: null,
    })
  );
});

it('discards an old account reply when the account changes during a request', async () => {
  mocks.settings.personalAiProvider = 'chatgpt-plan';
  let accountId = 'account-a';
  let finish: (value: string) => void = () => {};
  mocks.invoke.mockImplementation(async (command) => {
    if (command === 'get_chatgpt_plan_status')
      return {
        available: true,
        activeAccountId: accountId,
        pending: false,
        accounts: [{ id: accountId, label: accountId, signedIn: true, planEnabled: true }],
      };
    if (command === 'send_personal_chat')
      return new Promise<string>((resolve) => {
        finish = resolve;
      });
    return undefined;
  });
  await act(async () => render());
  enter('Old account question');
  await act(async () => button('Send')?.click());
  accountId = 'account-b';
  await act(async () => window.dispatchEvent(new Event('lumen:chatgpt-plan-changed')));
  await act(async () => finish('Late old account answer'));
  expect(host.textContent).not.toContain('Late old account answer');
  expect(host.textContent).not.toContain('Old account question');
  expect(mocks.invoke).toHaveBeenCalledWith('cancel_personal_chat', expect.any(Object));
});
