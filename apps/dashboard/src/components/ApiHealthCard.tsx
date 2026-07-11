import { useEffect, useState } from 'react';
import { type ApiHealth, fetchHealth } from '../lib/admin-api.js';
import { componentTone, overallHealthTone } from '../lib/health-view.js';
import { Badge } from './ui/Badge.js';
import { Card } from './ui/Card.js';

/**
 * Live API readiness widget (LUM-0022). Renders the public `/health` endpoint —
 * overall status + per-component config — so an operator sees a degraded API at a
 * glance from the dashboard, without tailing logs.
 */
export function ApiHealthCard() {
  const [health, setHealth] = useState<ApiHealth | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const ac = new AbortController();
    fetchHealth(ac.signal)
      .then((h) => {
        setHealth(h);
        setError(null);
      })
      .catch((e: unknown) => {
        if (e instanceof DOMException && e.name === 'AbortError') return;
        setError(e instanceof Error ? e.message : 'API unreachable');
      });
    return () => ac.abort();
  }, []);

  return (
    <Card title="API health" description="Live control-plane readiness (/health).">
      {error ? (
        <p className="text-sm text-rose-700">{error}</p>
      ) : !health ? (
        <p className="text-sm text-slate-500">Checking…</p>
      ) : (
        <>
          <div className="mb-3">
            <Badge tone={overallHealthTone(health.status)}>{health.status}</Badge>
          </div>
          <dl className="grid gap-2 text-sm sm:grid-cols-2">
            {Object.entries(health.components).map(([name, value]) => (
              <div key={name} className="flex items-center justify-between">
                <dt className="text-slate-500">{name}</dt>
                <dd>
                  <Badge tone={componentTone(value)}>{value}</Badge>
                </dd>
              </div>
            ))}
          </dl>
        </>
      )}
    </Card>
  );
}
