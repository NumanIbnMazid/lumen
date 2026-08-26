// @vitest-environment happy-dom

import type { VendorRoutingPolicy } from '@lumen/shared-contracts';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  RoutingPrimaryVendorSelect,
  RoutingProblemsAlert,
  VendorRoutingPage,
  focusRoutingEditorTarget,
  visibleRoutingProblems,
} from './VendorRoutingPage.js';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const policy = (version = 4): VendorRoutingPolicy => ({
  version,
  updatedAt: 1_800_000_000_000,
  updatedBy: 'admin',
  routes: [
    {
      capability: 'stt.batch',
      primaryVendorId: 'speechmatics',
      fallbackVendorIds: ['assemblyai'],
      selectors: [],
      failoverAfterConsecutiveErrors: 3,
      enabled: true,
    },
  ],
});

const vendorsResponse = {
  vendors: [
    {
      id: 'speechmatics',
      displayName: 'Speechmatics',
      status: 'active',
      capabilities: ['stt.batch'],
      regions: ['eu1'],
      languages: ['en'],
      supportsBengali: true,
      supportsCodeSwitching: true,
      authMode: 'temp-token',
      trainsOnCustomerData: false,
      updatedAt: 1_800_000_000_000,
    },
    {
      id: 'assemblyai',
      displayName: 'AssemblyAI',
      status: 'active',
      capabilities: ['stt.batch'],
      regions: ['us'],
      languages: ['en'],
      supportsBengali: false,
      supportsCodeSwitching: false,
      authMode: 'server-proxy',
      trainsOnCustomerData: false,
      updatedAt: 1_800_000_000_000,
    },
  ],
  routing: [
    {
      capability: 'stt.batch',
      enabled: true,
      primaryVendorId: 'speechmatics',
      primaryActive: true,
      fallbackVendorIds: ['assemblyai'],
      selectorCount: 0,
      hasBengaliSelector: false,
      canary: null,
    },
  ],
  policyVersion: 4,
  policyState: 'valid',
  policyProblems: [],
};

