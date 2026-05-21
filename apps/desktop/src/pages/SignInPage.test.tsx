// @vitest-environment happy-dom
import { act } from 'react';
import { type Root, createRoot } from 'react-dom/client';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

import { invoke } from '@tauri-apps/api/core';

import { SignInPage } from './SignInPage.js';

let container: HTMLDivElement | null = null;
let root: Root | null = null;

function shell(initialPath = '/sign-in') {
  return (
    <MemoryRouter initialEntries={[initialPath]}>
      <Routes>
        <Route path="/sign-in" element={<SignInPage />} />
        <Route path="/" element={<div data-testid="home-marker">Home</div>} />
      </Routes>
    </MemoryRouter>
  );
}

beforeEach(() => {
  container = document.createElement('div');
  document.body.appendChild(container);
  root = createRoot(container);
  vi.mocked(invoke).mockReset();
});

afterEach(() => {
  act(() => {
    root?.unmount();
  });
  if (container?.parentNode) container.parentNode.removeChild(container);
  container = null;
  root = null;
});

async function flushMicrotasks(): Promise<void> {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

/** Sets value on a controlled `<input>` so React’s `onChange` sees it in happy-dom. */
function setInputValue(el: HTMLInputElement, value: string): void {
  const proto = window.HTMLInputElement.prototype;
  const desc = Object.getOwnPropertyDescriptor(proto, 'value');
  desc?.set?.call(el, value);
  el.dispatchEvent(new Event('input', { bubbles: true }));
}

describe('SignInPage', () => {
  it('shows loading until auth status resolves', async () => {
    let resolveStatus!: (value: unknown) => void;
    const pending = new Promise((r) => {
      resolveStatus = r as (value: unknown) => void;
    });
    vi.mocked(invoke).mockImplementation((cmd: string) => {
      if (cmd === 'get_supabase_auth_status') return pending;
      return Promise.resolve(undefined);
    });

    await act(async () => {
      root?.render(shell());
    });
    expect(container?.textContent).toContain('Loading');

    await act(async () => {
      resolveStatus({
        signedIn: false,
        userId: null,
        userEmail: null,
        supabaseUrlConfigured: true,
      });
      await pending;
    });
    await flushMicrotasks();

    expect(container?.textContent).toContain('Welcome back');
  });

  it('shows disabled-build copy when Supabase is not configured', async () => {
    vi.mocked(invoke).mockImplementation((cmd: string) => {
      if (cmd === 'get_supabase_auth_status') {
        return Promise.resolve({
          signedIn: false,
          userId: null,
          userEmail: null,
          supabaseUrlConfigured: false,
        });
      }
      return Promise.resolve(undefined);
    });

    await act(async () => {
      root?.render(shell());
    });
    await flushMicrotasks();

    expect(container?.textContent).toContain('not enabled for this app build');
    expect(container?.textContent).toContain('administrator');
  });

  it('shows email sign-in when configured and not signed in', async () => {
    vi.mocked(invoke).mockImplementation((cmd: string) => {
      if (cmd === 'get_supabase_auth_status') {
        return Promise.resolve({
          signedIn: false,
          userId: null,
          userEmail: null,
          supabaseUrlConfigured: true,
        });
      }
      return Promise.resolve(undefined);
    });

    await act(async () => {
      root?.render(shell());
    });
    await flushMicrotasks();

    expect(container?.textContent).toContain('Welcome back');
    expect(container?.textContent).toContain('Continue with Google');
    expect(container?.textContent).toContain('or email');
  });

  it('shows account summary when already signed in', async () => {
    vi.mocked(invoke).mockImplementation((cmd: string) => {
      if (cmd === 'get_supabase_auth_status') {
        return Promise.resolve({
          signedIn: true,
          userId: 'uuid-test-user',
          userEmail: 'you@example.com',
          supabaseUrlConfigured: true,
        });
      }
      return Promise.resolve(undefined);
    });

    await act(async () => {
      root?.render(shell());
    });
    await flushMicrotasks();

    expect(container?.textContent).toContain('signed in');
    expect(container?.textContent).toContain('you@example.com');
    expect(container?.textContent).toContain('Sign out');
  });

  it('signs in, triggers sync, and navigates home', async () => {
    let statusCalls = 0;
    vi.mocked(invoke).mockImplementation((cmd: string, payload?: unknown) => {
      if (cmd === 'get_supabase_auth_status') {
        statusCalls += 1;
        if (statusCalls === 1) {
          return Promise.resolve({
            signedIn: false,
            userId: null,
            userEmail: null,
            supabaseUrlConfigured: true,
          });
        }
        return Promise.resolve({
          signedIn: true,
          userId: 'after-login',
          userEmail: 'a@b.co',
          supabaseUrlConfigured: true,
        });
      }
      if (cmd === 'supabase_sign_in_with_password') {
        expect(payload).toEqual({ email: 'a@b.co', password: 'secret' });
        return Promise.resolve({
          signedIn: true,
          userId: 'after-login',
          userEmail: 'a@b.co',
          supabaseUrlConfigured: true,
        });
      }
      if (cmd === 'trigger_cloud_sync_now') {
        return Promise.resolve(undefined);
      }
      return Promise.resolve(undefined);
    });

    await act(async () => {
      root?.render(shell());
    });
    await flushMicrotasks();

    const emailInput = container?.querySelector('input[type="email"]') as HTMLInputElement;
    const passwordInput = container?.querySelector('input[type="password"]') as HTMLInputElement;
    await act(async () => {
      setInputValue(emailInput, 'a@b.co');
      setInputValue(passwordInput, 'secret');
    });

    const signInBtn = [...(container?.querySelectorAll('button') ?? [])].find(
      (b) => b.textContent === 'Sign in with email'
    );
    expect(signInBtn).toBeTruthy();
    expect(signInBtn?.hasAttribute('disabled')).toBe(false);

    await act(async () => {
      signInBtn?.click();
      await Promise.resolve();
    });
    await flushMicrotasks();

    expect(container?.querySelector('[data-testid="home-marker"]')).toBeTruthy();
    expect(container?.textContent).toContain('Home');

    const cmds = vi.mocked(invoke).mock.calls.map((c) => c[0]);
    expect(cmds).toContain('supabase_sign_in_with_password');
    expect(cmds).toContain('trigger_cloud_sync_now');
  });
});
