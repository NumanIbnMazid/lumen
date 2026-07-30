import type { ProviderRateCard } from '@lumen/shared-contracts';
import { llmModelsFromRateCards, modelHasRateCard } from '../../lib/model-catalogue.js';
import { FormField, Input, Select } from '../ui/FormField.js';

export function ModelSelectField({
  label,
  hint,
  value,
  rateCards,
  onChange,
  showEmptyOption = false,
}: {
  label: string;
  hint?: string;
  value: string;
  rateCards: readonly ProviderRateCard[];
  onChange: (value: string) => void;
  /** When true, first option clears the field (for per-user overrides). */
  showEmptyOption?: boolean;
}) {
  const options = llmModelsFromRateCards(rateCards);
  const inCatalogue = modelHasRateCard(value, rateCards);
  const useCustom = value !== '' && !options.includes(value);

  return (
    <FormField label={label} {...(hint ? { hint } : {})}>
      <Select
        value={useCustom ? '__custom__' : value}
        onChange={(e) => {
          const next = e.target.value;
          if (next === '__custom__') {
            onChange(value && !options.includes(value) ? value : '');
            return;
          }
          onChange(next);
        }}
      >
        {showEmptyOption ? <option value="">— unchanged —</option> : null}
        {options.map((m) => (
          <option key={m} value={m}>
            {m}
          </option>
        ))}
        <option value="__custom__">Custom model…</option>
      </Select>
      {useCustom || value === '' ? (
        <Input
          className="mt-2 font-mono text-xs"
          placeholder="model-id"
          value={value}
          onChange={(e) => onChange(e.target.value)}
        />
      ) : null}
      {value && !inCatalogue ? (
        <p className="mt-1 text-xs text-rose-700">
          Both input and output <code className="text-[11px]">llm:{value}</code> rate cards are
          required. The API will reject this model until pricing is complete.
        </p>
      ) : null}
    </FormField>
  );
}
