import type { ProviderRateCard } from '@lumen/shared-contracts';

/** LLM model ids from rate-card SKUs (`llm:gpt-5-nano` → `gpt-5-nano`). */
export function llmModelsFromRateCards(cards: readonly ProviderRateCard[]): string[] {
  const models = new Set<string>();
  for (const card of cards) {
    if (card.sku.startsWith('llm:')) models.add(card.sku.slice(4));
  }
  return [...models].sort();
}

export function modelHasRateCard(model: string, cards: readonly ProviderRateCard[]): boolean {
  if (!model.trim()) return true;
  return cards.some((c) => c.sku === `llm:${model}` || c.sku === model);
}
