import type { Vendor } from '@lumen/shared-contracts';
import { describe, expect, it } from 'vitest';
import {
  capabilityLabel,
  primaryHealthTone,
  vendorName,
  vendorStatusTone,
} from './vendor-routing-view.js';

const vendors: Vendor[] = [
  {
    id: 'speechmatics',
    displayName: 'Speechmatics',
    status: 'active',
    capabilities: ['stt.live', 'stt.batch'],
    regions: [],
    languages: [],
    supportsBengali: true,
    supportsCodeSwitching: false,
    authMode: 'temp-token',
    trainsOnCustomerData: false,
    updatedAt: 1_760_000_000_000,
  },
];

describe('vendor-routing-view', () => {
  it('labels known capabilities and passes through unknown ids', () => {
    expect(capabilityLabel('stt.batch')).toBe('Batch transcription');
    expect(capabilityLabel('llm.recap')).toBe('Recap (LLM)');
    // Unknown capability id falls through to the raw string, never throws.
    expect(capabilityLabel('future.capability' as never)).toBe('future.capability');
  });

  it('maps vendor status to a badge tone (active=success, benchmark=warn)', () => {
    expect(vendorStatusTone('active')).toBe('success');
    expect(vendorStatusTone('benchmark-only')).toBe('warn');
    expect(vendorStatusTone('disabled')).toBe('neutral');
  });

  it('resolves vendor display names, falling back to the id', () => {
    expect(vendorName(vendors, 'speechmatics')).toBe('Speechmatics');
    expect(vendorName(vendors, 'unknown-vendor')).toBe('unknown-vendor');
  });

  it('flags an inactive primary as danger', () => {
    expect(primaryHealthTone(true)).toBe('success');
    expect(primaryHealthTone(false)).toBe('danger');
  });
});
