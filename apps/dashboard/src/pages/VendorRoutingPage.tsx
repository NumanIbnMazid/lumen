import type {
  Capability,
  RoutingPolicyChange,
  Vendor,
  VendorChangeSideEffectPreview,
  VendorRoutingPolicy,
} from '@lumen/shared-contracts';
import type { ColumnDef } from '@tanstack/react-table';
import { useEffect, useMemo, useRef, useState } from 'react';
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
  hasOperationalRoutingChanges,
  operationalRoutingFingerprint,
  pendingPrimarySwaps,
  previewSummaryLine,
  reapplyPrimarySwapIntents,
  routingChainProblems,
  routingPolicyChangeSummaryLine,
} from '../lib/vendor-routing-edit.js';
import {
  capabilityLabel,
  primaryHealthTone,
  vendorName,
  vendorStatusTone,
} from '../lib/vendor-routing-view.js';

export function visibleRoutingProblems(
  chainProblems: readonly string[],
  serverProblems: readonly string[] | null
): string[] {
  return [...new Set([...chainProblems, ...(serverProblems ?? [])])];
}

export function RoutingProblemsAlert({ problems }: { problems: readonly string[] }) {
  if (problems.length === 0) return null;
  return (
    <div
      id="routing-errors"
      className="mb-3 rounded-lg border border-rose-200 bg-rose-50 p-3"
      role="alert"
    >
      <p className="text-sm font-medium text-rose-700">Could not apply routing change:</p>
      <ul className="mt-1 list-disc pl-5 text-xs text-rose-700">
        {problems.map((problem) => (
          <li key={problem}>{problem}</li>
        ))}
      </ul>
    </div>
  );
}

export function RoutingPrimaryVendorSelect({
  capability,
  current,
  options,
  problems,
  disabled = false,
  onChange,
}: {
  capability: Capability;
  current: string;
  options: ReadonlyArray<Pick<Vendor, 'id' | 'displayName'>>;
  problems: readonly string[];
  disabled?: boolean;
  onChange: (vendorId: string) => void;
}) {
  const hasCapabilityProblem = problems.some((problem) => problem.startsWith(capability));
  return (
    <Select
      aria-label={`Primary vendor for ${capabilityLabel(capability)}`}
      aria-describedby={[
        `routing-help-${capability}`,
        hasCapabilityProblem ? 'routing-errors' : null,
      ]
        .filter(Boolean)
        .join(' ')}
      aria-invalid={hasCapabilityProblem}
      disabled={disabled}
      value={current}
      onChange={(event) => onChange(event.target.value)}
    >
      {options.map((vendor) => (
        <option key={vendor.id} value={vendor.id}>
          {vendor.displayName}
        </option>
      ))}
    </Select>
  );
}

type FocusTarget = 'edit-entry' | 'first-select' | 'preview' | 'save' | 'conflict-recovery';

export function focusRoutingEditorTarget(root: ParentNode, target: FocusTarget): boolean {
  const selector =
    target === 'edit-entry'
      ? '[data-routing-action="edit-entry"]'
      : target === 'conflict-recovery'
        ? '[data-routing-action="conflict-recovery"]'
        : target === 'save'
          ? '[data-routing-action="save"]'
          : target === 'preview'
            ? '[data-routing-action="preview"]'
            : 'select[aria-label^="Primary vendor for"]';
  const element = root.querySelector<HTMLElement>(selector);
  element?.focus();
  return element !== null && element.ownerDocument.activeElement === element;
}

