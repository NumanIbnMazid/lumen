import { CreateLiveRateCardRequest, type ProviderRateCard } from '@lumen/shared-contracts';
import { useRef, useState } from 'react';
import { createLiveRateCard } from '../../lib/admin-api.js';
import { Button } from '../ui/Button.js';
import { Checkbox, FormField, Input, Select } from '../ui/FormField.js';
import { Modal } from '../ui/Modal.js';

export function CreateLiveRateCardModal({
  onClose,
  onCreated,
}: {
  onClose: () => void;
  onCreated: (card: ProviderRateCard) => Promise<void>;
}) {
  const [provider, setProvider] = useState('');
  const [sku, setSku] = useState('');
  const [amount, setAmount] = useState('');
  const [source, setSource] = useState('');
  const [verified, setVerified] = useState(false);
  const [busy, setBusy] = useState(false);
  const saving = useRef(false);
  const [error, setError] = useState<string | null>(null);
  const parsed = CreateLiveRateCardRequest.safeParse({
    provider,
    sku,
    unit: 'hour',
    unitCostUsd: amount.trim() ? Number(amount) : undefined,
    source,
    verified,
  });
  const save = async () => {
    if (!parsed.success || saving.current) return;
    saving.current = true;
    setBusy(true);
    setError(null);
    try {
      const { card } = await createLiveRateCard(parsed.data);
      await onCreated(card);
      onClose();
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setError(
        message === 'rate_card_exists'
          ? 'A rate already exists for this provider and live SKU. Open the existing card to review it.'
          : message
      );
    } finally {
      saving.current = false;
      setBusy(false);
    }
  };
  return (
    <Modal
      open
      title="Add live speech rate"
      onClose={() => {
        if (!busy) onClose();
      }}
      description="Enter a verified provider cost for a missing live speech SKU. Existing rates are never overwritten."
      footer={
        <>
          <Button variant="secondary" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button onClick={() => void save()} disabled={busy || !parsed.success}>
            {busy ? 'Saving…' : 'Create rate card'}
          </Button>
        </>
      }
    >
      <fieldset disabled={busy} className="grid gap-4">
        <FormField label="Speech provider">
          <Select
            aria-label="Speech provider"
            value={provider}
            disabled={busy}
            onChange={(e) => setProvider(e.target.value)}
          >
            <option value="">Select a provider</option>
            <option value="meta">Meta Muse</option>
            <option value="assemblyai">AssemblyAI</option>
            <option value="speechmatics">Speechmatics</option>
            <option value="soniox">Soniox</option>
            <option value="elevenlabs">ElevenLabs</option>
          </Select>
        </FormField>
        <FormField
          label="Live SKU"
          hint="Create each missing accuracy SKU used by your plans, using the provider's verified rate."
        >
          <Select
            aria-label="Live SKU"
            value={sku}
            disabled={busy}
            onChange={(e) => setSku(e.target.value)}
          >
            <option value="">Select a SKU</option>
            <option value="rt_standard">Realtime standard</option>
            <option value="rt_enhanced">Realtime enhanced</option>
          </Select>
        </FormField>
        <FormField label="USD per audio hour">
          <Input
            aria-label="USD per audio hour"
            type="number"
            min="0"
            step="any"
            value={amount}
            disabled={busy}
            onChange={(e) => setAmount(e.target.value)}
          />
        </FormField>
        <FormField
          label="Pricing source or invoice reference"
          hint="Use a public pricing link or a non-sensitive reference. Do not enter API keys."
        >
          <Input
            aria-label="Pricing source or invoice reference"
            value={source}
            maxLength={2048}
            disabled={busy}
            onChange={(e) => setSource(e.target.value)}
          />
        </FormField>
        <Checkbox
          label="I verified this rate and its per-hour unit against the source."
          checked={verified}
          onChange={setVerified}
        />
        {error ? (
          <p role="alert" className="text-sm text-rose-700">
            {error}
          </p>
        ) : null}
      </fieldset>
    </Modal>
  );
}