function jsonResponse(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

afterEach(() => {
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

describe('VendorRoutingPage malformed-policy accessibility', () => {
  it('renders local chain errors and links the invalid capability control to them', () => {
    const localProblem = "stt.live fallback: primary vendor 'soniox' cannot also be a fallback";
    const problems = visibleRoutingProblems([localProblem], null);
    const html = renderToStaticMarkup(
      <>
        <RoutingProblemsAlert problems={problems} />
        <RoutingPrimaryVendorSelect
          capability="stt.live"
          current="soniox"
          options={[{ id: 'soniox', displayName: 'Soniox' }]}
          problems={problems}
          onChange={() => {}}
        />
        <span id="routing-help-stt.live">Live transcription routing help</span>
      </>
    );

    expect(html).toContain('id="routing-errors"');
    expect(html).toContain('role="alert"');
    expect(html).toContain('aria-invalid="true"');
    expect(html).toContain('aria-describedby="routing-help-stt.live routing-errors"');
    expect(html).toContain(localProblem.replaceAll("'", '&#x27;'));
  });

  it('deduplicates the same local and server problem', () => {
    expect(visibleRoutingProblems(['stt.live: broken'], ['stt.live: broken'])).toEqual([
      'stt.live: broken',
    ]);
  });

  it('focuses the requested surviving editor control', () => {
    document.body.innerHTML = `
      <button data-routing-action="edit-entry">Edit</button>
      <button data-routing-action="preview">Preview</button>
      <select aria-label="Primary vendor for Batch transcription"></select>
    `;

    expect(focusRoutingEditorTarget(document, 'first-select')).toBe(true);
    expect(document.activeElement?.getAttribute('aria-label')).toContain('Primary vendor');
    expect(focusRoutingEditorTarget(document, 'preview')).toBe(true);
    expect(document.activeElement?.getAttribute('data-routing-action')).toBe('preview');
  });

  it('preserves an explicit conflict until Reapply or Reload and restores focus', async () => {
    let policyReads = 0;
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.endsWith('/admin/vendors')) return jsonResponse(vendorsResponse);
      if (url.endsWith('/admin/routing-policy') && (init?.method ?? 'GET') === 'GET') {
        policyReads += 1;
        return jsonResponse({
          state: 'valid',
          revision: policyReads === 1 ? 4 : 5,
          policy: policy(policyReads === 1 ? 4 : 5),
          problems: [],
          suggestedReplacement: null,
        });
      }
      if (url.endsWith('/admin/routing-policy/preview')) {
        return jsonResponse(
          {
            currentVersion: 5,
            detail: 'Reload the current policy, then explicitly reapply or discard your draft.',
          },
          409
        );
      }
      throw new Error(`unexpected fetch: ${url}`);
    });
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);

    await act(async () => {
      root.render(<VendorRoutingPage />);
    });
    await vi.waitFor(() => expect(host.textContent).toContain('Edit routing'));
    const edit = host.querySelector<HTMLButtonElement>('[data-routing-action="edit-entry"]');
    await act(async () => edit?.click());
    await vi.waitFor(() =>
      expect(document.activeElement?.getAttribute('aria-label')).toContain('Primary vendor')
    );
    const select = host.querySelector<HTMLSelectElement>(
      'select[aria-label^="Primary vendor for"]'
    );
    await act(async () => {
      if (!select) throw new Error('primary select missing');
      select.value = 'assemblyai';
      select.dispatchEvent(new Event('change', { bubbles: true }));
    });
    const preview = host.querySelector<HTMLButtonElement>('[data-routing-action="preview"]');
    preview?.focus();
    await act(async () => preview?.click());
    await vi.waitFor(() => expect(host.textContent).toContain('newer routing policy'));
    expect(document.activeElement?.getAttribute('data-routing-action')).toBe('conflict-recovery');
    expect(
      host.querySelector<HTMLSelectElement>('select[aria-label^="Primary vendor for"]')?.disabled
    ).toBe(true);

    const preserve = [...host.querySelectorAll('button')].find(
      (button) => button.textContent === 'Reapply draft'
    ) as HTMLButtonElement | undefined;
    await act(async () => preserve?.click());
    await vi.waitFor(() => expect(host.textContent).not.toContain('newer routing policy'));
    expect(document.activeElement?.getAttribute('data-routing-action')).toBe('preview');
    expect(
      host.querySelector<HTMLSelectElement>('select[aria-label^="Primary vendor for"]')?.value
    ).toBe('assemblyai');

    await act(async () => root.unmount());
  });

  it('shows invalid-policy reasons and preserves the complete repair draft after conflict', async () => {
    const safeRepair = policy(8);
    const repairRoute = safeRepair.routes[0];
    if (!repairRoute) throw new Error('repair route missing');
    repairRoute.primaryVendorId = 'assemblyai';
    repairRoute.fallbackVendorIds = ['speechmatics'];
    let policyReads = 0;
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.endsWith('/admin/vendors')) {
        return jsonResponse({
          ...vendorsResponse,
          routing: [],
          policyVersion: 8,
          policyState: 'invalid',
          policyProblems: [
            'Stored routing policy version does not match its authoritative revision.',
          ],
        });
      }
      if (url.endsWith('/admin/routing-policy') && (init?.method ?? 'GET') === 'GET') {
        policyReads += 1;
        return policyReads === 1
          ? jsonResponse({
              state: 'invalid',
              revision: 8,
              policy: null,
              problems: [
                'Stored routing policy version does not match its authoritative revision.',
              ],
              suggestedReplacement: safeRepair,
            })
          : jsonResponse({
              state: 'valid',
              revision: 9,
              policy: policy(9),
              problems: [],
              suggestedReplacement: null,
            });
      }
      if (url.endsWith('/admin/routing-policy/preview')) {
        return jsonResponse({ currentVersion: 9, detail: 'The routing policy changed.' }, 409);
      }
      throw new Error(`unexpected fetch: ${url}`);
    });
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);

    await act(async () => root.render(<VendorRoutingPage />));
    await vi.waitFor(() => expect(host.textContent).toContain('Stored policy is invalid'));
    expect(host.textContent).toContain('does not match its authoritative revision');
    expect(host.textContent).toContain('Routing status');
    expect(host.textContent).toContain('Inactive');

    const edit = host.querySelector<HTMLButtonElement>('[data-routing-action="edit-entry"]');
    await act(async () => edit?.click());
    await vi.waitFor(() =>
      expect(
        host.querySelector<HTMLSelectElement>('select[aria-label^="Primary vendor for"]')?.value
      ).toBe('assemblyai')
    );
    const preview = host.querySelector<HTMLButtonElement>('[data-routing-action="preview"]');
    await act(async () => preview?.click());
    await vi.waitFor(() => expect(host.textContent).toContain('Preserve full repair draft'));
    const preserve = [...host.querySelectorAll('button')].find(
      (button) => button.textContent === 'Preserve full repair draft'
    ) as HTMLButtonElement | undefined;
    await act(async () => preserve?.click());
    await vi.waitFor(() => expect(host.textContent).not.toContain('newer routing policy'));
    expect(
      host.querySelector<HTMLSelectElement>('select[aria-label^="Primary vendor for"]')?.value
    ).toBe('assemblyai');
    expect(document.activeElement?.getAttribute('data-routing-action')).toBe('preview');

    await act(async () => root.unmount());
  });

  it('locks the draft while Preview is in flight', async () => {
    let resolvePreview!: (response: Response) => void;
    const pendingPreview = new Promise<Response>((resolve) => {
      resolvePreview = resolve;
    });
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.endsWith('/admin/vendors')) return jsonResponse(vendorsResponse);
      if (url.endsWith('/admin/routing-policy') && (init?.method ?? 'GET') === 'GET') {
        return jsonResponse({
          state: 'valid',
          revision: 4,
          policy: policy(),
          problems: [],
          suggestedReplacement: null,
        });
      }
      if (url.endsWith('/admin/routing-policy/preview')) return pendingPreview;
      throw new Error(`unexpected fetch: ${url}`);
    });
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);

    await act(async () => root.render(<VendorRoutingPage />));
    await vi.waitFor(() => expect(host.textContent).toContain('Edit routing'));
    await act(async () =>
      host.querySelector<HTMLButtonElement>('[data-routing-action="edit-entry"]')?.click()
    );
    const select = await vi.waitFor(() => {
      const element = host.querySelector<HTMLSelectElement>(
        'select[aria-label^="Primary vendor for"]'
      );
      expect(element).not.toBeNull();
      return element;
    });
    if (!select) throw new Error('primary select missing');
    await act(async () => {
      select.value = 'assemblyai';
      select.dispatchEvent(new Event('change', { bubbles: true }));
    });
    await act(async () =>
      host.querySelector<HTMLButtonElement>('[data-routing-action="preview"]')?.click()
    );
    await vi.waitFor(() =>
      expect(
        host.querySelector<HTMLSelectElement>('select[aria-label^="Primary vendor for"]')?.disabled
      ).toBe(true)
    );

    await act(async () =>
      resolvePreview(jsonResponse({ changes: [], previews: [], currentVersion: 4 }))
    );
    await vi.waitFor(() =>
      expect(
        host.querySelector<HTMLSelectElement>('select[aria-label^="Primary vendor for"]')?.disabled
      ).toBe(false)
    );
    expect(document.activeElement?.getAttribute('data-routing-action')).toBe('save');
    await act(async () => root.unmount());
  });

  it('returns focus to Preview after a server validation response', async () => {
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.endsWith('/admin/vendors')) return jsonResponse(vendorsResponse);
      if (url.endsWith('/admin/routing-policy') && (init?.method ?? 'GET') === 'GET') {
        return jsonResponse({
          state: 'valid',
          revision: 4,
          policy: policy(),
          problems: [],
          suggestedReplacement: null,
        });
      }
      if (url.endsWith('/admin/routing-policy/preview')) {
        return jsonResponse({ problems: ['The server rejected this draft.'] }, 422);
      }
      throw new Error(`unexpected fetch: ${url}`);
    });
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);

    await act(async () => root.render(<VendorRoutingPage />));
    await vi.waitFor(() => expect(host.textContent).toContain('Edit routing'));
    await act(async () =>
      host.querySelector<HTMLButtonElement>('[data-routing-action="edit-entry"]')?.click()
    );
    const select = host.querySelector<HTMLSelectElement>(
      'select[aria-label^="Primary vendor for"]'
    );
    if (!select) throw new Error('primary select missing');
    await act(async () => {
      select.value = 'assemblyai';
      select.dispatchEvent(new Event('change', { bubbles: true }));
    });
    const preview = host.querySelector<HTMLButtonElement>('[data-routing-action="preview"]');
    preview?.focus();
    await act(async () => preview?.click());
    await vi.waitFor(() => expect(host.textContent).toContain('server rejected this draft'));
    expect(document.activeElement?.getAttribute('data-routing-action')).toBe('preview');
    await act(async () => root.unmount());
  });

  it('keeps non-primary repair changes previewable after the server becomes valid', async () => {
    const safeRepair = policy(8);
    const repairRoute = safeRepair.routes[0];
    if (!repairRoute) throw new Error('repair route missing');
    repairRoute.failoverAfterConsecutiveErrors = 7;
    let policyReads = 0;
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.endsWith('/admin/vendors')) {
        return jsonResponse({
          ...vendorsResponse,
          policyVersion: 8,
          policyState: 'invalid',
          policyProblems: ['Invalid stored policy.'],
        });
      }
      if (url.endsWith('/admin/routing-policy') && (init?.method ?? 'GET') === 'GET') {
        policyReads += 1;
        return policyReads === 1
          ? jsonResponse({
              state: 'invalid',
              revision: 8,
              policy: null,
              problems: ['Invalid stored policy.'],
              suggestedReplacement: safeRepair,
            })
          : jsonResponse({
              state: 'valid',
              revision: 9,
              policy: policy(9),
              problems: [],
              suggestedReplacement: null,
            });
      }
      if (url.endsWith('/admin/routing-policy/preview')) {
        return jsonResponse({ currentVersion: 9, detail: 'The routing policy changed.' }, 409);
      }
      throw new Error(`unexpected fetch: ${url}`);
    });
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);

    await act(async () => root.render(<VendorRoutingPage />));
    await vi.waitFor(() => expect(host.textContent).toContain('Review safe repair'));
    await act(async () =>
      host.querySelector<HTMLButtonElement>('[data-routing-action="edit-entry"]')?.click()
    );
    await act(async () =>
      host.querySelector<HTMLButtonElement>('[data-routing-action="preview"]')?.click()
    );
    await vi.waitFor(() => expect(host.textContent).toContain('Preserve full repair draft'));
    await act(async () =>
      host.querySelector<HTMLButtonElement>('[data-routing-action="conflict-recovery"]')?.click()
    );
    const preview = await vi.waitFor(() => {
      const element = host.querySelector<HTMLButtonElement>('[data-routing-action="preview"]');
      expect(element?.disabled).toBe(false);
      return element;
    });
    if (!preview) throw new Error('preview action missing');
    expect(preview.disabled).toBe(false);
    await act(async () => root.unmount());
  });

  it('recognizes when another operator already applied the complete repair', async () => {
    const safeRepair = policy(8);
    let policyReads = 0;
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.endsWith('/admin/vendors')) {
        return jsonResponse({
          ...vendorsResponse,
          policyVersion: 8,
          policyState: 'invalid',
          policyProblems: ['Invalid stored policy.'],
        });
      }
      if (url.endsWith('/admin/routing-policy') && (init?.method ?? 'GET') === 'GET') {
        policyReads += 1;
        return policyReads === 1
          ? jsonResponse({
              state: 'invalid',
              revision: 8,
              policy: null,
              problems: ['Invalid stored policy.'],
              suggestedReplacement: safeRepair,
            })
          : jsonResponse({
              state: 'valid',
              revision: 9,
              policy: policy(9),
              problems: [],
              suggestedReplacement: null,
            });
      }
      if (url.endsWith('/admin/routing-policy/preview')) {
        return jsonResponse({ currentVersion: 9, detail: 'The routing policy changed.' }, 409);
      }
      throw new Error(`unexpected fetch: ${url}`);
    });
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);

    await act(async () => root.render(<VendorRoutingPage />));
    await vi.waitFor(() => expect(host.textContent).toContain('Review safe repair'));
    await act(async () =>
      host.querySelector<HTMLButtonElement>('[data-routing-action="edit-entry"]')?.click()
    );
    await act(async () =>
      host.querySelector<HTMLButtonElement>('[data-routing-action="preview"]')?.click()
    );
    await vi.waitFor(() => expect(host.textContent).toContain('Preserve full repair draft'));
    await act(async () =>
      host.querySelector<HTMLButtonElement>('[data-routing-action="conflict-recovery"]')?.click()
    );
    await vi.waitFor(() => expect(host.textContent).toContain('No save is needed'));
    expect(host.querySelector<HTMLButtonElement>('[data-routing-action="preview"]')?.disabled).toBe(
      true
    );
    expect(document.activeElement?.getAttribute('aria-label')).toContain('Primary vendor');
    await act(async () => root.unmount());
  });

  it('renders policy validity from the exact revision opened in the editor', async () => {
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.endsWith('/admin/vendors')) return jsonResponse(vendorsResponse);
      if (url.endsWith('/admin/routing-policy') && (init?.method ?? 'GET') === 'GET') {
        return jsonResponse({
          state: 'invalid',
          revision: 5,
          policy: null,
          problems: ['The exact newly-read policy is invalid.'],
          suggestedReplacement: policy(5),
        });
      }
      throw new Error(`unexpected fetch: ${url}`);
    });
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);

    await act(async () => root.render(<VendorRoutingPage />));
    expect(host.textContent).not.toContain('Stored policy is invalid');
    await act(async () =>
      host.querySelector<HTMLButtonElement>('[data-routing-action="edit-entry"]')?.click()
    );
    await vi.waitFor(() => expect(host.textContent).toContain('Stored policy is invalid'));
    expect(host.textContent).toContain('The exact newly-read policy is invalid.');
    expect(host.textContent).toContain('policy (v5)');
    await act(async () => root.unmount());
  });

  it('clears a stale invalid warning when the exact editor revision is valid', async () => {
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const url = String(input);
      if (url.endsWith('/admin/vendors')) {
        return jsonResponse({
          ...vendorsResponse,
          policyState: 'invalid',
          policyProblems: ['The earlier summary was invalid.'],
        });
      }
      if (url.endsWith('/admin/routing-policy') && (init?.method ?? 'GET') === 'GET') {
        return jsonResponse({
          state: 'valid',
          revision: 5,
          policy: policy(5),
          problems: [],
          suggestedReplacement: null,
        });
      }
      throw new Error(`unexpected fetch: ${url}`);
    });
    const host = document.createElement('div');
    document.body.append(host);
    const root = createRoot(host);

    await act(async () => root.render(<VendorRoutingPage />));
    await vi.waitFor(() => expect(host.textContent).toContain('Stored policy is invalid'));
    await act(async () =>
      host.querySelector<HTMLButtonElement>('[data-routing-action="edit-entry"]')?.click()
    );
    await vi.waitFor(() => expect(host.textContent).not.toContain('Stored policy is invalid'));
    expect(host.textContent).not.toContain('The earlier summary was invalid.');
    expect(host.textContent).toContain('policy (v5)');
    await act(async () => root.unmount());
  });
});
