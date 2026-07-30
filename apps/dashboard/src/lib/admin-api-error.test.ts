import { describe, expect, it } from 'vitest';
import { describeAdminApiError } from './admin-api.js';

describe('describeAdminApiError', () => {
  it('turns missing LLM rate units into an actionable operator message', () => {
    expect(
      describeAdminApiError('/admin/config', 409, {
        error: 'llm_rate_card_missing',
        provider: 'assemblyai',
        sku: 'llm:gpt-4.1',
        missingUnits: ['mtok_in', 'mtok_out'],
      })
    ).toBe(
      'Cannot activate this model: add the missing input-token and output-token rate cards for assemblyai / llm:gpt-4.1.'
    );
  });

  it('retains API messages and a stable HTTP fallback', () => {
    expect(
      describeAdminApiError('/admin/config', 409, {
        error: 'conflict',
        message: 'Configuration changed',
      })
    ).toBe('Configuration changed');
    expect(describeAdminApiError('/admin/config', 500, null)).toBe('/admin/config HTTP 500');
  });
});
