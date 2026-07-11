import { useEffect, useState } from 'react';
import { type RetentionStatusResponse, fetchRetentionStatus } from '../lib/admin-api.js';
import {
  formatRetentionWindow,
  retentionCountLabel,
  retentionTone,
} from '../lib/retention-view.js';
import { Badge } from './ui/Badge.js';
import { Card } from './ui/Card.js';

/**
 * Data-retention visibility (LUM-0041). Shows each category's retention window and
 * how many rows are already past it. Read-only — deletion/enforcement is a
 * separate owner-gated job; this card is the operator's view of the debt.
 */
export function RetentionStatusCard() {
  const [status, setStatus] = useState<RetentionStatusResponse | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    fetchRetentionStatus(controller.signal)
      .then(setStatus)
      .catch((e) => {
        if (e instanceof DOMException && e.name === 'AbortError') return;
        setError(e instanceof Error ? e.message : String(e));
      });
    return () => controller.abort();
  }, []);

  return (
    <Card
      title="Data retention"
      description="Retention windows and rows already past them. Deletion is a separate, owner-gated job."
    >
      {error ? (
        <p className="text-sm text-rose-700">{error}</p>
      ) : !status ? (
        <p className="text-sm text-slate-500">Loading…</p>
      ) : (
        <table className="w-full text-sm">
          <thead>
            <tr className="text-left text-xs text-slate-500">
              <th className="pb-2 font-medium">Category</th>
              <th className="pb-2 font-medium">Window</th>
              <th className="pb-2 text-right font-medium">Past retention</th>
            </tr>
          </thead>
          <tbody>
            {status.categories.map((cat) => (
              <tr key={cat.key} className="border-t border-slate-100">
                <td className="py-2 text-slate-700">{cat.label}</td>
                <td className="py-2 text-slate-500">{formatRetentionWindow(cat.retentionDays)}</td>
                <td className="py-2 text-right">
                  <Badge tone={retentionTone(cat.expiredCount)}>
                    {retentionCountLabel(cat.expiredCount)}
                  </Badge>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </Card>
  );
}
