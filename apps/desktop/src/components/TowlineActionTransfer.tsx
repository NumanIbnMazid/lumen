import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import {
  type TowlineConnectionView,
  type TowlineTransfer,
  reviewedActions,
  sameDestination,
  towline,
} from '../lib/towline.js';

type Draft = ReturnType<typeof reviewedActions>[number];
const labels: Record<TowlineTransfer['state'], string> = {
  pending: 'Pending',
  open: 'Open',
  completed: 'Completed',
  missing: 'Missing',
  conflict: 'Conflict',
  unavailable: 'Unavailable',
};
const buttonClass =
  'glass-input px-3 py-2 rounded-lg text-sm disabled:opacity-50 disabled:cursor-not-allowed';

type Props = { meetingId: string; readActions: () => string[] };

export function TowlineActionTransfer(props: Props) {
  return <MeetingActionTransfer key={props.meetingId} {...props} />;
}

function receiptIdentity(receipt: TowlineTransfer) {
  return JSON.stringify([receipt.origin, receipt.accountId, receipt.key]);
}

function MeetingActionTransfer({ meetingId, readActions }: Props) {
  const [connection, setConnection] = useState<TowlineConnectionView | null>(null);
  const [reviewDestination, setReviewDestination] = useState<TowlineConnectionView | null>(null);
  const [drafts, setDrafts] = useState<Draft[] | null>(null);
  const [receipts, setReceipts] = useState<TowlineTransfer[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [notice, setNotice] = useState('');
  const [loaded, setLoaded] = useState(false);
  const lock = useRef(false);
  const reviewTitle = useRef<HTMLHeadingElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    let active = true;
    Promise.all([towline.connection(), towline.transfers(meetingId)])
      .then(([destination, rows]) => {
        if (active) {
          setConnection(destination);
          setReceipts((current) => {
            const known = new Set(current.map(receiptIdentity));
            return [...current, ...rows.filter((row) => !known.has(receiptIdentity(row)))];
          });
          setLoaded(true);
        }
      })
      .catch(() => {
        if (active) setError('Could not load Towline history. Retry to check saved transfers.');
      });
    return () => {
      active = false;
    };
  }, [meetingId]);
  const reviewOpen = drafts !== null;
  const wasReviewOpen = useRef(false);
  useLayoutEffect(() => {
    if (reviewOpen) reviewTitle.current?.focus();
    else if (wasReviewOpen.current) trigger.current?.focus();
    wasReviewOpen.current = reviewOpen;
  }, [reviewOpen]);

  function update(index: number, patch: Partial<Draft>) {
    setDrafts(
      (current) =>
        current?.map((draft, i) => (i === index ? { ...draft, ...patch } : draft)) ?? null
    );
  }
  function remember(receipt: TowlineTransfer) {
    setReceipts((current) => [
      receipt,
      ...current.filter((row) => receiptIdentity(row) !== receiptIdentity(receipt)),
    ]);
  }
  async function run(action: () => Promise<void>) {
    if (lock.current) return;
    lock.current = true;
    setBusy(true);
    setError('');
    setNotice('');
    try {
      await action();
    } catch {
      setError(
        'Towline could not finish this action. Your review and saved transfers are kept. Check the connection in Automations and retry.'
      );
    } finally {
      lock.current = false;
      setBusy(false);
    }
  }
  async function review() {
    // Read the live editor before any async work; a debounced saved summary can be stale.
    const next = reviewedActions(readActions());
    const current = await towline.connection();
    setConnection(current);
    if (!current?.available) {
      setError('Connect Towline in Automations before reviewing a transfer.');
      return;
    }
    setReviewDestination(current);
    setDrafts(next);
  }
  async function send() {
    if (!drafts || !reviewDestination) return;
    const current = await towline.connection();
    setConnection(current);
    if (
      !current?.available ||
      current.origin !== reviewDestination.origin ||
      current.accountId !== reviewDestination.accountId
    ) {
      setError(
        'The Towline destination changed or is unavailable. Close this review, check Automations, then review again.'
      );
      return;
    }
    let sent = 0;
    let queued = 0;
    for (const [index, draft] of drafts.entries()) {
      if (!draft.selected) continue;
      const receipt = await towline.send({
        expectedOrigin: reviewDestination.origin,
        expectedAccountId: reviewDestination.accountId,
        meetingId,
        actionText: draft.actionText,
        occurrence: draft.occurrence,
        title: draft.title,
        notes: draft.notes,
        due: draft.due || null,
        timestampMs: null,
      });
      remember(receipt);
      update(index, { selected: false });
      if (receipt.state === 'open' || receipt.state === 'completed') sent++;
      else queued++;
    }
    setNotice(
      `${sent} sent to Inbox.${queued ? ` ${queued} saved transfer(s) need attention below. Retry uses the saved fields.` : ''}`
    );
  }

  return (
    <section
      aria-label="Towline action transfers"
      aria-busy={busy}
      className="glass rounded-2xl p-4 space-y-3"
      style={{ color: 'var(--lumen-text-primary)' }}
    >
      <div className="flex flex-wrap items-center gap-3">
        <h3 className="text-sm font-semibold">Towline actions</h3>
        <button
          ref={trigger}
          type="button"
          className={buttonClass}
          disabled={busy || drafts !== null}
          onClick={() => void run(review)}
        >
          Send to Towline
        </button>
        {!loaded && (
          <button
            type="button"
            className={buttonClass}
            disabled={busy}
            onClick={() =>
              void run(async () => {
                const [destination, rows] = await Promise.all([
                  towline.connection(),
                  towline.transfers(meetingId),
                ]);
                setConnection(destination);
                setReceipts(rows);
                setLoaded(true);
              })
            }
          >
            Reload transfer history
          </button>
        )}
      </div>
      <p className="text-xs" style={{ color: 'var(--lumen-text-secondary)' }}>
        Select and review actions before sending. No transcript, meeting title, assignee or inferred
        date is included. Set up the connection in Automations.
      </p>
      <p role="alert" className="text-sm" style={{ color: 'var(--lumen-status-warn-text)' }}>
        {error}
      </p>
      <output className="block text-sm">{busy ? 'Working with Towline…' : notice}</output>
      {drafts && (
        <form
          className="space-y-3"
          onKeyDown={(event) => {
            if (
              event.key === 'Enter' &&
              (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229)
            ) {
              event.preventDefault();
              event.stopPropagation();
            }
          }}
          onSubmit={(event) => {
            event.preventDefault();
            void run(send);
          }}
        >
          <h4 ref={reviewTitle} tabIndex={-1} className="font-medium">
            Review actions for Towline
          </h4>
          <p className="text-xs break-all">
            Inbox for {reviewDestination?.accountName} · {reviewDestination?.origin}
          </p>
          {drafts.length === 0 && (
            <p>
              No action items in the current recap. Add items under Actions, then close and review
              again.
            </p>
          )}
          {drafts.map((draft, index) => (
            <fieldset
              key={`${draft.actionText}:${draft.occurrence}`}
              disabled={busy}
              className="rounded-xl border p-3 space-y-2"
              style={{ borderColor: 'var(--lumen-glass-border)' }}
            >
              <legend className="text-sm">Action {index + 1}</legend>
              <label className="flex gap-2 text-sm">
                <input
                  type="checkbox"
                  checked={draft.selected}
                  onChange={(event) => update(index, { selected: event.target.checked })}
                />
                Include action {index + 1}
              </label>
              <p
                className="text-xs whitespace-pre-wrap break-words"
                style={{ color: 'var(--lumen-text-secondary)' }}
              >
                Source action: {draft.actionText}
              </p>
              <label className="block text-sm">
                Task title
                <input
                  aria-label={`Task title ${index + 1}`}
                  className="glass-input block w-full rounded-lg p-2 mt-1"
                  value={draft.title}
                  maxLength={1024}
                  required={draft.selected}
                  onChange={(event) => update(index, { title: event.target.value })}
                />
              </label>
              <label className="block text-sm">
                Notes (optional)
                <textarea
                  aria-label={`Task notes ${index + 1}`}
                  className="glass-input block w-full rounded-lg p-2 mt-1"
                  value={draft.notes}
                  maxLength={65536}
                  onChange={(event) => update(index, { notes: event.target.value })}
                />
              </label>
              <label className="block text-sm">
                Due date (optional)
                <input
                  aria-label={`Task due date ${index + 1}`}
                  className="glass-input block rounded-lg p-2 mt-1"
                  type="date"
                  value={draft.due}
                  onChange={(event) => update(index, { due: event.target.value })}
                />
              </label>
            </fieldset>
          ))}
          <button
            className={buttonClass}
            type="submit"
            disabled={
              busy ||
              !drafts.some((draft) => draft.selected) ||
              drafts.some((draft) => draft.selected && !draft.title.trim())
            }
          >
            Send selected to Inbox
          </button>{' '}
          <button
            className={buttonClass}
            type="button"
            disabled={busy}
            onClick={() => {
              setDrafts(null);
            }}
          >
            Close review
          </button>
        </form>
      )}
      {receipts.length > 0 && (
        <div className="space-y-3">
          <h4 className="text-sm font-medium">Transfer history</h4>
          {receipts.map((receipt) => {
            const current = sameDestination(connection, receipt);
            return (
              <article
                key={receiptIdentity(receipt)}
                className="rounded-xl border p-3 space-y-2 text-sm"
                style={{ borderColor: 'var(--lumen-glass-border)' }}
              >
                <h5 className="font-medium break-words">{receipt.title}</h5>
                <p>
                  {labels[receipt.state]} ·{' '}
                  {receipt.checkedAt === null
                    ? 'Not checked yet'
                    : `Checked ${new Date(receipt.checkedAt).toLocaleString()}`}
                </p>
                <p className="text-xs break-all" style={{ color: 'var(--lumen-text-secondary)' }}>
                  Destination: {receipt.origin} · Account {receipt.accountId}
                  {!current ? ' · Original connection required to retry or refresh' : ''}
                </p>
                {receipt.notes && (
                  <p className="whitespace-pre-wrap break-words">{receipt.notes}</p>
                )}
                {receipt.due && <p>Due {receipt.due}</p>}
                {receipt.error && (
                  <p style={{ color: 'var(--lumen-status-warn-text)' }}>{receipt.error}</p>
                )}
                {(receipt.state === 'pending' || receipt.state === 'unavailable') && (
                  <button
                    type="button"
                    className={buttonClass}
                    disabled={busy || !current}
                    onClick={() =>
                      void run(async () => {
                        remember(
                          await towline.retry(receipt.key, receipt.origin, receipt.accountId)
                        );
                      })
                    }
                  >
                    Retry saved transfer
                  </button>
                )}{' '}
                {receipt.taskId && (
                  <>
                    <button
                      type="button"
                      className={buttonClass}
                      disabled={busy || !current}
                      onClick={() =>
                        void run(async () => {
                          remember(
                            await towline.refresh(receipt.key, receipt.origin, receipt.accountId)
                          );
                        })
                      }
                    >
                      Refresh status
                    </button>{' '}
                    <button
                      type="button"
                      className={buttonClass}
                      disabled={busy}
                      onClick={() =>
                        void run(async () => {
                          await towline.openTask(receipt);
                        })
                      }
                    >
                      Open in Towline
                    </button>
                  </>
                )}
                {receipt.state === 'conflict' && (
                  <p>
                    This action already has a different saved payload. Check the existing task
                    before sending a changed action.
                  </p>
                )}
                {receipt.state === 'missing' && (
                  <p>The linked task is missing. Refresh never recreates it.</p>
                )}
              </article>
            );
          })}
        </div>
      )}
    </section>
  );
}
