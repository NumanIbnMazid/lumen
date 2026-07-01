import { SEED_RATE_CARDS } from '@lumen/billing-core';
import { describe, expect, it } from 'vitest';
import { llmModelsFromRateCards, modelHasRateCard } from './model-catalogue.js';

describe('model-catalogue', () => {
  it('extracts llm model ids from rate cards', () => {
    const models = llmModelsFromRateCards(SEED_RATE_CARDS);
    expect(models).toContain('gpt-5-nano');
    expect(models).toContain('gemini-2.5-flash-lite');
  });

  it('detects missing rate cards for custom models', () => {
    expect(modelHasRateCard('gpt-5-nano', SEED_RATE_CARDS)).toBe(true);
    expect(modelHasRateCard('unknown-model', SEED_RATE_CARDS)).toBe(false);
  });
});
