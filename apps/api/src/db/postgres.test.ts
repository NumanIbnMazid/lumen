import { SEED_RATE_CARDS } from '@lumen/billing-core';
import { describe, expect, it } from 'vitest';
import { seedDefaultCatalog } from './postgres.js';

describe('seedDefaultCatalog', () => {
  it('backfills every missing rate card even when plan revisions already exist', async () => {
    const statements: string[] = [];
    const pool = {
      query: async (statement: string) => {
        statements.push(statement);
        if (statement.includes('count(*)::int as n from pricing_plan_revision')) {
          return { rows: [{ n: 4 }] };
        }
        return { rows: [] };
      },
    };

    await seedDefaultCatalog(pool, async () => {
      throw new Error('existing plans must not be seeded again');
    });

    expect(statements.filter((statement) => statement.includes('provider_rate_card'))).toHaveLength(
      SEED_RATE_CARDS.length
    );
    const cardInserts = statements.filter((statement) => statement.includes('provider_rate_card'));
    expect(
      cardInserts.every((statement) => statement.includes('on conflict (id) do nothing'))
    ).toBe(true);
    expect(statements.some((statement) => statement.includes('pricing_plan ('))).toBe(false);
  });
});
