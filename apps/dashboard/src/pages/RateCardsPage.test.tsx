// @vitest-environment happy-dom
import type { CreateLiveRateCardRequest, ProviderRateCard } from '@lumen/shared-contracts';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createLiveRateCard } from '../lib/admin-api.js';
import { RateCardsPage } from './RateCardsPage.js';

let cards: ProviderRateCard[] = [];
vi.mock('../hooks/useAdminData.js', () => ({
  useAdminData: () => ({ data: { rateCards: cards }, loading: false, reload: async () => {} }),
}));
vi.mock('../lib/admin-api.js', () => ({
  createLiveRateCard: vi.fn(async (request: CreateLiveRateCardRequest) => {
    const { verified: _verified, ...pricing } = request;
    const card = { ...pricing, id: 'synthetic-card', effectiveFrom: 1000, verifiedAt: 1000 };
    cards.push(card);
    return { card };
  }),
}));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
const host = document.createElement('div');
document.body.appendChild(host);
let root = createRoot(host);
afterEach(() => {
  act(() => root.unmount());
  root = createRoot(host);
  cards = [];
  vi.clearAllMocks();
});

function button(label: string) {
  const found = Array.from(host.querySelectorAll('button')).find(
    (entry) => entry.textContent === label
  );
  if (!found) throw new Error(`Missing button: ${label}`);
  return found;
}
async function setField(label: string, value: string) {
  const field = host.querySelector<HTMLInputElement | HTMLSelectElement>(`[aria-label="${label}"]`);
  if (!field) throw new Error(`Missing field: ${label}`);
  await act(async () => {
    Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value')?.set?.call(field, value);
    field.dispatchEvent(
      new Event(field.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true })
    );
  });
}

describe('operator live rate provisioning', () => {
  it.each(['meta', 'assemblyai'])(
    'requires an explicit verified %s price and displays the created card',
    async (provider) => {
      await act(async () => root.render(<RateCardsPage />));
      await act(async () => button('Add live speech rate').click());
      expect(
        (host.querySelector('[aria-label="USD per audio hour"]') as HTMLInputElement).value
      ).toBe('');
      expect(button('Create rate card').disabled).toBe(true);
      await setField('Speech provider', provider);
      await setField('Live SKU', 'rt_standard');
      await setField('USD per audio hour', '0.72');
      await setField('Pricing source or invoice reference', 'synthetic-reference');
      expect(button('Create rate card').disabled).toBe(true);
      await act(async () =>
        host.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click()
      );
      expect(button('Create rate card').disabled).toBe(false);
      await act(async () => {
        button('Create rate card').click();
        button('Create rate card').click();
      });
      expect(createLiveRateCard).toHaveBeenCalledOnce();
      expect(createLiveRateCard).toHaveBeenCalledWith({
        provider,
        sku: 'rt_standard',
        unit: 'hour',
        unitCostUsd: 0.72,
        source: 'synthetic-reference',
        verified: true,
      });
      expect(host.querySelector('[aria-labelledby="drawer-title"]')?.textContent).toContain(
        '$0.72/hr'
      );
      expect(host.textContent).toContain('Operator-verified rate.');
      expect(host.textContent).toContain('synthetic-reference');
      expect(host.textContent).toContain(provider);
      expect(host.querySelector('[aria-label="USD per audio hour"]')).toBeNull();
    }
  );

  it('keeps entered evidence visible when creation is rejected', async () => {
    vi.mocked(createLiveRateCard).mockRejectedValueOnce(new Error('rate_card_exists'));
    await act(async () => root.render(<RateCardsPage />));
    await act(async () => button('Add live speech rate').click());
    await setField('Speech provider', 'meta');
    await setField('Live SKU', 'rt_standard');
    await setField('USD per audio hour', '0');
    await setField('Pricing source or invoice reference', 'synthetic-zero-rate-reference');
    await act(async () => host.querySelector<HTMLInputElement>('input[type="checkbox"]')?.click());
    await act(async () => button('Create rate card').click());
    expect(host.querySelector('[role="alert"]')?.textContent).toBe(
      'A rate already exists for this provider and live SKU. Open the existing card to review it.'
    );
    expect(
      (host.querySelector('[aria-label="USD per audio hour"]') as HTMLInputElement).value
    ).toBe('0');
    expect(button('Create rate card').disabled).toBe(false);
  });
});
