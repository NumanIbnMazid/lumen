import type {
  Capability,
  Vendor,
  VendorChangeSideEffectPreview,
  VendorRoutingPolicy,
} from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useEffect, useMemo, useState } from 'react';
import { AdminTable, sortableHeader } from '../components/ui/AdminTable.js';
import { Badge } from '../components/ui/Badge.js';
import { Button } from '../components/ui/Button.js';
import { Card } from '../components/ui/Card.js';
import { Select } from '../components/ui/FormField.js';
import { PageHeader } from '../components/ui/PageHeader.js';
import { Spinner } from '../components/ui/Spinner.js';
import { StatCard } from '../components/ui/StatCard.js';
import {
  type AdminVendorsResponse,
  type RoutingSummaryRow,
  fetchRoutingPolicy,
  fetchVendors,
  previewRoutingPolicy,
  putRoutingPolicy,
} from '../lib/admin-api.js';
import {
  applyPrimarySwap,
  eligiblePrimaryVendors,
  pendingPrimarySwaps,
  preparePolicyForSave,
  previewSummaryLine,
} from '../lib/vendor-routing-edit.js';
import {
  capabilityLabel,
  primaryHealthTone,
  vendorName,
  vendorStatusTone,
} from '../lib/vendor-routing-view.js';

export function VendorRoutingPage() {
  const [data, setData] = useState<AdminVendorsResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  // Editor state. `base` is the policy we diff/save against; `draft` carries the
  // in-progress swaps. `preview` is cleared on every edit so Save always follows
  // a fresh preview (preview-before-PUT).
  const [base, setBase] = useState<VendorRoutingPolicy | null>(null);
  const [draft, setDraft] = useState<VendorRoutingPolicy | null>(null);
  const [preview, setPreview] = useState<VendorChangeSideEffectPreview[] | null>(null);
  const [busy, setBusy] = useState<'idle' | 'entering' | 'previewing' | 'saving'>('idle');
  const [problems, setProblems] = useState<string[] | null>(null);
  const editing = draft !== null && base !== null;

  const load = () => {
    setLoading(true);
    setError(null);
    return fetchVendors()
      .then(setData)
      .catch((e) => setError(e instanceof Error ? e.message : String(e)))
      .finally(() => setLoading(false));
  };

  useEffect(() => {
    const controller = new AbortController();
    setLoading(true);
    fetchVendors(controller.signal)
      .then(setData)
      .catch((e) => {
        if (!controller.signal.aborted) setError(e instanceof Error ? e.message : String(e));
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoading(false);
      });
    return () => controller.abort();
  }, []);

  const vendors = data?.vendors ?? [];

  const enterEdit = async () => {
    setBusy('entering');
    setProblems(null);
    try {
      const { policy } = await fetchRoutingPolicy();
      setBase(policy);
      setDraft(policy);
      setPreview(null);
    } catch (e) {
      setProblems([e instanceof Error ? e.message : String(e)]);
    } finally {
      setBusy('idle');
    }
  };

  const cancelEdit = () => {
    setBase(null);
    setDraft(null);
    setPreview(null);
    setProblems(null);
  };

  const swaps = base && draft ? pendingPrimarySwaps(base, draft) : [];

  const runPreview = async () => {
    if (!draft) return;
    setBusy('previewing');
    setProblems(null);
    try {
      const res = await previewRoutingPolicy(draft);
      setPreview(res.previews);
    } catch (e) {
      setProblems([e instanceof Error ? e.message : String(e)]);
    } finally {
      setBusy('idle');
    }
  };

  const save = async () => {
    if (!draft || !base) return;
    setBusy('saving');
    setProblems(null);
    try {
      const result = await putRoutingPolicy(preparePolicyForSave(draft, base, Date.now()));
      if (!result.ok) {
        setProblems(result.problems);
        return;
      }
      cancelEdit();
      await load(); // refresh the summary from the newly-stored policy
    } catch (e) {
      setProblems([e instanceof Error ? e.message : String(e)]);
    } finally {
      setBusy('idle');
    }
  };

  const routingColumns = useMemo<ColumnDef<RoutingSummaryRow>[]>(
    () => [
      {
        accessorKey: 'capability',
        header: sortableHeader('Capability'),
        cell: ({ getValue }) => (
          <span className="font-medium">{capabilityLabel(getValue<Capability>())}</span>
        ),
      },
      {
        accessorKey: 'primaryVendorId',
        header: 'Primary',
        cell: ({ row }) => {
          const capability = row.original.capability;
          if (editing && draft) {
            const options = eligiblePrimaryVendors(vendors, capability);
            const current =
              draft.routes.find((r) => r.capability === capability)?.primaryVendorId ??
              row.original.primaryVendorId;
            return (
              <Select
                value={current}
                onChange={(e) => {
                  // Any edit invalidates a prior preview (preview-before-save).
                  setDraft(applyPrimarySwap(draft, capability, e.target.value));
                  setPreview(null);
                  setProblems(null);
                }}
              >
                {options.map((v) => (
                  <option key={v.id} value={v.id}>
                    {v.displayName}
                  </option>
                ))}
              </Select>
            );
          }
          return (
            <div className="flex items-center gap-2">
              <span>{vendorName(vendors, row.original.primaryVendorId)}</span>
              <Badge tone={primaryHealthTone(row.original.primaryActive)}>
                {row.original.primaryActive ? 'active' : 'inactive'}
              </Badge>
            </div>
          );
        },
      },
      {
        id: 'fallbacks',
        header: 'Fallbacks',
        cell: ({ row }) =>
          row.original.fallbackVendorIds.length === 0 ? (
            <span className="text-slate-400">—</span>
          ) : (
            <span className="text-sm">
              {row.original.fallbackVendorIds.map((id) => vendorName(vendors, id)).join(' → ')}
            </span>
          ),
      },
      {
        id: 'bengali',
        header: 'Bengali route',
        cell: ({ row }) =>
          row.original.hasBengaliSelector ? (
            <Badge tone="info">bn selector</Badge>
          ) : (
            <span className="text-slate-400">—</span>
          ),
      },
      {
        id: 'canary',
        header: 'Canary',
        cell: ({ row }) => {
          const c = row.original.canary;
          return c ? (
            <Badge tone="warn">
              {c.percent}% → {vendorName(vendors, c.vendorId)}
            </Badge>
          ) : (
            <span className="text-slate-400">—</span>
          );
        },
      },
      {
        accessorKey: 'enabled',
        header: 'Enabled',
        cell: ({ getValue }) => (
          <Badge tone={getValue<boolean>() ? 'success' : 'neutral'}>
            {getValue<boolean>() ? 'on' : 'off'}
          </Badge>
        ),
      },
    ],
    [vendors, editing, draft]
  );

  const vendorColumns = useMemo<ColumnDef<Vendor>[]>(
    () => [
      {
        accessorKey: 'displayName',
        header: sortableHeader('Vendor'),
        cell: ({ row }) => (
          <div className="flex flex-col">
            <span className="font-medium">{row.original.displayName}</span>
            <span className="font-mono text-xs text-slate-400">{row.original.id}</span>
          </div>
        ),
      },
      {
        accessorKey: 'status',
        header: sortableHeader('Status'),
        cell: ({ row }) => (
          <Badge tone={vendorStatusTone(row.original.status)}>{row.original.status}</Badge>
        ),
      },
      {
        id: 'bengali',
        header: 'Bengali',
        cell: ({ row }) =>
          row.original.supportsBengali ? (
            <Badge tone="success">yes</Badge>
          ) : (
            <span className="text-slate-400">no</span>
          ),
      },
      {
        id: 'capabilities',
        header: 'Capabilities',
        cell: ({ row }) => (
          <div className="flex flex-wrap gap-1">
            {row.original.capabilities.map((cap: Capability) => (
              <Badge key={cap} tone="neutral">
                {cap}
              </Badge>
            ))}
          </div>
        ),
      },
    ],
    []
  );

  if (loading && !data) return <Spinner label="Loading vendor routing…" />;

  if (error) {
    return (
      <>
        <PageHeader title="Vendor routing" description="How each capability routes to a vendor." />
        <Card>
          <p className="text-sm text-red-600">Could not load vendor routing: {error}</p>
        </Card>
      </>
    );
  }

  if (!data) return null;

  const activeVendors = vendors.filter((v) => v.status === 'active').length;
  const bengaliRoutes = data.routing.filter((r) => r.hasBengaliSelector).length;
  const inactivePrimaries = data.routing.filter((r) => !r.primaryActive).length;
  const canSave = editing && preview !== null && swaps.length > 0 && busy === 'idle';

  return (
    <>
      <PageHeader
        title="Vendor routing"
        description={`Capability → vendor policy (v${data.policyVersion}).`}
      />

      <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
        <StatCard
          label="Active vendors"
          value={activeVendors}
          hint={`${vendors.length} in registry`}
        />
        <StatCard label="Bengali-routed capabilities" value={bengaliRoutes} />
        <StatCard
          label="Routes with inactive primary"
          value={inactivePrimaries}
          hint={inactivePrimaries > 0 ? 'needs attention' : 'all healthy'}
        />
      </div>

      <Card
        title="Capability routing"
        action={
          editing ? (
            <div className="flex items-center gap-2">
              <Button variant="ghost" onClick={cancelEdit} disabled={busy !== 'idle'}>
                Cancel
              </Button>
              <Button
                variant="secondary"
                onClick={runPreview}
                disabled={swaps.length === 0 || busy !== 'idle'}
              >
                {busy === 'previewing' ? 'Previewing…' : 'Preview changes'}
              </Button>
              <Button onClick={save} disabled={!canSave}>
                {busy === 'saving' ? 'Saving…' : 'Save'}
              </Button>
            </div>
          ) : (
            <Button variant="secondary" onClick={enterEdit} disabled={busy !== 'idle'}>
              {busy === 'entering' ? 'Loading…' : 'Edit routing'}
            </Button>
          )
        }
      >
        {editing ? (
          <p className="mb-3 text-xs text-slate-500">
            Swap a capability's primary vendor (active vendors advertising that capability only).
            You must Preview side effects before Save is enabled.
            {swaps.length > 0 ? ` ${swaps.length} pending change(s).` : ''}
          </p>
        ) : null}

        {problems && problems.length > 0 ? (
          <div className="mb-3 rounded-lg border border-rose-200 bg-rose-50 p-3">
            <p className="text-sm font-medium text-rose-700">Could not apply routing change:</p>
            <ul className="mt-1 list-disc pl-5 text-xs text-rose-700">
              {problems.map((p) => (
                <li key={p}>{p}</li>
              ))}
            </ul>
          </div>
        ) : null}

        {editing && preview ? (
          <div className="mb-3 rounded-lg border border-slate-200 bg-slate-50 p-3">
            <p className="text-sm font-medium text-slate-700">
              Preview ({preview.length} change{preview.length === 1 ? '' : 's'})
            </p>
            {preview.length === 0 ? (
              <p className="mt-1 text-xs text-slate-500">No primary-route changes to preview.</p>
            ) : (
              <ul className="mt-1 space-y-1 text-xs text-slate-600">
                {preview.map((p) => (
                  <li key={p.capability}>{previewSummaryLine(p)}</li>
                ))}
              </ul>
            )}
          </div>
        ) : null}

        <AdminTable
          data={data.routing}
          columns={routingColumns}
          searchPlaceholder="Search capability…"
          pageSize={20}
          emptyTitle="No routes configured"
        />
      </Card>

      <Card title="Vendor registry">
        <AdminTable
          data={vendors}
          columns={vendorColumns}
          searchPlaceholder="Search vendor…"
          pageSize={20}
          emptyTitle="No vendors"
        />
      </Card>
    </>
  );
}
