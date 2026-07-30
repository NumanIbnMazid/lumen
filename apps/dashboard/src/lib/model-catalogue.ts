import type { ProviderRateCard } from '@lumen/shared-contracts';

/** LLM model ids from rate-card SKUs (`llm:gpt-5-nano` → `gpt-5-nano`). */
export function llmModelsFromRateCards(cards: readonly ProviderRateCard[]): string[] {
  const models = new Set<string>();
  for (const card of cards) {
    if (card.sku.startsWith('llm:')) {
      const model = card.sku.slice(4);
      if (modelHasRateCard(model, cards)) models.add(model);
    }
  }
  return [...models].sort();
}

export function modelHasRateCard(model: string, cards: readonly ProviderRateCard[]): boolean {
  if (!model.trim()) return true;
  const matching = cards.filter(
    (card) => card.provider === 'assemblyai' && (card.sku === `llm:${model}` || card.sku === model)
  );
  return (
    matching.some((card) => card.unit === 'mtok_in') &&
    matching.some((card) => card.unit === 'mtok_out')
  );
}