export function VendorRoutingPage() {
  const [data, setData] = useState<AdminVendorsResponse | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  // Editor state. `base` is the policy we diff/save against; `draft` carries the
  // in-progress swaps. `preview` is cleared on every edit so Save always follows
  // a fresh preview (preview-before-PUT).
  const [base, setBase] = useState<VendorRoutingPolicy | null>(null);
  const [draft, setDraft] = useState<VendorRoutingPolicy | null>(null);
  const [baseRevision, setBaseRevision] = useState(0);
  const [editMode, setEditMode] = useState<'update' | 'repair'>('update');
  const [editorPolicyState, setEditorPolicyState] = useState<{
    state: 'valid' | 'invalid';
    problems: string[];
  } | null>(null);
  const [preview, setPreview] = useState<{
    changes: RoutingPolicyChange[];
    pricing: VendorChangeSideEffectPreview[];
    draftFingerprint: string;
  } | null>(null);
  const [conflict, setConflict] = useState<{ currentVersion: number; message: string } | null>(
    null
  );
  const [status, setStatus] = useState('');
  const [busy, setBusy] = useState<'idle' | 'entering' | 'previewing' | 'saving'>('idle');
  const [problems, setProblems] = useState<string[] | null>(null);
  const [focusTarget, setFocusTarget] = useState<FocusTarget | null>(null);
  const pageRef = useRef<HTMLDivElement>(null);
  const editing = draft !== null && base !== null;

  useEffect(() => {
    if (busy !== 'idle' || !focusTarget || !pageRef.current) return;
    if (focusRoutingEditorTarget(pageRef.current, focusTarget)) setFocusTarget(null);
  }, [focusTarget, busy]);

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
      const response = await fetchRoutingPolicy();
      const policy = response.state === 'valid' ? response.policy : response.suggestedReplacement;
      setBase(policy);
      setDraft(structuredClone(policy));
      setBaseRevision(response.revision);
      setEditMode(response.state === 'valid' ? 'update' : 'repair');
      setEditorPolicyState({
        state: response.state,
        problems: response.state === 'valid' ? [] : response.problems,
      });
      setPreview(null);
      setConflict(null);
      setStatus(
        response.state === 'valid'
          ? `Editing routing policy version ${response.revision}.`
          : `Stored policy version ${response.revision} is invalid and inactive. Review the safe replacement before repairing it.`
      );
      setFocusTarget('first-select');
    } catch (e) {
      setProblems([e instanceof Error ? e.message : String(e)]);
      setFocusTarget('edit-entry');
    } finally {
      setBusy('idle');
    }
  };

  const cancelEdit = () => {
    setBase(null);
    setDraft(null);
    setPreview(null);
    setConflict(null);
    setEditorPolicyState(null);
    setProblems(null);
    setStatus('Routing edit cancelled.');
    setFocusTarget('edit-entry');
  };

  const swaps = base && draft ? pendingPrimarySwaps(base, draft) : [];
  const hasOperationalChanges = base && draft ? hasOperationalRoutingChanges(base, draft) : false;
  const chainProblems = useMemo(() => (draft ? routingChainProblems(draft) : []), [draft]);
  const visibleProblems = useMemo(
    () => visibleRoutingProblems(chainProblems, problems),
    [chainProblems, problems]
  );
  const routingRows = useMemo<RoutingSummaryRow[]>(() => {
    if (!editing || !draft) return data?.routing ?? [];
    return draft.routes.map((route) => {
      const primary = vendors.find((vendor) => vendor.id === route.primaryVendorId);
      return {
        capability: route.capability,
        enabled: route.enabled,
        primaryVendorId: route.primaryVendorId,
        primaryActive:
          primary?.status === 'active' && primary.capabilities.includes(route.capability),
        fallbackVendorIds: route.fallbackVendorIds,
        selectorCount: route.selectors.length,
        hasBengaliSelector: route.selectors.some(
          (selector) =>
            selector.kind === 'language' && selector.match.toLowerCase().startsWith('bn')
        ),
        canary: route.canary ?? null,
      };
    });
  }, [data?.routing, draft, editing, vendors]);

  const runPreview = async () => {
    if (!draft) return;
    if (chainProblems.length > 0) {
      setProblems(chainProblems);
      return;
    }
    setBusy('previewing');
    setProblems(null);
    const submittedDraft = structuredClone(draft);
    const draftFingerprint = operationalRoutingFingerprint(submittedDraft);
    try {
      const res = await previewRoutingPolicy(baseRevision, editMode, submittedDraft);
      if (!res.ok) {
        if (res.kind === 'conflict') {
          setConflict({ currentVersion: res.currentVersion, message: res.message });
          setStatus('Routing policy changed on the server. Your draft is preserved.');
          setFocusTarget('conflict-recovery');
        } else {
          setProblems(res.problems);
          setFocusTarget('preview');
        }
        setPreview(null);
        return;
      }
      setPreview({ changes: res.changes, pricing: res.previews, draftFingerprint });
      setStatus(`Preview complete with ${res.changes.length} operational changes.`);
      setFocusTarget('save');
    } catch (e) {
      setProblems([e instanceof Error ? e.message : String(e)]);
      setFocusTarget('preview');
    } finally {
      setBusy('idle');
    }
  };

  const save = async () => {
    if (!draft || !base) return;
    if (chainProblems.length > 0) {
      setProblems(chainProblems);
      return;
    }
    setBusy('saving');
    setProblems(null);
    const submittedDraft = structuredClone(draft);
    try {
      const result = await putRoutingPolicy(baseRevision, editMode, submittedDraft);
      if (!result.ok) {
        if (result.kind === 'conflict') {
          setConflict({ currentVersion: result.currentVersion, message: result.message });
          setPreview(null);
          setStatus('Save stopped because the routing policy changed. Your draft is preserved.');
          setFocusTarget('conflict-recovery');
        } else {
          setProblems(result.problems);
          setFocusTarget('save');
        }
        return;
      }
      cancelEdit();
      setStatus(`Routing policy version ${result.policyVersion} saved.`);
      await load(); // refresh the summary from the newly-stored policy
    } catch (e) {
      setProblems([e instanceof Error ? e.message : String(e)]);
      setFocusTarget('save');
    } finally {
      setBusy('idle');
    }
  };

  const reloadAfterConflict = async (reapply: boolean) => {
    if (!base || !draft) return;
    const intents = pendingPrimarySwaps(base, draft);
    setBusy('entering');
    setProblems(null);
    try {
      const response = await fetchRoutingPolicy();
      const current = response.state === 'valid' ? response.policy : response.suggestedReplacement;
      const nextDraft = reapply
        ? editMode === 'repair'
          ? structuredClone(draft)
          : response.state === 'valid'
            ? reapplyPrimarySwapIntents(response.policy, intents)
            : structuredClone(draft)
        : structuredClone(current);
      const nextMode = response.state === 'valid' ? 'update' : 'repair';
      const nextHasChanges = hasOperationalRoutingChanges(current, nextDraft);
      setBase(current);
      setDraft(nextDraft);
      setBaseRevision(response.revision);
      setEditMode(nextMode);
      setEditorPolicyState({
        state: response.state,
        problems: response.state === 'valid' ? [] : response.problems,
      });
      setPreview(null);
      setConflict(null);
      setStatus(
        reapply
          ? response.state === 'valid' && !nextHasChanges
            ? 'The latest policy already contains this complete draft. No save is needed.'
            : editMode === 'repair'
              ? 'The complete repair draft was preserved against the latest server revision. Review every route and preview again before saving.'
              : response.state === 'valid'
                ? 'Draft primary-vendor intentions reapplied to the latest policy. Preview again before saving.'
                : 'The complete draft was preserved because the latest server policy also requires repair. Review and preview again before saving.'
          : response.state === 'valid'
            ? `Loaded current routing policy version ${response.revision}; the stale draft was discarded.`
            : `Loaded the latest safe repair for version ${response.revision}; the stale draft was discarded.`
      );
      setFocusTarget(
        reapply && (nextMode === 'repair' || nextHasChanges) ? 'preview' : 'first-select'
      );
    } catch (e) {
      setProblems([e instanceof Error ? e.message : String(e)]);
      setFocusTarget('conflict-recovery');
    } finally {
      setBusy('idle');
    }
  };

  const isOnDeviceVendor = (id: string) => id === 'local' || id === 'moonshine';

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
            const currentIsOnDevice = isOnDeviceVendor(current);
            return (
              <div className="flex flex-col gap-1">
                <RoutingPrimaryVendorSelect
                  capability={capability}
                  current={current}
                  options={options}
                  problems={visibleProblems}
                  disabled={conflict !== null || busy !== 'idle'}
                  onChange={(vendorId) => {
                    setDraft(applyPrimarySwap(draft, capability, vendorId));
                    setPreview(null);
                    setProblems(null);
                  }}
                />
                {currentIsOnDevice ? (
                  <span className="text-[11px] leading-snug text-amber-700">
                    On-device — requires model download on each desktop (Settings → Transcription →
                    Download {current === 'local' ? 'Lumen Local (~85 MB)' : 'Moonshine (~250 MB)'}
                    ). Until downloaded, sessions will show a clear error instead of a transcript.
                  </span>
                ) : null}
              </div>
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
        cell: ({ row }) => {
          const fallbackVendorIds =
            editing && draft
              ? (draft.routes.find((route) => route.capability === row.original.capability)
                  ?.fallbackVendorIds ?? row.original.fallbackVendorIds)
              : row.original.fallbackVendorIds;
          return fallbackVendorIds.length === 0 ? (
            <span className="text-slate-400">—</span>
          ) : (
            <span className="text-sm">
              {fallbackVendorIds.map((id) => vendorName(vendors, id)).join(' → ')}
            </span>
          );
        },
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
    [vendors, editing, draft, visibleProblems, conflict, busy]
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
  const visiblePolicyState =
    editing && editorPolicyState ? editorPolicyState.state : data.policyState;
  const visiblePolicyProblems =
    editing && editorPolicyState ? editorPolicyState.problems : data.policyProblems;
  const visiblePolicyVersion = editing ? baseRevision : data.policyVersion;
  const canSave =
    editing &&
    preview !== null &&
    (hasOperationalChanges || editMode === 'repair') &&
    draft !== null &&
    preview.draftFingerprint === operationalRoutingFingerprint(draft) &&
    chainProblems.length === 0 &&
    conflict === null &&
    busy === 'idle';

  return (
    <div ref={pageRef}>
      <PageHeader
        title="Vendor routing"
        description={`Capability → vendor policy (v${visiblePolicyVersion}).`}
      />
      <p className="sr-only" aria-live="polite" aria-atomic="true">
        {status}
      </p>

      {visiblePolicyState === 'invalid' ? (
        <div className="mb-4 rounded-lg border border-rose-300 bg-rose-50 p-4" role="alert">
          <p className="font-medium text-rose-800">Stored policy is invalid and inactive</p>
          <p className="mt-1 text-sm text-rose-700">
            Transcription and AI routes fail closed until an administrator previews and saves an
            explicit safe repair.
          </p>
          {visiblePolicyProblems.length > 0 ? (
            <ul className="mt-2 list-disc space-y-1 pl-5 text-xs text-rose-700">
              {visiblePolicyProblems.map((problem) => (
                <li key={problem}>{problem}</li>
              ))}
            </ul>
          ) : null}
        </div>
      ) : null}

      <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
        <StatCard
          label="Active vendors"
          value={activeVendors}
          hint={`${vendors.length} in registry`}
        />
        <StatCard label="Bengali-routed capabilities" value={bengaliRoutes} />
        <StatCard
          label={
            visiblePolicyState === 'invalid' ? 'Routing status' : 'Routes with inactive primary'
          }
          value={visiblePolicyState === 'invalid' ? 'Inactive' : inactivePrimaries}
          hint={
            visiblePolicyState === 'invalid'
              ? 'repair required'
              : inactivePrimaries > 0
                ? 'needs attention'
                : 'all healthy'
          }
          tone={visiblePolicyState === 'invalid' || inactivePrimaries > 0 ? 'warn' : 'success'}
        />
      </div>

      <Card
        title="Capability routing"
        action={
          editing ? (
            <div className="flex flex-wrap items-center gap-2">
              <Button variant="ghost" onClick={cancelEdit} disabled={busy !== 'idle'}>
                Cancel
              </Button>
              <Button
                data-routing-action="preview"
                variant="secondary"
                onClick={runPreview}
                disabled={
                  (!hasOperationalChanges && editMode !== 'repair') ||
                  busy !== 'idle' ||
                  conflict !== null
                }
              >
                {busy === 'previewing' ? 'Previewing…' : 'Preview changes'}
              </Button>
              <Button data-routing-action="save" onClick={save} disabled={!canSave}>
                {busy === 'saving' ? 'Saving…' : 'Save'}
              </Button>
            </div>
          ) : (
            <Button
              data-routing-action="edit-entry"
              variant="secondary"
              onClick={enterEdit}
              disabled={busy !== 'idle'}
            >
              {busy === 'entering'
                ? 'Loading…'
                : visiblePolicyState === 'invalid'
                  ? 'Review safe repair'
                  : 'Edit routing'}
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

        <RoutingProblemsAlert problems={visibleProblems} />

        {conflict ? (
          <div className="mb-3 rounded-lg border border-amber-300 bg-amber-50 p-3" role="alert">
            <p className="text-sm font-medium text-amber-900">
              A newer routing policy (v{conflict.currentVersion}) is available.
            </p>
            <p className="mt-1 text-xs text-amber-800">{conflict.message}</p>
            <div className="mt-3 flex flex-wrap gap-2">
              <Button
                data-routing-action="conflict-recovery"
                variant="secondary"
                onClick={() => reloadAfterConflict(true)}
                disabled={busy !== 'idle'}
              >
                {busy === 'entering'
                  ? 'Reloading…'
                  : editMode === 'repair'
                    ? 'Preserve full repair draft'
                    : 'Reapply draft'}
              </Button>
              <Button
                variant="ghost"
                onClick={() => reloadAfterConflict(false)}
                disabled={busy !== 'idle'}
              >
                Reload current—discard draft
              </Button>
            </div>
          </div>
        ) : null}

        {editing && preview ? (
          <output
            className="mb-3 rounded-lg border border-slate-200 bg-slate-50 p-3"
            aria-live="polite"
          >
            <p className="text-sm font-medium text-slate-700">
              Preview ({preview.changes.length} operational change
              {preview.changes.length === 1 ? '' : 's'})
            </p>
            {preview.changes.length === 0 ? (
              <p className="mt-1 text-xs text-slate-500">No operational routing changes.</p>
            ) : (
              <ul className="mt-1 space-y-1 text-xs text-slate-600">
                {preview.changes.map((change, index) => (
                  <li key={`${change.capability}-${change.kind}-${index}`}>
                    {routingPolicyChangeSummaryLine(change)}
                  </li>
                ))}
              </ul>
            )}
            {preview.pricing.length > 0 ? (
              <ul className="mt-2 space-y-1 border-t border-slate-200 pt-2 text-xs text-slate-600">
                {preview.pricing.map((item, index) => (
                  <li key={`${item.capability}-${index}`}>{previewSummaryLine(item)}</li>
                ))}
              </ul>
            ) : null}
          </output>
        ) : null}

        <AdminTable
          data={routingRows}
          columns={routingColumns}
          searchPlaceholder="Search capability…"
          pageSize={20}
          emptyTitle="No routes configured"
        />
        {editing
          ? routingRows.map((route) => (
              <span
                key={route.capability}
                id={`routing-help-${route.capability}`}
                className="sr-only"
              >
                Select the primary vendor for {capabilityLabel(route.capability)}. Choosing an
                existing fallback promotes it and moves the former primary into that fallback
                position.
              </span>
            ))
          : null}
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
    </div>
  );
}
