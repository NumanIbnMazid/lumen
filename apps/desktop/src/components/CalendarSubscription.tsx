import { invoke } from '@tauri-apps/api/core';
import { type FormEvent, useCallback, useEffect, useState } from 'react';

/**
 * Subscribe to a calendar by pasting its secret ICS link (LUM-0259).
 *
 * Deliberately not OAuth. Every calendar worth reading publishes a private ICS
 * URL, so this needs no third party holding a token on the user's behalf, no
 * consent screen, and no per-platform binding — and it is read-only, so the
 * worst it can do to a calendar is nothing.
 */
export function CalendarSubscription() {
  const [url, setUrl] = useState('');
  const [saved, setSaved] = useState<string | null>(null);
  const [status, setStatus] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const current = (await invoke<string | null>('get_calendar_url')) ?? '';
      setUrl(current);
      setSaved(current);
    } catch {
      /* Not fatal — the field simply starts empty. */
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    setStatus(null);
    try {
      await invoke<void>('set_calendar_url', { url });
      setSaved(url);
      // Prove it works now rather than leaving the reader to discover at the
      // start of their next meeting that the link was wrong.
      const events = await invoke<unknown[]>('list_todays_events');
      setStatus(
        url.trim() === ''
          ? 'Calendar removed.'
          : `Connected — ${events.length} ${events.length === 1 ? 'meeting' : 'meetings'} today.`
      );
    } catch (e) {
      setStatus(typeof e === 'string' ? e : 'That calendar could not be read.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <form onSubmit={submit} className="space-y-2">
      <p className="text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
        Paste the private ICS link from your calendar. Lumen only reads it, and only to show today's
        meetings and suggest who is in the room.
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <input
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          placeholder="https://…/basic.ics"
          aria-label="Calendar link"
          className="glass-input min-w-0 flex-1 rounded-lg px-3 py-2 text-sm outline-none focus:glass-input-focus"
          style={{ color: 'var(--lumen-text-primary)' }}
        />
        <button
          type="submit"
          disabled={busy || url === saved}
          className="rounded-lg px-3 py-2 text-xs font-medium lumen-interactive-hover disabled:opacity-40"
          style={{ color: 'var(--lumen-text-secondary)' }}
        >
          {busy ? 'Checking…' : 'Save'}
        </button>
      </div>
      {status ? (
        <output className="block text-xs" style={{ color: 'var(--lumen-text-muted)' }}>
          {status}
        </output>
      ) : null}
    </form>
  );
}
